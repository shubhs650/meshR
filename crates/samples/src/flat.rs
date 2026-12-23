//! Solids with flat faces, each with one loop of straight edges. For tests, such as bodies that share a face.

use arena::Id;
use geom_api::vector::{Vector, add, cross, distance, dot, length, scale, sub};
use geom_api::{
    Body, BodyKind, CurvePoint, Edge, EdgeUse, Extent, Face, FaceUse, Geometry, Loop, OnCurve, OnSurface, Range, Shell,
    SurfacePoint, Topology, Vertex, Where,
};

pub struct Flat {
    topology: Topology,
    points: Vec<Vector>,
    /// The ends of each edge
    edges: Vec<[usize; 2]>,
    /// The corners of each face, counterclockwise seen from its front
    faces: Vec<Vec<usize>>,
    bodies: Vec<Vec<(usize, bool)>>,
}

impl Flat {
    /// Faces are lists of points, and bodies lists of faces, each with whether its front is outside.
    pub fn new(points: Vec<Vector>, faces: Vec<Vec<usize>>, bodies: Vec<Vec<(usize, bool)>>) -> Flat {
        let mut topology = Topology::default();
        let vertices: Vec<Id<Vertex>> = points
            .iter()
            .enumerate()
            .map(|(k, &point)| topology.vertices.push(Vertex { name: format!("v{}", k), point }))
            .collect();
        let mut edges: Vec<[usize; 2]> = Vec::new();
        for (number, corners) in faces.iter().enumerate() {
            let mut steps = Vec::new();
            for k in 0..corners.len() {
                let (from, to) = (corners[k], corners[(k + 1) % corners.len()]);
                let ends = [from.min(to), from.max(to)];
                let place = edges.iter().position(|edge| *edge == ends).unwrap_or_else(|| {
                    let name = format!("e{}", edges.len());
                    topology.edges.push(Edge { name, ends: Some(ends.map(|k| vertices[k])) });
                    edges.push(ends);
                    edges.len() - 1
                });
                steps.push(EdgeUse { edge: Id::new(place), is_forward: from < to });
            }
            topology.faces.push(Face { name: format!("f{}", number), loops: vec![Loop { edges: steps }], points: Vec::new() });
        }
        for (number, sides) in bodies.iter().enumerate() {
            let faces = sides.iter().map(|&(face, is_outward)| FaceUse { face: Id::new(face), is_outward }).collect();
            let shell = topology.shells.push(Shell { faces });
            topology.bodies.push(Body {
                name: format!("b{}", number),
                kind: BodyKind::Solid,
                shells: vec![shell],
                edges: Vec::new(),
            });
        }
        assert!(topology.faults().is_empty());
        Flat { topology, points, edges, faces, bodies }
    }

    /// Twice the area, along the normal
    fn double_area(&self, face: usize) -> Vector {
        let corners = &self.faces[face];
        let first = self.points[corners[0]];
        let parts = (2..corners.len()).map(|k| {
            cross(sub(self.points[corners[k - 1]], first), sub(self.points[corners[k]], first))
        });
        parts.fold([0.0; 3], add)
    }

    /// The first corner, the direction of the first edge, the one to its left, and the normal
    fn axes(&self, face: usize) -> [Vector; 4] {
        let corners = &self.faces[face];
        let (origin, next) = (self.points[corners[0]], self.points[corners[1]]);
        let x = scale(sub(next, origin), 1.0 / distance(next, origin));
        let normal = self.double_area(face);
        let normal = scale(normal, 1.0 / length(normal));
        [origin, x, cross(normal, x), normal]
    }
}

fn exactly(value: f64) -> Extent {
    Extent { value, error: value * 1e-14 }
}

impl Geometry for Flat {
    fn topology(&self) -> &Topology {
        &self.topology
    }

    fn bounds(&self) -> [Vector; 2] {
        let low = [0, 1, 2].map(|k| self.points.iter().fold(f64::INFINITY, |least, point| least.min(point[k])));
        let high = [0, 1, 2].map(|k| self.points.iter().fold(f64::NEG_INFINITY, |most, point| most.max(point[k])));
        [low, high]
    }

    fn face_range(&self, face: Id<Face>) -> [Range; 2] {
        let [origin, x, y, _] = self.axes(face.index());
        [x, y].map(|axis| {
            let at = self.faces[face.index()].iter().map(|&k| dot(sub(self.points[k], origin), axis));
            let (low, high) = at.fold((0.0f64, 0.0f64), |(low, high), at| (low.min(at), high.max(at)));
            Range { low, high, period: None }
        })
    }

    fn on_face(&self, face: Id<Face>, uv: [f64; 2]) -> SurfacePoint {
        let [origin, x, y, normal] = self.axes(face.index());
        let point = add(origin, add(scale(x, uv[0]), scale(y, uv[1])));
        let none = [0.0; 3];
        SurfacePoint { point, du: x, dv: y, duu: none, duv: none, dvv: none, normal }
    }

    fn project_to_face(&self, face: Id<Face>, point: Vector) -> OnSurface {
        let [origin, x, y, _] = self.axes(face.index());
        let uv = [dot(sub(point, origin), x), dot(sub(point, origin), y)];
        let on = self.on_face(face, uv).point;
        OnSurface { uv, point: on, distance: distance(on, point) }
    }

    fn edge_range(&self, edge: Id<Edge>) -> Range {
        Range { low: 0.0, high: self.length(edge).value, period: None }
    }

    fn on_edge(&self, edge: Id<Edge>, t: f64) -> CurvePoint {
        let [from, to] = self.edges[edge.index()].map(|k| self.points[k]);
        let first = scale(sub(to, from), 1.0 / distance(from, to));
        CurvePoint { point: add(from, scale(first, t)), first, second: [0.0; 3] }
    }

    fn project_to_edge(&self, edge: Id<Edge>, point: Vector) -> OnCurve {
        let from = self.points[self.edges[edge.index()][0]];
        let t = dot(sub(point, from), self.on_edge(edge, 0.0).first).max(0.0).min(self.length(edge).value);
        let on = self.on_edge(edge, t).point;
        OnCurve { t, point: on, distance: distance(on, point) }
    }

    /// Only for convex bodies.
    fn classify(&self, body: Id<Body>, point: Vector, tolerance: f64) -> Where {
        let mut most = f64::NEG_INFINITY;
        for &(face, is_outward) in &self.bodies[body.index()] {
            let [origin, _, _, normal] = self.axes(face);
            most = most.max(dot(sub(point, origin), normal) * if is_outward { 1.0 } else { -1.0 });
        }
        if most.abs() <= tolerance { Where::Boundary } else if most < 0.0 { Where::Inside } else { Where::Outside }
    }

    fn volume(&self, body: Id<Body>) -> Extent {
        let parts = self.bodies[body.index()].iter().map(|&(face, is_outward)| {
            let flux = dot(self.double_area(face), self.points[self.faces[face][0]]) / 6.0;
            if is_outward { flux } else { -flux }
        });
        exactly(parts.sum())
    }

    fn area(&self, face: Id<Face>) -> Extent {
        exactly(length(self.double_area(face.index())) / 2.0)
    }

    fn length(&self, edge: Id<Edge>) -> Extent {
        let [from, to] = self.edges[edge.index()].map(|k| self.points[k]);
        exactly(distance(from, to))
    }
}
