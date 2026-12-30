//! How the entities of a model bound each other.

use arena::{Arena, Id};
use fault::{Fault, Reason, Subject};

use crate::vector::Vector;

/// The faces of a solid's shell don't close.
pub const OPEN_SHELL: Reason = Reason("open-shell");
/// Two faces of a sheet have different ideas of which side is the front.
pub const NORMALS_DISAGREE: Reason = Reason("normals-disagree");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BodyKind {
    /// Its shells bound material.
    Solid,
    /// Faces with no volume, for shell elements
    Sheet,
    /// Edges alone, for beams
    Wire,
}

#[derive(Clone, Debug)]
pub struct Body {
    pub name: String,
    pub kind: BodyKind,
    /// One for the outside and one for each cavity, in any order
    pub shells: Vec<Id<Shell>>,
    /// The edges of a wire
    pub edges: Vec<Id<Edge>>,
}

#[derive(Clone, Debug)]
pub struct Shell {
    pub faces: Vec<FaceUse>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FaceUse {
    pub face: Id<Face>,
    /// Whether the face's normal points out of the body. Two bodies that touch at a face use it in opposite ways.
    pub is_outward: bool,
}

#[derive(Clone, Debug)]
pub struct Face {
    pub name: String,
    /// None for a whole sphere or torus
    pub loops: Vec<Loop>,
    /// Vertices within the face that a mesh has to keep, such as a cone's tip
    pub points: Vec<Id<Vertex>>,
}

/// Edges that follow each other and close, with the face on their left.
#[derive(Clone, Debug)]
pub struct Loop {
    pub edges: Vec<EdgeUse>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EdgeUse {
    pub edge: Id<Edge>,
    /// Whether the loop runs along it as its parameter grows
    pub is_forward: bool,
}

/// How the names of vertices and edges begin that the engine drew across from others. Those of a file are named by their numbers there.
pub const ACROSS: &str = "across from ";

#[derive(Clone, Debug)]
pub struct Edge {
    pub name: String,
    /// Where it starts and ends, or none if it is closed and has no vertex
    pub ends: Option<[Id<Vertex>; 2]>,
}

#[derive(Clone, Debug)]
pub struct Vertex {
    pub name: String,
    pub point: Vector,
}

#[derive(Clone, Debug, Default)]
pub struct Topology {
    pub bodies: Arena<Body>,
    pub shells: Arena<Shell>,
    pub faces: Arena<Face>,
    pub edges: Arena<Edge>,
    pub vertices: Arena<Vertex>,
}

impl Topology {
    /// All bodies, faces, edges and vertices
    pub fn subjects(&self) -> Vec<Subject> {
        let mut all: Vec<Subject> = self.bodies.ids().map(|body| Subject::Body(body.number())).collect();
        all.extend(self.faces.ids().map(|face| Subject::Face(face.number())));
        all.extend(self.edges.ids().map(|edge| Subject::Edge(edge.number())));
        all.extend(self.vertices.ids().map(|vertex| Subject::Vertex(vertex.number())));
        all
    }

    /// The bodies that a face bounds: the one that its normal points out of, and the one that it points into.
    pub fn sides(&self, face: Id<Face>) -> [Option<Id<Body>>; 2] {
        let mut sides = [None, None];
        for body in self.bodies.ids() {
            for &shell in self.bodies[body].shells.iter() {
                for face_use in self.shells[shell].faces.iter() {
                    if face_use.face == face {
                        sides[if face_use.is_outward { 0 } else { 1 }] = Some(body);
                    }
                }
            }
        }
        sides
    }

    /// The same for all faces, by their numbers
    pub fn all_sides(&self) -> Vec<[Option<Id<Body>>; 2]> {
        let mut sides = vec![[None, None]; self.faces.len()];
        for body in self.bodies.ids() {
            for &shell in self.bodies[body].shells.iter() {
                for face_use in self.shells[shell].faces.iter() {
                    sides[face_use.face.index()][if face_use.is_outward { 0 } else { 1 }] = Some(body);
                }
            }
        }
        sides
    }

    /// Each solid shell that isn't closed, by its first bad edge, each sheet with two faces that don't agree on the front, and each loop that
    /// isn't closed. The two faces at an edge run along it in opposite directions, once both are seen from outside or from the front.
    pub fn faults(&self) -> Vec<Fault> {
        let mut faults = Vec::new();
        for face in self.faces.ids() {
            for ring in self.faces[face].loops.iter() {
                if let Some(detail) = self.gap(ring) {
                    faults.push(Fault::new(OPEN_SHELL, Subject::Face(face.number()), detail));
                }
            }
        }
        // The place of each edge in the balance of the shell at hand
        let mut places = vec![usize::MAX; self.edges.len()];
        for body in self.bodies.ids() {
            let is_solid = match self.bodies[body].kind {
                BodyKind::Wire => continue,
                kind => kind == BodyKind::Solid,
            };
            for &shell in self.bodies[body].shells.iter() {
                let mut balance: Vec<(Id<Edge>, i32, i32)> = Vec::new();
                for face_use in self.shells[shell].faces.iter() {
                    for ring in self.faces[face_use.face].loops.iter() {
                        for step in ring.edges.iter() {
                            let turn = if step.is_forward == face_use.is_outward { 1 } else { -1 };
                            let place = &mut places[step.edge.index()];
                            if *place == usize::MAX {
                                *place = balance.len();
                                balance.push((step.edge, 0, 0));
                            }
                            balance[*place].1 += turn;
                            balance[*place].2 += 1;
                        }
                    }
                }
                balance.iter().for_each(|entry| places[entry.0.index()] = usize::MAX);
                for (edge, turns, uses) in balance {
                    if !is_solid && turns != 0 && uses == 2 {
                        let detail = format!("the 2 faces at this edge of {} don't agree on which side is the front", self.bodies[body].name);
                        faults.push(Fault::new(NORMALS_DISAGREE, Subject::Edge(edge.number()), detail));
                        break;
                    }
                    if is_solid && (turns != 0 || uses % 2 != 0) {
                        let name = &self.bodies[body].name;
                        let detail = format!("the shell of {} passes this edge {} time(s), which don't cancel", name, uses);
                        faults.push(Fault::new(OPEN_SHELL, Subject::Edge(edge.number()), detail));
                        break;
                    }
                }
            }
        }
        faults
    }

    fn gap(&self, ring: &Loop) -> Option<String> {
        if ring.edges.is_empty() {
            return Some(String::from("a loop has no edge"));
        }
        for (place, step) in ring.edges.iter().enumerate() {
            let next = ring.edges[(place + 1) % ring.edges.len()];
            let end = self.edges[step.edge].ends.map(|ends| ends[if step.is_forward { 1 } else { 0 }]);
            let start = self.edges[next.edge].ends.map(|ends| ends[if next.is_forward { 0 } else { 1 }]);
            // A closed edge with no vertex is a loop by itself.
            if end != start || (end.is_none() && ring.edges.len() > 1) {
                return Some(format!("its edge {} doesn't lead to edge {}", step.edge.number(), next.edge.number()));
            }
        }
        None
    }
}
