//! Some bodies of a model as a model of their own

use arena::{Arena, Id};
use fault::{Fault, Subject};

use crate::geometry::{CurvePoint, Extent, Geometry, OnCurve, OnSurface, Range, SurfacePoint, Where};
use crate::topology::{Body, Edge, Face, Shell, Topology, Vertex};
use crate::vector::Vector;

/// A model that has only some bodies of another one, with what bounds them. Entities have numbers of their own here, in the same order. So a view of
/// all bodies has the same numbers, unless something belongs to no body.
pub struct View<'a> {
    whole: &'a dyn Geometry,
    topology: Topology,
    bodies: Vec<Id<Body>>,
    faces: Vec<Id<Face>>,
    edges: Vec<Id<Edge>>,
    vertices: Vec<Id<Vertex>>,
}

/// Which items are wanted, in order, and the new number of each
fn chosen<T>(is_wanted: &[bool]) -> (Vec<Id<T>>, Vec<Option<Id<T>>>) {
    let mut list = Vec::new();
    let numbers = is_wanted.iter().enumerate().map(|(number, &is_wanted)| is_wanted.then(|| {
        list.push(Id::new(number));
        Id::new(list.len() - 1)
    })).collect();
    (list, numbers)
}

/// The new number of what is wanted because something else that is wanted has it
fn new<T>(numbers: &[Option<Id<T>>], old: Id<T>) -> Id<T> {
    numbers[old.index()].expect("what bounds something that is wanted is wanted")
}

impl<'a> View<'a> {
    pub fn new(whole: &'a dyn Geometry, bodies: &[Id<Body>]) -> View<'a> {
        let all = whole.topology();
        let mut is_body = vec![false; all.bodies.len()];
        bodies.iter().for_each(|body| is_body[body.index()] = true);
        let (mut is_face, mut is_edge, mut is_vertex) = (vec![false; all.faces.len()], vec![false; all.edges.len()], vec![false; all.vertices.len()]);
        for body in all.bodies.ids().filter(|body| is_body[body.index()]) {
            all.bodies[body].shells.iter().flat_map(|&shell| &all.shells[shell].faces).for_each(|side| is_face[side.face.index()] = true);
            all.bodies[body].edges.iter().for_each(|edge| is_edge[edge.index()] = true);
        }
        for face in all.faces.ids().filter(|face| is_face[face.index()]) {
            all.faces[face].loops.iter().flat_map(|ring| &ring.edges).for_each(|step| is_edge[step.edge.index()] = true);
            all.faces[face].points.iter().for_each(|vertex| is_vertex[vertex.index()] = true);
        }
        for edge in all.edges.ids().filter(|edge| is_edge[edge.index()]) {
            all.edges[edge].ends.iter().flatten().for_each(|vertex| is_vertex[vertex.index()] = true);
        }
        let (bodies, _) = chosen::<Body>(&is_body);
        let (faces, new_faces) = chosen::<Face>(&is_face);
        let (edges, new_edges) = chosen::<Edge>(&is_edge);
        let (vertices, new_vertices) = chosen::<Vertex>(&is_vertex);

        let mut topology = Topology { bodies: Arena::new(), shells: Arena::new(), faces: Arena::new(), edges: Arena::new(), vertices: Arena::new() };
        for &vertex in &vertices {
            topology.vertices.push(all.vertices[vertex].clone());
        }
        for &edge in &edges {
            let ends = all.edges[edge].ends.map(|ends| ends.map(|end| new(&new_vertices, end)));
            topology.edges.push(Edge { ends, ..all.edges[edge].clone() });
        }
        for &face in &faces {
            let mut own = all.faces[face].clone();
            own.loops.iter_mut().flat_map(|ring| &mut ring.edges).for_each(|step| step.edge = new(&new_edges, step.edge));
            own.points.iter_mut().for_each(|vertex| *vertex = new(&new_vertices, *vertex));
            topology.faces.push(own);
        }
        for &body in &bodies {
            let mut own = all.bodies[body].clone();
            for shell in &mut own.shells {
                let mut faces: Shell = all.shells[*shell].clone();
                faces.faces.iter_mut().for_each(|side| side.face = new(&new_faces, side.face));
                *shell = topology.shells.push(faces);
            }
            own.edges.iter_mut().for_each(|edge| *edge = new(&new_edges, *edge));
            topology.bodies.push(own);
        }
        View { whole, topology, bodies, faces, edges, vertices }
    }

    /// The number of a body in the whole model
    pub fn body(&self, own: Id<Body>) -> Id<Body> {
        self.bodies[own.index()]
    }

    pub fn face(&self, own: Id<Face>) -> Id<Face> {
        self.faces[own.index()]
    }

    pub fn edge(&self, own: Id<Edge>) -> Id<Edge> {
        self.edges[own.index()]
    }

    pub fn vertex(&self, own: Id<Vertex>) -> Id<Vertex> {
        self.vertices[own.index()]
    }

    /// The number here of a body of the whole model, if it is here
    pub fn own_body(&self, body: Id<Body>) -> Option<Id<Body>> {
        self.bodies.binary_search(&body).ok().map(|place| Id::new(place))
    }

    pub fn own_face(&self, face: Id<Face>) -> Option<Id<Face>> {
        self.faces.binary_search(&face).ok().map(|place| Id::new(place))
    }

    pub fn own_edge(&self, edge: Id<Edge>) -> Option<Id<Edge>> {
        self.edges.binary_search(&edge).ok().map(|place| Id::new(place))
    }

    pub fn own_vertex(&self, vertex: Id<Vertex>) -> Option<Id<Vertex>> {
        self.vertices.binary_search(&vertex).ok().map(|place| Id::new(place))
    }

    /// The subject of something that was said of this model, in the whole one
    pub fn outer(&self, subject: &Subject) -> Subject {
        let place = |number: u32| number as usize;
        match *subject {
            Subject::Body(own) => self.bodies.get(place(own)).map(|body| Subject::Body(body.number())),
            Subject::Face(own) => self.faces.get(place(own)).map(|face| Subject::Face(face.number())),
            Subject::Back(own) => self.faces.get(place(own)).map(|face| Subject::Back(face.number())),
            Subject::Edge(own) => self.edges.get(place(own)).map(|edge| Subject::Edge(edge.number())),
            Subject::Vertex(own) => self.vertices.get(place(own)).map(|vertex| Subject::Vertex(vertex.number())),
            _ => None,
        }.unwrap_or_else(|| subject.clone())
    }

    /// A fault of this model as one of the whole model, with its place
    pub fn told(&self, fault: Fault) -> Fault {
        let fault = crate::located(self, fault);
        Fault { subject: self.outer(&fault.subject), ..fault }
    }
}

impl Geometry for View<'_> {
    fn topology(&self) -> &Topology {
        &self.topology
    }

