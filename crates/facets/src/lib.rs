//! Bodies that exist only as triangles, as a geometry whose faces are those triangles. They come from sets of models for 3D printers, and test how tetrahedra fill what
//! nobody made for that. Only tests use this: the engine reads no triangles.

mod read;

use std::collections::{BTreeMap, HashMap};

use arena::Id;
use fault::{Fault, Reason, Subject};
use geom_api::vector::{Vector, add, cross, distance, dot, length, scale, sub};
use geom_api::{Body, BodyKind, CurvePoint, Edge, EdgeUse, Extent, Face, FaceUse, Geometry, Loop, OnCurve, OnSurface, Range, Shell, SurfacePoint, Topology, Vertex, Where};
use mesh_core::Frame;
use size_field::{Field, Source};
use skin::{Segment, Skin, Spot, Triangle};

pub use read::{NOT_TRIANGLES, read_stl};

/// Triangles that don't close, or that have an edge in more or less than two of them
pub const NOT_CLOSED: Reason = Reason("not-closed");
/// The triangles have their material outside.
pub const INSIDE_OUT: Reason = Reason("inside-out");

pub struct Facets {
    topology: Topology,
    points: Vec<Vector>,
    triangles: Vec<[u32; 3]>,
    /// The ends of each edge
    edges: Vec<[u32; 2]>,
}

impl Facets {
    /// One body, whose shells are the pieces that hang together. Each edge has to be in two triangles, once in each direction.
    pub fn new(points: Vec<Vector>, triangles: Vec<[u32; 3]>) -> Result<Facets, Fault> {
        let refuse = |triangle: usize, detail: String| Err(Fault::new(NOT_CLOSED, Subject::Face(triangle as u32), detail));
        let mut topology = Topology::default();
        let vertices: Vec<Id<Vertex>> = points.iter().map(|&point| topology.vertices.push(Vertex { name: String::new(), point })).collect();
        let mut known: HashMap<[u32; 2], (Id<Edge>, u8)> = HashMap::with_capacity(2 * triangles.len());
        let mut edges: Vec<[u32; 2]> = Vec::new();
        let mut leader: Vec<u32> = (0..points.len() as u32).collect();
        for (number, nodes) in triangles.iter().enumerate() {
            let mut ring = Vec::with_capacity(3);
            for k in 0..3 {
                let (from, to) = (nodes[k], nodes[(k + 1) % 3]);
                if from == to {
                    return refuse(number, String::from("it has two corners in one place"));
                }
                let ends = [from.min(to), from.max(to)];
                let entry = known.entry(ends).or_insert_with(|| {
                    edges.push(ends);
                    (topology.edges.push(Edge { name: String::new(), ends: Some(ends.map(|end| vertices[end as usize])) }), 0)
                });
                let way = if from < to { 1 } else { 2 };
                if entry.1 & way != 0 {
                    return refuse(number, format!("the edge from {} to {} is there twice in one direction", from, to));
                }
                entry.1 |= way;
                ring.push(EdgeUse { edge: entry.0, is_forward: from < to });
                let (one, other) = (find(&mut leader, from), find(&mut leader, to));
                leader[one.max(other) as usize] = one.min(other);
            }
            topology.faces.push(Face { name: String::new(), loops: vec![Loop { edges: ring }], points: Vec::new() });
        }
        if let Some((number, _)) = triangles.iter().enumerate().find(|(_, nodes)| (0..3).any(|k| {
            let (from, to) = (nodes[k], nodes[(k + 1) % 3]);
            known[&[from.min(to), from.max(to)]].1 != 3
        })) {
            return refuse(number, String::from("it has an edge with nothing on the other side"));
        }
        let mut pieces: BTreeMap<u32, Vec<FaceUse>> = BTreeMap::new();
        for (face, nodes) in topology.faces.ids().zip(&triangles) {
            pieces.entry(find(&mut leader, nodes[0])).or_default().push(FaceUse { face, is_outward: true });
        }
        let shells = pieces.into_values().map(|faces| topology.shells.push(Shell { faces })).collect();
        topology.bodies.push(Body { name: String::from("triangles"), kind: BodyKind::Solid, shells, edges: Vec::new() });
        let facets = Facets { topology, points, triangles, edges };
        if facets.volume(Id::new(0)).value > 0.0 { Ok(facets) } else {
            Err(Fault::new(INSIDE_OUT, Subject::Body(0), String::from("the triangles hold no volume, or look into their material")))
        }
    }

    /// The triangles as they are, with no node added
    pub fn skin(&self) -> Result<Skin, Fault> {
        let [low, high] = self.bounds();
        let mut skin = Skin::new(Frame::around(low, high)?);
        for (vertex, &point) in self.topology.vertices.ids().zip(&self.points) {
            skin.add_node(point, Spot::Vertex(vertex))?;
        }
        skin.segments = self.topology.edges.ids().zip(&self.edges).map(|(edge, &nodes)| Segment { nodes, edge }).collect();
        skin.triangles = self.topology.faces.ids().zip(&self.triangles).map(|(face, &nodes)| Triangle { nodes, face }).collect();
        Ok(skin)
    }

    /// At each corner the mean length of its edges, and from there on more by `growth` for each step of 1, up to `largest`
    pub fn sizes(&self, growth: f64, largest: f64) -> Field {
        let mut sums = vec![(0.0, 0.0); self.points.len()];
        for &[a, b] in &self.edges {
            let long = distance(self.points[a as usize], self.points[b as usize]);
            for end in [a, b] {
                sums[end as usize].0 += long;
                sums[end as usize].1 += 1.0;
            }
        }
        let sources = self.points.iter().zip(sums).filter(|(_, sum)| sum.1 > 0.0).map(|(&point, sum)| Source { point, radius: 0.0, size: sum.0 / sum.1 });
        Field::new(sources.collect(), growth, 1e-6 * largest, largest)
    }

