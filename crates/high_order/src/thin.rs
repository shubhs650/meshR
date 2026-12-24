//! Middle nodes of shells: on the true curve or surface, except where the element would fold

use std::collections::BTreeSet;

use fault::{Fault, Subject};
use geom_api::vector::{Vector, add, between, cross, distance, dot, scale, sub};
use skin::{Middles, Skin};

use crate::{KEPT, LEAST, WOULD_FOLD};

/// The least part along the straight element's normal that the normal of the curved one has anywhere, or a bound below it, as a part of
/// the straight element's. The corners come first and then the middles of the sides after each. `docs/algorithms/shell-check.md` has the
/// method, which the checker repeats in exact numbers.
pub fn least_normal(corners: &[Vector], middles: &[Vector]) -> f64 {
    let n = corners.len();
    let own = |at: Vector| sub(at, corners[0]);
    let corner: Vec<Vector> = corners.iter().map(|&at| own(at)).collect();
    // Points that pull on the sides
    let pull: Vec<Vector> =
        (0..n).map(|k| sub(scale(own(middles[k]), 2.0), scale(add(corner[k], corner[(k + 1) % n]), 0.5))).collect();
    if n == 3 {
        let straight = cross(sub(corner[1], corner[0]), sub(corner[2], corner[0]));
        let whole = dot(straight, straight);
        let u = [sub(pull[0], corner[0]), sub(corner[1], pull[0]), sub(pull[1], pull[2])];
        let v = [sub(pull[2], corner[0]), sub(pull[1], pull[0]), sub(corner[2], pull[2])];
        let part = |j: usize, k: usize| dot(cross(u[j], v[k]), straight);
        let parts = [
            part(0, 0), part(1, 1), part(2, 2), (part(0, 1) + part(1, 0)) / 2.0, (part(1, 2) + part(2, 1)) / 2.0, (part(2, 0) + part(0, 2)) / 2.0,
        ];
        return 4.0 * parts.into_iter().fold(f64::INFINITY, f64::min) / whole;
    }
    // The normal in the middle, which has twice the length for its half of the diagonals
    let straight = scale(cross(sub(corner[2], corner[0]), sub(corner[3], corner[1])), 0.5);
    let whole = dot(straight, straight);
    let sum = |all: &[Vector]| all.iter().fold([0.0; 3], |sum, &at| add(sum, at));
    let own_middles: Vec<Vector> = middles.iter().map(|&at| own(at)).collect();
    // The nodes put the centre there, and this point pulls on it so.
    let centre = add(scale(sum(&corner), -0.75), sum(&own_middles));
    let points = [[corner[0], pull[0], corner[1]], [pull[3], centre, pull[1]], [corner[3], pull[2], corner[2]]];
    let mut least = f64::INFINITY;
    const CHOOSE: [[f64; 4]; 3] = [[1.0, 1.0, 0.0, 0.0], [1.0, 2.0, 1.0, 0.0], [1.0, 3.0, 3.0, 1.0]];
    for q in 0..4usize {
        for p in 0..4usize {
            let mut total = 0.0;
            for i in 0..2 {
                for l in 0..2 {
                    if p < i || q < l || p - i > 2 || q - l > 2 {
                        continue;
                    }
                    let (k, j) = (p - i, q - l);
                    let (u, v) = (sub(points[j][i + 1], points[j][i]), sub(points[l + 1][k], points[l][k]));
                    total += CHOOSE[1][j] * CHOOSE[1][k] * dot(cross(u, v), straight);
                }
            }
            least = least.min(4.0 * total / (CHOOSE[2][p] * CHOOSE[2][q]));
        }
    }
    least / whole
}

/// The middles to use for the triangles and quadrilaterals of a skin, and by how much each that gave way is off, by its side. None may be
/// off by more than `give` times the length of its side.
pub fn thin_middles(skin: &Skin, truth: &Middles, give: f64) -> Result<(Middles, Vec<([u32; 2], f64)>, f64), Fault> {
    let mut middles = truth.clone();
    let elements = skin.triangles.iter().map(|one| (&one.nodes[..], one.face)).chain(skin.quads.iter().map(|one| (&one.nodes[..], one.face)));
    let sides = |nodes: &[u32]| -> Vec<[u32; 2]> { (0..nodes.len()).map(|k| [nodes[k], nodes[(k + 1) % nodes.len()]]).collect() };
    let elements: Vec<(&[u32], arena::Id<geom_api::Face>)> = elements.collect();
    let mut times = std::collections::BTreeMap::<[u32; 2], usize>::new();
    let least = |nodes: &[u32], middles: &Middles| {
        let corners: Vec<Vector> = nodes.iter().map(|&node| skin.position(node)).collect();
        let own: Vec<Vector> = sides(nodes).into_iter().map(|[a, b]| middles.get(a, b)).collect();
        least_normal(&corners, &own)
    };
    loop {
        let mut changed = BTreeSet::new();
        let mut evenness = f64::INFINITY;
        for &(nodes, face) in &elements {
            let bound = least(nodes, &middles);
            evenness = evenness.min(bound);
            if bound >= LEAST {
                continue;
            }
            let mut may_change = false;
            for [a, b] in sides(nodes) {
                let side = [a.min(b), a.max(b)];
                let straight = between(skin.position(side[0]), skin.position(side[1]), 0.5);
                let (off, long) = (distance(truth.get(a, b), straight), distance(skin.position(a), skin.position(b)));
                let count = times.get(&side).copied().unwrap_or(0) + 1;
                if off > 1e-9 * long && count < KEPT.len() && (1.0 - KEPT[count]) * off <= give * long {
                    changed.insert(side);
                    may_change = true;
                }
            }
            if !may_change && !(bound > 0.0) {
                let detail = String::from("a curved element would fold there, even with its sides closer to straight ones");
                return Err(Fault::new(WOULD_FOLD, Subject::Face(face.number()), detail).at(skin.position(nodes[0])));
            }
        }
        if changed.is_empty() {
            let given = times.iter().map(|(&[a, b], _)| ([a, b], distance(middles.get(a, b), truth.get(a, b)))).collect();
            return Ok((middles, given, evenness));
        }
        for side in changed {
            let count = times.entry(side).or_insert(0);
            *count += 1;
            let straight = between(skin.position(side[0]), skin.position(side[1]), 0.5);
            middles.set(side[0], side[1], between(straight, truth.get(side[0], side[1]), KEPT[*count]));
        }
    }
}
