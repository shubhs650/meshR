//! A bound below an element's determinant

use exact::{LIMIT, Point, six_volumes};
use geom_api::vector::{Vector, cross, dot, sub};

use crate::EDGES;

/// The three corners that each sum belongs to
pub(crate) const PICKS: [[usize; 3]; 20] = [
    [0, 0, 0], [1, 1, 1], [2, 2, 2], [3, 3, 3], [0, 0, 1], [0, 0, 2], [0, 0, 3], [1, 1, 0], [1, 1, 2], [1, 1, 3],
    [2, 2, 0], [2, 2, 1], [2, 2, 3], [3, 3, 0], [3, 3, 1], [3, 3, 2], [0, 1, 2], [0, 1, 3], [0, 2, 3], [1, 2, 3],
];

/// The orders of three things, of which the first three suffice if two of them are the same, and the first if all are
const ORDERS: [[usize; 3]; 6] = [[0, 1, 2], [0, 2, 1], [2, 0, 1], [1, 0, 2], [1, 2, 0], [2, 1, 0]];

fn orders([a, b, c]: [usize; 3]) -> usize {
    if a == b && b == c { 1 } else if a == b || b == c { 3 } else { 6 }
}

/// Twice how the element's map changes along each edge from corner 0, at each corner
fn ways(nodes: &[Vector; 10]) -> [[Vector; 4]; 3] {
    let mut controls = [[[0.0; 3]; 4]; 4];
    for k in 0..4 {
        controls[k][k] = nodes[k].map(|at| 2.0 * at);
    }
    for (place, [a, b]) in EDGES.into_iter().enumerate() {
        controls[a][b] = [0, 1, 2].map(|x| 4.0 * nodes[4 + place][x] - nodes[a][x] - nodes[b][x]);
        controls[b][a] = controls[a][b];
    }
    [1, 2, 3].map(|k| [0, 1, 2, 3].map(|j: usize| sub(controls[k][j], controls[0][j])))
}

/// Bounds of the determinant. Its lowest value is not below the least of them.
pub(crate) fn bounds(nodes: &[Vector; 10]) -> [f64; 20] {
    // Relative to a corner, so that nothing is lost far from the origin
    let ways = ways(&nodes.map(|node| sub(node, nodes[0])));
    PICKS.map(|pick| {
        let count = orders(pick);
        let sum: f64 = ORDERS[..count]
            .iter()
            .map(|order| {
                let [j, k, m] = order.map(|place| pick[place]);
                dot(cross(ways[0][j], ways[1][k]), ways[2][m])
            })
            .sum();
        sum / count as f64
    })
}

/// Six times the volume with straight edges
pub(crate) fn straight(nodes: &[Vector; 10]) -> f64 {
    dot(cross(sub(nodes[1], nodes[0]), sub(nodes[2], nodes[0])), sub(nodes[3], nodes[0]))
}

/// The least bound as a part of six straight volumes
pub(crate) fn evenness(nodes: &[Vector; 10]) -> f64 {
    bounds(nodes).into_iter().fold(f64::INFINITY, f64::min) / straight(nodes)
}

/// Whether all bounds are positive, in exact numbers. Says no if a number doesn't fit.
pub(crate) fn is_surely_positive(nodes: &[Point; 10]) -> bool {
    let steps = nodes.map(|node| [node.x(), node.y(), node.z()]);
    let mut controls = [[[0i64; 3]; 4]; 4];
    for k in 0..4 {
        controls[k][k] = steps[k].map(|at| 2 * at);
    }
    for (place, [a, b]) in EDGES.into_iter().enumerate() {
        controls[a][b] = [0, 1, 2].map(|x| 4 * steps[4 + place][x] - steps[a][x] - steps[b][x]);
        controls[b][a] = controls[a][b];
    }
    // The checker allows no more than this either.
    if controls.iter().flatten().flatten().any(|at| at.abs() > LIMIT / 2) {
        return false;
    }
    let point = |k: usize, j: usize| {
        let [x, y, z] = [0, 1, 2].map(|x| controls[k][j][x] - controls[0][j][x]);
        Point::new(x, y, z).expect("the difference of two halves of the grid is on it")
    };
    let ways = [1, 2, 3].map(|k| [0, 1, 2, 3].map(|j| point(k, j)));
    let origin = Point::new(0, 0, 0).expect("the origin is on the grid");
    PICKS.iter().all(|&pick| {
        // Each is at most 6 * 2^120, so six of them fit.
        let sum: i128 = ORDERS[..orders(pick)]
            .iter()
            .map(|order| {
                let [j, k, m] = order.map(|place| pick[place]);
                six_volumes(origin, ways[0][j], ways[1][k], ways[2][m])
            })
            .sum();
        sum > 0
    })
}
