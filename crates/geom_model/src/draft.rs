//! A model while it changes

use std::sync::Arc;

use fault::Subject;
use geom_api::vector::{Vector, distance};
use geom_api::{BodyKind, Extent};
use geom_shape::{Path, Surface};

use crate::finish::is_tip;
use crate::model::{FaceShape, Model};
use crate::trace::{Trace, trace};

#[derive(Clone, Debug)]
pub struct DraftVertex {
    pub name: String,
    pub point: Vector,
    /// The vertices of the model before that this one stands for
    pub from: Vec<usize>,
}

#[derive(Clone, Debug)]
pub struct DraftEdge {
    pub name: String,
    /// The same vertex twice if it closes
    pub ends: [usize; 2],
    pub path: Path,
    /// How far its vertices are from the ends of its path
    pub off: f64,
    pub from: Vec<usize>,
    /// If it is still the same
    pub length: Option<Extent>,
}

#[derive(Clone, Debug)]
pub struct DraftFace {
    pub name: String,
    /// What a fault points to, and how it calls the face
    pub source: Subject,
    pub label: String,
    pub surface: Surface,
    /// Edges, and whether a loop runs as they do. The face is on the left, seen with the surface's normal towards the eye.
    pub loops: Vec<Vec<(usize, bool)>>,
    /// Vertices within the face
    pub inner: Vec<usize>,
    pub from: Vec<usize>,
    /// What was measured, if neither its surface nor any of its edges changed since then
    pub known: Option<Arc<FaceShape>>,
}

#[derive(Clone, Debug)]
pub struct DraftBody {
    pub name: String,
    pub kind: BodyKind,
    /// For each shell its faces, and whether each one's normal points out
    pub shells: Vec<Vec<(usize, bool)>>,
    /// The edges of a wire
    pub edges: Vec<usize>,
    pub from: Vec<usize>,
}

#[derive(Clone, Debug, Default)]
pub struct Draft {
    pub vertices: Vec<DraftVertex>,
    pub edges: Vec<DraftEdge>,
    pub faces: Vec<DraftFace>,
    pub bodies: Vec<DraftBody>,
    /// How exact the file says it is
    pub uncertainty: f64,
    /// Gaps up to this are fine, because someone asked for that
    pub tolerance: f64,
    /// From where the faces' shares of volumes are seen, if they are known
    pub centre: Option<Vector>,
    /// If faces are measured only roughly, those that were. That is enough to compare models that are tried and dropped.
    pub rough: Option<Vec<usize>>,
}

pub fn turn_around(ring: &mut [(usize, bool)]) {
    ring.reverse();
    ring.iter_mut().for_each(|step| step.1 = !step.1);
}

/// The loops of a face without an edge that they use twice, in opposite directions: what came before one use now leads to what came after
/// the other. With them come the ends of the edge at which a loop turned back, which are now alone. None if they don't use it so.
pub fn joined(loops: &[Vec<(usize, bool)>], edge: usize) -> Option<(Vec<Vec<(usize, bool)>>, [bool; 2])> {
    let steps: Vec<(usize, bool)> = loops.iter().flatten().copied().collect();
    let place = |is_forward: bool| steps.iter().position(|&step| step == (edge, is_forward));
    let (one, other) = (place(true)?, place(false)?);
    // All loops as one list of steps with the place of the next one
    let mut next: Vec<usize> = Vec::new();
    for ring in loops {
        let start = next.len();
        next.extend((0..ring.len()).map(|k| start + (k + 1) % ring.len()));
    }
    let alone = [next[other] == one, next[one] == other];
    let before = |step: usize| next.iter().position(|&after| after == step).expect("each step follows one");
    let (before_one, before_other) = (before(one), before(other));
    let (after_one, after_other) = (next[one], next[other]);
    next[before_one] = after_other;
    next[before_other] = after_one;
    let mut is_done = vec![false; steps.len()];
    (is_done[one], is_done[other]) = (true, true);
    let mut left = Vec::new();
    for start in 0..steps.len() {
        let mut ring = Vec::new();
        let mut step = start;
        while !is_done[step] {
            is_done[step] = true;
            ring.push(steps[step]);
            step = next[step];
        }
        if !ring.is_empty() {
            left.push(ring);
        }
    }
    Some((left, alone))
}

impl Draft {
    /// The faces whose loops have an edge
    pub fn faces_at(&self, edge: usize) -> Vec<usize> {
        (0..self.faces.len()).filter(|&face| self.faces[face].loops.iter().flatten().any(|step| step.0 == edge)).collect()
    }

    /// Ends measuring roughly, and forgets what was measured so.
    pub fn exact(mut self) -> Draft {
        for face in self.rough.take().into_iter().flatten() {
            self.faces[face].known = None;
        }
        self
    }

    /// Forgets what was measured of the faces at an edge, and of the edge.
    pub fn edge_changed(&mut self, edge: usize) {
        self.edges[edge].length = None;
        for face in self.faces_at(edge) {
            self.faces[face].known = None;
        }
    }

    /// Lets all loops run along other edges in place of one. The list goes from its start to its end.
    pub fn replace_edge(&mut self, edge: usize, by: &[(usize, bool)]) {
        let mut backward = by.to_vec();
        turn_around(&mut backward);
        for face in self.faces_at(edge) {
            let face = &mut self.faces[face];
            face.known = None;
            for ring in &mut face.loops {
                *ring = ring.iter().flat_map(|&(at, is_forward)| match (at == edge, is_forward) {
                    (false, _) => vec![(at, is_forward)],
                    (true, true) => by.to_vec(),
                    (true, false) => backward.clone(),
                }).collect();
            }
        }
    }

