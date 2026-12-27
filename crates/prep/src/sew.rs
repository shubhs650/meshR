//! Brings edges together that lie on each other up to a tolerance

use std::collections::BTreeSet;

use fault::{Fault, Subject};
use geom_api::{BodyKind, Geometry};
use geom_api::vector::{Vector, distance};
use geom_model::{Draft, length_of};
use geom_shape::Path;
use virtual_topo::{Deviation, split_edge, split_ring};

use crate::NOT_SEWN;
use crate::work::Work;

/// Places along a path at which it is compared with another
const SAMPLES: usize = 24;

/// The furthest that one path is from another
fn away(path: &Path, other: &Path) -> Deviation {
    let range = path.range();
    let mut worst = Deviation::default();
    for k in 0..=SAMPLES {
        let point = path.point(range.low + (range.high - range.low) * k as f64 / SAMPLES as f64);
        worst = worst.or(Deviation { distance: other.project(point).distance, at: point });
    }
    worst
}

/// Whether one path runs along another one in the same direction. Both lie on each other.
fn runs_along(path: &Path, other: &Path) -> bool {
    let range = path.range();
    let whole = other.range();
    let on = |part: f64| other.project(path.point(range.low + (range.high - range.low) * part)).t;
    let mut step = on(0.55) - on(0.45);
    if let Some(period) = whole.period {
        step -= (step / period).round() * period;
    }
    step > 0.0
}

/// The smallest and the largest coordinates of a path, with some room around it
fn bounds(path: &Path, room: f64) -> [Vector; 2] {
    let mut around = [[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]];
    for pair in path.points().windows(2) {
        // Between two points it turns by up to a sixteenth of a turn, so it is less than a tenth of the way between them away from the straight step.
        let room = 0.1 * distance(pair[0], pair[1]) + room;
        for k in 0..3 {
            around[0][k] = around[0][k].min(pair[0][k].min(pair[1][k]) - room);
            around[1][k] = around[1][k].max(pair[0][k].max(pair[1][k]) + room);
        }
    }
    around
}

/// How often the faces of a body run along each edge
fn uses(draft: &Draft, body: usize) -> Vec<(u32, i32)> {
    let mut uses = vec![(0, 0); draft.edges.len()];
    for &(face, is_outward) in draft.bodies[body].shells.iter().flatten() {
        for &(edge, is_forward) in draft.faces[face].loops.iter().flatten() {
            uses[edge].0 += 1;
            uses[edge].1 += if is_forward == is_outward { 1 } else { -1 };
        }
    }
    uses
}

/// The edges of a body that have a face on one side only
fn free_edges(draft: &Draft, body: usize) -> Vec<usize> {
    uses(draft, body).iter().enumerate().filter(|(_, uses)| uses.0 == 1).map(|(edge, _)| edge).collect()
}

fn ends_of(draft: &Draft, edges: &[usize]) -> Vec<usize> {
    let mut ends: Vec<usize> = edges.iter().flat_map(|&edge| draft.edges[edge].ends).collect();
    ends.sort();
    ends.dedup();
    ends
}

/// Takes an edge no longer than the tolerance out of all loops, and makes one vertex of its ends.
pub(crate) fn collapse(draft: &mut Draft, edge: usize) -> Deviation {
    let [kept, gone] = draft.edges[edge].ends;
    let deviation = Deviation { distance: length_of(&draft.edges[edge].path).value, at: draft.vertices[gone].point };
    draft.replace_edge(edge, &[]);
    if kept != gone {
        draft.replace_vertex(gone, kept);
    }
    for face in &mut draft.faces {
        face.loops.retain(|ring| !ring.is_empty());
    }
    deviation
}

