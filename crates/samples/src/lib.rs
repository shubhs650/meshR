//! Meshes of simple shapes, for tests alone. They come from a bent lattice, and not from the engine's
//! generators, so a test of the checker or of a writer doesn't wait for those or inherit their mistakes.

mod bricks;
mod draft;
mod flat;
pub mod joined;
mod mixed;
mod shapes;
mod sheets;
mod skins;
mod thin;
mod turned;

use std::collections::HashMap;

use arena::Id;
use exact::Point;
use geom_analytic::{Model, Place};
use geom_api::vector::{cross, distance, dot, length, scale, sub};
use geom_api::Geometry;
use mesh_core::{Corner, Entity, Facet, Frame, Measure, Mesh, Neighbours, Region, Section, Segment, Shape, Side};
use skin::Spot;

pub use bricks::{BrickDraft, Grid};
pub use draft::{Draft, EDGES, Random};
pub use flat::Flat;
pub use mixed::{Fill, Mixture};
pub use shapes::{Sample, shapes};
pub use sheets::Sheets;
pub use thin::{ThinDraft, angle, pipe, plate, portal, shell, table, barrel, tee};
pub use skins::{shuffled, skin_of};
pub use turned::{Turned, any_place, mesh_at};

type Cell = [usize; 3];

/// Hexahedra in a pipe from a radius to 1, with wedges in one half of it if asked, and in a crooked block with straight edges if there is no radius
pub fn bricks(cells: Cell, inner: Option<f64>, height: f64, has_wedges: bool, is_second_order: bool) -> Mesh {
    let unit = (1u64 << 30) as f64;
    let around = |[i, j, k]: [f64; 3]| {
        let inner = inner.unwrap_or(0.0);
        let (angle, radius) = (std::f64::consts::TAU * j / cells[1] as f64, inner + (1.0 - inner) * i / cells[0] as f64);
        [radius * angle.cos(), radius * angle.sin(), height * k / cells[2] as f64].map(|x| x * unit)
    };
    let crooked = |[x, y, z]: [f64; 3]| [x + 0.1 * (y + z).sin(), y + 0.1 * (z + 2.0 * x).sin(), z + 0.1 * (x - y).sin()].map(|x| x * unit);
    let place: &dyn Fn([f64; 3]) -> [f64; 3] = if inner.is_some() { &around } else { &crooked };
    let is_halved = |[_, j, _]: Cell| has_wedges && 2 * j < cells[1];
    let draft = Grid { cells, closed: [false, inner.is_some(), false], body: &|_| Some(0), is_halved: &is_halved, is_second_order, place }.draft();
    if inner.is_some() { draft.mesh(1.0 / unit) } else { draft.straightened().mesh(1.0 / unit) }
}

/// A lattice of cubes, each cut into six tetrahedra around its diagonal, and bent into shape.
pub struct Lattice<'a> {
    pub cells: Cell,
    /// Directions in which the last cell is next to the first
    pub closed: [bool; 3],
    /// The body of each cell, or none for a hole
    pub body: &'a dyn Fn(Cell) -> Option<u32>,
    /// Where a corner goes. Its coordinates count cells.
    pub place: &'a dyn Fn([f64; 3]) -> [f64; 3],
}

/// The orders in which a path from corner to corner can take the three axes, and whether each is even.
const PATHS: [([usize; 3], bool); 6] = [
    ([0, 1, 2], true),
    ([1, 2, 0], true),
    ([2, 0, 1], true),
    ([0, 2, 1], false),
    ([2, 1, 0], false),
    ([1, 0, 2], false),
];

