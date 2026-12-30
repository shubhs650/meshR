//! Divides a solid into a block at each of its corners. `docs/algorithms/blocks.md` has the method.

use std::collections::{BTreeMap, BTreeSet};

use geom_api::vector::{Vector, add, cross, distance, dot, scale, sub, unit};
use geom_model::{Draft, DraftEdge, DraftVertex};
use geom_shape::{Basic, Curve, Free, Kind, Path, Place, SplineSurface, Surface};
use virtual_topo::{divide_face, split_edge};

use crate::{CUT_UNCLEAR, Cut};
use crate::decompose::{EVEN, angle_at};
use crate::opposite::onto;
use crate::pieces::{Panel, cut, part};

/// The most corners of a solid
const CORNERS: usize = 16;

/// The most corners of a face. With more of them the elements around its middle would be too narrow.
const SIDES: usize = 6;

/// Where a vertex on an edge may be to count as its middle: at least this part of the way from both ends
const MIDDLE: f64 = 0.2;

/// How often a solid is cut so that its corners have three sides each. An octahedron needs that twice.
const DEPTH: usize = 3;

/// A new face goes on past its edges by this part of its width.
const BEYOND: f64 = 0.05;

/// The most pieces that a new face has in one direction
const PIECES: usize = 64;

/// The edges between two corners of a solid, from one to the other
#[derive(Clone, Debug)]
struct Ridge {
    edges: Vec<usize>,
    ends: [usize; 2],
    middle: Option<usize>,
}

/// Faces that go on into each other. They are one side of the solid.
#[derive(Clone, Debug)]
struct Side {
    faces: Vec<usize>,
    ridges: Vec<usize>,
    /// The vertex within it from which lines lead to the middles of its ridges, if it has one
    centre: Option<usize>,
    lines: BTreeMap<usize, usize>,
}

#[derive(Debug)]
struct Seen {
    ridges: Vec<Ridge>,
    sides: Vec<Side>,
}

/// The smallest number that is one with this one
fn first(of: &[usize], mut at: usize) -> usize {
    while of[at] != at {
        at = of[at];
    }
    at
}

/// The edges of a solid with the faces on both sides, those that are flat, and to which side each face belongs. Faces belong to one if they go on into each other. None if an edge bends inwards.
struct Outside {
    uses: BTreeMap<usize, Vec<(usize, bool)>>,
    flat: BTreeSet<usize>,
    one: Vec<usize>,
    /// The sides at each vertex that is an end of an edge which isn't flat
    at: BTreeMap<usize, BTreeSet<usize>>,
}

impl Outside {
    fn of(draft: &Draft, shell: &[(usize, bool)]) -> Option<Outside> {
        let mut uses: BTreeMap<usize, Vec<(usize, bool)>> = BTreeMap::new();
        for (place, &(face, _)) in shell.iter().enumerate() {
            let own = &draft.faces[face];
            if own.loops.len() != 1 || !own.inner.is_empty() {
                return None;
            }
            for &(edge, is_forward) in &own.loops[0] {
                uses.entry(edge).or_default().push((place, is_forward));
            }
        }
        let mut one: Vec<usize> = (0..shell.len()).collect();
        let mut flat: BTreeSet<usize> = BTreeSet::new();
        for (&edge, around) in &uses {
            let [(a, _), (b, _)] = around[..] else { return None };
            let (wide, _) = angle_at(draft, shell, edge)?;
            if a == b || wide > 180.0 + EVEN {
                return None;
            }
            if wide >= 180.0 - EVEN {
                flat.insert(edge);
                let (a, b) = (first(&one, a), first(&one, b));
                one[a.max(b)] = a.min(b);
            }
        }
        let one: Vec<usize> = (0..one.len()).map(|place| first(&one, place)).collect();
        let mut at: BTreeMap<usize, BTreeSet<usize>> = BTreeMap::new();
        for (&edge, around) in uses.iter().filter(|use_| !flat.contains(use_.0)) {
            for end in draft.edges[edge].ends {
                at.entry(end).or_default().extend(around.iter().map(|step| one[step.0]));
            }
        }
        Some(Outside { uses, flat, one, at })
    }

