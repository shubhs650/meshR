//! Takes values at some nodes to all others: an affine function that fits best, and what it leaves, evened out over neighbours

use std::collections::BTreeSet;

use geom_api::vector::{Vector, add, dot, scale, sub};

/// Directions in which the known nodes reach less than this part of their longest extent, squared, don't count for the affine function.
const FLAT: f64 = 1e-2;

/// How far what is left may be from even, as a part of the largest value
const EVEN: f64 = 1e-10;

pub struct Spread {
    places: Vec<Vector>,
    known: Vec<usize>,
    /// The others, and for each node its number among them
    free: Vec<usize>,
    order: Vec<Option<usize>>,
    near: Vec<Vec<usize>>,
    middle: Vector,
    /// The pseudoinverse of the known places' covariance
    inverse: [Vector; 3],
}

/// The eigenvalues and eigenvectors of a symmetric matrix, by Jacobi's rotations
fn eigen(mut a: [Vector; 3]) -> [(f64, Vector); 3] {
    let mut v = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    for _ in 0..30 {
        for (p, q) in [(0, 1), (0, 2), (1, 2)] {
            if a[p][q] == 0.0 {
                continue;
            }
            let theta = (a[q][q] - a[p][p]) / (2.0 * a[p][q]);
            let t = if theta >= 0.0 { 1.0 } else { -1.0 } / (theta.abs() + (theta * theta + 1.0).sqrt());
            let c = 1.0 / (t * t + 1.0).sqrt();
            let s = t * c;
            for row in &mut a {
                (row[p], row[q]) = (c * row[p] - s * row[q], s * row[p] + c * row[q]);
            }
            for k in 0..3 {
                (a[p][k], a[q][k]) = (c * a[p][k] - s * a[q][k], s * a[p][k] + c * a[q][k]);
            }
            for row in &mut v {
                (row[p], row[q]) = (c * row[p] - s * row[q], s * row[p] + c * row[q]);
            }
        }
    }
    [0, 1, 2].map(|k| (a[k][k], [v[0][k], v[1][k], v[2][k]]))
}

/// The values of one thing at each node
pub type Values<const N: usize> = Vec<[f64; N]>;

impl Spread {
    /// `sides` are pairs of neighbours.
    pub fn new(places: Vec<Vector>, is_known: &[bool], sides: &BTreeSet<[usize; 2]>) -> Spread {
        let known: Vec<usize> = (0..places.len()).filter(|&node| is_known[node]).collect();
        let free: Vec<usize> = (0..places.len()).filter(|&node| !is_known[node]).collect();
        let mut order = vec![None; places.len()];
        free.iter().enumerate().for_each(|(k, &node)| order[node] = Some(k));
        let mut near = vec![Vec::new(); places.len()];
        for &[a, b] in sides {
            near[a].push(b);
            near[b].push(a);
        }
        let middle = scale(known.iter().fold([0.0; 3], |sum, &node| add(sum, places[node])), 1.0 / known.len().max(1) as f64);
        let mut spread = [[0.0; 3]; 3];
        for &node in &known {
            let from = sub(places[node], middle);
            for (row, x) in spread.iter_mut().zip(from) {
                *row = add(*row, scale(from, x));
            }
        }
        let axes = eigen(spread);
        let most = axes.iter().fold(0.0f64, |most, axis| most.max(axis.0));
        let mut inverse = [[0.0; 3]; 3];
        for (value, axis) in axes.into_iter().filter(|axis| axis.0 > FLAT * most) {
            for (row, x) in inverse.iter_mut().zip(axis) {
                *row = add(*row, scale(axis, x / value));
            }
        }
        Spread { places, known, free, order, near, middle, inverse }
    }

    /// The affine function that fits some values at the known nodes best, for any place
    pub fn affine<const N: usize>(&self, values: &[[f64; N]]) -> impl Fn(Vector) -> [f64; N] + use<N> {
        let count = self.known.len().max(1) as f64;
        let mut mean = [0.0; N];
        for &node in &self.known {
            for k in 0..N {
                mean[k] += values[node][k] / count;
            }
        }
        let mut slopes = [[0.0; 3]; N];
        for &node in &self.known {
            let from = sub(self.places[node], self.middle);
            for k in 0..N {
                slopes[k] = add(slopes[k], scale(from, values[node][k] - mean[k]));
            }
        }
        let (inverse, middle) = (self.inverse, self.middle);
        let slopes = slopes.map(|slope| [dot(inverse[0], slope), dot(inverse[1], slope), dot(inverse[2], slope)]);
        move |place| {
            let from = sub(place, middle);
            let mut value = mean;
            for k in 0..N {
                value[k] += dot(slopes[k], from);
            }
            value
        }
    }

    /// Fills in the values at all nodes that aren't known. `noise` is what doesn't count beside them.
    pub fn over<const N: usize>(&self, values: &mut Values<N>, noise: f64) {
        if self.known.is_empty() || self.free.is_empty() {
            return;
        }
        let affine = self.affine(values);
        for &node in &self.free {
            values[node] = affine(self.places[node]);
        }
        let mut rest = vec![[0.0; N]; self.places.len()];
        let mut most = 0.0f64;
        for &node in &self.known {
            let fits = affine(self.places[node]);
            for k in 0..N {
                rest[node][k] = values[node][k] - fits[k];
                most = most.max(rest[node][k].abs());
            }
        }
        if most <= noise {
            return;
        }
        for k in 0..N {
            let own = self.even(&rest.iter().map(|rest| rest[k]).collect::<Vec<f64>>(), EVEN * most);
            for (&node, value) in self.free.iter().zip(own) {
                values[node][k] += value;
            }
        }
    }

    /// Makes each free value the mean of its neighbours', by conjugate gradients.
    fn even(&self, known: &[f64], close: f64) -> Vec<f64> {
        let count = self.free.len();
        // Each node's number of neighbours times itself, less what they have
        let times = |x: &[f64]| -> Vec<f64> {
            self.free.iter().enumerate().map(|(k, &node)| {
                let others: f64 = self.near[node].iter().filter_map(|&other| self.order[other]).map(|other| x[other]).sum();
                self.near[node].len() as f64 * x[k] - others
            }).collect()
        };
        let product = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(a, b)| a * b).sum::<f64>();
        let mut rest: Vec<f64> = self.free.iter()
            .map(|&node| self.near[node].iter().filter(|&&other| self.order[other].is_none()).map(|&other| known[other]).sum())
            .collect();
        let mut x = vec![0.0; count];
        let weigh = |rest: &[f64]| -> Vec<f64> { rest.iter().zip(&self.free).map(|(rest, &node)| rest / self.near[node].len().max(1) as f64).collect() };
        let mut ahead = weigh(&rest);
        let mut way = ahead.clone();
        let mut size = product(&rest, &ahead);
        for _ in 0..4 * count + 50 {
            if rest.iter().all(|rest| rest.abs() <= close) {
                break;
            }
            let moved = times(&way);
            let step = size / product(&way, &moved);
            for k in 0..count {
                x[k] += step * way[k];
                rest[k] -= step * moved[k];
            }
            ahead = weigh(&rest);
            let next = product(&rest, &ahead);
            for k in 0..count {
                way[k] = ahead[k] + next / size * way[k];
            }
            size = next;
        }
        x
    }
}
