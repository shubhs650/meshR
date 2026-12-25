//! Bodies that exist only as triangles, as a geometry whose faces are the flat parts of their surface. They come from sets of models for 3D printers, and test how tetrahedra fill what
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
/// A triangle so flat that the checker would refuse any element beside it
pub const FLAT_TRIANGLE: Reason = Reason("flat-triangle");
/// The triangles have their material outside.
pub const INSIDE_OUT: Reason = Reason("inside-out");

/// Triangles beside each other in one plane
#[derive(Clone, Debug)]
struct Flat {
    triangles: Vec<u32>,
    origin: Vector,
    /// The ways along u and v, and the normal
    axes: [Vector; 3],
}

pub struct Facets {
    topology: Topology,
    points: Vec<Vector>,
    triangles: Vec<[u32; 3]>,
    /// The face of each triangle
    face_of: Vec<u32>,
    flats: Vec<Flat>,
    /// The ends of each edge between two faces
    edges: Vec<[u32; 2]>,
    /// Those of the triangles' other sides
    inner: Vec<[u32; 2]>,
    /// How far corners may be off the plane of their face
    off: f64,
}

/// Files have 24 binary digits for each number, so a corner may be this part of the largest one off its plane.
const DIGITS: f64 = 2.4e-7;
/// A triangle whose height is below this part of its longest edge is too flat. The checker's limit for an element is half of that.
const TOO_FLAT: f64 = 2e-6;

impl Facets {
    /// One body, whose shells are the pieces that hang together. Each edge has to be in two triangles, once in each direction.
    pub fn new(points: Vec<Vector>, triangles: Vec<[u32; 3]>) -> Result<Facets, Fault> {
        let refuse = |triangle: usize, detail: String| Err(Fault::new(NOT_CLOSED, Subject::Face(triangle as u32), detail));
        let mut topology = Topology::default();
        let vertices: Vec<Id<Vertex>> = points.iter().map(|&point| topology.vertices.push(Vertex { name: String::new(), point })).collect();
        // The sides of all triangles, in the order in which they come, with the one or two that have each
        let mut known: HashMap<[u32; 2], usize> = HashMap::with_capacity(2 * triangles.len());
        let mut sides: Vec<([u32; 2], [u32; 2])> = Vec::new();
        let mut leader: Vec<u32> = (0..points.len() as u32).collect();
        for (number, nodes) in triangles.iter().enumerate() {
            for k in 0..3 {
                let (from, to) = (nodes[k], nodes[(k + 1) % 3]);
                if from == to {
                    return refuse(number, String::from("it has two corners in one place"));
                }
                let ends = [from.min(to), from.max(to)];
                let place = *known.entry(ends).or_insert(sides.len());
                if place == sides.len() {
                    sides.push((ends, [NONE; 2]));
                }
                // The first one has it forwards.
                let user = &mut sides[place].1[if from < to { 0 } else { 1 }];
                if *user != NONE {
                    return refuse(number, format!("the edge from {} to {} is there twice in one direction", from, to));
                }
                *user = number as u32;
                let (one, other) = (find(&mut leader, from), find(&mut leader, to));
                leader[one.max(other) as usize] = one.min(other);
            }
        }
        if let Some(number) = sides.iter().filter(|side| side.1.contains(&NONE)).map(|side| side.1[0].min(side.1[1])).min() {
            return refuse(number as usize, String::from("it has an edge with nothing on the other side"));
        }
        let largest = points.iter().flatten().fold(0.0f64, |most, x| most.max(x.abs()));
        let off = DIGITS * largest;
        let (face_of, flats) = settled_parts(&points, &triangles, &sides, off)?;
        let mut rings: Vec<Vec<EdgeUse>> = vec![Vec::new(); flats.len()];
        let (mut edges, mut inner) = (Vec::new(), Vec::new());
        for &(ends, users) in &sides {
            let [one, other] = users.map(|triangle| face_of[triangle as usize]);
            if one == other {
                inner.push(ends);
                continue;
            }
            edges.push(ends);
            let edge = topology.edges.push(Edge { name: String::new(), ends: Some(ends.map(|end| vertices[end as usize])) });
            rings[one as usize].push(EdgeUse { edge, is_forward: true });
            rings[other as usize].push(EdgeUse { edge, is_forward: false });
        }
        // One ring for all loops of a face, in no order, since nobody follows them
        for ring in rings {
            topology.faces.push(Face { name: String::new(), loops: vec![Loop { edges: ring }], points: Vec::new() });
        }
        let mut pieces: BTreeMap<u32, Vec<FaceUse>> = BTreeMap::new();
        for (face, flat) in topology.faces.ids().zip(&flats) {
            pieces.entry(find(&mut leader, triangles[flat.triangles[0] as usize][0])).or_default().push(FaceUse { face, is_outward: true });
        }
        let shells = pieces.into_values().map(|faces| topology.shells.push(Shell { faces })).collect();
        topology.bodies.push(Body { name: String::from("triangles"), kind: BodyKind::Solid, shells, edges: Vec::new() });
        let facets = Facets { topology, points, triangles, face_of, flats, edges, inner, off };
        if facets.volume(Id::new(0)).value > 0.0 { Ok(facets) } else {
            Err(Fault::new(INSIDE_OUT, Subject::Body(0), String::from("the triangles hold no volume, or look into their material")))
        }
    }