    /// The edges at a vertex with four sides, in their order around it
    fn around(&self, draft: &Draft, vertex: usize) -> Option<[usize; 4]> {
        let mut left: Vec<(usize, [usize; 2])> = self.uses.iter().filter(|use_| !self.flat.contains(use_.0) && draft.edges[*use_.0].ends.contains(&vertex)).map(|(&edge, around)| {
            (edge, [self.one[around[0].0], self.one[around[1].0]])
        }).collect();
        if left.len() != 4 {
            return None;
        }
        let (edge, [_, mut side]) = left.remove(0);
        let mut order = vec![edge];
        while !left.is_empty() {
            let next = left.iter().position(|own| own.1.contains(&side))?;
            let (edge, [a, b]) = left.remove(next);
            side = if a == side { b } else { a };
            order.push(edge);
        }
        order.try_into().ok()
    }
}

/// The sides and ridges of a solid, if three of them meet at each corner. None if it isn't like that, or if lines on it lead elsewhere than from the middle of a side to those of its ridges.
fn seen(draft: &Draft, shell: &[(usize, bool)]) -> Option<Seen> {
    let Outside { uses, flat, one, at } = Outside::of(draft, shell)?;
    let own = |place: usize| one[place];
    if at.values().any(|sides| sides.len() > 3) {
        return None;
    }
    let is_corner = |vertex: usize| at.get(&vertex).is_some_and(|sides| sides.len() == 3);
    let mut ridges: Vec<Ridge> = Vec::new();
    let mut known: BTreeMap<usize, usize> = BTreeMap::new();
    let mut sides: Vec<Side> = Vec::new();
    for number in (0..shell.len()).filter(|&place| own(place) == place) {
        let faces: Vec<usize> = (0..shell.len()).filter(|&place| own(place) == number).map(|place| shell[place].0).collect();
        // Each edge around the side by where it starts
        let mut next: BTreeMap<usize, (usize, usize)> = BTreeMap::new();
        for (&edge, around) in uses.iter().filter(|use_| !flat.contains(use_.0)) {
            for &(place, is_forward) in around.iter().filter(|step| own(step.0) == number) {
                let is_forward = is_forward == shell[place].1;
                let [from, to] = draft.edges[edge].ends;
                if next.insert(if is_forward { from } else { to }, (edge, if is_forward { to } else { from })).is_some() {
                    return None;
                }
            }
        }
        let start = *next.keys().find(|&&vertex| is_corner(vertex))?;
        let mut around: Vec<usize> = Vec::new();
        let (mut vertex, mut left) = (start, next.len());
        while left > 0 {
            let from = vertex;
            let mut edges: Vec<usize> = Vec::new();
            let mut between: Vec<usize> = Vec::new();
            loop {
                let (edge, to) = *next.get(&vertex)?;
                if left == 0 {
                    return None;
                }
                left -= 1;
                edges.push(edge);
                vertex = to;
                if is_corner(vertex) {
                    break;
                }
                between.push(vertex);
            }
            let key = *edges.iter().min()?;
            let place = *known.entry(key).or_insert(ridges.len());
            if place == ridges.len() {
                if between.len() > 1 || from == vertex {
                    return None;
                }
                ridges.push(Ridge { edges, ends: [from, vertex], middle: between.first().copied() });
            }
            around.push(place);
            if vertex == start && left > 0 {
                return None;
            }
        }
        if around.len() < 3 || around.len() > SIDES {
            return None;
        }
        // Lines that are there already have to lead from one vertex to all ridges.
        let inner: Vec<usize> = uses.iter().filter(|use_| flat.contains(use_.0) && own(use_.1[0].0) == number).map(|use_| *use_.0).collect();
        let mut side = Side { faces, ridges: around, centre: None, lines: BTreeMap::new() };
        if let Some(&line) = inner.first() {
            let centre = draft.edges[line].ends.into_iter().find(|end| inner.iter().all(|&line| draft.edges[line].ends.contains(end)))?;
            for &line in &inner {
                let [a, b] = draft.edges[line].ends;
                let foot = if a == centre { b } else { a };
                let ridge = *side.ridges.iter().find(|&&ridge| ridges[ridge].middle == Some(foot))?;
                side.lines.insert(ridge, line);
            }
            if side.lines.len() != side.ridges.len() || inner.len() != side.ridges.len() {
                return None;
            }
            side.centre = Some(centre);
        } else if side.faces.len() != 1 {
            return None;
        }
        sides.push(side);
    }
    let corners = at.values().filter(|sides| sides.len() == 3).count();
    // What has no hole through it has as many corners and sides as this, taken with its ridges.
    (corners <= CORNERS && corners + sides.len() == ridges.len() + 2).then_some(Seen { ridges, sides })
}

