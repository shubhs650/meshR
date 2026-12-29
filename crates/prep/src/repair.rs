//! Takes out what is too small to mesh, or there twice

use fault::{Fault, Subject};
use geom_api::{BodyKind, Geometry};
use geom_api::vector::{Vector, dot, scale};
use geom_model::{Draft, length_of};
use virtual_topo::{Deviation, merge_edges, merge_faces, plan_edge_merge, plan_face_merge};

use crate::sew::{collapse, zip};
use crate::work::Work;
use crate::{NOT_REMOVABLE, NOT_SEWN};

/// The middle of a face's first edge, to say where it is
pub(crate) fn beside(draft: &Draft, face: usize) -> Vector {
    draft.faces[face].loops.first().and_then(|ring| ring.first()).map_or([0.0; 3], |&(edge, _)| {
        let path = &draft.edges[edge].path;
        path.at((path.range().low + path.range().high) / 2.0).point
    })
}

/// Of all solids together, if all faces are measured
fn volume(draft: &Draft) -> Option<f64> {
    draft.bodies.iter().filter(|body| body.kind == BodyKind::Solid).flat_map(|body| body.shells.iter().flatten())
        .map(|&(face, is_outward)| draft.faces[face].known.as_ref().map(|known| if is_outward { known.share.value } else { -known.share.value })).sum()
}

/// Takes out a face and closes the gap by bringing its neighbours' edges together.
fn remove_sliver(draft: &mut Draft, face: usize, width: f64) -> Result<Deviation, Fault> {
    let mut edges: Vec<usize> = draft.faces[face].loops.iter().flatten().map(|step| step.0).collect();
    let (name, at) = (draft.faces[face].name.clone(), beside(draft, face));
    let no = |reason, why: &str| Fault::new(reason, Subject::Face(face as u32), format!("{}: {}", name, why)).at(at);
    edges.sort();
    edges.dedup();
    if draft.sides(face).len() != 1 {
        return Err(no(NOT_REMOVABLE, "it is between two bodies"));
    }
    draft.tolerance = draft.tolerance.max(width);
    draft.settle()?;
    let (before, area) = (volume(draft), draft.faces[face].known.as_ref().map_or(0.0, |known| known.area.value));
    draft.remove_face(face);
    draft.faces[face].loops.clear();
    let (left, deviation) = zip(draft, edges.clone(), width, false)?;
    if !left.is_empty() {
        return Err(no(NOT_SEWN, &format!("its neighbours don't come together within {:.3e}", width)));
    }
    // The end of a thin wall is narrow too, but its neighbours are the two sides of the wall.
    for edge in edges {
        let normals: Vec<Vector> = draft.faces_at(edge).into_iter().filter_map(|face| {
            let (_, is_outward) = *draft.sides(face).first()?;
            let path = &draft.edges[edge].path;
            let surface = &draft.faces[face].surface;
            let normal = surface.at(surface.project(path.at((path.range().low + path.range().high) / 2.0).point).uv).normal;
            Some(if is_outward { normal } else { scale(normal, -1.0) })
        }).collect();
        if let [one, other] = normals[..] {
            if dot(one, other) < -0.9 {
                return Err(no(NOT_REMOVABLE, "it is the end of a thin wall"));
            }
        }
    }
    // The other faces stay where they are, so there is only a little to gain or lose beside it. If not, a neighbour's loop now goes around
    // something else.
    draft.settle()?;
    let change = before.zip(volume(draft)).map_or(0.0, |(before, after)| after - before);
    if change.abs() > 4.0 * area * width {
        return Err(no(NOT_REMOVABLE, &format!("the volume would change by {:.3e} without it", change)));
    }
    Ok(deviation)
}

impl Work {
    /// Takes out edges that aren't longer than `length`, so that their ends become one vertex. Those that can't go come back with the
    /// reason.
    pub fn remove_short_edges(&mut self, length: f64) -> Vec<(usize, Fault)> {
        let model = self.model();
        let all = model.topology();
        let is_short = |&edge: &arena::Id<geom_api::Edge>| model.length(edge).value <= length && all.edges[edge].ends.is_some_and(|ends| ends[0] != ends[1]);
        let edges: Vec<usize> = all.edges.ids().filter(is_short).map(|edge| edge.index()).collect();
        self.apply_each(&format!("remove edges up to {:.3e}", length), &edges, &mut |draft, &edge| {
            let is_there = !draft.faces_at(edge).is_empty();
            if !is_there {
                // Another one took it along.
                return Ok(Deviation::default());
            }
            if length_of(&draft.edges[edge].path).value > length || draft.edges[edge].ends[0] == draft.edges[edge].ends[1] {
                let detail = format!("{}: it is a closed edge now", draft.edges[edge].name);
                return Err(Fault::new(NOT_REMOVABLE, Subject::Edge(edge as u32), detail));
            }
            Ok(collapse(draft, edge))
        })
    }

