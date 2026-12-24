//! Whether solids hang together by more than a point or an edge. `docs/algorithms/tet-mesh.md` says why that has to be known.

use std::collections::BTreeMap;

use arena::Id;
use fault::{Fault, NOT_SUPPORTED, Subject};
use geom_api::{BodyKind, Edge, Face, Geometry, Shell, Vertex};

/// Groups of things that were joined two by two
struct Groups(Vec<usize>);

impl Groups {
    fn of(&mut self, mut one: usize) -> usize {
        while self.0[one] != one {
            self.0[one] = self.0[self.0[one]];
            one = self.0[one];
        }
        one
    }

    fn join(&mut self, one: usize, other: usize) {
        let (one, other) = (self.of(one), self.of(other));
        self.0[one.max(other)] = one.min(other);
    }
}

/// Refuses a solid with a vertex or an edge that alone holds two parts of its shell together. A mesh of it would be right in shape, but the parts
/// could turn there, and a solver has no answer then.
pub fn check_hinges(geometry: &dyn Geometry) -> Result<(), Fault> {
    let all = geometry.topology();
    for body in all.bodies.items().iter().filter(|body| body.kind == BodyKind::Solid) {
        for &shell in &body.shells {
            if let Some(subject) = hinge_of(geometry, shell) {
                let what = if let Subject::Edge(_) = subject { "along this edge" } else { "at this point" };
                let detail = format!("parts of {} hang together {} alone, so that they could turn there. Each has to be a solid by itself", body.name, what);
                return Err(Fault::new(NOT_SUPPORTED, subject, detail));
            }
        }
    }
    Ok(())
}

fn hinge_of(geometry: &dyn Geometry, shell: Id<Shell>) -> Option<Subject> {
    let all = geometry.topology();
    let faces: Vec<Id<Face>> = all.shells[shell].faces.iter().map(|side| side.face).collect();
    let mut at_edges: BTreeMap<Id<Edge>, Vec<usize>> = BTreeMap::new();
    let mut at_vertices: BTreeMap<Id<Vertex>, Vec<usize>> = BTreeMap::new();
    for (number, &face) in faces.iter().enumerate() {
        for step in all.faces[face].loops.iter().flat_map(|ring| &ring.edges) {
            at_edges.entry(step.edge).or_default().push(number);
            all.edges[step.edge].ends.iter().flatten().for_each(|&end| at_vertices.entry(end).or_default().push(number));
        }
        all.faces[face].points.iter().for_each(|&point| at_vertices.entry(point).or_default().push(number));
    }
    // Two faces at an edge go on into each other. Where four meet, it isn't known which two do.
    let mut groups = Groups((0..faces.len()).collect());
    at_edges.values().filter(|sides| sides.len() == 2).for_each(|sides| groups.join(sides[0], sides[1]));
    let mut is_split = |sides: &Vec<usize>| sides.iter().any(|&side| groups.of(side) != groups.of(sides[0]));
    if let Some((edge, _)) = at_edges.iter().find(|(_, sides)| is_split(sides)) {
        return Some(Subject::Edge(edge.number()));
    }
    at_vertices.iter().find(|(_, sides)| is_split(sides)).map(|(vertex, _)| Subject::Vertex(vertex.number()))
}
