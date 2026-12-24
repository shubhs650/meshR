//! Second-order tetrahedra: a node in the middle of each edge, on the true curve or surface where the edge is on the skin.
//! `docs/algorithms/curved-tets.md` describes the method.

mod bounds;
mod relax;
mod thin;

pub use thin::{least_normal, thin_middles};

use std::collections::HashMap;

use exact::{LIMIT, Point};
use fault::{Fault, INTERNAL, NOT_SUPPORTED, Reason, Subject};
use geom_api::Geometry;
use geom_api::vector::{Vector, add, between, distance, scale};
use mesh_core::{Mesh, Shape};
use mesh_tet::Volume;

use crate::bounds::{evenness, is_surely_positive};

/// An element whose sides follow the true surface would be flat or turned over somewhere.
pub const WOULD_FOLD: Reason = Reason("curved-element-folds");

/// The corners of each edge, in the order in which an element has the nodes in their middles
pub(crate) const EDGES: [[usize; 2]; 6] = [[0, 1], [1, 2], [2, 0], [0, 3], [1, 3], [2, 3]];

/// Elements whose bound is below this part of their straight volume are worked on.
const GOAL: f64 = 0.4;

/// Where moves inside leave an element's bound below this part of its straight volume, middle nodes on the skin give way.
const LEAST: f64 = 0.1;

/// How much of the way from the straight side to the true surface a middle node keeps each time that it gives way
const KEPT: [f64; 4] = [1.0, 0.5, 0.25, 0.0];

/// A middle node on the skin that isn't on the true curve or surface
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Given {
    pub node: u32,
    pub distance: f64,
    pub at: Vector,
}

/// What was done
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Outcome {
    /// Moves of middle nodes inside
    pub moves: usize,
    /// The middle nodes on the skin that gave way
    pub given: Vec<Given>,
    /// The least bound of an element's determinant, as a part of six times its straight volume
    pub evenness: f64,
}

/// The mesh of the volume with curved elements. Middle nodes on the skin are on the true curve or surface. Where an element would fold,
/// they give way towards the straight side, by up to `give` times its length, and the outcome lists them. So do those of the sides in
/// `asked`, one step for each time that a side is there. Each element was found to be positive all over, by exact numbers.
pub fn second_order(geometry: &dyn Geometry, volume: &Volume, give: f64, asked: &[[u32; 2]]) -> Result<(Mesh, Outcome), Fault> {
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
    mesh.segments = straight.segments.clone();
    mesh.corners = straight.corners.clone();
    mesh.groups = straight.groups.clone();

    let block = &straight.blocks()[0];
    let mut known: HashMap<[u32; 2], u32> = HashMap::with_capacity(block.len() * 5 / 4);
    // Whether each middle node may move, which those inside may
    let mut free = Vec::new();
    // The corners at the ends of its side
    let mut ends: Vec<[u32; 2]> = Vec::new();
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
                    ends.push([a, b]);
                    known.insert([a, b], node);
                    node
                }
            };
        }
        elements.push(nodes);
    }

    let step = mesh.frame.step();
    // How often each middle node gave way
    let mut times = vec![0usize; free.len()];
    // Where the middle node of a side goes the next time, if that is allowed and makes any difference
    let next_place = |k: usize, times: usize| -> Option<Vector> {
        let [a, b] = ends[k];
        let truth = middles.find(a, b)?;
        let (from, to) = (volume.skin.position(a), volume.skin.position(b));
        let straight = between(from, to, 0.5);
        let place = between(straight, truth, *KEPT.get(times + 1)?);
        let is_bent = distance(straight, truth) > 2.0 * step;
        (is_bent && distance(place, truth) <= give * distance(from, to)).then_some(place)
    };
    for &[a, b] in asked {
        let Some(&node) = known.get(&[a.min(b), a.max(b)]) else { continue };
        let k = node as usize - first_middle;
        if let Some(place) = next_place(k, times[k]) {
            times[k] += 1;
            let place = mesh.frame.snap(place)?;
            mesh.set_node(node, place);
        }
    }
    let mut moves = relax::relax(&mut mesh, &elements, first_middle, &free);
    loop {
        let mut chosen: Vec<usize> = Vec::new();
        // Middle nodes inside, of elements that are bad because of what others around them need
        let mut pulled: Vec<u32> = Vec::new();
        for nodes in &elements {
            let places = nodes.map(|node| steps(mesh.nodes()[node as usize]));
            if evenness(&places) >= LEAST {
                continue;
            }
            // The side on the skin that helps most if it gives way
            let gain = |place: usize| {
                let k = nodes[place] as usize - first_middle;
                let mut moved = places;
                moved[place] = steps(mesh.frame.snap(next_place(k, times[k])?).ok()?);
                Some((evenness(&moved), k))
            };
            match (4..10).filter_map(gain).max_by(|a, b| a.0.total_cmp(&b.0)) {
                Some((_, k)) => chosen.push(k),
                None => pulled.extend(nodes[4..].iter().filter(|&&node| free[node as usize - first_middle])),
            }
        }
        if !pulled.is_empty() {
            pulled.sort_unstable();
            pulled.dedup();
            for nodes in elements.iter().filter(|nodes| nodes[4..].iter().any(|node| pulled.binary_search(node).is_ok())) {
                let sides = nodes[4..].iter().map(|&node| node as usize - first_middle);
                chosen.extend(sides.filter(|&k| next_place(k, times[k]).is_some()));
            }
        }
        chosen.sort_unstable();
        chosen.dedup();
        if chosen.is_empty() {
            break;
        }
        for k in chosen {
            let place = next_place(k, times[k]).expect("it was looked at before");
            times[k] += 1;
            let place = mesh.frame.snap(place)?;
            mesh.set_node((first_middle + k) as u32, place);
        }
        // Back to where they start from
        for &node in &pulled {
            let [a, b] = ends[node as usize - first_middle].map(|end| straight.nodes()[end as usize]);
            mesh.set_node(node, half(a, b));
        }
        moves += relax::relax(&mut mesh, &elements, first_middle, &free);
    }
    let mut used = middles.clone();
    let mut given = Vec::new();
    for (k, _) in times.iter().enumerate().filter(|(_, times)| **times > 0) {
        let (node, [a, b]) = ((first_middle + k) as u32, ends[k]);
        let at = mesh.position(node);
        used.set(a, b, at);
        given.push(Given { node, distance: distance(at, middles.get(a, b)), at });
    }
    mesh.measures = volume.skin.measures(geometry, &middles, Some(&used));
    let mut outcome = Outcome { moves, given, evenness: f64::INFINITY };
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