/// Where half the length of a path is behind it
fn half(path: &Path) -> f64 {
    let range = path.range();
    let steps = 64;
    let place = |k: f64| range.low + (range.high - range.low) * k / steps as f64;
    let points: Vec<Vector> = (0..=steps).map(|k| path.point(place(k as f64))).collect();
    let mut behind = vec![0.0];
    for pair in points.windows(2) {
        behind.push(behind[behind.len() - 1] + distance(pair[0], pair[1]));
    }
    let goal = behind[steps] / 2.0;
    let k = behind.partition_point(|&far| far < goal).clamp(1, steps);
    place(k as f64 - (behind[k] - goal) / (behind[k] - behind[k - 1]))
}

fn mean(points: &[Vector]) -> Vector {
    scale(points.iter().fold([0.0; 3], |sum, &point| add(sum, point)), 1.0 / points.len() as f64)
}

/// The least scaled Jacobian at the corners of a block. It has a corner of the solid, the middles of three ridges, the centres of the sides after each of them, and the centre of the solid.
fn least(corner: Vector, middles: [Vector; 3], centres: [Vector; 3], inside: Vector) -> f64 {
    let at = |from: Vector, to: [Vector; 3]| {
        let [a, b, c] = to.map(|to| unit(sub(to, from)).unwrap_or([0.0; 3]));
        dot(cross(a, b), c)
    };
    let own = at(corner, middles);
    let sign = if own < 0.0 { -1.0 } else { 1.0 };
    let mut least = own.abs();
    for k in 0..3 {
        // The side between ridge k and the next one comes after ridge k.
        let (next, last) = ((k + 1) % 3, (k + 2) % 3);
        least = least.min(-sign * at(middles[k], [corner, centres[k], centres[last]]));
        least = least.min(-sign * at(centres[k], [middles[k], middles[next], inside]));
    }
    least.min(-sign * at(inside, centres))
}

/// The control points of a cubic curve with equal pieces along an edge, from one end to the other. It has as many pieces as it needs to stay on the edge.
fn along(path: &Path, is_forward: bool, near: f64) -> Option<Vec<Vector>> {
    let range = path.range();
    let (from, long) = if is_forward { (range.low, range.high - range.low) } else { (range.high, range.low - range.high) };
    let mut pieces = 1;
    while pieces <= PIECES {
        let step = long / pieces as f64;
        let places: Vec<(Vector, Vector)> = (0..=pieces).map(|k| {
            let on = path.at(from + step * k as f64);
            (on.point, scale(on.first, step / 3.0))
        }).collect();
        let mut points = vec![places[0].0];
        points.extend(places.windows(2).flat_map(|pair| [add(pair[0].0, pair[0].1), sub(pair[1].0, pair[1].1), pair[1].0]));
        let is_near = points.windows(4).step_by(3).all(|own| {
            let middle = scale(add(add(own[0], own[3]), scale(add(own[1], own[2]), 3.0)), 0.125);
            path.project(middle).distance <= near
        });
        if is_near && (pieces > 1 || matches!(path.curve(), Curve::Line { .. } | Curve::Straight(_))) {
            return Some(points);
        }
        pieces *= 2;
    }
    None
}

