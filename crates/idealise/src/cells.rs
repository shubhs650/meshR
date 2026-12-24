//! What the lines on a leaf bound, and which of it has a wall

use std::collections::BTreeMap;

use fault::{Fault, Subject};
use geom_api::vector::{Vector, cross, distance, dot, sub, unit};
use geom_model::{Draft, DraftEdge, DraftVertex};
use geom_shape::{Basic, Kind, Place, Surface};

use crate::NO_JOINT;
use crate::lines::Lines;
use crate::walls::{Walls, to_segment};

type Ring = Vec<(usize, bool)>;

/// A part of a leaf between lines
pub struct Cell {
    pub leaf: usize,
    /// With the cell on the left, seen with the leaf's normal towards the eye
    pub loops: Vec<Ring>,
    pub wall: usize,
    /// The solid's faces to which the leaf's normal points, and those behind
    pub front: Vec<usize>,
    pub back: Vec<usize>,
}

/// A step of a ring in the plane of u and v, with the ring's number
struct Step {
    ends: [[f64; 2]; 2],
    ring: usize,
}

/// Which rings bound the same cell. The last number is for what is below everything. A step that runs towards smaller u has its cell below it,
/// and one towards larger u above it, so the way down from the first kind leads to the next ring of the cell.
fn cells_of(rings: &[Vec<Step>], turns: &[i64], period: Option<f64>) -> Vec<usize> {
    let mut group: Vec<usize> = (0..=rings.len()).collect();
    fn first(group: &[usize], mut at: usize) -> usize {
        while group[at] != at {
            at = group[at];
        }
        at
    }
    let ends = rings.iter().flatten().flat_map(|step| step.ends).fold([f64::INFINITY, f64::NEG_INFINITY], |[low, high], [u, _]| [low.min(u), high.max(u)]);
    let tiny = 1e-9 * (ends[1] - ends[0]);
    for (number, ring) in rings.iter().enumerate() {
        let mut starts: Vec<[f64; 2]> = ring.iter().filter(|step| step.ends[1][0] < step.ends[0][0] - tiny)
            .map(|Step { ends: [a, b], .. }| [0, 1].map(|k| 0.63 * a[k] + 0.37 * b[k])).collect();
        if starts.is_empty() && turns[number] == 0 {
            // Both sides of lines along v
            let lowest = ring.iter().map(|step| step.ends[0]).min_by(|a, b| a[1].total_cmp(&b[1]));
            starts.extend(lowest.map(|[u, v]| [u + 3.0 * tiny, v]));
        }
        for [u, v] in starts {
            let mut best: Option<(f64, usize)> = None;
            for step in rings.iter().flatten() {
                let [a, b] = step.ends;
                if !(b[0] > a[0] + tiny) {
                    continue;
                }
                let shifts = if period.is_some() { -3..=3 } else { 0..=0 };
                for k in shifts {
                    let at = u + k as f64 * period.unwrap_or(0.0);
                    if !(at >= a[0] && at <= b[0]) {
                        continue;
                    }
                    let height = a[1] + (at - a[0]) / (b[0] - a[0]) * (b[1] - a[1]);
                    let room = 1e-9 * (v.abs() + height.abs());
                    if height < v - room && best.is_none_or(|best| height > best.0) {
                        best = Some((height, step.ring));
                    }
                }
            }
            let below = best.map_or(rings.len(), |best| best.1);
            let (a, b) = (first(&group, number), first(&group, below));
            group[a.min(b)] = a.max(b);
        }
    }
    (0..=rings.len()).map(|ring| first(&group, ring)).collect()
}

