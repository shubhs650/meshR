//! Triangles and quadrilaterals in space: where their normal points, how large they are and which flat triangles go through their nodes.
//! `docs/algorithms/shell-check.md` has the method.

use crate::curved::gauss;
use crate::file::{File, Flat};

pub(crate) type Steps = [i64; 3];
pub(crate) type Wide = [i128; 3];

pub(crate) fn steps(file: &File, node: u32) -> Steps {
    let node = file.nodes[node as usize];
    [node.x(), node.y(), node.z()]
}

fn sum(points: &[(i64, Steps)]) -> Steps {
    [0, 1, 2].map(|k| points.iter().map(|(factor, point)| factor * point[k]).sum())
}

fn less(p: Steps, q: Steps) -> Steps {
    sum(&[(1, p), (-1, q)])
}

/// Numbers up to 2^47 are fine.
fn cross(p: Steps, q: Steps) -> Wide {
    let minor = |j: usize, k: usize| p[j] as i128 * q[k] as i128 - p[k] as i128 * q[j] as i128;
    [minor(1, 2), minor(2, 0), minor(0, 1)]
}

fn add(total: &mut Wide, factor: i128, part: Wide) {
    for k in 0..3 {
        total[k] += factor * part[k];
    }
}

/// The product, and the sum of its absolute terms
fn product(p: Wide, q: Wide) -> (f64, f64) {
    let terms = [0, 1, 2].map(|k| p[k] as f64 * q[k] as f64);
    (terms.iter().sum(), terms.iter().map(|term| term.abs()).sum())
}

/// Whether the angle between them is surely below 90 degrees. Rounding is off by less than 1e-14 of the terms.
pub(crate) fn is_alike(p: Wide, q: Wide) -> bool {
    let (sum, size) = product(p, q);
    sum > 1e-12 * size
}

/// Twice the area that the corners span, along the normal in the middle
pub(crate) fn facing(file: &File, flat: &Flat) -> Wide {
    let corners = flat.corners();
    let at = |k: usize| steps(file, corners[k]);
    if corners.len() == 3 { cross(less(at(1), at(0)), less(at(2), at(0))) } else { cross(less(at(2), at(0)), less(at(3), at(1))) }
}

const BINOMIAL: [[i128; 4]; 4] = [[1, 0, 0, 0], [1, 1, 0, 0], [1, 2, 1, 0], [1, 3, 3, 1]];

/// The normal as the product of the derivatives, in Bernstein's form: each coefficient is a vector over a positive number.
pub(crate) struct Normal {
    is_triangle: bool,
    /// For a triangle in both directions together, and for a quadrilateral in each
    degree: usize,
    /// A triangle of degree 2 has those of the corners first and then between them, a quadrilateral has rows of `degree + 1`.
    parts: Vec<(Wide, f64)>,
}

impl Normal {
    pub fn of(file: &File, flat: &Flat) -> Normal {
        let corners: Vec<Steps> = flat.corners().iter().map(|&node| steps(file, node)).collect();
        let middles: Vec<Steps> = flat.middles().iter().map(|&node| steps(file, node)).collect();
        // Twice the control point between two corners
        let between = |k: usize| sum(&[(4, middles[k]), (-1, corners[k]), (-1, corners[(k + 1) % corners.len()])]);
        match (corners.len(), middles.is_empty()) {
            (3, true) => Normal { is_triangle: true, degree: 0, parts: vec![(facing(file, flat), 1.0)] },
            (3, false) => {
                let [a, b, c] = [0, 1, 2].map(|k| sum(&[(2, corners[k])]));
                let [ab, bc, ca] = [0, 1, 2].map(between);
                // The derivatives at each corner
                let (u, v) = ([less(ab, a), less(b, ab), less(bc, ca)], [less(ca, a), less(bc, ab), less(c, ca)]);
                let mut parts: Vec<(Wide, f64)> = (0..3).map(|k| (cross(u[k], v[k]), 1.0)).collect();
                for [j, k] in [[0, 1], [1, 2], [2, 0]] {
                    let mut both = cross(u[j], v[k]);
                    add(&mut both, 1, cross(u[k], v[j]));
                    parts.push((both, 2.0));
                }
                Normal { is_triangle: true, degree: 2, parts }
            }
            (_, true) => {
                let at = |k: usize| cross(less(corners[(k + 1) % 4], corners[k]), less(corners[(k + 3) % 4], corners[k]));
                Normal { is_triangle: false, degree: 1, parts: [0, 1, 3, 2].map(|k| (at(k), 1.0)).to_vec() }
            }
            (_, false) => {
                // Four times the 3 by 3 control points of the same shape with a ninth node, which is where the eight put the middle
                let [a, b, c, d] = [0, 1, 2, 3].map(|k| sum(&[(4, corners[k])]));
                let [ab, bc, cd, da] = [0, 1, 2, 3].map(|k| sum(&[(2, between(k))]));
                let all: Vec<(i64, Steps)> = corners.iter().map(|&p| (-3, p)).chain(middles.iter().map(|&p| (4, p))).collect();
                let points = [[a, ab, b], [da, sum(&all), bc], [d, cd, c]];
                let mut parts = Vec::with_capacity(16);
                for q in 0..4 {
                    for p in 0..4 {
                        let mut total = [0i128; 3];
                        for i in 0..2.min(p + 1) {
                            for l in 0..2.min(q + 1) {
                                let (k, j) = (p - i, q - l);
                                if k <= 2 && j <= 2 {
                                    let (u, v) = (less(points[j][i + 1], points[j][i]), less(points[l + 1][k], points[l][k]));
                                    add(&mut total, BINOMIAL[2][j] * BINOMIAL[2][k], cross(u, v));
                                }
                            }
                        }
                        parts.push((total, 4.0 * (BINOMIAL[3][p] * BINOMIAL[3][q]) as f64));
                    }
                }
                Normal { is_triangle: false, degree: 3, parts }
            }
        }
    }