impl Lattice<'_> {
    /// Without facets and measures. `bounds` has to hold every corner.
    fn mesh(&self, bounds: [[f64; 3]; 2]) -> Mesh {
        let mut mesh = Mesh::new(Frame::around(bounds[0], bounds[1]).unwrap());
        let section = mesh.add_section(Section::Solid);
        let sizes = [0, 1, 2].map(|k| self.cells[k] + if self.closed[k] { 0 } else { 1 });
        let mut nodes = vec![u32::MAX; sizes[0] * sizes[1] * sizes[2]];
        for i in 0..self.cells[0] {
            for j in 0..self.cells[1] {
                for k in 0..self.cells[2] {
                    let Some(body) = (self.body)([i, j, k]) else { continue };
                    let region = mesh.add_region(Region { body, entity: Entity::Body(body), material: 0, section });
                    for (path, is_even) in PATHS {
                        let mut corner = [i, j, k];
                        let mut tet = [0u32; 4];
                        for step in 0..4 {
                            if step > 0 {
                                corner[path[step - 1]] += 1;
                            }
                            let wrapped = [0, 1, 2].map(|k| corner[k] % sizes[k]);
                            let place = (wrapped[0] * sizes[1] + wrapped[1]) * sizes[2] + wrapped[2];
                            if nodes[place] == u32::MAX {
                                let point = mesh.frame.snap((self.place)(wrapped.map(|c| c as f64))).unwrap();
                                nodes[place] = mesh.add_node(point);
                            }
                            tet[step] = nodes[place];
                        }
                        if !is_even {
                            tet.swap(0, 1);
                        }
                        mesh.add_element(Shape::Tet4, &tet, region);
                    }
                }
            }
        }
        mesh
    }
}

fn body_of(mesh: &Mesh, element: u32) -> u32 {
    mesh.regions[mesh.blocks()[0].region(element as usize) as usize].body
}

/// Adds a facet wherever a tetrahedron meets the outside or another body. `face` names the CAD face from the corners.
fn add_facets(mesh: &mut Mesh, face: &dyn Fn([[f64; 3]; 3]) -> u32) {
    let near = Neighbours::of(mesh);
    let mut facets = Vec::new();
    for element in 0..mesh.blocks()[0].len() as u32 {
        let body = body_of(mesh, element);
        for (number, corners) in Shape::Tet4.faces().iter().enumerate() {
            let front = near.across(Side { element, face: number as u8 }).map(|side| body_of(mesh, side.element));
            if front == Some(body) || front.is_some_and(|other| other < body) {
                continue;
            }
            let nodes = mesh.blocks()[0].nodes(element as usize);
            let triangle = [nodes[corners[0]], nodes[corners[1]], nodes[corners[2]]];
            facets.push(Facet::triangle(triangle, face(triangle.map(|node| mesh.position(node))), front, Some(body)));
        }
    }
    mesh.facets = facets;
}

/// Adds what lies on edges and vertices, what the geometry says of volumes and areas, and what flat facets make of them.
fn add_measures(mesh: &mut Mesh, model: &dyn Geometry) {
    let skin = skin_of(mesh, model);
    let numbers: HashMap<Point, u32> = mesh.nodes().iter().enumerate().map(|(node, &point)| (point, node as u32)).collect();
    let number = |node: u32| numbers[&skin.nodes[node as usize]];
    mesh.segments = skin.segments.iter().map(|segment| Segment { edge: segment.edge.number(), nodes: segment.nodes.map(number) }).collect();
    let corner = |(node, spot): (usize, &Spot)| match spot {
        Spot::Vertex(vertex) => Some(Corner { vertex: vertex.number(), node: number(node as u32) }),
        _ => None,
    };
    mesh.corners = skin.spots.iter().enumerate().filter_map(corner).collect();
    mesh.measures = skin.measures(model, &skin.middles(model).unwrap(), None);
}

/// The face whose surface lies closest to all three corners.
fn nearest_face(model: &dyn Geometry, corners: [[f64; 3]; 3]) -> u32 {
    let (mut best, mut least) = (0, f64::INFINITY);
    for face in model.topology().faces.ids() {
        let away = corners.map(|corner| model.project_to_face(face, corner).distance);
        let away = away[0].max(away[1]).max(away[2]);
        if away < least {
            (best, least) = (face.number(), away);
        }
    }
    best
}

fn finish(lattice: &Lattice<'_>, model: &dyn Geometry) -> Mesh {
    let mut mesh = lattice.mesh(model.bounds());
    add_facets(&mut mesh, &|corners| nearest_face(model, corners));
    add_measures(&mut mesh, model);
    mesh
}

/// Moves the square from -1 to 1 onto the disc of radius 1: each square ring becomes a circle.
fn to_disc(x: f64, y: f64) -> [f64; 2] {
    let (most, size) = (x.abs().max(y.abs()), (x * x + y * y).sqrt());
    if size == 0.0 { [0.0, 0.0] } else { [x * most / size, y * most / size] }
}

fn to_ball(at: [f64; 3]) -> [f64; 3] {
    let size = length(at);
    if size == 0.0 { at } else { scale(at, at[0].abs().max(at[1].abs()).max(at[2].abs()) / size) }
}