    /// Takes an edge out of a face that uses it on both sides, and says whether it did. A tip at which the edge ended alone stays.
    pub fn take_out(&mut self, face: usize, edge: usize) -> bool {
        let Some((loops, alone)) = joined(&self.faces[face].loops, edge) else { return false };
        let ends = self.edges[edge].ends;
        let face = &mut self.faces[face];
        face.known = None;
        face.loops = loops;
        for vertex in [1, 0].into_iter().filter(|&end| alone[end]).map(|end| ends[end]) {
            if is_tip(&face.surface, self.vertices[vertex].point) && !face.inner.contains(&vertex) {
                face.inner.push(vertex);
            }
        }
        true
    }

    /// Lets everything use one vertex in place of another. The edges at it end as much farther away from their curves.
    pub fn replace_vertex(&mut self, vertex: usize, by: usize) {
        let away = distance(self.vertices[vertex].point, self.vertices[by].point);
        for edge in 0..self.edges.len() {
            if self.edges[edge].ends.contains(&vertex) {
                self.edges[edge].ends = self.edges[edge].ends.map(|end| if end == vertex { by } else { end });
                self.edges[edge].off += away;
                self.edge_changed(edge);
            }
        }
        for face in &mut self.faces {
            if face.inner.contains(&vertex) {
                face.inner = face.inner.iter().map(|&inner| if inner == vertex { by } else { inner }).collect();
                face.known = None;
            }
        }
        let from = std::mem::take(&mut self.vertices[vertex].from);
        self.vertices[by].from.extend(from);
    }

    /// Takes a face out of all shells.
    pub fn remove_face(&mut self, face: usize) {
        for shell in self.bodies.iter_mut().flat_map(|body| &mut body.shells) {
            shell.retain(|side| side.0 != face);
        }
    }

    /// The loops of a face in the parameters of a surface, which may be another one than its own
    pub fn trace(&self, loops: &[Vec<(usize, bool)>], surface: &Surface) -> Trace {
        trace(surface, &|edge| &self.edges[edge].path, loops)
    }

    /// The same with shorter steps where `is_far` says so of an edge between two parameters
    pub fn fine_trace(&self, loops: &[Vec<(usize, bool)>], surface: &Surface, is_far: &dyn Fn(usize, [f64; 2]) -> bool) -> Trace {
        let mut trace = self.trace(loops, surface);
        trace.refine(surface, &|edge| &self.edges[edge].path, is_far);
        trace
    }

    /// The body that has a face, and whether the face's normal points out of it
    pub fn sides(&self, face: usize) -> Vec<(usize, bool)> {
        let of_body = |body: usize| self.bodies[body].shells.iter().flatten().filter(move |side| side.0 == face).map(move |side| (body, side.1));
        (0..self.bodies.len()).flat_map(of_body).collect()
    }
}

impl Model {
    /// Everything as it is, ready for changes. What stays the same isn't measured again.
    pub fn draft(&self) -> Draft {
        let topology = &self.topology;
        let mut draft = Draft { uncertainty: self.uncertainty, tolerance: self.tolerance, centre: Some(self.centre), ..Draft::default() };
        for vertex in topology.vertices.ids() {
            let entity = &topology.vertices[vertex];
            draft.vertices.push(DraftVertex { name: entity.name.clone(), point: entity.point, from: vec![vertex.index()] });
        }
        for edge in topology.edges.ids() {
            let (entity, shape) = (&topology.edges[edge], &self.edges[edge.index()]);
            let ends = entity.ends.map_or_else(
                || {
                    // Something has to say where it starts, for as long as it can be cut.
                    let point = shape.path.point(shape.path.range().low);
                    draft.vertices.push(DraftVertex { name: format!("on {}", entity.name), point, from: Vec::new() });
                    [draft.vertices.len() - 1; 2]
                },
                |ends| ends.map(|end| end.index()),
            );
            draft.edges.push(DraftEdge {
                name: entity.name.clone(), ends, path: shape.path.clone(), off: shape.off, from: vec![edge.index()], length: Some(shape.length),
            });
        }
        for face in topology.faces.ids() {
            let (entity, shape) = (&topology.faces[face], &self.faces[face.index()]);
            draft.faces.push(DraftFace {
                name: entity.name.clone(),
                source: Subject::Face(face.number()),
                label: entity.name.clone(),
                surface: shape.surface.clone(),
                loops: entity.loops.iter().map(|ring| ring.edges.iter().map(|step| (step.edge.index(), step.is_forward)).collect()).collect(),
                inner: entity.points.iter().map(|point| point.index()).collect(),
                from: vec![face.index()],
                known: Some(shape.clone()),
            });
        }
        for body in topology.bodies.ids() {
            let entity = &topology.bodies[body];
            let faces = |shell: &arena::Id<geom_api::Shell>| {
                topology.shells[*shell].faces.iter().map(|side| (side.face.index(), side.is_outward)).collect::<Vec<(usize, bool)>>()
            };
            draft.bodies.push(DraftBody {
                name: entity.name.clone(), kind: entity.kind, shells: entity.shells.iter().map(faces).collect(),
                edges: entity.edges.iter().map(|edge| edge.index()).collect(), from: vec![body.index()],
            });
        }
        draft
    }
}
