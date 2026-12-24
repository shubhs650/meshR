//! Where the subject of a fault is, for a refusal that has to say so

use arena::Id;
use fault::{Fault, Subject};

use crate::geometry::Geometry;
use crate::topology::{Edge, Face};
use crate::vector::Vector;

fn on_edge(geometry: &dyn Geometry, edge: Id<Edge>) -> Vector {
    let range = geometry.edge_range(edge);
    geometry.on_edge(edge, (range.low + range.high) / 2.0).point
}

/// On the outline of a face, or in the middle of one without
fn on_face(geometry: &dyn Geometry, face: Id<Face>) -> Vector {
    match geometry.topology().faces[face].loops.first().and_then(|ring| ring.edges.first()) {
        Some(step) => on_edge(geometry, step.edge),
        None => geometry.on_face(face, geometry.face_range(face).map(|range| (range.low + range.high) / 2.0)).point,
    }
}

/// A point of an entity of the geometry. None for whatever else a fault may be about.
pub fn place_of(geometry: &dyn Geometry, subject: &Subject) -> Option<Vector> {
    let topology = geometry.topology();
    match *subject {
        Subject::Body(id) => {
            let body = topology.bodies.ids().find(|body| body.number() == id)?;
            let body = &topology.bodies[body];
            let face = body.shells.first().and_then(|&shell| topology.shells[shell].faces.first());
            face.map(|own| on_face(geometry, own.face)).or_else(|| body.edges.first().map(|&edge| on_edge(geometry, edge)))
        }
        Subject::Face(id) | Subject::Back(id) => topology.faces.ids().find(|face| face.number() == id).map(|face| on_face(geometry, face)),
        Subject::Edge(id) => topology.edges.ids().find(|edge| edge.number() == id).map(|edge| on_edge(geometry, edge)),
        Subject::Vertex(id) => topology.vertices.ids().find(|vertex| vertex.number() == id).map(|vertex| topology.vertices[vertex].point),
        Subject::Request | Subject::Node(_) | Subject::Element(_) | Subject::Line(_) => None,
    }
}

/// The fault with a place, if its subject has one and it doesn't say where on it
pub fn located(geometry: &dyn Geometry, mut fault: Fault) -> Fault {
    if fault.place.is_none() {
        fault.place = place_of(geometry, &fault.subject);
    }
    fault
}