/// `n` cells along each side.
pub fn block(n: usize, size: [f64; 3]) -> Mesh {
    block_model(n, size).0
}

pub fn block_model(n: usize, size: [f64; 3]) -> (Mesh, Model) {
    let mut model = Model::new();
    let part = model.block("block", Place::HOME, size).unwrap();
    model.add_body("block", part);
    let place = |at: [f64; 3]| [0, 1, 2].map(|k| at[k] * size[k] / n as f64);
    let mesh = finish(&Lattice { cells: [n; 3], closed: [false; 3], body: &|_| Some(0), place: &place }, &model);
    (mesh, model)
}

/// A cube of side 3 with a closed cubic cavity of side 1.
pub fn hollow_block(n: usize) -> Mesh {
    hollow_block_model(n).0
}

pub fn hollow_block_model(n: usize) -> (Mesh, Model) {
    let mut model = Model::new();
    let whole = model.block("block", Place::HOME, [3.0; 3]).unwrap();
    let hole = model.block("hole", Place::at([1.0; 3]), [1.0; 3]).unwrap();
    let part = model.hollow(whole, hole).unwrap();
    model.add_body("block", part);
    let body = |cell: Cell| if cell.iter().all(|&c| n <= c && c < 2 * n) { None } else { Some(0) };
    let place = |at: [f64; 3]| at.map(|c| c / n as f64);
    let mesh = finish(&Lattice { cells: [3 * n; 3], closed: [false; 3], body: &body, place: &place }, &model);
    (mesh, model)
}

/// A cylinder of radius 1 and height 2.
pub fn cylinder(n: usize) -> Mesh {
    cylinder_model(n).0
}

pub fn cylinder_model(n: usize) -> (Mesh, Model) {
    let mut model = Model::new();
    let part = model.cylinder("cylinder", Place::HOME, 1.0, 2.0).unwrap();
    model.add_body("cylinder", part);
    let place = |at: [f64; 3]| {
        let [x, y] = to_disc(at[0] / n as f64 - 1.0, at[1] / n as f64 - 1.0);
        [x, y, at[2] / n as f64]
    };
    let mesh = finish(&Lattice { cells: [2 * n; 3], closed: [false; 3], body: &|_| Some(0), place: &place }, &model);
    (mesh, model)
}

pub fn ball(n: usize) -> Mesh {
    ball_model(n).0
}

pub fn ball_model(n: usize) -> (Mesh, Model) {
    let mut model = Model::new();
    let part = model.ball("ball", Place::HOME, 1.0).unwrap();
    model.add_body("ball", part);
    let place = |at: [f64; 3]| to_ball(at.map(|c| c / n as f64 - 1.0));
    let mesh = finish(&Lattice { cells: [2 * n; 3], closed: [false; 3], body: &|_| Some(0), place: &place }, &model);
    (mesh, model)
}

/// A ball of radius 1 with a cavity of radius `inner`, and `layers` cells through its wall.
pub fn hollow_ball(n: usize, inner: f64, layers: usize) -> Mesh {
    hollow_ball_model(n, inner, layers).0
}

pub fn hollow_ball_model(n: usize, inner: f64, layers: usize) -> (Mesh, Model) {
    let mut model = Model::new();
    let whole = model.ball("ball", Place::HOME, 1.0).unwrap();
    let hole = model.ball("hole", Place::HOME, inner).unwrap();
    let part = model.hollow(whole, hole).unwrap();
    model.add_body("ball", part);
    let half = n + layers;
    let body = |cell: Cell| if cell.iter().all(|&c| layers <= c && c < layers + 2 * n) { None } else { Some(0) };
    let place = |at: [f64; 3]| {
        let from_centre = at.map(|c| c - half as f64);
        let ring = from_centre[0].abs().max(from_centre[1].abs()).max(from_centre[2].abs());
        let radius = inner + (1.0 - inner) * (ring - n as f64) / layers as f64;
        scale(from_centre, radius / length(from_centre))
    };
    let mesh = finish(&Lattice { cells: [2 * half; 3], closed: [false; 3], body: &body, place: &place }, &model);
    (mesh, model)
}

/// A tube around z of radius 1, with `cells` around, through the wall and along.
pub fn tube(cells: Cell, inner: f64, height: f64) -> Mesh {
    tube_model(cells, inner, height).0
}