/// The surface between four curves that bends no more than these: what two surfaces of straight lines between opposite ones have in common. The first one leads from `at` in the direction
/// of u and is straight, `far` is across from it, and `ends` are the others, of which the first one is straight.
fn between(far: &[Vector], other: &[Vector], at: Vector) -> Option<Surface> {
    let corners = [at, other[0], far[0], far[far.len() - 1]];
    let count = [far.len(), other.len()];
    let part = |k: usize, i: usize| i as f64 / (count[k] - 1) as f64;
    let mix = |a: Vector, b: Vector, part: f64| add(scale(a, 1.0 - part), scale(b, part));
    let mut points: Vec<Vec<Vector>> = (0..count[0]).map(|i| (0..count[1]).map(|j| {
        let (u, v) = (part(0, i), part(1, j));
        let low = mix(corners[0], corners[1], u);
        let start = mix(corners[0], corners[2], v);
        let flat = mix(low, mix(corners[2], corners[3], u), v);
        sub(add(mix(low, far[i], v), mix(start, other[j], u)), flat)
    }).collect()).collect();
    // Straight on past all four edges
    let beyond = |line: Vec<Vector>| {
        let by = BEYOND * ((line.len() - 1) / 3) as f64;
        let last = line.len() - 1;
        let past = |from: usize, before: usize, part: f64| add(line[from], scale(sub(line[from], line[before]), part * by));
        let mut all: Vec<Vector> = [3.0, 2.0, 1.0].map(|part| past(0, 1, part)).to_vec();
        all.extend(&line);
        all.extend([1.0, 2.0, 3.0].map(|part| past(last, last - 1, part)));
        all
    };
    points = points.into_iter().map(&beyond).collect();
    let turned: Vec<Vec<Vector>> = (0..points[0].len()).map(|j| beyond(points.iter().map(|line| line[j]).collect())).collect();
    let knots = count.map(|count| {
        let pieces = (count - 1) / 3;
        let by = BEYOND * pieces as f64;
        let mut knots = vec![-by; 4];
        knots.extend((0..=pieces).flat_map(|k| [k as f64; 3]));
        knots.extend([pieces as f64 + by; 4]);
        knots
    });
    let points: Vec<Vec<Vector>> = (0..turned[0].len()).map(|i| turned.iter().map(|line| line[i]).collect()).collect();
    Some(Surface::Free(Box::new(Free::new(SplineSurface::new([3, 3], knots, &points, None)?, [false, false]))))
}

/// The plane through a place with some points on it, with its normal like that of the way from `u` to `v`
fn plane(at: Vector, [u, v]: [Vector; 2], points: &[Vector], near: f64) -> Option<Surface> {
    let place = Place::along(at, unit(cross(sub(u, at), sub(v, at)))?, unit(sub(u, at))?)?;
    points.iter().all(|&point| dot(sub(point, at), place.z).abs() <= near).then_some(Surface::Basic(Basic { place, kind: Kind::Plane }))
}

/// Planes through the lines that lead across the sides of a solid from edge to edge, at right angles to these. A solid whose sides are parted in more than one direction can't be swept as it
/// is, but the pieces between such planes can.
pub(crate) fn along_lines(draft: &Draft, body: usize, near: f64) -> Vec<Surface> {
    let sides: Vec<(usize, bool)> = draft.bodies[body].shells.iter().flatten().copied().collect();
    let Some(outside) = Outside::of(draft, &sides) else { return Vec::new() };
    // The ends and the middle of each line, with the side that it is on
    let lines: Vec<(usize, usize, [Vector; 3])> = outside.flat.iter().map(|&edge| {
        let own = &draft.edges[edge].path;
        let range = own.range();
        (edge, outside.uses[&edge][0].0, [0.0, 0.5, 1.0].map(|part| own.point(range.low + (range.high - range.low) * part)))
    }).collect();
    let mut planes: Vec<Surface> = Vec::new();
    for (_, place, [from, middle, to]) in &lines {
        let (_, normal) = draft.faces[sides[*place].0].surface.away(*middle);
        let up = add(*from, normal);
        let Some(plane) = plane(*from, [*to, up], &[*middle], near) else { continue };
        let is_on = |plane: &Surface, points: &[Vector]| points.iter().all(|&point| plane.away(point).0.abs() <= near);
        // One that ends within the side doesn't part it.
        let along = lines.iter().filter(|other| outside.one[other.1] == outside.one[*place] && is_on(&plane, &other.2));
        let ends: BTreeSet<usize> = along.flat_map(|other| draft.edges[other.0].ends).filter(|end| outside.at.contains_key(end)).collect();
        if ends.len() > 1 && !planes.iter().any(|known| is_on(known, &[*from, *middle, *to, up])) {
            planes.push(plane);
        }
    }
    planes
}

