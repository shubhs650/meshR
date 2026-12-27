//! Pyramids between a quadrilateral and the tetrahedra on its two triangles, by opening the ring around the diagonal (Owen, Canann, Saigal 1997)

use std::collections::BTreeSet;

use geom_api::vector::{Vector, add, cross, dot, length, scale, sub};
use mesh_mixed::{shape_of, shape_of_pyramid};
use mesh_tet::{Cell, GONE, LARGEST_RING, NONE, Tets, best_fill};

use crate::quads::key;
use crate::{on_grid, steps};

/// Heights of the first try, as parts of the base's mean side: each this much of the one before
const HIGHEST: f64 = 0.8;
const LOWER: f64 = 0.8;
const HEIGHTS: usize = 12;
/// A pyramid has to be this good. 1 is one with equal edges.
const LEAST: f64 = 0.2;
/// The tetrahedra beside it get better later on, unless they are flat.
const BESIDE: f64 = 0.02;

/// The two tetrahedra between a triangle of the ring's nodes and both ends of the diagonal
fn over_and_under(p: u32, r: u32, [i, j, k]: [u32; 3], is_forth: bool) -> [[u32; 4]; 2] {
    if is_forth { [[i, k, j, p], [i, j, k, r]] } else { [[i, j, k, p], [i, k, j, r]] }
}

/// A node of the ring as the top, and the best way to fill the rest between the others. Gives the worst quality, as the search for a new node counts it, and the triangles
/// that part the ring. No side of the pyramid may be one of the `kept` edges, around which other pyramids need tetrahedra.
fn without_node(tets: &Tets, quad: [u32; 4], base: [u32; 4], nodes: &[u32], kept: &BTreeSet<u64>, place: impl Fn(u32) -> Vector) -> Option<(f64, Vec<[usize; 3]>)> {
    let [p, _, r, _] = quad;
    if !(3..=LARGEST_RING).contains(&nodes.len()) {
        return None;
    }
    let corners = base.map(&place);
    // Which of both ways the ring turns
    let is_forth = tets.sign(nodes[0], nodes[1], p, r) > 0;
    let rate = |i: usize, j: usize, k: usize| {
        let worth = if (i, k) == (0, nodes.len() - 1) {
            if base.iter().any(|&corner| kept.contains(&key(corner, nodes[j]))) {
                return None;
            }
            shape_of_pyramid(corners, place(nodes[j]))
        } else {
            8.0 * over_and_under(p, r, [nodes[i], nodes[j], nodes[k]], is_forth).map(|tet| shape_of(tet.map(&place))).into_iter().fold(f64::INFINITY, f64::min)
        };
        if worth > LEAST { Some(worth) } else { None }
    };
    let mut triangles = Vec::new();
    let worth = best_fill(nodes.len(), f64::INFINITY, rate, f64::min, |one, other| one > other, &mut triangles)?;
    Some((worth, triangles))
}

