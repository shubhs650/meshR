//! Edges on faces that go all around, which part a round end or a tip from the side around it. No cut is needed for them.

use std::collections::BTreeSet;

use geom_api::vector::{Vector, add, cross, dot, length, scale, sub, unit};
use geom_model::Draft;
use geom_shape::{Basic, Kind, Place, Surface};
use virtual_topo::{Region, divide_face};

use crate::CUT_UNCLEAR;
use crate::lines::Cutter;
use crate::pieces::draw;

/// How far from the edge of a round end to its top the new edge is, as a part of the height
const UP: f64 = 0.5;
/// How many places along an edge tell where a face goes from there
const PLACES: usize = 24;
/// A face without edges is looked at in a grid of this many places in each direction.
const GRID: usize = 12;

/// The planes that part the round ends of a face from the rest of it: one if the face has a loop, or two if it has none
pub(crate) fn planes(draft: &Draft, face: usize) -> Option<Vec<Surface>> {
    let own = &draft.faces[face];
    if own.loops.len() > 1 || matches!(own.surface, Surface::Basic(Basic { kind: Kind::Plane, .. })) {
        return None;
    }
    let plane = |at: Vector, way: Vector| {
        let any = if way[0].abs() < 0.6 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
        Some(Surface::Basic(Basic { place: Place::along(at, way, cross(any, way))?, kind: Kind::Plane }))
    };
    let Some(ring) = own.loops.first() else {
        let places = Region::new(draft, &own.surface, &own.loops).places(GRID);
        let middle = scale(places.iter().fold([0.0; 3], |sum, &at| add(sum, at)), 1.0 / places.len().max(1) as f64);
        // The two places that are the furthest from each other tell the long way through it.
        let far = |from: Vector| places.iter().copied().fold(from, |far, at| if length(sub(at, from)) > length(sub(far, from)) * (1.0 + 1e-6) { at } else { far });
        let one = far(middle);
        let other = far(one);
        let way = unit(sub(other, one))?;
        let [low, high] = [dot(way, one), dot(way, other)];
        let at = |part: f64| add(middle, scale(way, low + part * (high - low) - dot(way, middle)));
        return Some(vec![plane(at(0.25), way)?, plane(at(0.75), way)?]);
    };
    let mut around: Vec<Vector> = Vec::new();
    let mut inward = [0.0; 3];
    for &(edge, is_forward) in ring {
        let path = &draft.edges[edge].path;
        let range = path.range();
        for k in 0..PLACES {
            let on = path.at(range.low + (range.high - range.low) * (k as f64 + 0.5) / PLACES as f64);
            let normal = unit(own.surface.at(own.surface.project(on.point).uv).normal)?;
            inward = add(inward, scale(cross(normal, on.first), if is_forward { range.high - range.low } else { range.low - range.high }));
            around.push(on.point);
        }
    }
    let middle = scale(around.iter().fold([0.0; 3], |sum, &at| add(sum, at)), 1.0 / around.len() as f64);
    let wide = around.iter().map(|&at| length(sub(at, middle))).fold(0.0, f64::max);
    let top = match own.inner[..] {
        [tip] => draft.vertices[tip].point,
        _ => own.surface.project(add(middle, scale(unit(inward)?, 100.0 * wide))).point,
    };
    let way = unit(sub(top, middle))?;
    let highest = around.iter().map(|&at| dot(way, sub(at, middle))).fold(0.0, f64::max);
    let height = length(sub(top, middle));
    if height <= 2.0 * highest {
        return None;
    }
    Some(vec![plane(add(middle, scale(way, highest + UP * (height - highest))), way)?])
}

/// Draws the only line in which a plane meets a face on it, if that closes.
pub(crate) fn draw_ring(draft: &mut Draft, body: usize, face: usize, plane: &Surface) -> Option<Vec<usize>> {
    let cutter = Cutter::new(draft, body, plane);
    let meeting = cutter.meeting().ok()?;
    let lines: Vec<usize> = (0..meeting.lines.len()).filter(|&line| meeting.lines[line].face == face).collect();
    let &[line] = &lines[..] else { return None };
    if meeting.lines[line].ends.is_some() {
        return None;
    }
    let edges = draw(draft, &meeting, &[line], &BTreeSet::new(), "rim").ok()?;
    divide_face(draft, face, &[edges[&line]], CUT_UNCLEAR).ok()
}

/// The solid with its round ends and tips parted from the sides around them, for each way in which that can be done: one face alone, or two. `may_try` is asked before
/// each one, since a solid with many round faces has very many pairs of them.
pub(crate) fn rimmed(draft: &Draft, body: usize, may_try: &dyn Fn() -> bool) -> Vec<Draft> {
    let faces: Vec<usize> = draft.bodies[body].shells.iter().flatten().map(|side| side.0).collect();
    let one = |draft: &Draft, face: usize| -> Option<Draft> {
        let mut draft = draft.clone();
        let mut parts = vec![face];
        let planes = planes(&draft, face)?;
        if !may_try() {
            return None;
        }
        for plane in planes {
            // The second one is on what the first one left.
            let found = parts.iter().find_map(|&part| {
                let mut next = draft.clone();
                Some((draw_ring(&mut next, body, part, &plane)?, next))
            })?;
            parts.extend(found.0);
            draft = found.1;
        }
        Some(draft)
    };
    let mut found: Vec<Draft> = Vec::new();
    let single: Vec<(usize, Draft)> = faces.iter().filter_map(|&face| Some((face, one(draft, face)?))).collect();
    for (k, (_, with_one)) in single.iter().enumerate() {
        found.push(with_one.clone());
        found.extend(single[k + 1..].iter().filter_map(|(face, _)| one(with_one, *face)));
    }
    found
}
