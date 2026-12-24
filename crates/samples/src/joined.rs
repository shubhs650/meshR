//! Parts that ties and links hold together, for tests

use std::collections::BTreeMap;

use mesh_core::{Corner, Entity, Frame, Group, Hold, Link, Mesh, PointMass, Reach, Section, Shape, Spring, Tie};

use crate::mixed::{Fill, Mixture};
use crate::sheets::Sheets;
use crate::thin::{pipe, shell};

type Vector = [f64; 3];

/// Steps in a unit of length
const SIZE: f64 = 1073741824.0;
/// How far from the origin these tests go
const FAR: f64 = 12.0;

/// A frame that holds all of these tests
pub fn frame() -> Frame {
    Frame::for_curves([-FAR; 3], [FAR; 3]).expect("it has a size")
}

/// A block between two corners, bent afterwards
pub fn block(fill: Fill, is_second_order: bool, cells: [usize; 3], low: Vector, high: Vector, place: &dyn Fn(Vector) -> Vector) -> Mesh {
    let at = |at: Vector| place([0, 1, 2].map(|k| low[k] + (high[k] - low[k]) * at[k] / cells[k] as f64)).map(|x| x * SIZE);
    Mixture { cells, fill: &|_| Some((fill, 0)), is_second_order, place: &at }.draft().mesh_in(frame(), 1.0 / SIZE)
}

/// Numbers for the second mesh that the first one doesn't have
pub const NEXT: u32 = 100;

pub fn moved(entity: Entity) -> Entity {
    match entity {
        Entity::Body(id) => Entity::Body(id + NEXT),
        Entity::Face(id) => Entity::Face(id + NEXT),
        Entity::Edge(id) => Entity::Edge(id + NEXT),
        Entity::Vertex(id) => Entity::Vertex(id + NEXT),
        Entity::Back(id) => Entity::Back(id + NEXT),
    }
}

pub fn both(one: &Mesh, other: &Mesh) -> Mesh {
    let mut all = one.clone();
    all.append(other, &moved);
    all
}

/// The faces of a mesh whose facets all have their corners where something holds
pub fn faces_where(mesh: &Mesh, holds: &dyn Fn(Vector) -> bool) -> Vec<u32> {
    let mut faces: BTreeMap<u32, bool> = BTreeMap::new();
    for facet in &mesh.facets {
        let is_there = facet.corners().iter().all(|&node| holds(mesh.position(node)));
        *faces.entry(facet.face).or_insert(true) &= is_there;
    }
    faces.into_iter().filter(|(_, is_there)| *is_there).map(|(face, _)| face).collect()
}

pub fn near(x: f64, y: f64) -> bool {
    (x - y).abs() < 1e-6
}

/// A small block on a large one, with the small one's lower face tied. `lift` is how far it is above. Unless its width is a round one, it is a
/// bit off the middle, so that no nodes of both are in one place.
pub fn stack(fills: [Fill; 2], is_second_order: bool, cells: [[usize; 3]; 2], width: f64, lift: f64, place: &dyn Fn(Vector) -> Vector) -> Mesh {
    let lower = block(fills[0], is_second_order, cells[0], [-1.0, -1.0, 0.0], [1.0, 1.0, 1.0], &|at| at);
    let off = if width == 0.55 { 0.02 } else { 0.0 };
    let (low, high) = ([-width, off - width, 1.0 + lift], [width - off, width, 2.0 + lift]);
    let upper = block(fills[1], is_second_order, cells[1], low, high, &|at| at);
    let second = faces_where(&lower, &|at| near(at[2], 1.0));
    let first = faces_where(&upper, &|at| near(at[2], 1.0 + lift));
    // The same nodes, bent
    let (lower, upper) = if place([0.5; 3]) == [0.5; 3] { (lower, upper) } else {
        (block(fills[0], is_second_order, cells[0], [-1.0, -1.0, 0.0], [1.0, 1.0, 1.0], place),
         block(fills[1], is_second_order, cells[1], low, high, place))
    };
    let mut all = both(&lower, &upper);
    let first = first.into_iter().map(|face| face + NEXT).collect();
    all.ties.push(Tie { first, second, tolerance: 1e-3 });
    all.parts = Some(1);
    all
}

/// A cube that is tied all around, in the hollow of a larger one, or to a full one that is in the same place
pub fn plug(fills: [Fill; 2], is_second_order: bool, is_hollow: bool, tolerance: f64, place: &dyn Fn(Vector) -> Vector) -> Mesh {
    let from = if is_hollow { 1.5 } else { 0.5 };
    let cells = if is_hollow { [3; 3] } else { [1; 3] };
    // Not even inside of the full one, so that no nodes of both are in one place
    let uneven = |z: f64| if is_hollow { z } else { z + 0.1 * (z * z - 0.25) };
    let at = |[x, y, z]: Vector| place([x - from, y - from, uneven(z - from)]).map(|x| x * SIZE);
    let fill = |cell: [usize; 3]| if is_hollow && cell == [1; 3] { None } else { Some((fills[0], 0)) };
    let outer = Mixture { cells, fill: &fill, is_second_order, place: &at }.draft().mesh_in(frame(), 1.0 / SIZE);
    let inner = block(fills[1], is_second_order, [2; 3], [-0.5; 3], [0.5; 3], place);
    // The faces of the hollow are found before it is bent.
    let flat = Mixture { cells, fill: &fill, is_second_order, place: &|at| at.map(|x| (x - from) * SIZE) }.draft().mesh_in(frame(), 1.0 / SIZE);
    let second = faces_where(&flat, &|at| at.iter().all(|x| x.abs() < 0.5 + 1e-6));
    let mut all = both(&outer, &inner);
    let first = faces_where(&inner, &|_| true).into_iter().map(|face| face + NEXT).collect();
    all.ties.push(Tie { first, second, tolerance });
    all.parts = Some(1);
    all
}