/// Where the blocks of a solid go
struct Plan {
    seen: Seen,
    /// The middle of each ridge, with its parameter if it isn't a vertex yet
    middles: Vec<(Vector, f64)>,
    centres: Vec<Vector>,
    inside: Vector,
    corners: usize,
    /// The least scaled Jacobian of the blocks
    worst: f64,
}

/// None unless three sides meet at each corner, and all bend outwards
fn plan(draft: &Draft, body: usize) -> Option<Plan> {
    let [shell] = &draft.bodies[body].shells[..] else { return None };
    let seen = seen(draft, shell)?;
    let Seen { ridges, sides } = &seen;
    let point = |vertex: usize| draft.vertices[vertex].point;
    let mut middles: Vec<(Vector, f64)> = Vec::new();
    for ridge in ridges {
        let own = &draft.edges[ridge.edges[0]].path;
        middles.push(match ridge.middle {
            Some(vertex) => {
                let long: Vec<f64> = ridge.edges.iter().map(|&edge| draft.edges[edge].path.points().windows(2).map(|pair| distance(pair[0], pair[1])).sum()).collect();
                let part = long[0] / long.iter().sum::<f64>();
                if part.min(1.0 - part) < MIDDLE {
                    return None;
                }
                (point(vertex), 0.0)
            }
            None => { let t = half(own); (own.point(t), t) }
        });
    }
    let centres: Vec<Vector> = sides.iter().map(|side| match side.centre {
        Some(vertex) => point(vertex),
        None => draft.faces[side.faces[0]].surface.project(mean(&side.ridges.iter().map(|&ridge| middles[ridge].0).collect::<Vec<Vector>>())).point,
    }).collect();
    let inside = mean(&centres);
    let corners: BTreeSet<usize> = ridges.iter().flat_map(|ridge| ridge.ends).collect();
    let mut worst = f64::INFINITY;
    for &corner in &corners {
        let own: Vec<usize> = (0..ridges.len()).filter(|&ridge| ridges[ridge].ends.contains(&corner)).collect();
        let &[a, b, c] = &own[..] else { return None };
        let with = |one: usize, other: usize| sides.iter().position(|side| side.ridges.contains(&one) && side.ridges.contains(&other)).map(|side| centres[side]);
        worst = worst.min(least(point(corner), [a, b, c].map(|ridge| middles[ridge].0), [with(a, b)?, with(b, c)?, with(c, a)?], inside));
    }
    let corners = corners.len();
    Some(Plan { seen, middles, centres, inside, corners, worst })
}

/// The edges of a side between the two corners that it has, if there are no more: one row from each of them to the other. None if it has other corners.
fn lens(draft: &Draft, shell: &[(usize, bool)], outside: &Outside, side: usize) -> Option<[Vec<(usize, bool)>; 2]> {
    let mut next: BTreeMap<usize, (usize, bool)> = BTreeMap::new();
    for (&edge, around) in outside.uses.iter().filter(|use_| !outside.flat.contains(use_.0)) {
        for &(place, is_forward) in around.iter().filter(|step| outside.one[step.0] == side) {
            let is_forward = is_forward == shell[place].1;
            next.insert(draft.edges[edge].ends[if is_forward { 0 } else { 1 }], (edge, is_forward));
        }
    }
    let corners: Vec<usize> = next.keys().copied().filter(|vertex| outside.at[vertex].len() > 2).collect();
    let &[a, b] = &corners[..] else { return None };
    let row = |from: usize, to: usize| {
        let mut own = Vec::new();
        let mut vertex = from;
        while (vertex != to || own.is_empty()) && own.len() < next.len() {
            let &(edge, is_forward) = next.get(&vertex)?;
            own.push((edge, is_forward));
            vertex = draft.edges[edge].ends[if is_forward { 1 } else { 0 }];
        }
        (vertex == to).then_some(own)
    };
    Some([row(a, b)?, row(b, a)?])
}

/// The place halfway along a row of edges, and the direction there
fn halfway(draft: &Draft, row: &[(usize, bool)]) -> Option<(Vector, Vector)> {
    let long: Vec<f64> = row.iter().map(|step| draft.edges[step.0].path.points().windows(2).map(|pair| distance(pair[0], pair[1])).sum()).collect();
    let mut left = 0.5 * long.iter().sum::<f64>();
    for (&(edge, is_forward), &long) in row.iter().zip(&long) {
        if left <= long {
            let path = &draft.edges[edge].path;
            let on = path.at(if row.len() == 1 { half(path) } else {
                let part = if is_forward { left / long } else { 1.0 - left / long };
                path.range().low + (path.range().high - path.range().low) * part
            });
            return Some((on.point, scale(unit(on.first)?, if is_forward { 1.0 } else { -1.0 })));
        }
        left -= long;
    }
    None
}

