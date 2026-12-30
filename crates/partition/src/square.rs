//! Cuts square to a wall from edges with an inner corner. `docs/algorithms/cut-from.md` has the method.

use std::cell::OnceCell;
use std::collections::BTreeSet;

use geom_api::vector::{Vector, add, dot, length, scale, sub, unit};
use geom_model::Draft;
use geom_shape::{Path, Surface};
use virtual_topo::Region;

use crate::decompose::{Corner, beside, is_same};
use crate::opposite::{Drawn, draw_lines};
use crate::steps::sides;
use crate::strip::{Row, Strip, WIDE, across, cut_strips, rows};

/// In how many parts an edge is looked at. The ends of the parts are the places where it belongs on the other side of the wall.
const PARTS: usize = 24;

/// How far the cut stays away from edges on the other side of the wall, as a part of the wall's width
const ROOM: f64 = 0.5;

/// The cosine of how far the shortest way through the wall may be off its normal: 5 degrees
const ALONG: f64 = 0.996;

/// Where the material has 270 degrees all along to within this, the surface of the other face goes on square to the wall by itself.
const EVEN: f64 = 20.0;

/// The surfaces of the faces at a row of edges to which a cut may be square: those that go along the whole row, where the corner isn't an even one
pub(crate) fn hosts(draft: &Draft, sides: &[(usize, bool)], row: &Row, near: f64) -> Vec<(usize, Surface)> {
    let is_even = |edge: usize| (0..PARTS).all(|k| {
        let range = draft.edges[edge].path.range();
        let t = range.low + (range.high - range.low) * (k as f64 + 0.5) / PARTS as f64;
        Corner::at(draft, sides, edge, t).is_some_and(|corner| (corner.wide - 270.0).abs() <= EVEN)
    });
    let edges = row.edges();
    if edges.iter().all(|&edge| is_even(edge)) {
        return Vec::new();
    }
    let first = *edges.first().expect("a row has edges");
    let beside: Vec<usize> = sides.iter().map(|side| side.0).filter(|&face| draft.faces[face].loops.iter().flatten().any(|step| step.0 == first)).collect();
    let is_host = |face: &&usize| {
        let surface = &draft.faces[**face].surface;
        edges.iter().all(|&edge| host(draft, sides, edge, surface, near).is_some())
    };
    beside.iter().filter(is_host).map(|&face| (face, draft.faces[face].surface.clone())).collect()
}

/// The face at an edge that is on a surface, and whether its normal points out of the solid
fn host(draft: &Draft, sides: &[(usize, bool)], edge: usize, surface: &Surface, near: f64) -> Option<(usize, bool)> {
    let path = [draft.edges[edge].path.clone()];
    sides.iter().copied().find(|side| {
        let own = &draft.faces[side.0];
        own.loops.iter().flatten().any(|step| step.0 == edge) && is_same(&own.surface, surface, &path, near)
    })
}