/// The next ring step for each: from the end of a line, the one that has the same cell on its left
fn rings_of(draft: &Draft, surface: &Surface, lines: &[usize]) -> Result<Vec<Ring>, Fault> {
    let mut out: BTreeMap<usize, Vec<(usize, bool)>> = BTreeMap::new();
    for &line in lines {
        let [start, end] = draft.edges[line].ends;
        out.entry(start).or_default().push((line, true));
        out.entry(end).or_default().push((line, false));
    }
    let mut next: BTreeMap<(usize, bool), (usize, bool)> = BTreeMap::new();
    for (&vertex, steps) in &out {
        let at = draft.vertices[vertex].point;
        let normal = surface.at(surface.project(at).uv).normal;
        let long = steps.iter().map(|step| {
            let path = &draft.edges[step.0].path;
            let points: Vec<Vector> = path.parameters().into_iter().map(|t| path.at(t).point).collect();
            points.windows(2).map(|pair| distance(pair[0], pair[1])).sum::<f64>()
        });
        let far = 0.01 * long.fold(f64::INFINITY, f64::min);
        let ways: Vec<Vector> = steps.iter().map(|&(line, is_forward)| {
            let path = &draft.edges[line].path;
            let range = path.range();
            let sign = if is_forward { 1.0 } else { -1.0 };
            let end = if is_forward { range.low } else { range.high };
            let speed = path.at(end).first;
            let by = far / dot(speed, speed).sqrt();
            sub(path.at(end + sign * by.min(0.3 * (range.high - range.low))).point, at)
        }).collect();
        let x = unit(ways[0]).unwrap_or([1.0, 0.0, 0.0]);
        let y = cross(normal, x);
        let mut order: Vec<(f64, usize)> = ways.iter().enumerate().map(|(k, &way)| (dot(way, y).atan2(dot(way, x)), k)).collect();
        order.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (k, &(angle, step)) in order.iter().enumerate() {
            let before = order[(k + order.len() - 1) % order.len()];
            if k > 0 && angle - before.0 < 1e-6 {
                let detail = format!("two lines leave {} in the same direction", draft.vertices[vertex].name);
                return Err(Fault::new(NO_JOINT, Subject::Request, detail).at(at));
            }
            // Whoever comes in along this one goes on along the next one clockwise.
            let (line, is_forward) = steps[step];
            next.insert((line, !is_forward), steps[before.1]);
        }
    }
    let mut rings = Vec::new();
    let mut is_done: BTreeMap<(usize, bool), bool> = BTreeMap::new();
    for &line in lines {
        for start in [(line, true), (line, false)] {
            let mut ring = Vec::new();
            let mut step = start;
            while !is_done.contains_key(&step) {
                is_done.insert(step, true);
                ring.push(step);
                step = next[&step];
            }
            if !ring.is_empty() {
                rings.push(ring);
            }
        }
    }
    Ok(rings)
}

/// The same ball with its poles away from the lines
fn turned(surface: &Surface, points: &[Vector]) -> Surface {
    let Surface::Basic(Basic { place, kind: Kind::Sphere { radius } }) = surface else { return surface.clone() };
    let ways = [[0.0, 0.0, 1.0], [0.36, 0.48, 0.8], [0.8, 0.0, 0.6], [0.0, 0.8, 0.6], [0.6, 0.64, 0.48], [-0.48, 0.36, 0.8], [0.8, -0.6, 0.0], [0.48, 0.8, -0.36]];
    let room = |way: Vector| {
        let poles = [1.0, -1.0].map(|sign| [0, 1, 2].map(|k| place.origin[k] + sign * radius * way[k]));
        points.iter().map(|&point| distance(point, poles[0]).min(distance(point, poles[1]))).fold(f64::INFINITY, f64::min)
    };
    let best = ways.into_iter().map(|way| place.direction(way)).map(|way| (room(way), way)).max_by(|a, b| a.0.total_cmp(&b.0));
    let Some((_, way)) = best else { return surface.clone() };
    let x = if dot(way, place.x).abs() < 0.9 { place.x } else { place.y };
    // Its normals stay, and so does the sense in which u and v turn.
    Place::along(place.origin, way, x).map_or_else(|| surface.clone(), |place| Surface::Basic(Basic { place, kind: Kind::Sphere { radius: *radius } }))
}

/// A draft with the spots and lines, but without faces
pub fn frame(lines: &Lines) -> Draft {
    let mut draft = Draft::default();
    for (number, spot) in lines.spots.iter().enumerate() {
        draft.vertices.push(DraftVertex { name: format!("corner {}", number), point: spot.at, from: vec![number] });
    }
    for (number, line) in lines.lines.iter().enumerate() {
        let ends = line.ends.unwrap_or_else(|| {
            draft.vertices.push(DraftVertex { name: format!("on line {}", number), point: line.path.at(line.path.range().low).point, from: Vec::new() });
            [draft.vertices.len() - 1; 2]
        });
        let range = line.path.range();
        let off = [(range.low, ends[0]), (range.high, ends[1])].map(|(t, end)| distance(line.path.at(t).point, draft.vertices[end].point));
        draft.edges.push(DraftEdge { name: format!("line {}", number), ends, path: line.path.clone(), off: off[0].max(off[1]), from: vec![number], length: None });
    }
    draft
}

