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

/// What hangs together: solids as wholes, and faces of sheets and edges of wires by what they have in common
pub struct Parts<'a> {
    geometry: &'a dyn Geometry,
    sets: Sets,
    /// One place for each solid, face of a sheet, edge of a wire and point
    used: Vec<usize>,
}

/// The place of an entity among all faces, edges, vertices and points
fn place(geometry: &dyn Geometry, entity: Entity) -> usize {
    let all = geometry.topology();
    let edges = all.faces.len();
    match entity {
        Entity::Face(face) | Entity::Back(face) => face as usize,
        Entity::Edge(edge) => edges + edge as usize,
        Entity::Vertex(vertex) => edges + all.edges.len() + vertex as usize,
        Entity::Body(body) => {
            let own = &all.bodies.items()[body as usize];
            let face = own.shells.first().and_then(|&shell| all.shells[shell].faces.first()).map(|side| side.face.index());
            face.or_else(|| own.edges.first().map(|edge| edges + edge.index())).unwrap_or(0)
        }
    }
}

impl<'a> Parts<'a> {
    /// `joined` lists pairs of faces, edges or vertices that something else holds together. `points` are nodes in no element, which are vertices beyond those of
    /// the geometry.
    pub fn new(geometry: &'a dyn Geometry, points: usize, joined: &[[Entity; 2]]) -> Parts<'a> {
        let all = geometry.topology();
        let [edge_place, vertex_place] = [place(geometry, Entity::Edge(0)), place(geometry, Entity::Vertex(0))];
        let mut sets = Sets::new(vertex_place + all.vertices.len() + points);
        let edge_ends = |sets: &mut Sets, edge: Id<Edge>| {
            all.edges[edge].ends.iter().flatten().for_each(|vertex| sets.join(edge_place + edge.index(), vertex_place + vertex.index()));
        };
        let whole_face = |sets: &mut Sets, face: Id<Face>| {
            for step in all.faces[face].loops.iter().flat_map(|ring| &ring.edges) {
                sets.join(face.index(), edge_place + step.edge.index());
                edge_ends(sets, step.edge);
            }
            all.faces[face].points.iter().for_each(|vertex| sets.join(face.index(), vertex_place + vertex.index()));
        };
        let mut used: Vec<usize> = (0..points).map(|point| vertex_place + all.vertices.len() + point).collect();
        for body in all.bodies.items() {
            let mut first = None;
            for side in body.shells.iter().flat_map(|&shell| &all.shells[shell].faces) {
                let own = side.face.index();
                whole_face(&mut sets, side.face);
                used.push(own);
                if body.kind == BodyKind::Solid {
                    sets.join(own, *first.get_or_insert(own));
                }
            }
            for &edge in &body.edges {
                edge_ends(&mut sets, edge);
                used.push(edge_place + edge.index());
            }
        }
        joined.iter().for_each(|&[one, other]| sets.join(place(geometry, one), place(geometry, other)));
        Parts { geometry, sets, used }
    }

    pub fn count(&mut self) -> u32 {
        let Parts { sets, used, .. } = self;
        used.iter().map(|&one| sets.first(one)).collect::<BTreeSet<usize>>().len() as u32
    }

    /// Whether two entities hang together
    pub fn are_one(&mut self, one: Entity, other: Entity) -> bool {
        self.sets.first(place(self.geometry, one)) == self.sets.first(place(self.geometry, other))
    }
}