/// Planes of which each brings a solid closer to pieces with three sides at each corner and three ridges or more around each side. No planes if it is there already, and None if it can't get there.
fn first_cuts(draft: &Draft, body: usize) -> Option<Vec<Place>> {
    let [shell] = &draft.bodies[body].shells[..] else { return None };
    let outside = Outside::of(draft, shell)?;
    if outside.at.values().any(|sides| sides.len() > 4) || outside.at.values().filter(|sides| sides.len() > 2).count() > CORNERS {
        return None;
    }
    // A side like that of an orange's slice is parted halfway between its tips.
    for side in (0..shell.len()).filter(|&place| outside.one[place] == place) {
        let Some(rows) = lens(draft, shell, &outside, side) else { continue };
        let [(a, one), (b, other)] = [halfway(draft, &rows[0])?, halfway(draft, &rows[1])?];
        let (across, along) = (sub(b, a), sub(one, other));
        let normal = sub(along, scale(across, dot(along, across) / dot(across, across)));
        return Some(vec![Place::along(a, normal, across)?]);
    }
    let Some((&vertex, _)) = outside.at.iter().find(|own| own.1.len() == 4) else { return Some(Vec::new()) };
    let at = draft.vertices[vertex].point;
    let ways = outside.around(draft, vertex)?.map(|edge| {
        let path = &draft.edges[edge].path;
        let is_start = draft.edges[edge].ends[0] == vertex;
        let on = path.at(if is_start { path.range().low } else { path.range().high });
        scale(on.first, if is_start { 1.0 } else { -1.0 })
    });
    Some((0..2).filter_map(|k| Place::along(at, cross(ways[k], ways[k + 2]), ways[k])).collect())
}

/// The solid cut until no vertex has four sides and no side has only two ridges, with its pieces and the worst shape that their blocks will have. Of several ways the best one is taken.
fn quartered(draft: Draft, body: usize, depth: usize) -> Option<(Draft, Vec<usize>, f64)> {
    let ways = first_cuts(&draft, body)?;
    if ways.is_empty() {
        let worst = plan(&draft, body)?.worst;
        return Some((draft, vec![body], worst));
    }
    if depth == 0 {
        return None;
    }
    let mut best: Option<(Draft, Vec<usize>, f64)> = None;
    for place in ways {
        let mut next = draft.clone();
        let Ok(parts) = cut(&mut next, body, &Cut::through(Surface::Basic(Basic { place, kind: Kind::Plane }))) else { continue };
        let mut done = Some((next, Vec::new(), f64::INFINITY));
        for part in parts {
            done = done.and_then(|(next, mut all, worst)| {
                let (next, parts, own) = quartered(next, part, depth - 1)?;
                all.extend(parts);
                Some((next, all, worst.min(own)))
            });
        }
        if let Some(done) = done.filter(|done| best.as_ref().is_none_or(|best| done.2 > best.2 + 1e-6)) {
            best = Some(done);
        }
    }
    best
}

/// The solid with a block at each of its corners. A corner where four sides meet is parted first. None unless all of it bends outwards, and no block folds.
pub(crate) fn blocked(draft: &Draft, body: usize, near: f64) -> Option<Draft> {
    let (mut draft, pieces, worst) = quartered(draft.clone(), body, DEPTH)?;
    if !(worst > 0.0) {
        return None;
    }
    for piece in pieces {
        draft = divided(&draft, piece, near)?;
    }
    Some(draft)
}