/// Where the edges of a row belong on the other side of the wall whose one side is on a surface: straight below them, but not nearer to an edge there than a part of the wall's width
fn feet(draft: &Draft, sides: &[(usize, bool)], row: &Row, surface: &Surface, near: f64) -> Option<Vec<Drawn>> {
    let long = WIDE * row.long(draft);
    let regions: Vec<OnceCell<Region>> = sides.iter().map(|_| OnceCell::new()).collect();
    let is_on = |k: usize, at: Vector| {
        let own = &draft.faces[sides[k].0];
        let on = own.surface.project(at);
        on.distance <= 10.0 * near && regions[k].get_or_init(|| Region::new(draft, &own.surface, &own.loops)).has(on.uv)
    };
    row.edges().into_iter().map(|edge| {
        let (host, is_out) = host(draft, sides, edge, surface, near)?;
        let path = &draft.edges[edge].path;
        let range = path.range();
        let from: Vec<Vector> = (0..=PARTS).map(|k| path.point(range.low + (range.high - range.low) * k as f64 / PARTS as f64)).collect();
        // The nearest face straight below a place
        let below = |&from: &Vector| {
            let into = scale(unit(surface.at(surface.project(from).uv).normal)?, if is_out { -1.0 } else { 1.0 });
            let foot = |k: usize| {
                let on = draft.faces[sides[k].0].surface.project(from);
                let way = sub(on.point, from);
                let is_there = length(way) > 10.0 * near && length(way) <= long && dot(way, into) >= ALONG * length(way);
                (is_there && is_on(k, on.point)).then(|| (k, length(way)))
            };
            (0..sides.len()).filter(|&k| sides[k].0 != host).filter_map(foot).min_by(|a, b| a.1.total_cmp(&b.1))
        };
        // Beside a bore, some places may be over it.
        let (first, wide) = from.iter().filter_map(below).min_by(|a, b| a.1.total_cmp(&b.1))?;
        let there = &draft.faces[sides[first].0].surface;
        let same: Vec<usize> = (0..sides.len()).filter(|&k| {
            let paths: Vec<Path> = draft.faces[sides[k].0].loops.iter().flatten().map(|step| draft.edges[step.0].path.clone()).collect();
            k == first || is_same(&draft.faces[sides[k].0].surface, there, &paths, near)
        }).collect();
        let borders = borders(draft, &same.iter().map(|&k| sides[k].0).collect::<Vec<usize>>());
        let places: Vec<Vector> = from.iter().map(|&from| Some(there.project(aside(draft, &borders, there.project(from).point, ROOM * wide)?).point)).collect::<Option<_>>()?;
        let on: Vec<usize> = places[1..PARTS].iter().map(|&at| same.iter().copied().find(|&k| is_on(k, at))).collect::<Option<_>>()?;
        let faces: BTreeSet<usize> = on.into_iter().map(|k| sides[k].0).collect();
        Some(Drawn { edge, faces: faces.into_iter().collect(), places })
    }).collect()
}

/// The edges of some faces on one surface where that surface goes on into another one, each with its face and how that passes it
fn borders(draft: &Draft, faces: &[usize]) -> Vec<(usize, (usize, bool))> {
    let steps: Vec<(usize, (usize, bool))> = faces.iter().flat_map(|&face| draft.faces[face].loops.iter().flatten().map(move |&step| (face, step))).collect();
    steps.iter().copied().filter(|own| steps.iter().filter(|other| other.1.0 == own.1.0).count() == 1).collect()
}

/// A place moved away from the nearest border, so that it is on the inner side of it by about `room` at least. Whatever is farther in hardly moves, and there is no kink between both.
fn aside(draft: &Draft, borders: &[(usize, (usize, bool))], at: Vector, room: f64) -> Option<Vector> {
    let near = borders.iter().map(|&(face, step)| (draft.edges[step.0].path.project(at), face, step)).min_by(|a, b| a.0.distance.total_cmp(&b.0.distance));
    let Some((on, face, step)) = near else { return Some(at) };
    let inward = beside(draft, face, step, on.t)?.1;
    let deep = dot(sub(at, on.point), inward);
    let further = ((deep - room).powi(2) + (0.5 * room).powi(2)).sqrt();
    Some(add(at, scale(inward, (deep + room + further) / 2.0 - deep)))
}

/// Cuts a solid from some of its edges square to the face there that is on a surface, down to the other side of the wall. None if that can't be done.
pub(crate) fn cut_square(draft: &mut Draft, body: usize, edges: &[usize], surface: &Surface, tolerance: f64) -> Option<()> {
    let from = rows(draft, edges);
    let own = sides(draft, body);
    let before = draft.edges.len();
    let mut lines = Vec::new();
    for row in &from {
        lines.extend(feet(draft, &own, row, surface, tolerance)?);
    }
    draw_lines(draft, &lines, tolerance)?;
    let own = sides(draft, body);
    let new: BTreeSet<usize> = own.iter().flat_map(|side| draft.faces[side.0].loops.iter().flatten()).map(|step| step.0).filter(|&edge| edge >= before).collect();
    let there = rows(draft, &new.into_iter().collect::<Vec<usize>>());
    let strips = from.iter().map(|row| Strip::new(draft, row, &there[across(draft, &own, row, &there, WIDE)?])).collect::<Option<Vec<Strip>>>()?;
    cut_strips(draft, body, &strips).ok().map(|_| ())
}
