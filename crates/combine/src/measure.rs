//! How good quadrilaterals, hexahedra and wedges are

use geom_api::vector::{Vector, add, cross, dot, length, scale, sub};

/// The worst sine of a quadrilateral's angles, and the worst cosine between the normals at its corners and the one in its middle. Nothing or less if it is folded
pub(crate) fn quad([a, b, c, d]: [Vector; 4]) -> [f64; 2] {
    let middle = cross(sub(c, a), sub(d, b));
    let corners = [a, b, c, d];
    let size = length(middle);
    let mut least = [f64::INFINITY; 2];
    for k in 0..4 {
        let (one, other) = (sub(corners[(k + 1) % 4], corners[k]), sub(corners[(k + 3) % 4], corners[k]));
        let normal = cross(one, other);
        let (own, sides) = (length(normal), length(one) * length(other));
        let found = if own > 0.0 && sides > 0.0 && size > 0.0 { [own / sides, dot(normal, middle) / (own * size)] } else { [0.0; 2] };
        least = [least[0].min(found[0]), least[1].min(found[1])];
    }
    least
}

/// The determinant of three edges over the product of their lengths
fn scaled(at: Vector, [a, b, c]: [Vector; 3]) -> f64 {
    let [a, b, c] = [sub(a, at), sub(b, at), sub(c, at)];
    let all = length(a) * length(b) * length(c);
    if all > 0.0 { dot(cross(a, b), c) / all } else { 0.0 }
}

/// The others along the edges at each corner of a hexahedron, so that they turn like the axes
const AT_HEX: [[usize; 3]; 8] = [[1, 3, 4], [2, 0, 5], [3, 1, 6], [0, 2, 7], [7, 5, 0], [4, 6, 1], [5, 7, 2], [6, 4, 3]];
const AT_WEDGE: [[usize; 3]; 6] = [[1, 2, 3], [2, 0, 4], [0, 1, 5], [5, 4, 0], [3, 5, 1], [4, 3, 2]];

/// The worst of the corners: 1 for a box
pub(crate) fn hexahedron(at: &[Vector; 8]) -> f64 {
    (0..8).map(|k| scaled(at[k], AT_HEX[k].map(|other| at[other]))).fold(f64::INFINITY, f64::min)
}

/// 1 for a wedge on a regular triangle
pub(crate) fn wedge(at: &[Vector; 6]) -> f64 {
    let most = 0.75_f64.sqrt();
    (0..6).map(|k| scaled(at[k], AT_WEDGE[k].map(|other| at[other])) / most).fold(f64::INFINITY, f64::min)
}

/// The least of the numbers that weigh the determinant of an element's map, as a part of the largest: if it is above 0, the element is folded nowhere.
fn least(values: [[[f64; 3]; 3]; 3]) -> f64 {
    // The middle number of a parabola is twice its value halfway less the mean of its ends.
    let bend = |[a, b, c]: [f64; 3]| [a, 2.0 * b - 0.5 * (a + c), c];
    let along = |rows: [[f64; 3]; 3]| -> [[f64; 3]; 3] {
        let columns = [0, 1, 2].map(|k| bend([rows[0][k], rows[1][k], rows[2][k]]));
        [0, 1, 2].map(|j| [columns[0][j], columns[1][j], columns[2][j]])
    };
    let inner = values.map(|rows| along(rows.map(bend)));
    let mut all = [0.0; 27];
    for j in 0..3 {
        for k in 0..3 {
            let [x, y, z] = bend([inner[0][j][k], inner[1][j][k], inner[2][j][k]]);
            (all[9 * j + 3 * k], all[9 * j + 3 * k + 1], all[9 * j + 3 * k + 2]) = (x, y, z);
        }
    }
    let most = all.iter().copied().fold(0.0, f64::max);
    if most > 0.0 { all.iter().copied().fold(f64::INFINITY, f64::min) / most } else { 0.0 }
}

const PLACES: [f64; 3] = [0.0, 0.5, 1.0];

/// For a hexahedron
pub(crate) fn openness(at: &[Vector; 8]) -> f64 {
    let mix = |weights: [f64; 4], ends: [[usize; 2]; 4]| {
        weights.iter().zip(ends).fold([0.0; 3], |sum, (&weight, [from, to])| add(sum, scale(sub(at[to], at[from]), weight)))
    };
    let four = |s: f64, t: f64| [(1.0 - s) * (1.0 - t), s * (1.0 - t), s * t, (1.0 - s) * t];
    least(PLACES.map(|x| PLACES.map(|y| PLACES.map(|z| {
        let one = mix(four(y, z), [[0, 1], [3, 2], [7, 6], [4, 5]]);
        let two = mix(four(x, z), [[0, 3], [1, 2], [5, 6], [4, 7]]);
        let three = mix(four(x, y), [[0, 4], [1, 5], [2, 6], [3, 7]]);
        dot(cross(one, two), three)
    }))))
}

/// For a wedge, as a hexahedron with two edges in one place
pub(crate) fn openness_of_wedge(at: &[Vector; 6]) -> f64 {
    // The determinant is of the first degree in the triangle's coordinates and of the second along the wedge.
    let values = [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]].map(|[x, y]| PLACES.map(|z| {
        let between = |low: usize, high: usize| add(scale(at[low], 1.0 - z), scale(at[high], z));
        let [a, b, c] = [between(0, 3), between(1, 4), between(2, 5)];
        let up = [(1.0 - x - y, 0, 3), (x, 1, 4), (y, 2, 5)].iter().fold([0.0; 3], |sum, &(weight, low, high)| add(sum, scale(sub(at[high], at[low]), weight)));
        dot(cross(sub(b, a), sub(c, a)), up)
    }));
    let all = values.map(|[a, b, c]| [a, 2.0 * b - 0.5 * (a + c), c]);
    let most = all.iter().flatten().copied().fold(0.0, f64::max);
    if most > 0.0 { all.iter().flatten().copied().fold(f64::INFINITY, f64::min) / most } else { 0.0 }
}
