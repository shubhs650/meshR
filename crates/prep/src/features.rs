//! Holes, pockets, logos and bosses: faces that hang together, whose outline is made of whole inner loops of other faces

use std::collections::BTreeSet;
use std::f64::consts::{FRAC_PI_2, SQRT_2};

use fault::{Fault, Subject};
use geom_api::vector::{Vector, add, cross, dot, length, scale, sub, unit};
use geom_api::{Geometry, Range};
use geom_model::{Draft, is_tip};
use virtual_topo::{Deviation, is_tip_or_pole};

use crate::NOT_REMOVABLE;
use crate::repair::beside;
use crate::work::Work;

/// What to look for
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Holes and pockets, round or not, through or blind. Their place becomes solid.
    Hole,
    /// What stands out. It goes.
    Boss,
}

/// The most faces that one of them has
const MOST: usize = 400;

/// A loop, by its face and its place there
type Ring = (usize, usize);

/// The place on a loop at which it starts, and the ways across it into the face, and out of the body from there
fn inwards(draft: &Draft, face: usize, edge: usize, is_forward: bool, is_outward: bool) -> (Vector, Option<Vector>, Vector) {
    let path = &draft.edges[edge].path;
    let range = path.range();
    let at = path.at(range.low + 0.37 * (range.high - range.low));
    let surface = &draft.faces[face].surface;
    let normal = surface.at(surface.project(at.point).uv).normal;
    let along = if is_forward { at.first } else { at.first.map(|x| -x) };
    (at.point, unit(cross(normal, along)), if is_outward { normal } else { normal.map(|x| -x) })
}

/// Whether a loop is the edge of something within its face, and not an outer one: what it goes around is to its right, and that is a part
/// of the surface without a corner, such as the middle of a head
fn is_inner(draft: &Draft, (face, ring): Ring) -> bool {
    let surface = &draft.faces[face].surface;
    let trace = draft.trace(std::slice::from_ref(&draft.faces[face].loops[ring]), surface);
    let samples = || trace.loops[0].iter().flat_map(|stretch| &stretch.samples).map(|sample| sample.1);
    let range = surface.range()[1];
    let end = match trace.turns(surface.range()).as_deref() {
        Some([[0, 0]]) => {
            let area: f64 = samples().zip(samples().skip(1)).map(|(a, b)| (a[0] - b[0]) * (a[1] + b[1]) / 2.0).sum();
            return area < 0.0;
        }
        // Around the axis, with the face above or below
        Some([[1, 0]]) => range.low,
        Some([[-1, 0]]) => range.high,
        _ => return false,
    };
    if !(end.is_finite() && is_tip_or_pole(surface, end)) {
        return false;
    }
    let pole = surface.at([surface.range()[0].low, end]);
    // More than this is no hole in a head, but the head itself.
    !is_tip(surface, pole.point) && samples().all(|uv| dot(surface.at(uv).normal, pole.normal) > 0.5)
}

/// Angles over a quarter of a turn at which a box around a loop is tried first
const ANGLES: usize = 32;

/// Steps of a search that narrows to two thirds in each one: ten million times in all
const NARROWINGS: usize = 40;

/// Where a function is least between two ends, if it has one valley there
fn least(mut low: f64, mut high: f64, of: &dyn Fn(f64) -> f64) -> f64 {
    for _ in 0..NARROWINGS {
        let third = (high - low) / 3.0;
        if of(low + third) <= of(high - third) { high -= third } else { low += third }
    }
    (low + high) / 2.0
}

/// How far a loop reaches along a way
fn reach(draft: &Draft, ring: &[(usize, bool)], way: Vector) -> f64 {
    ring.iter().map(|&(edge, _)| {
        let path = &draft.edges[edge].path;
        let along = |t: f64| dot(path.at(t).point, way);
        let places = path.parameters();
        let best = (0..places.len()).max_by(|&a, &b| along(places[a]).total_cmp(&along(places[b]))).unwrap_or(0);
        let beside = [places[best.saturating_sub(1)], places[(best + 1).min(places.len() - 1)]];
        // The furthest point of a curve is mostly between two samples.
        along(places[best]).max(along(least(beside[0], beside[1], &|t| -along(t))))
    }).fold(f64::NEG_INFINITY, f64::max)
}