pub fn tube_model(cells: Cell, inner: f64, height: f64) -> (Mesh, Model) {
    let mut model = Model::new();
    let part = model.tube("tube", Place::HOME, inner, 1.0, height).unwrap();
    model.add_body("tube", part);
    let place = |at: [f64; 3]| {
        let angle = -std::f64::consts::TAU * at[0] / cells[0] as f64;
        let radius = inner + (1.0 - inner) * at[1] / cells[1] as f64;
        [radius * angle.cos(), radius * angle.sin(), height * at[2] / cells[2] as f64]
    };
    let mesh = finish(&Lattice { cells, closed: [true, false, false], body: &|_| Some(0), place: &place }, &model);
    (mesh, model)
}

/// A torus with radii 2 and 0.5.
pub fn ring(n: usize) -> Mesh {
    ring_model(n).0
}

pub fn ring_model(n: usize) -> (Mesh, Model) {
    let mut model = Model::new();
    let part = model.ring("ring", Place::HOME, 2.0, 0.5).unwrap();
    model.add_body("ring", part);
    let place = |at: [f64; 3]| {
        let angle = -std::f64::consts::TAU * at[0] / (8 * n) as f64;
        let [across, up] = to_disc(at[1] / n as f64 - 1.0, at[2] / n as f64 - 1.0);
        let radius = 2.0 + 0.5 * across;
        [radius * angle.cos(), radius * angle.sin(), 0.5 * up]
    };
    let mesh = finish(&Lattice { cells: [8 * n, 2 * n, 2 * n], closed: [true, false, false], body: &|_| Some(0), place: &place }, &model);
    (mesh, model)
}

/// Two bodies that share a face: a unit cube, and one like it on top.
pub fn two_blocks(n: usize) -> Mesh {
    two_blocks_model(n).0
}

pub fn two_blocks_model(n: usize) -> (Mesh, Flat) {
    // Faces 0 to 5 belong to the lower cube, by axis and then side, and 5 is where they meet. 6 to 10 are the upper one's.
    let corner = |k: usize| [(k & 1) as f64, (k >> 1 & 1) as f64, (k >> 2) as f64];
    let sides = |low: usize| {
        [[0, 4, 6, 2], [1, 3, 7, 5], [0, 1, 5, 4], [2, 6, 7, 3], [0, 2, 3, 1], [4, 5, 7, 6]].map(|side| side.map(|k| k + low))
    };
    let (lower, upper) = (sides(0), sides(4));
    let faces: Vec<Vec<usize>> = lower.iter().chain([0, 1, 2, 3, 5].map(|k| &upper[k])).map(|side| side.to_vec()).collect();
    let bodies = vec![(0..6).map(|face| (face, true)).collect(), vec![(5, false), (6, true), (7, true), (8, true), (9, true), (10, true)]];
    let model = Flat::new((0..12).map(corner).collect(), faces, bodies);
    let body = |cell: Cell| Some(if cell[2] < n { 0 } else { 1 });
    let place = |at: [f64; 3]| at.map(|c| c / n as f64);
    let lattice = Lattice { cells: [n, n, 2 * n], closed: [false; 3], body: &body, place: &place };
    let mut mesh = lattice.mesh(model.bounds());
    // The sides of the two cubes are in the same planes, so the height decides.
    add_facets(&mut mesh, &|corners| {
        let face = nearest_face(&model, corners);
        if face < 4 && corners.iter().any(|c| c[2] > 1.0) { face + 6 } else { face }
    });
    add_measures(&mut mesh, &model);
    (mesh, model)
}