/// The cells of a leaf that have a wall, and the leaf's surface as they need it
pub fn find(draft: &Draft, walls: &Walls, lines: &Lines, leaf: usize) -> Result<(Surface, Vec<Cell>), Fault> {
    let own: Vec<usize> = (0..lines.lines.len()).filter(|&line| lines.lines[line].leaves.contains(&leaf)).collect();
    let points: Vec<Vector> = own.iter().flat_map(|&line| {
        let path = &draft.edges[line].path;
        path.parameters().into_iter().map(|t| path.at(t).point)
    }).collect();
    let surface = turned(&walls.leaves[leaf].surface, &points);
    let rings = rings_of(draft, &surface, &own)?;
    let ranges = surface.range();

    // The rings in u and v. If v closes too, it is cut where no line is.
    let trace = draft.trace(&rings, &surface);
    let mut steps: Vec<Vec<Step>> = trace.loops.iter().enumerate().map(|(ring, stretches)| {
        let pairs = stretches.iter().flat_map(|stretch| stretch.samples.windows(2).map(|pair| [pair[0].1, pair[1].1]));
        pairs.map(|ends| Step { ends, ring }).collect()
    }).collect();
    let no = |detail: &str| {
        let name = &walls.leaves[leaf].sides.first().map_or(String::new(), |side| format!("face {}", side.0));
        Fault::new(NO_JOINT, Subject::Request, format!("the lines on the wall of {} {}", name, detail)).at(points.first().copied().unwrap_or([0.0; 3]))
    };
    let turns = trace.turns(ranges).ok_or_else(|| no("don't close"))?;
    if let Some(period) = ranges[1].period {
        if turns.iter().any(|turns| turns[1] != 0) {
            return Err(Fault::new(fault::NOT_SUPPORTED, Subject::Request, String::from("lines around the thin way of a ring")));
        }
        let mut heights: Vec<[f64; 2]> = steps.iter().map(|ring| {
            let all = ring.iter().flat_map(|step| step.ends).map(|uv| uv[1]);
            all.fold([f64::INFINITY, f64::NEG_INFINITY], |[low, high], v| [low.min(v), high.max(v)])
        }).map(|[low, high]| [low.rem_euclid(period), low.rem_euclid(period) + high - low]).collect();
        heights.sort_by(|a, b| a[0].total_cmp(&b[0]));
        // The widest gap between them
        let (mut top, mut widest) = (heights.last().map_or(0.0, |last| last[1]) - period, (0.0, 0.0));
        for [low, high] in &heights {
            if low - top > widest.0 {
                widest = (low - top, top.max(low - 0.5 * (low - top)));
            }
            top = top.max(*high);
        }
        if widest.0 < 1e-6 * period {
            return Err(Fault::new(fault::NOT_SUPPORTED, Subject::Request, String::from("lines all around a ring")));
        }
        for ring in &mut steps {
            let low = ring.iter().map(|step| step.ends[0][1]).fold(f64::INFINITY, f64::min);
            let by = widest.1 + (low - widest.1).rem_euclid(period) - low;
            ring.iter_mut().flat_map(|step| &mut step.ends).for_each(|uv| uv[1] += by);
        }
    }
    let around: Vec<i64> = turns.iter().map(|turns| turns[0]).collect();
    let mut group = cells_of(&steps, &around, ranges[0].period);
    if ranges[1].period.is_some() {
        // What is below everything goes on above everything: the rings with a cell above them and nothing higher
        let bottom = group[rings.len()];
        let height = |ring: &Vec<Step>| ring.iter().map(|step| step.ends[0][1]).fold(f64::NEG_INFINITY, f64::max);
        if let Some(top) = (0..rings.len()).filter(|&ring| around[ring] > 0).max_by(|&a, &b| height(&steps[a]).total_cmp(&height(&steps[b]))) {
            let top = group[top];
            group.iter_mut().filter(|cell| **cell == top).for_each(|cell| *cell = bottom);
        }
    }

    // Below everything or above it, there is a part of the surface only if it ends at a pole or a tip.
    let has_end = |v: f64| ranges[1].period.is_some() || v.is_finite() && virtual_topo::is_tip_or_pole(&surface, v);
    let mut cells = Vec::new();
    for cell in 0..=rings.len() {
        let own: Vec<usize> = (0..rings.len()).filter(|&ring| group[ring] == cell).collect();
        let is_lowest = cell == group[rings.len()];
        let is_highest = own.iter().any(|&ring| around[ring] > 0) && own.iter().all(|&ring| around[ring] >= 0);
        if own.is_empty() && !is_lowest || is_lowest && !has_end(ranges[1].low) || is_highest && !has_end(ranges[1].high) {
            continue;
        }
        let loops: Vec<Ring> = own.iter().map(|&ring| rings[ring].clone()).collect();
        if let Some(found) = judged(draft, walls, &surface, leaf, loops)? {
            cells.push(found);
        }
    }
    Ok((surface, cells))
}

/// How many places a cell has along u and v, and how many if none of them is in it
const GRIDS: [usize; 3] = [12, 40, 120];

