//! What lines on a surface bound

use std::collections::BTreeMap;

use fault::{Fault, NOT_SUPPORTED, Reason, Subject};
use geom_api::Range;
use geom_api::vector::{Vector, cross, distance, dot, sub, unit};
use geom_model::{Draft, Stretch};
use geom_shape::{Basic, Kind, Place, Surface};

use crate::is_tip_or_pole;
use crate::region::traced;

/// Edges that follow each other, and whether each one runs forward
pub type Ring = Vec<(usize, bool)>;

/// A step of a ring in the plane of u and v, with the ring's number
struct Step {
    ends: [[f64; 2]; 2],
    ring: usize,
    /// Whether it only leads over the gap between two edges that don't quite meet. Such steps cross others next to the vertex.
    is_joint: bool,
    /// How far the line may be away from this straight step, along u and along v
    bend: [f64; 2],
}

/// How far a line may be away from the straight step between two places on it, going by how much it turns to the steps before and after
fn bend(before: Option<[f64; 2]>, [a, b]: [[f64; 2]; 2], after: Option<[f64; 2]>) -> [f64; 2] {
    let way = [b[0] - a[0], b[1] - a[1]];
    let by = |other: [f64; 2]| {
        let next = [other[0] - b[0], other[1] - b[1]];
        let long = |way: [f64; 2]| way[0].abs().max(way[1].abs());
        let part = long(way) / long(next).max(f64::MIN_POSITIVE);
        [0, 1].map(|k| (next[k] * part - way[k]).abs() / 4.0)
    };
    let mirrored = before.map(|[u, v]| [a[0] + b[0] - u, a[1] + b[1] - v]);
    let all: Vec<[f64; 2]> = mirrored.into_iter().chain(after).map(by).filter(|by| by[0].is_finite() && by[1].is_finite()).collect();
    [0, 1].map(|k| all.iter().map(|by| by[k]).fold(0.0, f64::max))
}

/// The steps that run towards larger u, by where they are
struct Above<'a> {
    low: f64,
    /// How wide a column is
    wide: f64,
    columns: Vec<Vec<&'a Step>>,
}

impl<'a> Above<'a> {
    /// Steps no longer than `tiny` along u don't count.
    fn new(rings: &'a [Vec<Step>], [low, high]: [f64; 2], tiny: f64) -> Above<'a> {
        let steps: Vec<&Step> = rings.iter().flatten().filter(|step| step.ends[1][0] > step.ends[0][0] + tiny).collect();
        let count = steps.len().clamp(1, 1 << 16);
        let mut above = Above { low, wide: (high - low) / count as f64, columns: vec![Vec::new(); count] };
        for step in steps {
            let [first, last] = step.ends.map(|end| above.column(end[0]));
            above.columns[first..=last].iter_mut().for_each(|column| column.push(step));
        }
        above
    }

    fn column(&self, u: f64) -> usize {
        // What is outside, or not a number, counts to the first or the last one.
        (((u - self.low) / self.wide).max(0.0) as usize).min(self.columns.len() - 1)
    }

    /// All steps that may pass a place
    fn near(&self, u: f64) -> impl Iterator<Item = &'a Step> + '_ {
        self.columns[self.column(u)].iter().copied()
    }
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
    let tall = rings.iter().flatten().flat_map(|step| step.ends).fold([f64::INFINITY, f64::NEG_INFINITY], |[low, high], [_, v]| [low.min(v), high.max(v)]);
    let near = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).abs() <= tiny && (a[1] - b[1]).abs() <= 1e-9 * (tall[1] - tall[0]);
    let above = Above::new(rings, [ends[0], ends[1]], tiny);
    // Next to a vertex that isn't quite on its edges, one line may pass on the wrong side of another by as much as the gap there.
    let gap = rings.iter().flatten().filter(|step| step.is_joint).fold([0.0_f64; 2], |gap, Step { ends: [a, b], .. }| [0, 1].map(|k| gap[k].max((a[k] - b[k]).abs())));
    for (number, ring) in rings.iter().enumerate() {
        // With the step itself, whose other way is in the ring on its other side and is as high but for rounding
        let mut starts: Vec<([f64; 2], [[f64; 2]; 2], [f64; 2])> = ring.iter().filter(|step| !step.is_joint && step.ends[1][0] < step.ends[0][0] - tiny)
            .map(|Step { ends: [a, b], bend, .. }| ([0, 1].map(|k| 0.63 * a[k] + 0.37 * b[k]), [*a, *b], *bend)).collect();
        if starts.is_empty() && turns[number] == 0 {
            // Both sides of lines along v
            let lowest = ring.iter().map(|step| step.ends[0]).min_by(|a, b| a[1].total_cmp(&b[1]));
            starts.extend(lowest.map(|[u, v]| ([u + 3.0 * tiny, v], [[f64::NAN; 2]; 2], [0.0; 2])));
        }
        // What is below each of them, and whether that is clear. Where one line leaves another without a corner, both are as high for a while, and
        // nobody can say which one is below.
        let mut links: Vec<(usize, bool)> = Vec::new();
        for ([u, v], own, bend) in starts {
            let steepness = |[a, b]: [[f64; 2]; 2]| if a[0] == b[0] { 0.0 } else { ((b[1] - a[1]) / (b[0] - a[0])).abs() };
            let own_gap = if own[0][0].is_nan() { 0.0 } else { gap[1] + bend[1] + (gap[0] + bend[0]) * steepness(own) };
            let mut best: Option<(f64, usize)> = None;
            let mut is_clear = true;
            let shifts = if period.is_some() { -3..=3 } else { 0..=0 };
            for k in shifts {
                let by = k as f64 * period.unwrap_or(0.0);
                let at = u + by;
                for step in above.near(at) {
                    let [a, b] = step.ends;
                    let is_itself = near([own[1][0] + by, own[1][1]], a) && near([own[0][0] + by, own[0][1]], b);
                    if !(at >= a[0] && at <= b[0]) || is_itself {
                        continue;
                    }
                    let height = a[1] + (at - a[0]) / (b[0] - a[0]) * (b[1] - a[1]);
                    let room = 1e-9 * (v.abs() + height.abs());
                    is_clear &= (height - v).abs() > room + 2.0 * own_gap + step.bend[1] + (2.0 * gap[0] + step.bend[0]) * steepness([a, b]);
                    if height < v - room && best.is_none_or(|best| height > best.0) {
                        best = Some((height, step.ring));
                    }
                }
            }
            links.push((best.map_or(rings.len(), |best| best.1), is_clear));
        }
        let any_clear = links.iter().any(|link| link.1);
        for (below, _) in links.into_iter().filter(|link| link.1 || !any_clear) {
            let (a, b) = (first(&group, number), first(&group, below));
            group[a.min(b)] = a.max(b);
        }
    }
    (0..=rings.len()).map(|ring| first(&group, ring)).collect()
}