/// Makes one edge of each two in the list that lie on each other up to the tolerance, after cutting them at each other's vertices, or of all
/// that do if `is_for_all`. The edges that stay alone come back.
pub fn zip(draft: &mut Draft, mut edges: Vec<usize>, tolerance: f64, is_for_all: bool) -> Result<(Vec<usize>, Deviation), Fault> {
    let mut worst = Deviation::default();
    // Vertices that are close become one: each goes to the first one that is near.
    let vertices = ends_of(draft, &edges);
    let is_free_ring = |draft: &Draft, vertex: usize| {
        let mut at = draft.edges.iter().filter(|edge| edge.ends.contains(&vertex));
        matches!((at.next(), at.next()), (Some(edge), None) if edge.path.range().period.is_some())
    };
    // Looking through all edges takes long, so only for those that close.
    let closed: BTreeSet<usize> = edges.iter().map(|&edge| draft.edges[edge].ends).filter(|ends| ends[0] == ends[1]).map(|ends| ends[0]).collect();
    let mut kept: Vec<usize> = Vec::new();
    for vertex in vertices {
        // Where a circle starts means nothing.
        if closed.contains(&vertex) && is_free_ring(draft, vertex) {
            continue;
        }
        let point = draft.vertices[vertex].point;
        let near = kept.iter().copied().map(|other| (distance(draft.vertices[other].point, point), other))
            .filter(|(gap, _)| *gap <= tolerance).min_by(|a, b| a.0.total_cmp(&b.0));
        let Some((gap, other)) = near else {
            kept.push(vertex);
            continue;
        };
        for &edge in &edges {
            let ends = draft.edges[edge].ends;
            if ends == [vertex, other] || ends == [other, vertex] {
                if length_of(&draft.edges[edge].path).value > 2.0 * tolerance {
                    let detail = format!("the ends of {} are closer than the tolerance {:.3e}, and it isn't short", draft.edges[edge].name, tolerance);
                    return Err(Fault::new(NOT_SEWN, Subject::Edge(edge as u32), detail).at(point));
                }
                draft.replace_edge(edge, &[]);
            }
        }
        worst = worst.or(Deviation { distance: gap, at: point });
        draft.replace_vertex(vertex, other);
    }
    for face in &mut draft.faces {
        face.loops.retain(|ring| !ring.is_empty());
    }
    let is_there = |draft: &Draft, edge: usize| draft.faces.iter().any(|face| face.loops.iter().flatten().any(|step| step.0 == edge));
    edges.retain(|&edge| is_there(draft, edge));

    // Cut edges where another one ends.
    let mut place = 0;
    while place < edges.len() {
        let edge = edges[place];
        place += 1;
        let [low, high] = bounds(&draft.edges[edge].path, tolerance);
        let is_close = |point: Vector| (0..3).all(|k| point[k] >= low[k] && point[k] <= high[k]);
        let near = kept.iter().copied().filter(|vertex| !draft.edges[edge].ends.contains(vertex)).find_map(|vertex| {
            let point = draft.vertices[vertex].point;
            if !is_close(point) {
                return None;
            }
            let on = draft.edges[edge].path.project(point);
            let ends = draft.edges[edge].ends;
            let is_ring = ends[0] == ends[1] && is_free_ring(draft, ends[0]);
            let is_inside = is_ring || draft.edges[edge].ends.iter().all(|&end| distance(draft.vertices[end].point, on.point) > tolerance);
            (on.distance <= tolerance && is_inside).then_some((vertex, on.t, is_ring))
        });
        let Some((vertex, t, is_ring)) = near else { continue };
        worst = worst.or(Deviation { distance: distance(draft.vertices[vertex].point, draft.edges[edge].path.point(t)), at: draft.vertices[vertex].point });
        if is_ring {
            split_ring(draft, edge, t, Some(vertex))?;
        } else {
            let (new, _) = split_edge(draft, edge, t, Some(vertex))?;
            edges.push(new);
        }
        // There may be more vertices on it.
        place -= 1;
    }

    // Pairs
    let mut left: Vec<usize> = Vec::new();
    for edge in edges {
        let mut best: Option<(f64, usize, Deviation)> = None;
        for (place, &other) in left.iter().enumerate() {
            let [mut a, mut b] = [draft.edges[edge].ends, draft.edges[other].ends];
            a.sort();
            b.sort();
            let are_rings = || a[0] == a[1] && b[0] == b[1] && is_free_ring(draft, a[0]) && is_free_ring(draft, b[0]);
            if a != b && !are_rings() {
                continue;
            }
            let paths = [&draft.edges[edge].path, &draft.edges[other].path];
            let gap = away(paths[0], paths[1]).or(away(paths[1], paths[0]));
            if gap.distance <= tolerance && best.as_ref().is_none_or(|best| gap.distance < best.0) {
                best = Some((gap.distance, place, gap));
            }
        }
        let Some((_, place, gap)) = best else {
            left.push(edge);
            continue;
        };
        let other = if is_for_all { left[place] } else { left.remove(place) };
        worst = worst.or(gap);
        let is_along = runs_along(&draft.edges[edge].path, &draft.edges[other].path);
        draft.replace_edge(edge, &[(other, is_along)]);
        let from = std::mem::take(&mut draft.edges[edge].from);
        draft.edges[other].from.extend(from);
    }
    Ok((left, worst))
}