/// How many places away from its lines tell enough of a cell
const ENOUGH: usize = 5;

/// A cell with its wall, or none if there is no material
fn judged(draft: &Draft, walls: &Walls, surface: &Surface, leaf: usize, loops: Vec<Ring>) -> Result<Option<Cell>, Fault> {
    let trace = draft.trace(&loops, surface);
    let steps: Vec<[Vector; 2]> = loops.iter().flatten().flat_map(|&(line, _)| {
        let path = &draft.edges[line].path;
        let points: Vec<Vector> = path.parameters().into_iter().map(|t| path.at(t).point).collect();
        points.windows(2).map(|pair| [pair[0], pair[1]]).collect::<Vec<_>>()
    }).collect();
    // Beside a joint, there is the inside of the other wall and no side of this one.
    let room = 0.6 * walls.walls.iter().map(|wall| wall.thickness).fold(0.0, f64::max);
    let mut places: Vec<(f64, Vector)> = Vec::new();
    for count in GRIDS {
        let found = virtual_topo::places(surface, &trace, count).into_iter().map(|uv| surface.at(uv).point);
        places = found.map(|point| (steps.iter().map(|&step| to_segment(point, step)).fold(f64::INFINITY, f64::min), point)).collect();
        if places.iter().filter(|place| place.0 > room).count() >= ENOUGH {
            break;
        }
    }
    places.sort_by(|a, b| b.0.total_cmp(&a.0));
    let deep = places.iter().filter(|place| place.0 > room).count();
    places.truncate(deep.max(ENOUGH));
    let sides = &walls.leaves[leaf].sides;
    let thick = walls.leaves[leaf].walls.iter().map(|&wall| walls.walls[wall].thickness).fold(0.0, f64::max);
    let beside = |point: Vector, is_front: bool| {
        let near = sides.iter().filter(|side| side.1 == is_front).filter_map(|&(face, _)| Some((walls.sides[&face].holds(point)?, face)));
        near.filter(|near| near.0 <= 1.5 * thick).min_by(|a, b| a.0.total_cmp(&b.0)).map(|near| near.1)
    };
    let (mut both, mut one, mut none) = (BTreeMap::<[usize; 2], usize>::new(), 0, 0);
    for &(_, point) in &places {
        match [beside(point, true), beside(point, false)] {
            [Some(front), Some(back)] => *both.entry([front, back]).or_default() += 1,
            [None, None] => none += 1,
            _ => one += 1,
        }
    }
    let full: usize = both.values().sum();
    let at = places.first().map(|place| place.1);
    let fault = |detail: String| {
        let fault = Fault::new(NO_JOINT, Subject::Face(sides[0].0 as u32), format!("in the wall behind face {}, {}", sides[0].0, detail));
        if let Some(at) = at { fault.at(at) } else { fault }
    };
    if places.is_empty() {
        return Err(fault(String::from("a part is too narrow to look into")));
    }
    if 10 * full <= places.len() && none > one {
        return Ok(None);
    }
    if 10 * none > places.len() || 2 * full < places.len() {
        return Err(fault(format!("a part has material at {} of {} places, only one side of a wall at {}, and nothing at {}", full, places.len(), one, none)));
    }
    let (&[front, back], &most) = both.iter().max_by_key(|entry| entry.1).expect("there is one");
    let wall = walls.leaves[leaf].walls.iter().copied().find(|&wall| {
        let faces = walls.walls[wall].faces;
        faces == [front, back] || faces == [back, front]
    });
    let Some(wall) = wall else {
        return Err(fault(format!("faces {} and {} are at its sides and aren't a wall", front, back)));
    };
    // Other pairs of faces on the same surfaces are fine, as on both sides of a line that only one side has.
    let is_like = |&[a, b]: &[usize; 2]| {
        let own = walls.leaves[leaf].walls.iter().map(|&wall| &walls.walls[wall]).find(|wall| wall.faces == [a, b] || wall.faces == [b, a]);
        own.is_some_and(|own| (own.thickness - walls.walls[wall].thickness).abs() <= 0.02 * own.thickness)
    };
    let like: usize = both.iter().filter(|(pair, _)| is_like(pair)).map(|(_, count)| count).sum();
    if 10 * like < 9 * full {
        return Err(fault(format!("a part has more than one thickness: {} of {} places are between faces {} and {}", most, full, front, back)));
    }
    let list = |side: usize| {
        let mut faces: Vec<usize> = both.keys().map(|pair| pair[side]).collect();
        faces.sort();
        faces.dedup();
        faces
    };
    Ok(Some(Cell { leaf, loops, wall, front: list(0), back: list(1) }))
}
