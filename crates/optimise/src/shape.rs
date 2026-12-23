//! How good a tetrahedron is, and which way a node has to go to make it better.

use geom_api::vector::{Vector, add, cross, dot, length, scale, sub};

/// The smallest sine of the six angles between the faces, below zero if the tetrahedron is turned inside out. Zero for a
/// flat one, and 0.94 for a regular one.
#[inline]
pub fn quality([a, b, c, d]: [Vector; 4]) -> f64 {
    let (u, v, w) = (sub(b, a), sub(c, a), sub(d, a));
    let (p, q) = (sub(c, b), sub(d, b));
    let across = [square(cross(q, p)), square(cross(v, w)), square(cross(w, u)), square(cross(u, v))];
    let volume = dot(u, cross(v, w));
    // Two faces meet in an edge, and the product of their normals is six volumes times this edge.
    let least = (square(u) / (across[2] * across[3]))
        .min(square(v) / (across[1] * across[3]))
        .min(square(w) / (across[1] * across[2]))
        .min(square(p) / (across[0] * across[3]))
        .min(square(q) / (across[0] * across[2]))
        .min(square(sub(d, c)) / (across[0] * across[1]));
    let sine = volume * least.sqrt();
    // A face without any area makes this not a number.
    if sine.is_nan() { 0.0 } else { sine }
}

#[inline]
fn square(a: Vector) -> f64 {
    dot(a, a)
}

/// The sine of the angle at each edge of `[a, b, c, d]`, and how it changes as d moves. The first three are at the edges to d.
pub fn sines([a, b, c, d]: [Vector; 4]) -> [(f64, Vector); 6] {
    // Everything is seen from d. The normals point inwards, and that of the face across from d doesn't change.
    let corners = [sub(a, d), sub(b, d), sub(c, d)];
    let base = cross(sub(b, a), sub(c, a));
    let volume = -dot(base, corners[0]);
    let mut result = [(0.0, [0.0; 3]); 6];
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
    result
}

/// The point of the convex hull of the slopes that is closest to zero. Going that way raises all of them, unless it is zero.
pub fn uphill(slopes: &[Vector]) -> Vector {
    let Some(&first) = slopes.first() else { return [0.0; 3] };
    let mut best = slopes.iter().fold(first, |best, &slope| if square(slope) < square(best) { slope } else { best });
    for _ in 0..40 {
        let worst = slopes.iter().fold(first, |worst, &slope| if dot(slope, best) < dot(worst, best) { slope } else { worst });
        let step = sub(worst, best);
        let gain = -dot(best, step);
        if !(gain > 1e-3 * square(best)) {
            break;
        }
        best = add(best, scale(step, (gain / square(step)).min(1.0)));
    }
    best
}