    /// Those of the whole model, so that all views have the same grid
    fn bounds(&self) -> [Vector; 2] {
        self.whole.bounds()
    }

    fn face_range(&self, face: Id<Face>) -> [Range; 2] {
        self.whole.face_range(self.face(face))
    }

    fn on_face(&self, face: Id<Face>, uv: [f64; 2]) -> SurfacePoint {
        self.whole.on_face(self.face(face), uv)
    }

    fn project_to_face(&self, face: Id<Face>, point: Vector) -> OnSurface {
        self.whole.project_to_face(self.face(face), point)
    }

    fn is_within(&self, face: Id<Face>, uv: [f64; 2]) -> bool {
        self.whole.is_within(self.face(face), uv)
    }

    fn looseness(&self, face: Id<Face>) -> f64 {
        self.whole.looseness(self.face(face))
    }

    fn looseness_of_edge(&self, edge: Id<Edge>) -> f64 {
        self.whole.looseness_of_edge(self.edge(edge))
    }

    fn edge_range(&self, edge: Id<Edge>) -> Range {
        self.whole.edge_range(self.edge(edge))
    }

    fn on_edge(&self, edge: Id<Edge>, t: f64) -> CurvePoint {
        self.whole.on_edge(self.edge(edge), t)
    }

    fn project_to_edge(&self, edge: Id<Edge>, point: Vector) -> OnCurve {
        self.whole.project_to_edge(self.edge(edge), point)
    }

    fn classify(&self, body: Id<Body>, point: Vector, tolerance: f64) -> Where {
        self.whole.classify(self.body(body), point, tolerance)
    }

    fn volume(&self, body: Id<Body>) -> Extent {
        self.whole.volume(self.body(body))
    }

    fn area(&self, face: Id<Face>) -> Extent {
        self.whole.area(self.face(face))
    }

    fn length(&self, edge: Id<Edge>) -> Extent {
        self.whole.length(self.edge(edge))
    }
}