pub fn same(at: Vector) -> Vector {
    at
}

/// Around the axis of y, with z as the radius from there and x as the angle
pub fn rolled([x, y, z]: Vector) -> Vector {
    let (radius, angle) = (z + 0.5, 0.8 * x);
    [radius * angle.sin(), y, radius * angle.cos()]
}

/// A bar of a solid that goes on as a beam or a shell, held by links to the nodes that are near. It is 1 wide and 0.2 high, along x with the joint
/// at 0, and as long on both sides.
pub struct Continued {
    pub flat: Option<Shape>,
    pub line: Option<(Shape, Section)>,
    pub is_second_order: bool,
    /// Where the thin part starts, which may be in front of the solid's end
    pub start: f64,
    pub long: f64,
    pub cells: [usize; 3],
}

impl Continued {
    pub fn mesh(&self) -> Mesh {
        let (start, long) = (self.start, self.long);
        let solid = block(Fill::Hex, self.is_second_order, self.cells, [-long, -0.5, -0.1], [0.0, 0.5, 0.1], &same);
        let mut sheets = Sheets::new([-FAR; 3], [FAR; 3]);
        let along = self.cells[0] + 1;
        if let Some(shape) = self.flat {
            sheets.patch(0, &shell(0.2), shape, [along, 2], long, [0, 1, 2, 3].map(|edge| Some((edge, true))), &|[u, v]| [start + long * u, v - 0.5, 0.0]);
        }
        if let Some((shape, section)) = &self.line {
            sheets.bar(4, section, *shape, along, long, &|t| [start + long * t, 0.0, 0.0]);
        }
        let thin = sheets.finish();
        let ends: Vec<u32> = (0..thin.nodes().len() as u32).filter(|&node| near(thin.position(node)[0], start)).collect();
        let mut all = both(&solid, &in_frame(&thin));
        let count = solid.nodes().len() as u32;
        let end: Vec<u32> = (0..count).filter(|&node| near(solid.position(node)[0], 0.0)).collect();
        let mut reach: Vec<Vec<u32>> = vec![Vec::new(); ends.len()];
        for node in end {
            let [_, y, _] = solid.position(node);
            let far = |k: usize| (thin.position(ends[k])[1] - y).abs();
            let nearest = (0..ends.len()).min_by(|&a, &b| far(a).total_cmp(&far(b))).expect("it has an end");
            reach[nearest].push(node);
        }
        for (&node, nodes) in ends.iter().zip(reach) {
            all.links.push(Link { hold: Hold::Rigid, node: count + node, reach: Reach::Nodes(nodes) });
        }
        all.parts = Some(1);
        all
    }
}

/// The same mesh in the frame of all these tests
pub fn in_frame(mesh: &Mesh) -> Mesh {
    let mut other = mesh.clone();
    other.frame = frame();
    for node in 0..mesh.nodes().len() as u32 {
        let point = other.frame.snap(mesh.position(node)).expect("it is there");
        other.set_node(node, point);
    }
    other
}

/// A block with a node above it that holds its upper face
pub fn loaded(hold: Hold) -> Mesh {
    let mut mesh = block(Fill::Hex, false, [2, 2, 1], [-1.0, -1.0, 0.0], [1.0, 1.0, 1.0], &same);
    let faces = faces_where(&mesh, &|at| near(at[2], 1.0));
    let point = mesh.frame.snap([0.2, 0.0, 2.0]).expect("it is there");
    let node = mesh.add_node(point);
    mesh.corners.push(Corner { vertex: 50, node });
    mesh.groups.push(Group { name: "LOAD".to_string(), members: vec![Entity::Vertex(50)] });
    mesh.links.push(Link { hold, node, reach: Reach::Faces(faces) });
    mesh.masses.push(PointMass { node, mass: 12.5 });
    mesh.springs.push(Spring { node, other: None, stiffness: [0.0, 0.0, 1e3] });
    mesh.parts = Some(1);
    mesh
}

/// A plate and a column on it, which starts at the middle of an element and holds that one's nodes
pub fn post(x: f64) -> Mesh {
    let mut sheets = Sheets::new([-FAR; 3], [FAR; 3]);
    sheets.patch(0, &shell(0.02), Shape::Quad4, [3, 3], 4.0, [0, 1, 2, 3].map(|edge| Some((edge, true))), &|[u, v]| [2.0 * u - 1.0, 2.0 * v - 1.0, 0.0]);
    let plate = sheets.finish();
    let mut sheets = Sheets::new([-FAR; 3], [FAR; 3]);
    sheets.bar(0, &pipe([0.0, 1.0, 0.0]), Shape::Line2, 2, 1.0, &|t| [x, 0.0, t]);
    let mut all = both(&plate, &sheets.finish());
    let node = (0..all.nodes().len() as u32).find(|&node| all.position(node) == [x, 0.0, 0.0]).expect("it is there");
    let nodes = (0..plate.nodes().len() as u32).filter(|&node| { let [a, b, _] = plate.position(node); a.abs() < 0.4 && b.abs() < 0.4 }).collect();
    all.links.push(Link { hold: Hold::Rigid, node, reach: Reach::Nodes(nodes) });
    all.parts = Some(1);
    all
}
