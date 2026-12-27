//! Ties between faces that lie on each other

use std::collections::{BTreeMap, BTreeSet};

use geom_api::vector::{Vector, add, distance, scale};
use mesh_core::{Mesh, Tie};

use crate::Near;

/// CAD faces on two sides that lie on each other, and how far apart they are at most
#[derive(Clone, Debug, PartialEq)]
pub struct Tied {
    pub sides: [Vec<u32>; 2],
    pub tolerance: f64,
}

/// The nodes in the middle of the sides of some facets, if there are any
pub fn middles(mesh: &Mesh, faces: &BTreeSet<u32>) -> BTreeMap<[u32; 2], u32> {
    let mut sides: BTreeSet<[u32; 2]> = BTreeSet::new();
    for facet in mesh.facets.iter().filter(|facet| faces.contains(&facet.face)) {
        let corners = facet.corners();
        sides.extend((0..corners.len()).map(|k| [corners[k], corners[(k + 1) % corners.len()]]).map(|[a, b]| [a.min(b), a.max(b)]));
    }
    let mut found = BTreeMap::new();
    for block in mesh.blocks().iter().filter(|block| block.shape().is_second_order() && block.shape().dimension() == 3) {
        let shape = block.shape();
        for element in 0..block.len() {
            let nodes = block.nodes(element);
            for (place, &[a, b]) in shape.edges().iter().enumerate() {
                let side = [nodes[a].min(nodes[b]), nodes[a].max(nodes[b])];
                if sides.contains(&side) {
                    found.insert(side, nodes[shape.corners() + place]);
                }
            }
        }
    }
    found
}

/// What there is of one side of a tie
struct Side {
    nodes: BTreeSet<u32>,
    /// Flat pieces between all nodes and the middles of facets
    pieces: Vec<[Vector; 3]>,
    /// How far those pieces may be from the elements' own sides
    bend: f64,
}

/// Flat pieces between all nodes of a facet and its middle, and how far those may be from the element's own side. A flat facet is one piece.
fn pieces_of(mesh: &Mesh, corners: &[u32], middles: &BTreeMap<[u32; 2], u32>) -> (Vec<[Vector; 3]>, f64) {
    let count = corners.len();
    let at: Vec<Vector> = corners.iter().map(|&node| mesh.position(node)).collect();
    if count == 3 && middles.is_empty() {
        return (vec![[at[0], at[1], at[2]]], 0.0);
    }
    let sum = |points: &[Vector]| points.iter().fold([0.0; 3], |sum, &at| add(sum, at));
    let halves: Vec<Vector> = (0..count).map(|k| scale(add(at[k], at[(k + 1) % count]), 0.5)).collect();
    let own: Vec<Vector> = (0..count).map(|k| {
        let (a, b) = (corners[k], corners[(k + 1) % count]);
        middles.get(&[a.min(b), a.max(b)]).map_or(halves[k], |&node| mesh.position(node))
    }).collect();
    // The middle of the element's side, by its shape functions
    let (corner, middle) = if count == 3 { (-1.0 / 9.0, 4.0 / 9.0) } else { (-0.25, 0.5) };
    let centre = add(scale(sum(&at), corner), scale(sum(&own), middle));
    let pieces = (0..count).flat_map(|k| [[at[k], own[k], centre], [own[k], at[(k + 1) % count], centre]]).collect();
    // Between the points above, a parabola leaves the straight way by a quarter of what it does in the middle.
    let flat = scale(sum(&at), 1.0 / count as f64);
    let bends = own.iter().zip(&halves).map(|(own, half)| distance(*own, *half)).fold(distance(centre, flat), f64::max);
    // Within a warped facet it is a quarter of how far its diagonals are apart.
    let warp = if count == 4 { distance(scale(add(at[0], at[2]), 0.5), scale(add(at[1], at[3]), 0.5)) } else { 0.0 };
    (pieces, 0.5 * bends + 0.25 * warp)
}

fn side_of(mesh: &Mesh, faces: &[u32]) -> Side {
    let faces: BTreeSet<u32> = faces.iter().copied().collect();
    let middles = middles(mesh, &faces);
    let mut side = Side { nodes: middles.values().copied().collect(), pieces: Vec::new(), bend: 0.0 };
    for facet in mesh.facets.iter().filter(|facet| faces.contains(&facet.face)) {
        side.nodes.extend(facet.corners().iter().copied());
        let (pieces, bend) = pieces_of(mesh, facet.corners(), &middles);
        side.pieces.extend(pieces);
        side.bend = side.bend.max(bend);
    }
    side
}

/// Lets the side with more nodes follow the other one, and finds how far apart the two are. If nodes of that side follow something already, as those in `held` do, it is the other way
/// around.
pub fn tie(mesh: &mut Mesh, wanted: &[Tied], held: &BTreeSet<u32>) {
    let mut held = held.clone();
    for tied in wanted {
        let sides = tied.sides.each_ref().map(|faces| side_of(mesh, faces));
        let is_free = [0, 1].map(|k: usize| sides[k].nodes.is_disjoint(&held));
        let first = if is_free[0] != is_free[1] { if is_free[0] { 0 } else { 1 } } else if sides[1].nodes.len() > sides[0].nodes.len() { 1 } else { 0 };
        // Both ways: on a round face, nodes of either side are in front of the other one's flat facets or behind them.
        let apart = [0, 1].map(|k: usize| {
            let near = Near::new(sides[1 - k].pieces.clone());
            sides[k].nodes.iter().filter_map(|&node| near.nearest(mesh.position(node))).map(|near| near.0).fold(0.0, f64::max) + sides[1 - k].bend
        });
        held.extend(sides[first].nodes.iter().copied());
        mesh.ties.push(Tie {
            first: tied.sides[first].clone(), second: tied.sides[1 - first].clone(),
            // With some room for rounding to the grid
            tolerance: 1.01 * apart[0].max(apart[1]) + tied.tolerance.max(4.0 * mesh.frame.step()),
        });
    }
}