/// The size of a loop, seen along the way around which it runs: the diagonal of the box around it, over that of a square around a circle of
/// diameter 1. That is the diameter of a circle and the side of a square. The box may lie at any angle, and the one with the least diagonal
/// counts, so it doesn't matter how the model lies.
fn wide(draft: &Draft, (face, ring): Ring) -> f64 {
    let Some(axis) = unit(turn_of(draft, (face, ring)).0) else { return f64::INFINITY };
    let beside = if axis[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
    let Some(x) = unit(cross(axis, beside)) else { return f64::INFINITY };
    let y = cross(axis, x);
    let way = |angle: f64| add(scale(x, angle.cos()), scale(y, angle.sin()));
    let ring = &draft.faces[face].loops[ring];
    let points: Vec<Vector> = ring.iter().flat_map(|&(edge, _)| {
        let path = &draft.edges[edge].path;
        path.parameters().into_iter().map(|t| path.at(t).point)
    }).collect();
    let diagonal_at = |angle: f64| {
        let sides = [angle, angle + FRAC_PI_2].map(|angle| {
            let way = way(angle);
            let along = points.iter().map(|&point| dot(point, way));
            let (low, high) = along.fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), at| (low.min(at), high.max(at)));
            high - low
        });
        sides[0].hypot(sides[1])
    };
    let step = FRAC_PI_2 / ANGLES as f64;
    let first = (0..ANGLES).map(|k| k as f64 * step).min_by(|&a, &b| diagonal_at(a).total_cmp(&diagonal_at(b))).unwrap_or(0.0);
    let angle = least(first - step, first + step, &diagonal_at);
    let sides = [angle, angle + FRAC_PI_2].map(|angle| reach(draft, ring, way(angle)) + reach(draft, ring, scale(way(angle), -1.0)));
    sides[0].hypot(sides[1]) / SQRT_2
}

/// Whether something of a size is within a limit. Something exactly as large as that is, however its last digits are rounded.
fn is_within(size: f64, limit: f64) -> bool {
    size <= limit * (1.0 + 1e-6)
}

/// A hole or boss: its faces, and an edge of each loop that is around it, with that loop's face. Edges keep their numbers in a draft, and
/// loops don't.
#[derive(Clone, Debug)]
struct Feature {
    kind: Kind,
    faces: Vec<usize>,
    rings: Vec<(usize, usize)>,
}

/// How much larger than a hole's mouth a round cave has to be so that it is a place of its own
const CAVE: f64 = 16.0;

/// Whether what a loop leads to ends at another loop: that is an inner one. The only loop of a ball is one as well, but the ball at the end
/// of a rod belongs to the rod, and so does a small round pocket to its mouth. A vessel is more than the hole that leads into it.
fn ends_at(draft: &Draft, (face, ring): Ring, kind: Kind) -> bool {
    if !is_inner(draft, (face, ring)) {
        return false;
    }
    let area = draft.faces[face].known.as_ref().map_or(0.0, |known| known.area.value);
    draft.faces[face].loops.len() > 1 || (kind == Kind::Hole && area > CAVE * length(turn_of(draft, (face, ring)).0) / 2.0)
}

