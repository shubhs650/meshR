//! The other diagonal of two triangles

use std::collections::HashMap;
use std::f64::consts::PI;

use geom_api::vector::{Vector, add, cross, dot, length, scale, sub};

use crate::Triangle;

/// What two triangles `a c d` and `c a b` have that could take the diagonal from b to d in place of a to c
#[derive(Clone, Copy, Debug)]
pub struct Turn {
    /// The sum of the angles across from the diagonal that is there
    pub angles: f64,
    /// How far the four corners are from one plane
    pub off: f64,
    pub longest: f64,
}

impl Turn {
    /// Whether Delaunay's rule prefers the other diagonal. In a plane, taking it wherever that is so comes to an end (Lawson 1977). With four corners on a circle
    /// both are as good, and rounding must not decide.
    pub fn is_better(&self) -> bool {
        self.angles > PI + 1e-6
    }
}

/// None if one of the new triangles would look to another side than the old ones do together, or be flat.
pub fn turn([a, b, c, d]: [Vector; 4]) -> Option<Turn> {
    let normal = |p: Vector, q: Vector, r: Vector| cross(sub(q, p), sub(r, p));
    let angle = |at: Vector| {
        let (p, q) = (sub(a, at), sub(c, at));
        length(cross(p, q)).atan2(dot(p, q))
    };
    // The side of a triangle without an area says nothing.
    let old = [normal(a, c, d), normal(c, a, b)];
    let all = add(old[0], old[1]);
    let much = length(all);
    let is_alike = |one: Vector| dot(one, all) > 0.9 * length(one) * much;
    let is_nothing = |one: Vector| length(one) < 1e-3 * much;
    let longest = [sub(b, a), sub(c, b), sub(d, c), sub(a, d), sub(c, a), sub(d, b)].map(length).into_iter().fold(0.0, f64::max);
    // The checker refuses what is about a quarter as flat as this.
    let has_area = |one: Vector| length(one) > 4e-6 * longest * longest;
    if ![normal(b, c, d), normal(b, d, a)].into_iter().all(|one| has_area(one) && is_alike(one)) || !old.into_iter().all(|one| is_nothing(one) || is_alike(one)) {
        return None;
    }
    let up = scale(all, 1.0 / much);
    let heights = [0.0, dot(sub(b, a), up), dot(sub(c, a), up), dot(sub(d, a), up)];
    let off = heights.into_iter().fold(0.0, f64::max) - heights.into_iter().fold(0.0, f64::min);
    Some(Turn { angles: angle(b) + angle(d), off, longest })
}

/// The triangles at an edge
#[derive(Default)]
struct Side {
    users: [u32; 2],
    count: usize,
    is_edge: bool,
}

fn key(a: u32, b: u32) -> [u32; 2] {
    [a.min(b), a.max(b)]
}

/// Takes other diagonals within the faces until Delaunay's rule holds everywhere, but leaves the given edges of the geometry. For triangles whose faces are all flat, as
/// nothing here asks how far one is from its face.
pub fn turn_diagonals(triangles: &mut [Triangle], edges: impl Iterator<Item = [u32; 2]>, place: impl Fn(u32) -> Vector) {
    let mut sides: HashMap<[u32; 2], Side> = HashMap::new();
    let mut open = Vec::new();
    for (number, triangle) in triangles.iter().enumerate() {
        let [a, b, c] = triangle.nodes;
        for ends in [key(a, b), key(b, c), key(c, a)] {
            let side = sides.entry(ends).or_default();
            if side.count < 2 {
                side.users[side.count] = number as u32;
            }
            side.count += 1;
            if side.count == 2 {
                open.push(ends);
            }
        }
    }
    for [a, b] in edges {
        sides.entry(key(a, b)).or_default().is_edge = true;
    }
    while let Some(ends) = open.pop() {
        let Some(&Side { users: [one, other], count: 2, is_edge: false }) = sides.get(&ends) else { continue };
        let [first, second] = [one, other].map(|number| triangles[number as usize]);
        if first.face != second.face {
            continue;
        }
        // As seen from outside: one is a, c, d and the other c, a, b.
        let top = |nodes: [u32; 3]| (0..3).find(|&k| !ends.contains(&nodes[k]));
        let (Some(k), Some(j)) = (top(first.nodes), top(second.nodes)) else { continue };
        let [a, c, d] = [first.nodes[(k + 1) % 3], first.nodes[(k + 2) % 3], first.nodes[k]];
        let b = second.nodes[j];
        let is_known = sides.get(&key(b, d)).is_some_and(|side| side.count > 0);
        if is_known || !turn([a, b, c, d].map(|node| place(node))).is_some_and(|turn| turn.is_better()) {
            continue;
        }
        triangles[one as usize].nodes = [b, c, d];
        triangles[other as usize].nodes = [b, d, a];
        sides.insert(ends, Side::default());
        sides.insert(key(b, d), Side { users: [one, other], count: 2, is_edge: false });
        for (ends, from, to) in [(key(d, a), one, other), (key(b, c), other, one)] {
            if let Some(side) = sides.get_mut(&ends) {
                side.users = side.users.map(|user| if user == from { to } else { user });
            }
        }
        open.extend([key(a, b), key(b, c), key(c, d), key(d, a)]);
    }
}