/// One solid with a block at each of its corners
fn divided(draft: &Draft, body: usize, near: f64) -> Option<Draft> {
    let Plan { seen: Seen { ridges, sides }, middles, centres, inside, corners, .. } = plan(draft, body)?;
    let names = format!("blocks of {}", draft.bodies[body].name);
    let point = |draft: &Draft, vertex: usize| draft.vertices[vertex].point;
    let mut draft = draft.clone();
    let new_vertex = |draft: &mut Draft, point: Vector, what: &str| {
        draft.vertices.push(DraftVertex { name: format!("{} of {}", what, names), point, from: Vec::new() });
        draft.vertices.len() - 1
    };
    let mut feet: Vec<usize> = Vec::new();
    for (ridge, &(_, t)) in ridges.iter().zip(&middles) {
        feet.push(match ridge.middle {
            Some(vertex) => vertex,
            None => split_edge(&mut draft, ridge.edges[0], t, None).ok()?.1,
        });
    }
    let mut hubs: Vec<(usize, BTreeMap<usize, usize>)> = Vec::new();
    for (side, &centre) in sides.iter().zip(&centres) {
        if let Some(vertex) = side.centre {
            hubs.push((vertex, side.lines.clone()));
            continue;
        }
        let face = side.faces[0];
        let surface = draft.faces[face].surface.clone();
        let hub = new_vertex(&mut draft, centre, "centre of a side");
        let mut lines: BTreeMap<usize, usize> = BTreeMap::new();
        for &ridge in &side.ridges {
            let to = point(&draft, feet[ridge]);
            let straight = Path::new(Curve::Line { start: centre, direction: sub(to, centre) }, [0.0, 1.0], false);
            let places: Vec<Vector> = (0..=8).map(|k| surface.project(straight.point(k as f64 / 8.0)).point).collect();
            let path = onto(&straight, &surface, &places, near)?;
            let off = [centre, to].iter().zip([path.range().low, path.range().high]).map(|(&at, t)| distance(at, path.point(t))).fold(0.0, f64::max);
            if off > near {
                return None;
            }
            lines.insert(ridge, draft.edges.len());
            draft.edges.push(DraftEdge { name: format!("line {} of {}", draft.edges.len(), names), ends: [hub, feet[ridge]], path, off, from: Vec::new(), length: None });
        }
        let parts = divide_face(&mut draft, face, &lines.values().copied().collect::<Vec<usize>>(), CUT_UNCLEAR).ok()?;
        if parts.len() != side.ridges.len() {
            return None;
        }
        hubs.push((hub, lines));
    }
    let middle = new_vertex(&mut draft, inside, "centre");
    let mut spokes: Vec<usize> = Vec::new();
    for &(hub, _) in &hubs {
        let path = Path::new(Curve::Line { start: inside, direction: sub(point(&draft, hub), inside) }, [0.0, 1.0], false);
        spokes.push(draft.edges.len());
        draft.edges.push(DraftEdge { name: format!("line {} of {}", draft.edges.len(), names), ends: [middle, hub], path, off: 0.0, from: Vec::new(), length: None });
    }
    let mut new: Vec<usize> = Vec::new();
    for ridge in 0..ridges.len() {
        let own: Vec<usize> = (0..sides.len()).filter(|&side| sides[side].ridges.contains(&ridge)).collect();
        let &[one, other] = &own[..] else { return None };
        // From the centre to that of one side, on to the ridge, and back over the other side
        let lines = [one, other].map(|side| hubs[side].1[&ridge]);
        let step = |line: usize, from: usize| (line, draft.edges[line].ends[0] == from);
        let ring = vec![step(spokes[one], middle), step(lines[0], hubs[one].0), step(lines[1], feet[ridge]), step(spokes[other], hubs[other].0)];
        let [far, end] = [(lines[1], hubs[other].0), (lines[0], hubs[one].0)].map(|(line, from)| along(&draft.edges[line].path, draft.edges[line].ends[0] == from, 0.1 * near));
        let (far, end) = (far?, end?);
        let points: Vec<Vector> = far.iter().chain(&end).copied().collect();
        let ways = [one, other].map(|side| point(&draft, hubs[side].0));
        let surface = plane(inside, ways, &points, 0.1 * near).or_else(|| between(&far, &end, inside))?;
        new.push(Panel { surface, loops: vec![ring] }.add(&mut draft, body, &names, new.len()));
    }
    let own: Vec<(usize, bool)> = draft.bodies[body].shells[0].clone();
    let pieces = part(&mut draft, body, &own, &new).ok()?;
    (pieces.len() == corners).then_some(draft)
}