/// Puts a pyramid on `p q r s`, on the side where the volume has the diagonal `p r`, and marks the two tetrahedra in its place as gone. `behind` are faces of tetrahedra that are gone, or were behind it always.
/// `kept` has the diagonals of quadrilaterals that get their pyramids later.
pub(crate) fn open(tets: &mut Tets, quad: [u32; 4], behind: [(u32, usize); 2], kept: &BTreeSet<u64>) -> Option<(Cell, [u32; 2])> {
    let [p, q, r, s] = quad;
    // The ring from one triangle to the other
    let mut near = tets.near(behind[0].0, behind[0].1);
    // The first triangle may be either of both.
    let first = tets.face(behind[0].0, behind[0].1).into_iter().find(|node| ![p, r].contains(node))?;
    let last = if first == q { s } else { q };
    let (mut ring, mut nodes) = (Vec::new(), vec![first]);
    loop {
        if near == NONE || tets.tag(near / 4) == GONE || ring.len() > 100 {
            return None;
        }
        let tet = near / 4;
        let next = tets.corners(tet).into_iter().find(|node| ![p, r, nodes[nodes.len() - 1]].contains(node))?;
        ring.push(tet);
        let corner = tets.place_of(tet, nodes[nodes.len() - 1])?;
        nodes.push(next);
        if next == last {
            break;
        }
        if tets.is_wall(tet, corner) {
            return None;
        }
        near = tets.near(tet, corner);
    }
    let tag = tets.tag(ring[0]);
    let place = |node: u32| steps(tets.node(node));
    let at = quad.map(place);
    let middle = scale(add(add(at[0], at[1]), add(at[2], at[3])), 0.25);
    let normal = cross(sub(at[2], at[0]), sub(at[3], at[1]));
    // The volume is where the first tetrahedron has its other node.
    let is_ahead = (tets.sign(p, first, r, nodes[1]) > 0) == (first == q);
    let (base, way) = if is_ahead { (quad, scale(normal, 1.0 / length(normal))) } else { ([p, s, r, q], scale(normal, -1.0 / length(normal))) };
    let corners = base.map(place);
    let long = (0..4).map(|k| length(sub(at[(k + 1) % 4], at[k]))).sum::<f64>() / 4.0;
    // All tetrahedra that the ring becomes, without the new node
    let beside: Vec<[u32; 3]> = nodes.windows(2).flat_map(|pair| [[p, pair[0], pair[1]], [r, pair[1], pair[0]]]).collect();
    let places: Vec<[Vector; 3]> = beside.iter().map(|nodes| nodes.map(place)).collect();
    let turn = {
        let [a, b, c] = places[0];
        let up = dot(cross(sub(b, a), sub(c, a)), sub(place(r), a));
        if up < 0.0 { -1.0 } else { 1.0 }
    };
    let quality = |top: Vector| -> [f64; 2] {
        let worst = places.iter().map(|&[a, b, c]| if turn > 0.0 { shape_of([a, b, c, top]) } else { shape_of([a, c, b, top]) }).fold(f64::INFINITY, f64::min);
        [shape_of_pyramid(corners, top), worst]
    };
    // The lesser of both, or some value up to `least` as soon as it can't be more than that
    let score = |top: Vector, least: f64| {
        let mut worst = shape_of_pyramid(corners, top);
        for &[a, b, c] in &places {
            if worst <= least {
                break;
            }
            worst = worst.min(8.0 * if turn > 0.0 { shape_of([a, b, c, top]) } else { shape_of([a, c, b, top]) });
        }
        worst
    };
    let mut best: Option<(f64, Vector)> = None;
    let mut height = HIGHEST * long;
    for _ in 0..HEIGHTS {
        for from in [middle, scale(add(at[0], at[2]), 0.5)] {
            let top = add(from, scale(way, height));
            let found = score(top, best.map_or(f64::NEG_INFINITY, |best| best.0));
            if best.is_none_or(|best| found > best.0) {
                best = Some((found, top));
            }
        }
        height *= LOWER;
    }
    let (mut worth, mut top) = best?;
    let mut step = 0.1 * long;
    for _ in 0..6 {
        let mut is_better = true;
        while is_better {
            is_better = false;
            for way in [[1.0, 0.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, 1.0], [0.0, 0.0, -1.0]] {
                let next = add(top, scale(way, step));
                let enough = 1.001 * worth.max(0.0) + 1e-9;
                let found = score(next, enough);
                if found > enough {
                    (worth, top, is_better) = (found, next, true);
                }
            }
        }
        step /= 2.0;
    }
    let point = on_grid(top)?;
    let new_worth = {
        let [own, others] = quality(steps(point));
        if own < LEAST || others < BESIDE { 0.0 } else { own.min(8.0 * others) }
    };
    if let Some((worth, triangles)) = without_node(tets, quad, base, &nodes, kept, place).filter(|_| new_worth == 0.0) {
        let mut new: Vec<[u32; 4]> = Vec::new();
        let mut top = NONE;
        for [i, j, k] in triangles {
            if (i, k) == (0, nodes.len() - 1) {
                top = nodes[j];
                let [a, b, c, d] = base;
                new.extend([[a, b, c, top], [a, c, d, top]]);
            } else {
                new.extend(over_and_under(p, r, [nodes[i], nodes[j], nodes[k]], turn > 0.0));
            }
        }
        // The pyramid's own two come last.
        let own = new.iter().position(|tet| tet[3] == top && tet[0] == base[0] && tet[1] == base[1] && tet[2] == base[2])?;
        new.rotate_left(own + 2);
        if worth > 0.0 && new.iter().all(|&[a, b, c, d]| tets.sign(a, b, c, d) > 0) && tets.replace(&ring, &new) {
            let count = new.len() - 2;
            let own = [0, 1].map(|k| tets.filled()[count + k]);
            own.into_iter().for_each(|tet| tets.set_tag(tet, GONE));
            let [a, b, c, d] = base;
            return Some((Cell { nodes: vec![a, b, c, d, top], tag }, own));
        }
    }
    if new_worth == 0.0 {
        return None;
    }
    let m = tets.add_node(point);
    let mut new: Vec<[u32; 4]> = beside.iter().map(|&[a, b, c]| if turn > 0.0 { [a, b, c, m] } else { [a, c, b, m] }).collect();
    let count = new.len();
    let [a, b, c, d] = base;
    // The diagonal is from the first to the third corner either way.
    new.extend([[a, b, c, m], [a, c, d, m]]);
    if new.iter().any(|&[a, b, c, d]| tets.sign(a, b, c, d) <= 0) || !tets.replace(&ring, &new) {
        tets.drop_last_node();
        return None;
    }
    let own = [0, 1].map(|k| tets.filled()[count + k]);
    own.into_iter().for_each(|tet| tets.set_tag(tet, GONE));
    Some((Cell { nodes: vec![a, b, c, d, m], tag }, own))
}