/// Lets all faces of a body agree on which side is inside, as far as they hang together. Whether that is the right side, the volume says.
pub(crate) fn orient(draft: &mut Draft, body: usize) {
    let mut sides: Vec<Vec<(usize, usize, bool)>> = vec![Vec::new(); draft.edges.len()];
    for (shell, faces) in draft.bodies[body].shells.iter().enumerate() {
        for (place, &(face, _)) in faces.iter().enumerate() {
            for &(edge, is_forward) in draft.faces[face].loops.iter().flatten() {
                sides[edge].push((shell, place, is_forward));
            }
        }
    }
    let shells = &mut draft.bodies[body].shells;
    let mut is_done: Vec<Vec<bool>> = shells.iter().map(|shell| vec![false; shell.len()]).collect();
    for start in shells.iter().enumerate().flat_map(|(shell, faces)| (0..faces.len()).map(move |place| (shell, place))).collect::<Vec<(usize, usize)>>() {
        let mut open = vec![start];
        while let Some((shell, place)) = open.pop() {
            if std::mem::replace(&mut is_done[shell][place], true) {
                continue;
            }
            let (face, is_outward) = shells[shell][place];
            for &(edge, is_forward) in draft.faces[face].loops.iter().flatten() {
                let &[one, two] = &sides[edge][..] else { continue };
                let (other_shell, other, other_forward) = if (one.0, one.1) == (shell, place) { two } else { one };
                if !is_done[other_shell][other] {
                    // They run along the edge in opposite directions, once both are seen from outside.
                    shells[other_shell][other].1 = other_forward != (is_forward == is_outward);
                    open.push((other_shell, other));
                }
            }
        }
    }
}

impl Work {
    /// Joins the faces of each body where their edges lie on each other up to the tolerance, and makes a solid of each sheet that is closed
    /// then. Refuses if a solid stays open. If all bodies are closed solids, there is nothing to do.
    pub fn sew(&mut self, tolerance: f64) -> Result<Deviation, Fault> {
        let mut worst = Deviation::default();
        let model = self.model();
        let all = &model.topology().bodies;
        if self.open().is_empty() && all.ids().all(|body| all[body].kind == BodyKind::Solid && model.volume(body).value > 0.0) {
            return Ok(worst);
        }
        for is_turned in [false, true] {
            let done = self.apply(&format!("sew with {:.3e}", tolerance), &mut |draft| {
                draft.tolerance = draft.tolerance.max(tolerance);
                let mut worst = Deviation::default();
                for body in 0..draft.bodies.len() {
                    let edges = free_edges(draft, body);
                    let (_, deviation) = zip(draft, edges, tolerance, false)?;
                    worst = worst.or(deviation);
                    orient(draft, body);
                    if is_turned {
                        draft.bodies[body].shells.iter_mut().flatten().for_each(|side| side.1 = !side.1);
                    }
                    if uses(draft, body).iter().all(|uses| uses.1 == 0) {
                        draft.bodies[body].kind = BodyKind::Solid;
                    } else if draft.bodies[body].kind == BodyKind::Solid {
                        let left = free_edges(draft, body);
                        let detail = format!("{} edges of {} still have one face, with a tolerance of {:.3e}", left.len(), draft.bodies[body].name, tolerance);
                        let fault = Fault::new(NOT_SEWN, Subject::Body(body as u32), detail);
                        let middle = |edge: &usize| {
                            let path = &draft.edges[*edge].path;
                            path.at((path.range().low + path.range().high) / 2.0).point
                        };
                        return Err(left.first().map(middle).map_or(fault.clone(), |at: Vector| fault.at(at)));
                    }
                }
                Ok(worst)
            });
            match done {
                Ok(change) => {
                    worst = change.deviation;
                    break;
                }
                // The faces agree, and all look the wrong way.
                Err(fault) if fault.reason == crate::INSIDE_OUT && !is_turned => {}
                Err(fault) => return Err(fault),
            }
        }
        Ok(worst)
    }
}
