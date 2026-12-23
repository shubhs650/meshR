//! The same geometry somewhere else, and turned.

use arena::Id;
use geom_analytic::Place;
use geom_api::vector::Vector;
use geom_api::{Body, CurvePoint, Edge, Extent, Face, Geometry, OnCurve, OnSurface, Range, SurfacePoint, Topology, Where};
use mesh_core::{Frame, Mesh};

use crate::Random;

/// Its home is `place`, whose axes have to be right angles apart.
pub struct Turned {
    inner: Box<dyn Geometry>,
    place: Place,
    /// A test may change this.
    pub topology: Topology,
}

impl Turned {
    pub fn new(inner: Box<dyn Geometry>, place: Place) -> Turned {
        let mut topology = inner.topology().clone();
        for vertex in inner.topology().vertices.ids() {
            topology.vertices[vertex].point = place.point(topology.vertices[vertex].point);
        }
        Turned { inner, place, topology }
    }
}

/// A place turned by any angle and up to 5 away from home in each direction
pub fn any_place(random: &mut Random) -> Place {
    loop {
        let [z, x, origin] = [0, 1, 2].map(|_| [0, 1, 2].map(|_| random.around(1000) as f64 / 200.0));
        if let Some(place) = Place::along(origin, z, x) {
            return place;
        }
    }
}

/// The mesh with its nodes at the place, on a grid of its own
pub fn mesh_at(mesh: &Mesh, geometry: &dyn Geometry, place: &Place) -> Mesh {
    let [low, high] = geometry.bounds();
    let mut other = mesh.clone();
    other.frame = Frame::around(low, high).unwrap();
    for node in 0..mesh.nodes().len() as u32 {
        other.set_node(node, other.frame.snap(place.point(mesh.position(node))).unwrap());
    }
    other
}

impl Geometry for Turned {
    fn topology(&self) -> &Topology {
        &self.topology
    }

    fn bounds(&self) -> [Vector; 2] {
        let [low, high] = self.inner.bounds();
        let mut turned = [[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]];
        for corner in 0..8 {
            let at = self.place.point([0, 1, 2].map(|k| if corner >> k & 1 == 1 { high[k] } else { low[k] }));
            for k in 0..3 {
                turned[0][k] = turned[0][k].min(at[k]);
                turned[1][k] = turned[1][k].max(at[k]);
            }
        }
        turned
    }

    fn face_range(&self, face: Id<Face>) -> [Range; 2] {
        self.inner.face_range(face)
    }

    fn on_face(&self, face: Id<Face>, uv: [f64; 2]) -> SurfacePoint {
        let on = self.inner.on_face(face, uv);
        let turn = |way| self.place.direction(way);
        SurfacePoint {
            point: self.place.point(on.point),
            du: turn(on.du),
            dv: turn(on.dv),
            duu: turn(on.duu),
            duv: turn(on.duv),
            dvv: turn(on.dvv),
            normal: turn(on.normal),
        }
    }

    fn project_to_face(&self, face: Id<Face>, point: Vector) -> OnSurface {
        let on = self.inner.project_to_face(face, self.place.local(point));
        OnSurface { point: self.place.point(on.point), ..on }
    }

    fn edge_range(&self, edge: Id<Edge>) -> Range {
        self.inner.edge_range(edge)
    }

    fn on_edge(&self, edge: Id<Edge>, t: f64) -> CurvePoint {
        let on = self.inner.on_edge(edge, t);
        CurvePoint {
            point: self.place.point(on.point),
            first: self.place.direction(on.first),
            second: self.place.direction(on.second),
        }
    }

    fn project_to_edge(&self, edge: Id<Edge>, point: Vector) -> OnCurve {
        let on = self.inner.project_to_edge(edge, self.place.local(point));
        OnCurve { point: self.place.point(on.point), ..on }
    }

    fn classify(&self, body: Id<Body>, point: Vector, tolerance: f64) -> Where {
        self.inner.classify(body, self.place.local(point), tolerance)
    }

    fn volume(&self, body: Id<Body>) -> Extent {
        self.inner.volume(body)
    }

    fn area(&self, face: Id<Face>) -> Extent {
        self.inner.area(face)
    }

    fn length(&self, edge: Id<Edge>) -> Extent {
        self.inner.length(edge)
    }
}