/// The faces that a loop leads to, up to other loops of its kind. None if they go on into the rest of the body.
fn behind(draft: &Draft, start: Ring) -> Option<(Feature, Vec<Ring>)> {
    let kind = kind_of(draft, start)?;
    let mut faces: Vec<usize> = Vec::new();
    let mut rings = vec![start];
    let mut open: Vec<(usize, usize)> = draft.faces[start.0].loops[start.1].iter().map(|step| (step.0, start.0)).collect();
    while let Some((edge, from)) = open.pop() {
        for face in draft.faces_at(edge) {
            if face == from || faces.contains(&face) {
                continue;
            }
            let ring = draft.faces[face].loops.iter().position(|ring| ring.iter().any(|step| step.0 == edge))?;
            if rings.contains(&(face, ring)) {
                continue;
            }
            if ends_at(draft, (face, ring), kind) {
                rings.push((face, ring));
                continue;
            }
            faces.push(face);
            if faces.len() > MOST {
                return None;
            }
            open.extend(draft.faces[face].loops.iter().flatten().filter(|step| step.0 != edge).map(|step| (step.0, face)));
        }
    }
    // A face that one way reached as an outline and another way as a part belongs to neither.
    let is_clear = rings.iter().all(|ring| !faces.contains(&ring.0));
    // All of an outline has to lead to these faces.
    let is_whole = rings.iter().all(|&(face, ring)| {
        draft.faces[face].loops[ring].iter().all(|step| draft.faces_at(step.0).iter().any(|other| faces.contains(other)))
    });
    let with_edges = rings.iter().map(|&(face, ring)| (face, draft.faces[face].loops[ring][0].0)).collect();
    (is_clear && is_whole && !faces.is_empty()).then(|| (Feature { kind, faces, rings: with_edges }, rings))
}

/// Twice the area that a loop goes around, as a vector, and the middle of the loop
fn turn_of(draft: &Draft, (face, ring): Ring) -> (Vector, Vector) {
    let points: Vec<Vector> = draft.faces[face].loops[ring].iter().flat_map(|&(edge, is_forward)| {
        let path = &draft.edges[edge].path;
        let Range { low, high, .. } = path.range();
        let count = 32;
        (0..count).map(move |k| {
            let part = k as f64 / count as f64;
            path.at(if is_forward { low + part * (high - low) } else { high - part * (high - low) }).point
        })
    }).collect();
    let middle = scale(points.iter().fold([0.0; 3], |sum, &point| add(sum, point)), 1.0 / points.len() as f64);
    let turn = (0..points.len()).fold([0.0; 3], |sum, k| {
        add(sum, cross(sub(points[k], middle), sub(points[(k + 1) % points.len()], middle)))
    });
    (turn, middle)
}

/// How wide what is behind some loops is on average: four times its volume over the area of its walls, which is the diameter of a long round
/// hole, and less for a flat one. If a small hole leads into a vessel, this is large.
fn width_of(draft: &Draft, faces: &[usize], rings: &[Ring]) -> Option<f64> {
    let centre = draft.centre?;
    let (mut volume, mut area) = (0.0, 0.0);
    for &face in faces {
        let known = draft.faces[face].known.as_ref()?;
        let is_outward = draft.sides(face).first()?.1;
        volume += if is_outward { known.share.value } else { -known.share.value };
        area += known.area.value;
    }
    // Flat lids over the loops close it. A loop runs around its hole as the lid's edge does, seen from outside of the body.
    for &ring in rings {
        let (turn, middle) = turn_of(draft, ring);
        let is_outward = draft.sides(ring.0).first()?.1;
        let share = dot(turn, sub(middle, centre)) / 6.0;
        volume += if is_outward { share } else { -share };
    }
    Some(4.0 * volume.abs() / area)
}

fn kind_of(draft: &Draft, (face, ring): Ring) -> Option<Kind> {
    let &(edge, is_forward) = draft.faces[face].loops[ring].first()?;
    let (_, is_outward) = *draft.sides(face).first()?;
    let (_, _, out) = inwards(draft, face, edge, is_forward, is_outward);
    // The neighbour goes down into the body at a hole, and up at a boss.
    let other = draft.faces_at(edge).into_iter().find(|&other| other != face)?;
    let is_forward = draft.faces[other].loops.iter().flatten().find(|step| step.0 == edge)?.1;
    let (_, way, _) = inwards(draft, other, edge, is_forward, true);
    Some(if dot(way?, out) < 0.0 { Kind::Hole } else { Kind::Boss })
}

