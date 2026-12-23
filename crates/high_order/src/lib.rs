//! Second-order tetrahedra: a node in the middle of each edge, on the true curve or surface where the edge is on the skin.
//! `docs/algorithms/curved-tets.md` describes the method.

mod bounds;
mod relax;

use std::collections::HashMap;

use exact::{LIMIT, Point};
use fault::{Fault, INTERNAL, NOT_SUPPORTED, Reason, Subject};
use geom_api::Geometry;
use geom_api::vector::{Vector, add, scale};
use mesh_core::{Mesh, Shape};
use mesh_tet::Volume;

use crate::bounds::{evenness, is_surely_positive};

/// An element whose sides follow the true surface would be flat or turned over somewhere.
pub const WOULD_FOLD: Reason = Reason("curved-element-folds");

/// The corners of each edge, in the order in which an element has the nodes in their middles
pub(crate) const EDGES: [[usize; 2]; 6] = [[0, 1], [1, 2], [2, 0], [0, 3], [1, 3], [2, 3]];

/// Elements whose bound is below this part of their straight volume are worked on.
const GOAL: f64 = 0.4;

/// What was done
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Outcome {
    /// Moves of middle nodes inside
    pub moves: usize,
    /// The least bound of an element's determinant, as a part of six times its straight volume
    pub evenness: f64,
}

/// The mesh of the volume with curved elements. All middle nodes on the skin are on the true curve or surface, and stay there.
/// Each element was found to be positive all over, by exact numbers.
pub fn second_order(geometry: &dyn Geometry, volume: &Volume) -> Result<(Mesh, Outcome), Fault> {
    let middles = volume.skin.middles(geometry)?;
    let straight = volume.into_mesh(geometry)?;
    let on_skin = volume.skin.nodes.len();
    // All nodes of the skin are in elements, so they keep their numbers.
    if straight.nodes().len() < on_skin || straight.nodes()[..on_skin] != volume.skin.nodes[..] {
        return Err(Fault::new(INTERNAL, Subject::Request, String::from("the skin's nodes have other numbers in the mesh")));
    }

    let mut mesh = Mesh::new(straight.frame);
    for &node in straight.nodes() {
        // Twice this is within a quarter of the grid, and half is needed.
        if [node.x(), node.y(), node.z()].iter().any(|at| at.abs() > LIMIT / 8) {
            let detail = String::from("the grid has no room for curved elements: it has to come from `Frame::for_curves`");
            return Err(Fault::new(NOT_SUPPORTED, Subject::Request, detail));
        }
        mesh.add_node(node);
    }
    mesh.regions = straight.regions.clone();
    mesh.sections = straight.sections.clone();
    mesh.facets = straight.facets.clone();
    mesh.groups = straight.groups.clone();
    mesh.measures = volume.skin.measures(geometry, &middles, true);

    let block = &straight.blocks()[0];
    let mut known: HashMap<[u32; 2], u32> = HashMap::with_capacity(block.len() * 5 / 4);
    // Whether each middle node may move, which those inside may
    let mut free = Vec::new();
    let first_middle = mesh.nodes().len();
    let mut elements = Vec::with_capacity(block.len());
    for number in 0..block.len() {
        let corners = block.nodes(number);
        let mut nodes = [0; 10];
        nodes[..4].copy_from_slice(corners);
        for (place, [a, b]) in EDGES.into_iter().enumerate() {
            let (a, b) = (corners[a].min(corners[b]), corners[a].max(corners[b]));
            nodes[4 + place] = match known.get(&[a, b]) {
                Some(&node) => node,
                None => {
                    let place = middles.find(a, b);
                    let node = mesh.add_node(match place {
                        Some(place) => mesh.frame.snap(place)?,
                        None => half(straight.nodes()[a as usize], straight.nodes()[b as usize]),
                    });
                    free.push(place.is_none());
                    known.insert([a, b], node);
                    node
                }
            };
        }
        elements.push(nodes);
    }

    let moves = relax::relax(&mut mesh, &elements, first_middle, &free);
    let mut outcome = Outcome { moves, evenness: f64::INFINITY };
    for (number, nodes) in elements.iter().enumerate() {
        let points = nodes.map(|node| mesh.nodes()[node as usize]);
        if !is_surely_positive(&points) {
            let sum = nodes[..4].iter().fold([0.0; 3], |sum, &node| add(sum, mesh.position(node)));
            let detail = String::from("an element that follows the true surface would fold; smaller elements here would bend less");
            return Err(Fault::new(WOULD_FOLD, Subject::Element(number as u32), detail).at(scale(sum, 0.25)));
        }
        outcome.evenness = outcome.evenness.min(evenness(&points.map(steps)));
        mesh.add_element(Shape::Tet10, nodes, block.region(number));
    }
    Ok((mesh, outcome))
}

pub(crate) fn steps(point: Point) -> Vector {
    [point.x() as f64, point.y() as f64, point.z() as f64]
}

fn half(a: Point, b: Point) -> Point {
    let middle = |p: i64, q: i64| (p + q).div_euclid(2);
    Point::new(middle(a.x(), b.x()), middle(a.y(), b.y()), middle(a.z(), b.z())).expect("the middle of two points on the grid is on it")
}