    /// The nodes as they are. In the flat parts the diagonals follow Delaunay's rule, since those that a file has may be needles from one end to the other.
    pub fn skin(&self) -> Result<Skin, Fault> {
        let [low, high] = self.bounds();
        let mut skin = Skin::new(Frame::around(low, high)?);
        for (vertex, &point) in self.topology.vertices.ids().zip(&self.points) {
            skin.add_node(point, Spot::Vertex(vertex))?;
        }
        skin.segments = self.topology.edges.ids().zip(&self.edges).map(|(edge, &nodes)| Segment { nodes, edge }).collect();
        skin.triangles = self.face_of.iter().zip(&self.triangles).map(|(&face, &nodes)| Triangle { nodes, face: Id::new(face as usize) }).collect();
        let edges = self.edges.iter().copied();
        skin::turn_diagonals(&mut skin.triangles, edges, |node| self.points[node as usize]);
        Ok(skin)
    }

    /// At each corner the mean length of its edges, and from there on more by `growth` for each step of 1, up to `largest`
    pub fn sizes(&self, growth: f64, largest: f64) -> Field {
        let mut sums = vec![(0.0, 0.0); self.points.len()];
        for &[a, b] in self.edges.iter().chain(&self.inner) {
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

    fn ends(&self, edge: Id<Edge>) -> [Vector; 2] {
        self.edges[edge.index()].map(|node| self.points[node as usize])
    }
}

const NONE: u32 = u32::MAX;

/// Flat faces in which each triangle looks ahead, once their diagonals are turned. Where one doesn't, those that rounding turned over become faces of their own, and if
/// that isn't it, all of them do.
fn settled_parts(points: &[Vector], triangles: &[[u32; 3]], sides: &[([u32; 2], [u32; 2])], off: f64) -> Result<(Vec<u32>, Vec<Flat>), Fault> {
    let mut is_alone = vec![false; triangles.len()];
    loop {
        let (face_of, flats) = flat_parts(points, triangles, sides, off, &is_alone);
        let edges = sides.iter().filter(|side| face_of[side.1[0] as usize] != face_of[side.1[1] as usize]).map(|side| side.0);
        let mut now: Vec<Triangle> = face_of.iter().zip(triangles).map(|(&face, &nodes)| Triangle { nodes, face: Id::new(face as usize) }).collect();
        skin::turn_diagonals(&mut now, edges, |node| points[node as usize]);
        let mut has_changed = false;
        for triangle in &now {
            let [a, b, c] = triangle.nodes.map(|node| points[node as usize]);
            let normal = cross(sub(b, a), sub(c, a));
            let longest = distance(a, b).max(distance(b, c)).max(distance(c, a));
            let flat = &flats[triangle.face.index()];
            if dot(normal, flat.axes[2]) <= 0.1 * length(normal) && flat.triangles.len() > 1 {
                let across = |own: u32| { let [a, b, c] = triangles[own as usize].map(|node| points[node as usize]); dot(cross(sub(b, a), sub(c, a)), flat.axes[2]) };
                let mut over: Vec<u32> = flat.triangles.iter().copied().filter(|&own| across(own) <= 0.0).collect();
                if over.is_empty() {
                    over.clone_from(&flat.triangles);
                }
                for own in over {
                    is_alone[own as usize] = true;
                }
                has_changed = true;
            } else if length(normal) < TOO_FLAT * longest * longest {
                let detail = format!("its height is {:.1e} of its longest edge", length(normal) / (longest * longest));
                return Err(Fault::new(FLAT_TRIANGLE, Subject::Node(triangle.nodes[0]), detail).at(geom_api::vector::between(a, b, 0.5)));
            }
        }
        if !has_changed {
            return Ok((face_of, flats));
        }
    }
}

/// Which triangles make a flat face together, from the largest one on: all that hang together, have their corners in its plane and look to the same side
fn flat_parts(points: &[Vector], triangles: &[[u32; 3]], sides: &[([u32; 2], [u32; 2])], off: f64, is_alone: &[bool]) -> (Vec<u32>, Vec<Flat>) {
    let corners = |triangle: u32| triangles[triangle as usize].map(|node| points[node as usize]);
    let across = |triangle: u32| { let [a, b, c] = corners(triangle); cross(sub(b, a), sub(c, a)) };
    let mut beside = vec![[NONE; 3]; triangles.len()];
    for &(_, [one, other]) in sides {
        for (from, to) in [(one, other), (other, one)] {
            let free = beside[from as usize].iter().position(|&own| own == NONE).expect("a triangle has three sides");
            beside[from as usize][free] = to;
        }
    }
    let mut order: Vec<(u32, f64)> = (0..triangles.len() as u32).map(|triangle| (triangle, length(across(triangle)))).collect();
    order.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    let mut face_of = vec![NONE; triangles.len()];
    let mut flats: Vec<Flat> = Vec::new();
    for (first, _) in order {
        if face_of[first as usize] != NONE {
            continue;
        }
        let number = flats.len() as u32;
        let own = corners(first);
        let axes = axes(own);
        face_of[first as usize] = number;
        let mut found = vec![first];
        let mut place = 0;
        while place < found.len() {
            for next in beside[found[place] as usize] {
                // A triangle without an area looks nowhere.
                let is_ahead = || { let [a, b, c] = corners(next); dot(across(next), axes[2]) > -off * distance(a, b).max(distance(b, c)).max(distance(c, a)) };
                let is_flat = || corners(next).iter().all(|&corner| dot(sub(corner, own[0]), axes[2]).abs() <= off) && is_ahead();
                if face_of[next as usize] == NONE && !is_alone[first as usize] && !is_alone[next as usize] && is_flat() {
                    face_of[next as usize] = number;
                    found.push(next);
                }
            }
            place += 1;
        }
        flats.push(Flat { triangles: found, origin: own[0], axes });
    }
    (face_of, flats)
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
        let Flat { triangles, origin, axes: [u, v, _] } = &self.flats[face.index()];
        [u, v].map(|&axis| {
            let along = || triangles.iter().flat_map(|&triangle| self.triangles[triangle as usize]).map(|node| dot(sub(self.points[node as usize], *origin), axis));
            Range { low: along().fold(f64::INFINITY, f64::min), high: along().fold(f64::NEG_INFINITY, f64::max), period: None }
        })
    }

    fn on_face(&self, face: Id<Face>, [u, v]: [f64; 2]) -> SurfacePoint {
        let Flat { origin, axes: [du, dv, normal], .. } = self.flats[face.index()];
        let none = [0.0; 3];
        SurfacePoint { point: add(origin, add(scale(du, u), scale(dv, v))), du, dv, duu: none, duv: none, dvv: none, normal }
    }

    fn project_to_face(&self, face: Id<Face>, point: Vector) -> OnSurface {
        let Flat { origin, axes: [du, dv, _], .. } = self.flats[face.index()];
        let from = sub(point, origin);
        let uv = [dot(from, du), dot(from, dv)];
        let on = self.on_face(face, uv).point;
        OnSurface { uv, point: on, distance: distance(on, point) }
    }

    fn looseness(&self, _face: Id<Face>) -> f64 {
        self.off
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
        // The plane of several triangles may be this far from each of them.
        let shared = self.topology.faces.ids().filter(|face| self.flats[face.index()].triangles.len() > 1);
        let loose: f64 = shared.map(|face| self.off * self.area(face).value.abs()).sum();
        Extent { value, error: 1e-12 * most + loose }
    }

    /// Of the triangles as they lie in the face's plane, where one without an area may be turned over by rounding
    fn area(&self, face: Id<Face>) -> Extent {
        let Flat { triangles, axes: [_, _, normal], .. } = &self.flats[face.index()];
        let (mut value, mut error) = (0.0, 0.0);
        for &triangle in triangles {
            let [a, b, c] = self.triangles[triangle as usize].map(|node| self.points[node as usize]);
            let (u, v) = (sub(b, a), sub(c, a));
            value += 0.5 * dot(cross(u, v), *normal);
            error += 1e-13 * length(u) * length(v);
        }
        if triangles.len() > 1 {
            let around: f64 = self.topology.faces[face].loops.iter().flat_map(|ring| &ring.edges).map(|step| self.length(step.edge).value).sum();
            error += self.off * around;
        }
        Extent { value, error }
    }

    fn length(&self, edge: Id<Edge>) -> Extent {
        let [a, b] = self.ends(edge);
        let value = distance(a, b);
        Extent { value, error: 1e-13 * value }
    }
}
