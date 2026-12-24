//! Whether triangles meet where they shouldn't.

use exact::{Axis, Point, orient, turn};

use crate::file::File;
use crate::refusal::Refusals;
use crate::tree::{Bounds, Tree};

/// Three points that aren't on one line, and the numbers of their nodes. Equal numbers have to mean equal points, and
/// different ones different points.
#[derive(Clone, Copy)]
pub struct Triangle {
    pub nodes: [u32; 3],
    pub points: [Point; 3],
}

/// An axis along which the triangle isn't seen edge-on
pub(crate) fn open_axis([a, b, c]: [Point; 3]) -> Option<Axis> {
    [Axis::X, Axis::Y, Axis::Z].into_iter().find(|&axis| turn(a, b, c, axis) != 0)
}

/// Whether segments `pq` and `ab` meet, seen along the axis. If all four points are on one line, it says no.
fn segments_meet(p: Point, q: Point, a: Point, b: Point, axis: Axis) -> bool {
    let (at_a, at_b) = (turn(p, q, a, axis), turn(p, q, b, axis));
    let (at_p, at_q) = (turn(a, b, p, axis), turn(a, b, q, axis));
    (at_a, at_b) != (0, 0) && at_a * at_b <= 0 && at_p * at_q <= 0
}

/// Whether the segment touches the triangle. Ends and borders count.
pub(crate) fn touches(p: Point, q: Point, corners: [Point; 3]) -> bool {
    let [a, b, c] = corners;
    let (at_p, at_q) = (orient(a, b, c, p), orient(a, b, c, q));
    if at_p * at_q > 0 {
        return false;
    }
    let same_way = |signs: [i32; 3]| signs.iter().all(|&sign| sign >= 0) || signs.iter().all(|&sign| sign <= 0);
    if (at_p, at_q) != (0, 0) {
        return same_way([orient(p, q, a, b), orient(p, q, b, c), orient(p, q, c, a)]);
    }
    // All in one plane. If the segment covers part of an edge without crossing another one, it has an end on that edge.
    let axis = open_axis(corners).expect("a triangle has an area");
    let holds = |point| same_way([turn(a, b, point, axis), turn(b, c, point, axis), turn(c, a, point, axis)]);
    let crosses = |from, to| segments_meet(p, q, from, to, axis);
    holds(p) || holds(q) || crosses(a, b) || crosses(b, c) || crosses(c, a)
}

/// Whether two triangles meet anywhere but in the nodes and the edge that they share.
pub fn meet(one: &Triangle, other: &Triangle) -> bool {
    let is_shared = |node: u32, triangle: &Triangle| triangle.nodes.contains(&node);
    // Turned so that the nodes they share come first
    let turned = |triangle: &Triangle, beside: &Triangle| {
        let shared = triangle.nodes.map(|node| is_shared(node, beside));
        let start = match shared {
            [false, true, false] | [false, true, true] => 1,
            [false, false, true] | [true, false, true] => 2,
            _ => 0,
        };
        let points = [0, 1, 2].map(|k| triangle.points[(start + k) % 3]);
        (points, shared.iter().filter(|&&is_shared| is_shared).count())
    };
    let ([a, b, c], shared) = turned(one, other);
    let ([d, e, f], _) = turned(other, one);
    match shared {
        0 => {
            let crosses = |p, q| touches(p, q, [d, e, f]);
            let is_crossed = |p, q| touches(p, q, [a, b, c]);
            crosses(a, b) || crosses(b, c) || crosses(c, a) || is_crossed(d, e) || is_crossed(e, f) || is_crossed(f, d)
        }
        1 => touches(b, c, [d, e, f]) || touches(e, f, [a, b, c]),
        2 => {
            // `f` is on the plane of the other, on the same side of `ab` as `c`.
            orient(a, b, c, f) == 0 && {
                let axis = open_axis([a, b, c]).expect("a triangle has an area");
                turn(a, b, c, axis) == turn(a, b, f, axis)
            }
        }
        _ => true,
    }
}

/// The outer facets meet only in the nodes that they share.
pub(crate) fn check_boundary(file: &File) -> Result<(), Refusals> {
    let outside: Vec<u32> =
        (0..file.facets.len() as u32).filter(|&number| file.facets[number as usize].is_outside()).collect();
    let triangle = |number: u32| {
        let nodes = file.facets[number as usize].nodes;
        Triangle { nodes, points: nodes.map(|node| file.nodes[node as usize]) }
    };
    let boxes: Vec<Bounds> = outside.iter().map(|&number| Bounds::of(&triangle(number).points)).collect();
    let mut found = Refusals::new();
    Tree::new(&boxes).pairs(|one, other| {
        let (one, other) = (outside[one as usize], outside[other as usize]);
        if meet(&triangle(one), &triangle(other)) {
            let place = file.middle(&file.facets[one as usize].nodes);
            found.add("boundary-crosses", Some(place), || format!("facets {} and {} meet", one, other));
        }
    });
    found.finish()
}