    pub fn triangles(&self) -> &[[u32; 3]] {
        &self.triangles
    }

    fn corners(&self, face: Id<Face>) -> [Vector; 3] {
        self.triangles[face.index()].map(|node| self.points[node as usize])
    }

    fn ends(&self, edge: Id<Edge>) -> [Vector; 2] {
        self.edges[edge.index()].map(|node| self.points[node as usize])
    }
}

fn find(leader: &mut [u32], mut number: u32) -> u32 {
    while leader[number as usize] != number {
        let up = leader[leader[number as usize] as usize];
        leader[number as usize] = up;
        number = up;
    }
    number
}

/// The triangle's plane has its first corner at 0 0, `u` along its first edge in lengths, and `v` across it.
fn axes([a, b, c]: [Vector; 3]) -> [Vector; 3] {
    let normal = cross(sub(b, a), sub(c, a));
    // Two short sides give the best normal, and any will do for a flat triangle, which can't be filled anyway.
    let normal = if length(normal) > 0.0 { scale(normal, 1.0 / length(normal)) } else { [0.0, 0.0, 1.0] };
    let u = scale(sub(b, a), 1.0 / length(sub(b, a)));
    [u, cross(normal, u), normal]
}

impl Geometry for Facets {
    fn topology(&self) -> &Topology {
        &self.topology
    }

    fn bounds(&self) -> [Vector; 2] {
        self.points.iter().fold([[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]], |[low, high], point| {
            [[0, 1, 2].map(|k| low[k].min(point[k])), [0, 1, 2].map(|k| high[k].max(point[k]))]
        })
    }

    fn face_range(&self, face: Id<Face>) -> [Range; 2] {
        let corners = self.corners(face);
        let [u, v, _] = axes(corners);
        [u, v].map(|axis| {
            let along = corners.map(|corner| dot(sub(corner, corners[0]), axis));
            Range { low: along.iter().copied().fold(f64::INFINITY, f64::min), high: along.iter().copied().fold(f64::NEG_INFINITY, f64::max), period: None }
        })
    }

    fn on_face(&self, face: Id<Face>, [u, v]: [f64; 2]) -> SurfacePoint {
        let corners = self.corners(face);
        let [du, dv, normal] = axes(corners);
        let none = [0.0; 3];
        SurfacePoint { point: add(corners[0], add(scale(du, u), scale(dv, v))), du, dv, duu: none, duv: none, dvv: none, normal }
    }

    fn project_to_face(&self, face: Id<Face>, point: Vector) -> OnSurface {
        let corners = self.corners(face);
        let [du, dv, _] = axes(corners);
        let from = sub(point, corners[0]);
        let uv = [dot(from, du), dot(from, dv)];
        let on = self.on_face(face, uv).point;
        OnSurface { uv, point: on, distance: distance(on, point) }
    }

    fn edge_range(&self, _edge: Id<Edge>) -> Range {
        Range { low: 0.0, high: 1.0, period: None }
    }

    fn on_edge(&self, edge: Id<Edge>, t: f64) -> CurvePoint {
        let [a, b] = self.ends(edge);
        CurvePoint { point: geom_api::vector::between(a, b, t), first: sub(b, a), second: [0.0; 3] }
    }

    fn project_to_edge(&self, edge: Id<Edge>, point: Vector) -> OnCurve {
        let [a, b] = self.ends(edge);
        let along = sub(b, a);
        let t = (dot(sub(point, a), along) / dot(along, along)).clamp(0.0, 1.0);
        let on = self.on_edge(edge, t).point;
        OnCurve { t, point: on, distance: distance(on, point) }
    }

    /// By how often the triangles go around the point. Slow, since it asks all of them.
    fn classify(&self, _body: Id<Body>, point: Vector, tolerance: f64) -> Where {
        let mut turns = 0.0;
        for nodes in &self.triangles {
            let [a, b, c] = nodes.map(|node| sub(self.points[node as usize], point));
            let sizes = [a, b, c].map(length);
            if sizes.iter().any(|&size| size <= tolerance) {
                return Where::Boundary;
            }
            let below = sizes[0] * sizes[1] * sizes[2] + dot(a, b) * sizes[2] + dot(b, c) * sizes[0] + dot(c, a) * sizes[1];
            turns += 2.0 * dot(a, cross(b, c)).atan2(below);
        }
        if turns > std::f64::consts::TAU { Where::Inside } else { Where::Outside }
    }

    fn volume(&self, _body: Id<Body>) -> Extent {
        // Seen from a corner of the model, so that a far place costs no digits
        let from = self.bounds()[0];
        let (mut value, mut most) = (0.0, 0.0);
        for nodes in &self.triangles {
            let [a, b, c] = nodes.map(|node| sub(self.points[node as usize], from));
            let part = dot(a, cross(b, c)) / 6.0;
            value += part;
            most += part.abs();
        }
        Extent { value, error: 1e-12 * most }
    }

    fn area(&self, face: Id<Face>) -> Extent {
        let [a, b, c] = self.corners(face);
        let (u, v) = (sub(b, a), sub(c, a));
        Extent { value: 0.5 * length(cross(u, v)), error: 1e-13 * length(u) * length(v) }
    }

    fn length(&self, edge: Id<Edge>) -> Extent {
        let [a, b] = self.ends(edge);
        let value = distance(a, b);
        Extent { value, error: 1e-13 * value }
    }
}
