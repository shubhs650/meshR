//! How many parts a mesh has to have that nothing joins, by the geometry

use std::collections::BTreeSet;

use arena::Id;
use geom_api::{BodyKind, Edge, Face, Geometry};
use mesh_core::Entity;

/// Sets that grow together. Each is known by its first member.
pub struct Sets(Vec<u32>);

impl Sets {
    pub fn new(count: usize) -> Sets {
        Sets((0..count as u32).collect())
    }

    pub fn first(&mut self, mut one: usize) -> usize {
        while self.0[one] as usize != one {
            self.0[one] = self.0[self.0[one] as usize];
            one = self.0[one] as usize;
        }
        one
    }

    pub fn join(&mut self, one: usize, other: usize) {
        let (one, other) = (self.first(one), self.first(other));
        self.0[one.max(other)] = one.min(other) as u32;
    }
}

/// Counts what hangs together: solids as wholes, and faces of sheets and edges of wires by what they have in common. `joined` lists pairs of faces, edges
/// or vertices that something else holds together. `points` are nodes in no element, which are vertices beyond those of the geometry.
pub fn parts(geometry: &dyn Geometry, points: usize, joined: &[[Entity; 2]]) -> u32 {
    let all = geometry.topology();
    let starts = [0, all.faces.len(), all.faces.len() + all.edges.len()];
    let place = |entity: Entity| match entity {
        Entity::Face(face) | Entity::Back(face) => starts[0] + face as usize,
        Entity::Edge(edge) => starts[1] + edge as usize,
        Entity::Vertex(vertex) => starts[2] + vertex as usize,
        Entity::Body(body) => {
            let own = &all.bodies.items()[body as usize];
            own.shells.first().and_then(|&shell| all.shells[shell].faces.first()).map(|side| starts[0] + side.face.index())
                .or_else(|| own.edges.first().map(|edge| starts[1] + edge.index())).unwrap_or(starts[0])
        }
    };
    let mut sets = Sets::new(starts[2] + all.vertices.len() + points);
    let edge_ends = |sets: &mut Sets, edge: Id<Edge>| {
        all.edges[edge].ends.iter().flatten().for_each(|vertex| sets.join(starts[1] + edge.index(), starts[2] + vertex.index()));
    };
    let whole_face = |sets: &mut Sets, face: Id<Face>| {
        for step in all.faces[face].loops.iter().flat_map(|ring| &ring.edges) {
            sets.join(starts[0] + face.index(), starts[1] + step.edge.index());
            edge_ends(sets, step.edge);
        }
        all.faces[face].points.iter().for_each(|vertex| sets.join(starts[0] + face.index(), starts[2] + vertex.index()));
    };
    let mut used: Vec<usize> = (0..points).map(|point| starts[2] + all.vertices.len() + point).collect();
    for body in all.bodies.items() {
        let mut first = None;
        for side in body.shells.iter().flat_map(|&shell| &all.shells[shell].faces) {
            let own = starts[0] + side.face.index();
            whole_face(&mut sets, side.face);
            used.push(own);
            if body.kind == BodyKind::Solid {
                sets.join(own, *first.get_or_insert(own));
            }
        }
        for &edge in &body.edges {
            edge_ends(&mut sets, edge);
            used.push(starts[1] + edge.index());
        }
    }
    joined.iter().for_each(|&[one, other]| sets.join(place(one), place(other)));
    used.into_iter().map(|one| sets.first(one)).collect::<BTreeSet<usize>>().len() as u32
}