/// The next ring step for each: from the end of a line, the one that has the same cell on its left
fn rings_of(draft: &Draft, surface: &Surface, lines: &[usize], reason: Reason) -> Result<Vec<Ring>, Fault> {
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
            let points: Vec<Vector> = path.points();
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
                return Err(Fault::new(reason, Subject::Request, detail).at(at));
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

/// The parts of a surface between lines, which are edges of the draft: each by its rings, with the part on the left as seen with the normal towards
/// the eye. A line that only leads into a part is in its ring twice. What goes on without an end isn't a part. With them comes the surface as they
/// need it: a ball may be turned. `what` is the lines' name in a fault for `reason`.
pub fn cells(draft: &Draft, surface: &Surface, lines: &[usize], reason: Reason, what: &str) -> Result<(Surface, Vec<Vec<Ring>>), Fault> {
    let points: Vec<Vector> = lines.iter().flat_map(|&line| {
        let path = &draft.edges[line].path;
        path.points().into_iter()
    }).collect();
    let surface = turned(surface, &points);
    let rings = rings_of(draft, &surface, lines, reason)?;
    let mut ranges = surface.range();

    // The rings in u and v. If v closes too, it is cut where no line is.
    let trace = traced(draft, &surface, &rings).0;
    let mut steps: Vec<Vec<Step>> = trace.loops.iter().enumerate().map(|(ring, stretches)| {
        let is_joint = |stretch: &Stretch| stretch.edge.is_none() && !stretch.samples.iter().all(|sample| is_tip_or_pole(&surface, sample.1[1]));
        stretches.iter().flat_map(|stretch| {
            let (places, is_joint) = (&stretch.samples, is_joint(stretch));
            let at = |k: usize| places.get(k).map(|sample| sample.1);
            (1..places.len()).map(move |k| {
                let ends = [places[k - 1].1, places[k].1];
                Step { ends, ring, is_joint, bend: bend(if k > 1 { at(k - 2) } else { None }, ends, at(k + 1)) }
            })
        }).collect()
    }).collect();
    let no = |detail: &str| Fault::new(reason, Subject::Request, format!("{} {}", what, detail)).at(points.first().copied().unwrap_or([0.0; 3]));
    let mut turns = trace.turns(ranges).ok_or_else(|| no("don't close"))?;
    if ranges.iter().all(|range| range.period.is_some()) && turns.iter().any(|turns| turns[1] != 0) && turns.iter().all(|turns| turns[0] == 0) {
        // Rings around the tube of a torus. A quarter turn of the plane of u and v makes them run along the first parameter, with the same side on
        // their left.
        steps.iter_mut().flatten().for_each(|step| {
            step.ends = step.ends.map(|[u, v]| [v, -u]);
            step.bend = [step.bend[1], step.bend[0]];
        });
        turns.iter_mut().for_each(|turns| *turns = [turns[1], 0]);
        ranges = [ranges[1], Range { low: -ranges[0].high, high: -ranges[0].low, period: ranges[0].period }];
    }
    // Without a line, the whole ring is one part and needs no cut.
    if let Some(period) = ranges[1].period.filter(|_| !rings.is_empty()) {
        if turns.iter().any(|turns| turns[1] != 0) {
            return Err(Fault::new(NOT_SUPPORTED, Subject::Request, String::from("lines around a ring in both ways")));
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
            return Err(Fault::new(NOT_SUPPORTED, Subject::Request, String::from("lines all around a ring")));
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
    let has_end = |v: f64| ranges[1].period.is_some() || v.is_finite() && is_tip_or_pole(&surface, v);
    let mut cells = Vec::new();
    for cell in 0..=rings.len() {
        let own: Vec<usize> = (0..rings.len()).filter(|&ring| group[ring] == cell).collect();
        let is_lowest = cell == group[rings.len()];
        let is_highest = own.iter().any(|&ring| around[ring] > 0) && own.iter().all(|&ring| around[ring] >= 0);
        if own.is_empty() && !is_lowest || is_lowest && !has_end(ranges[1].low) || is_highest && !has_end(ranges[1].high) {
            continue;
        }
        cells.push(own.iter().map(|&ring| rings[ring].clone()).collect());
    }
    Ok((surface, cells))
}