    /// Takes out faces that are nowhere wider than `width`, and lets their neighbours meet.
    pub fn remove_slivers(&mut self, width: f64) -> Vec<(usize, Fault)> {
        let model = self.model();
        let is_narrow = |&face: &arena::Id<geom_api::Face>| crate::diagnose::width(model, face).is_some_and(|wide| wide <= width);
        let faces: Vec<usize> = model.topology().faces.ids().filter(is_narrow).map(|face| face.index()).collect();
        self.apply_each(&format!("remove faces up to {:.3e} wide", width), &faces, &mut |draft, &face| remove_sliver(draft, face, width))
    }

    /// Makes one edge of edges that follow each other without a corner, where nothing else meets them. `turn` is the largest corner to
    /// ignore, in degrees.
    pub fn merge_smooth_edges(&mut self, turn: f64) -> Vec<(usize, Fault)> {
        self.merge_edges_where(turn, &|_, _| true)
    }

    /// The same only for pairs of edges that a rule allows
    pub fn merge_edges_where(&mut self, turn: f64, is_allowed: &dyn Fn(&Draft, [usize; 2]) -> bool) -> Vec<(usize, Fault)> {
        let all = self.model().topology();
        let mut uses = vec![0; all.vertices.len()];
        all.edges.ids().filter_map(|edge| all.edges[edge].ends).flatten().for_each(|end| uses[end.index()] += 1);
        let draft = self.model().draft();
        // Corners are meant to stay.
        let is_smooth = |vertex: usize| plan_edge_merge(&draft, vertex, turn).is_ok_and(|plan| is_allowed(&draft, plan.edges));
        let vertices: Vec<usize> = (0..uses.len()).filter(|&vertex| uses[vertex] == 2 && is_smooth(vertex)).collect();
        let mut failed = self.apply_each(&format!("merge edges that turn by up to {} degrees", turn), &vertices, &mut |draft, &vertex| {
            merge_edges(draft, vertex, turn).map(|_| Deviation::default())
        });
        failed.retain(|(_, fault)| fault.reason != virtual_topo::NOT_JOINABLE);
        failed
    }

    /// Makes one face of neighbours that lie on one surface, up to the tolerance, such as the halves of a cylinder.
    pub fn merge_same_faces(&mut self, tolerance: f64) -> Vec<(usize, Fault)> {
        self.merge_faces_where(tolerance, &|_, _| true)
    }

    /// The same only for pairs of faces that a rule allows
    pub fn merge_faces_where(&mut self, tolerance: f64, is_allowed: &dyn Fn(&Draft, [usize; 2]) -> bool) -> Vec<(usize, Fault)> {
        let draft = self.model().draft();
        let is_between_same = |edge: &usize| {
            matches!(&draft.faces_at(*edge)[..], &[one, other] if is_allowed(&draft, [one, other]) && plan_face_merge(&draft, one, other, tolerance).is_ok())
        };
        let edges: Vec<usize> = (0..draft.edges.len()).filter(is_between_same).collect();
        let mut failed = self.apply_each(&format!("merge faces on one surface up to {:.3e}", tolerance), &edges, &mut |draft, &edge| {
            let faces = draft.faces_at(edge);
            let &[one, other] = &faces[..] else {
                return Err(Fault::new(virtual_topo::NOT_JOINABLE, Subject::Edge(edge as u32), String::from("it isn't between two faces")));
            };
            // By now they may be larger than they were.
            if !is_allowed(draft, [one, other]) {
                return Err(Fault::new(virtual_topo::NOT_JOINABLE, Subject::Edge(edge as u32), String::from("the two faces have to stay apart")));
            }
            merge_faces(draft, one, other, tolerance).map(|(_, deviation)| deviation)
        });
        failed.retain(|(_, fault)| fault.reason != virtual_topo::NOT_JOINABLE);
        failed
    }
}
