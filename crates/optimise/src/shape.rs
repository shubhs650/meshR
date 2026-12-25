//! How good a tetrahedron is, and which way a node has to go to make it better.

use geom_api::vector::{Vector, add, cross, dot, length, scale, sub};

/// The checker refuses an element whose height is a millionth of its longest edge. On a needle of a triangle that takes no small angle. So such a height counts as
/// 1e-5, like the sine of an angle in a well shaped element of that height, and more counts with its square. From 3e-4 on it is no concern.
const TALL: f64 = 1e7;

/// The smallest sine of the six angles between the faces, below zero if the tetrahedron is turned inside out. Zero for a
/// flat one, and 0.94 for a regular one. It is less than that if the tetrahedron has nearly no height.
#[inline]
pub fn quality([a, b, c, d]: [Vector; 4]) -> f64 {
    let (u, v, w) = (sub(b, a), sub(c, a), sub(d, a));
    let (p, q) = (sub(c, b), sub(d, b));
    let across = [square(cross(q, p)), square(cross(v, w)), square(cross(w, u)), square(cross(u, v))];
    let volume = dot(u, cross(v, w));
    // Two faces meet in an edge, and the product of their normals is six volumes times this edge.
    let edges = [square(u), square(v), square(w), square(p), square(q), square(sub(d, c))];
    let least = (edges[0] / (across[2] * across[3]))
        .min(edges[1] / (across[1] * across[3]))
        .min(edges[2] / (across[1] * across[2]))
        .min(edges[3] / (across[0] * across[3]))
        .min(edges[4] / (across[0] * across[2]))
        .min(edges[5] / (across[0] * across[1]));
    let height = volume * volume / (largest(&across) * largest(&edges));
    let sine = (volume * least.sqrt()).min(TALL * height);
    // A face without any area makes this not a number.
    if sine.is_nan() { 0.0 } else { sine }
}

#[inline]
fn largest(of: &[f64]) -> f64 {
    of.iter().fold(0.0, |most, &one| most.max(one))
}

#[inline]
fn square(a: Vector) -> f64 {
    dot(a, a)
}

/// What `quality` is the least of, and how it changes as d moves: the sine of the angle at each edge of `[a, b, c, d]`, with those at the edges to d first, and
/// what the height counts.
pub fn parts([a, b, c, d]: [Vector; 4]) -> [(f64, Vector); 7] {
    // Everything is seen from d. The normals point inwards, and that of the face across from d doesn't change.
    let corners = [sub(a, d), sub(b, d), sub(c, d)];
    let base = cross(sub(b, a), sub(c, a));
    let volume = -dot(base, corners[0]);
    let mut result = [(0.0, [0.0; 3]); 7];
    // How the logarithm of each side face's area changes: face k has all corners but k.
    let mut areas = [0.0; 3];
    let mut slopes = [[0.0; 3]; 3];
    for k in 0..3 {
        let (u, v) = (corners[(k + 1) % 3], corners[(k + 2) % 3]);
        let normal = cross(u, v);
        areas[k] = length(normal);
        slopes[k] = scale(cross(sub(u, v), normal), 1.0 / square(normal));
    }
    let base_area = length(base);
    let growth = scale(base, 1.0 / volume);
    for k in 0..3 {
        let (i, j) = ((k + 1) % 3, (k + 2) % 3);
        // The edge from corner k to d is between the faces i and j.
        let reach = length(corners[k]);
        let sine = volume * reach / (areas[i] * areas[j]);
        let slope = sub(sub(sub(growth, scale(corners[k], 1.0 / (reach * reach))), slopes[i]), slopes[j]);
        result[k] = (sine, scale(slope, sine));
        // The edge from i to j is between face k and the base.
        let sine = volume * length(sub(corners[i], corners[j])) / (areas[k] * base_area);
        result[3 + k] = (sine, scale(sub(growth, slopes[k]), sine));
    }
    // The height is six volumes over twice the largest area. Half of the logarithm of what it counts changes like that of height over longest edge.
    let (mut face, mut change) = (base_area, growth);
    let (mut edge, mut away) = (0.0f64, [0.0; 3]);
    for k in 0..3 {
        if areas[k] > face {
            (face, change) = (areas[k], sub(growth, slopes[k]));
        }
        edge = edge.max(square(sub(corners[k], corners[(k + 1) % 3])));
    }
    for corner in corners {
        if square(corner) > edge {
            (edge, away) = (square(corner), scale(corner, 1.0 / square(corner)));
        }
    }
    let height = TALL * volume * volume / (face * face * edge);
    result[6] = (height, scale(add(change, away), 2.0 * height));
    result
}

/// The point of the convex hull of the slopes that is closest to zero. Going that way raises all of them at the rate of the
/// square of its length, unless it is zero, where there is no way that raises all.
pub fn uphill(slopes: &[Vector]) -> Vector {
    let Some(&first) = slopes.first() else { return [0.0; 3] };
    // The corners of the vertex, side or triangle that has the closest point so far, as Gilbert, Johnson and Keerthi do it.
    let mut corners = vec![slopes.iter().fold(first, |best, &slope| if square(slope) < square(best) { slope } else { best })];
    let mut best = corners[0];
    for _ in 0..20 {
        let new = slopes.iter().fold(first, |worst, &slope| if dot(slope, best) < dot(worst, best) { slope } else { worst });
        if dot(new, best) >= (1.0 - 1e-3) * square(best) || corners.contains(&new) {
            break;
        }
        if let [a, b, c] = corners[..] {
            // Four corners around zero have it inside.
            let side = |a: Vector, b: Vector, c: Vector| dot(a, cross(b, c));
            let sides = [side(a, b, c), side(a, c, new), side(a, new, b), side(b, new, c)];
            if sides.iter().all(|&side| side > 0.0) || sides.iter().all(|&side| side < 0.0) {
                return [0.0; 3];
            }
        }
        let old = std::mem::take(&mut corners);
        let mut closest = (square(new), new, vec![new]);
        let mut offer = |point: Option<Vector>, with: &[Vector]| {
            if let Some(point) = point.filter(|&point| square(point) < closest.0) {
                closest = (square(point), point, with.to_vec());
            }
        };
        for (k, &one) in old.iter().enumerate() {
            offer(on_side(new, one), &[new, one]);
            for &other in &old[k + 1..] {
                offer(on_triangle(new, one, other), &[new, one, other]);
            }
        }
        (_, best, corners) = closest;
    }
    best
}

/// The point between a and b that is closest to zero, if it isn't one of them
fn on_side(a: Vector, b: Vector) -> Option<Vector> {
    let along = sub(b, a);
    let part = -dot(a, along) / square(along);
    if 0.0 < part && part < 1.0 { Some(add(a, scale(along, part))) } else { None }
}

/// The point inside the triangle that is closest to zero, if it isn't on a side
fn on_triangle(a: Vector, b: Vector, c: Vector) -> Option<Vector> {
    let normal = cross(sub(b, a), sub(c, a));
    let point = scale(normal, dot(a, normal) / square(normal));
    let is_inside = |a: Vector, b: Vector| dot(normal, cross(sub(b, a), sub(point, a))) > 0.0;
    if is_inside(a, b) && is_inside(b, c) && is_inside(c, a) { Some(point) } else { None }
}