    /// Whether it is within 90 degrees of a direction everywhere
    pub fn is_along(&self, direction: Wide) -> bool {
        self.parts.iter().all(|&(part, _)| is_alike(part, direction))
    }

    /// The area in square steps. It isn't exact if the element is curved, as in `curved::areas`.
    pub fn area(&self) -> f64 {
        let parts: Vec<[f64; 3]> = self.parts.iter().map(|&(part, over)| part.map(|c| c as f64 / over)).collect();
        let size = |weights: &[f64]| {
            let at = [0, 1, 2].map(|k| parts.iter().zip(weights).map(|(part, weight)| weight * part[k]).sum::<f64>());
            at.iter().map(|c| c * c).sum::<f64>().sqrt()
        };
        if self.degree == 0 {
            return size(&[1.0]) / 2.0;
        }
        let mut total = 0.0;
        let rule = gauss::<8>();
        for [s, one] in rule {
            for [t, other] in rule {
                total += one * other * if self.is_triangle {
                    let [a, b, c] = [1.0 - s, s * (1.0 - t), s * t];
                    s * size(&[a * a, b * b, c * c, 2.0 * a * b, 2.0 * b * c, 2.0 * c * a])
                } else {
                    let row = |x: f64| -> Vec<f64> {
                        let n = self.degree;
                        (0..=n).map(|k| BINOMIAL[n][k] as f64 * x.powi(k as i32) * (1.0 - x).powi((n - k) as i32)).collect()
                    };
                    let (along, across) = (row(s), row(t));
                    let weights: Vec<f64> = across.iter().flat_map(|y| along.iter().map(move |x| x * y)).collect();
                    size(&weights)
                };
            }
        }
        total
    }
}

/// Flat triangles through all nodes, turning as the element does
pub(crate) fn pieces(flat: &Flat) -> Vec<[u32; 3]> {
    cut(flat.corners(), flat.middles())
}

/// The same for corners and the nodes in the middle of the sides, if there are any
pub(crate) fn cut(corners: &[u32], middles: &[u32]) -> Vec<[u32; 3]> {
    let places: &[[usize; 3]] = match (corners.len(), middles.is_empty()) {
        (3, true) => &[[0, 1, 2]],
        (3, false) => &[[0, 3, 5], [3, 1, 4], [5, 4, 2], [3, 4, 5]],
        (_, true) => &[[0, 1, 2], [0, 2, 3]],
        (_, false) => &[[0, 4, 7], [4, 1, 5], [5, 2, 6], [6, 3, 7], [4, 5, 6], [4, 6, 7]],
    };
    let node = |k: usize| if k < corners.len() { corners[k] } else { middles[k - corners.len()] };
    places.iter().map(|triangle| triangle.map(node)).collect()
}

/// Whether the flat triangles are within 90 degrees of a direction as well
pub(crate) fn are_pieces_along(file: &File, flat: &Flat, direction: Wide) -> bool {
    pieces(flat).into_iter().all(|triangle| {
        let [a, b, c] = triangle.map(|node| steps(file, node));
        is_alike(cross(less(b, a), less(c, a)), direction)
    })
}