/// A slice of height 1 between two flat faces that meet at the z axis, `degrees` apart, and one across at x = 1.
pub fn wedge_model(n: usize, degrees: f64) -> (Mesh, Flat) {
    let rise = degrees.to_radians().tan();
    let points = vec![
        [0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, rise, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 1.0], [1.0, rise, 1.0],
    ];
    let faces = vec![vec![0, 2, 1], vec![3, 4, 5], vec![0, 1, 4, 3], vec![1, 2, 5, 4], vec![2, 0, 3, 5]];
    let model = Flat::new(points, faces, vec![(0..5).map(|face| (face, true)).collect()]);
    let mut mesh = Mesh::new(Frame::around([0.0; 3], [1.0, rise, 1.0]).unwrap());
    let section = mesh.add_section(Section::Solid);
    let region = mesh.add_region(Region { body: 0, entity: Entity::Body(0), material: 0, section });
    let mut nodes = std::collections::BTreeMap::new();
    for i in 0..n {
        for j in 0..=i {
            for k in 0..n {
                for (path, is_even) in PATHS {
                    let mut corner = [i, j, k];
                    let mut corners = [corner; 4];
                    for step in 0..3 {
                        corner[path[step]] += 1;
                        corners[step + 1] = corner;
                    }
                    // On the diagonal, only half of the cell is inside.
                    if corners.iter().any(|c| c[1] > c[0]) {
                        continue;
                    }
                    let mut tet = corners.map(|c| {
                        *nodes.entry(c).or_insert_with(|| {
                            let at = [c[0] as f64, c[1] as f64 * rise, c[2] as f64].map(|x| x / n as f64);
                            let point = mesh.frame.snap(at).unwrap();
                            mesh.add_node(point)
                        })
                    });
                    if !is_even {
                        tet.swap(0, 1);
                    }
                    mesh.add_element(Shape::Tet4, &tet, region);
                }
            }
        }
    }
    add_facets(&mut mesh, &|corners| nearest_face(&model, corners));
    add_measures(&mut mesh, &model);
    (mesh, model)
}

/// The volume of the mesh by floating point, body by body in one sum
pub fn volume(mesh: &Mesh) -> f64 {
    let block = &mesh.blocks()[0];
    (0..block.len())
        .map(|element| {
            let [a, b, c, d] = [0, 1, 2, 3].map(|k| mesh.position(block.nodes(element)[k]));
            dot(cross(sub(b, a), sub(c, a)), sub(d, a)) / 6.0
        })
        .sum()
}

/// The longest edge
pub fn longest(mesh: &Mesh) -> f64 {
    let block = &mesh.blocks()[0];
    let mut most = 0.0f64;
    for element in 0..block.len() {
        for [a, b] in Shape::Tet4.edges() {
            let nodes = block.nodes(element);
            most = most.max(distance(mesh.position(nodes[*a]), mesh.position(nodes[*b])));
        }
    }
    most
}

/// One element of each of these solid shapes, side by side, with a CAD face for each of its faces. All middles are halfway.
pub fn one_of_each(shapes: &[Shape]) -> Mesh {
    // A cube of 8 steps, of which the other shapes take a part
    let corners = |shape: Shape| -> &'static [[i64; 3]] {
        match shape.corners() {
            4 => &[[0, 0, 0], [8, 0, 0], [0, 8, 0], [0, 0, 8]],
            5 => &[[0, 0, 0], [8, 0, 0], [8, 8, 0], [0, 8, 0], [4, 4, 8]],
            6 => &[[0, 0, 0], [8, 0, 0], [0, 8, 0], [0, 0, 8], [8, 0, 8], [0, 8, 8]],
            _ => &[[0, 0, 0], [8, 0, 0], [8, 8, 0], [0, 8, 0], [0, 0, 8], [8, 0, 8], [8, 8, 8], [0, 8, 8]],
        }
    };
    let frame = Frame::around([-1024.0; 3], [1024.0; 3]).expect("the box is fine");
    let mut mesh = Mesh::new(frame);
    let section = mesh.add_section(Section::Solid);
    let mut face = 0;
    for (number, &shape) in shapes.iter().enumerate() {
        let places: Vec<[i64; 3]> = corners(shape).iter().map(|&[x, y, z]| [x + 16 * number as i64, y, z]).collect();
        let mut nodes = Vec::new();
        let mut add = |[x, y, z]: [i64; 3]| nodes.push(mesh.add_node(frame.snap([x, y, z].map(|at| at as f64 / 8.0)).expect("it is on the grid")));
        places.iter().for_each(|&place| add(place));
        if shape.is_second_order() {
            for &[a, b] in shape.edges() {
                add([0, 1, 2].map(|k| (places[a][k] + places[b][k]) / 2));
            }
        }
        let body = number as u32;
        let region = mesh.add_region(Region { body, entity: Entity::Body(body), material: 0, section });
        mesh.add_element(shape, &nodes, region);
        for corners in shape.faces() {
            let at: Vec<u32> = corners.iter().map(|&corner| nodes[corner]).collect();
            mesh.facets.push(match at[..] {
                [a, b, c] => Facet::triangle([a, b, c], face, None, Some(body)),
                [a, b, c, d] => Facet::quadrilateral([a, b, c, d], face, None, Some(body)),
                _ => unreachable!("a face has three or four corners"),
            });
            face += 1;
        }
    }
    mesh
}