impl Work {
    /// Takes away holes, pockets and engraved marks, or bosses and raised marks, whose outlines are up to `diameter` wide. Those that can't
    /// go come back with the reason, by a face and one of its loops.
    pub fn remove_features(&mut self, kind: Kind, diameter: f64) -> Vec<(Ring, Fault)> {
        let draft = self.model().draft();
        let mut seen: BTreeSet<Vec<usize>> = BTreeSet::new();
        let mut items: Vec<(Ring, Feature)> = Vec::new();
        for face in 0..draft.faces.len() {
            for ring in 0..draft.faces[face].loops.len() {
                let start = (face, ring);
                if !is_inner(&draft, start) || !is_within(wide(&draft, start), diameter) {
                    continue;
                }
                let Some((feature, rings)) = behind(&draft, start) else { continue };
                let is_small = rings.iter().all(|&ring| is_within(wide(&draft, ring), diameter))
                    && width_of(&draft, &feature.faces, &rings).is_some_and(|wide| is_within(wide, diameter));
                let mut faces = feature.faces.clone();
                faces.sort_unstable();
                // Most have several loops, each of which leads to it. The narrow part of a hole in steps is a hole as well, and so is the
                // whole. Both are taken, in either order, so that one still goes if the other has to stay.
                if feature.kind == kind && is_small && seen.insert(faces) {
                    items.push((start, feature));
                }
            }
        }
        let what = match kind {
            Kind::Hole => "fill holes",
            Kind::Boss => "remove bosses",
        };
        let failed = self.apply_each(&format!("{} up to {:.3e} wide", what, diameter), &items, &mut |draft, (_, feature)| {
            remove(draft, feature);
            Ok(Deviation::default())
        });
        failed.into_iter().map(|((ring, _), fault)| (ring, fault)).collect()
    }

    /// Takes away the holes and bosses to which some faces belong, all or none of them.
    pub fn remove_features_of(&mut self, faces: &[usize]) -> Result<Deviation, Fault> {
        let all = &self.model().topology().faces;
        let names: Vec<&str> = faces.iter().take(3).map(|&face| all[arena::Id::new(face)].name.as_str()).collect();
        let what = format!("remove what {}{} belongs to", names.join(", "), if faces.len() > 3 { " and others" } else { "" });
        let change = self.apply(&what, &mut |draft| {
            let mut gone: Vec<usize> = Vec::new();
            for &face in faces {
                if gone.contains(&face) {
                    continue;
                }
                let Some(feature) = feature_of(draft, face) else {
                    let detail = format!("{}: no inner loops of other faces go around it", draft.faces[face].name);
                    return Err(Fault::new(NOT_REMOVABLE, Subject::Face(face as u32), detail).at(beside(draft, face)));
                };
                remove(draft, &feature);
                gone.extend_from_slice(&feature.faces);
            }
            Ok(Deviation::default())
        })?;
        Ok(change.deviation)
    }
}

/// The hole or boss to which a face belongs: its own loops may go around that, or those of all that is around it
fn feature_of(draft: &Draft, face: usize) -> Option<Feature> {
    let mut seen = vec![face];
    let mut place = 0;
    while place < seen.len() && seen.len() < MOST {
        for edge in draft.faces[seen[place]].loops.iter().flatten().map(|step| step.0).collect::<Vec<usize>>() {
            for other in draft.faces_at(edge) {
                let ring = draft.faces[other].loops.iter().position(|ring| ring.iter().any(|step| step.0 == edge));
                let start = ring.map(|ring| (other, ring)).filter(|&ring| is_inner(draft, ring));
                if let Some((feature, _)) = start.and_then(|start| behind(draft, start)).filter(|(feature, _)| feature.faces.contains(&face)) {
                    return Some(feature);
                }
                if !seen.contains(&other) {
                    seen.push(other);
                }
            }
        }
        place += 1;
    }
    None
}

/// Takes away the faces of a hole or boss, and the loops around it.
fn remove(draft: &mut Draft, feature: &Feature) {
    for &(face, edge) in &feature.rings {
        draft.faces[face].loops.retain(|ring| !ring.iter().any(|step| step.0 == edge));
        draft.faces[face].known = None;
    }
    for &face in &feature.faces {
        draft.remove_face(face);
        draft.faces[face].loops.clear();
        draft.faces[face].inner.clear();
    }
}
