//! Takes values at some nodes to all others: an affine function that fits best, and what it leaves, evened out over neighbours

use std::collections::BTreeMap;

use geom_api::vector::{Vector, add, between, cross, distance, dot, length, scale, sub, unit};

/// Directions in which the known nodes reach less than this part of their longest extent, squared, don't count for the affine function.
const FLAT: f64 = 1e-2;

/// How far what is left may be from even, as a part of the largest value
const EVEN: f64 = 1e-10;

/// Up to this much change for each step along the surface, places keep their order wherever the change leads.
const STEEP: f64 = 0.3;
/// Where it is more, the fourth power of the steepness is made least in place of its square, so that it evens out. In each of
/// some rounds, the draw between neighbours follows it by this power. With twice as much it would swing and never settle.
const FOLLOW: f64 = 1.0 / 3.0;
const ROUNDS: usize = 8;

/// Pairs of neighbours, the lower number first, with how much they draw each other: the width of the strip between them for its length, as finite
/// volumes have it. So values that grow evenly over the surface stay even where small cells lie beside large ones.
pub type Sides = BTreeMap<[usize; 2], f64>;

/// The sides of cells, which are given by the numbers of their nodes
pub fn sides_of(places: &[Vector], cells: impl Iterator<Item = Vec<usize>>) -> Sides {
    let mut sides = Sides::new();
    for cell in cells {
        let middle = scale(cell.iter().fold([0.0; 3], |sum, &node| add(sum, places[node])), 1.0 / cell.len() as f64);
        for k in 0..cell.len() {
            let (a, b) = (cell[k], cell[(k + 1) % cell.len()]);
            let long = distance(places[a], places[b]);
            let wide = distance(between(places[a], places[b], 0.5), middle);
            // Crooked cells may have hardly any width there, but no node may be left alone.
            *sides.entry([a.min(b), a.max(b)]).or_insert(0.0) += if long > 0.0 { (wide / long).clamp(1e-2, 1e2) } else { 1e2 };
        }
    }
    sides
}

/// The neighbours of each node, with how much they draw it
type Near = Vec<Vec<(usize, f64)>>;

pub struct Spread {
    places: Vec<Vector>,
    known: Vec<usize>,
    /// The others, and for each node its number among them
    free: Vec<usize>,
    order: Vec<Option<usize>>,
    near: Near,
    middle: Vector,
    /// The pseudoinverse of the known places' covariance
    inverse: [Vector; 3],
    /// If the known places lie about in a plane, its normal
    normal: Option<Vector>,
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
    pub fn new(places: Vec<Vector>, is_known: &[bool], sides: &Sides) -> Spread {
        let known: Vec<usize> = (0..places.len()).filter(|&node| is_known[node]).collect();
        let free: Vec<usize> = (0..places.len()).filter(|&node| !is_known[node]).collect();
        let mut order = vec![None; places.len()];
        free.iter().enumerate().for_each(|(k, &node)| order[node] = Some(k));
        let mut near = vec![Vec::new(); places.len()];
        for (&[a, b], &weight) in sides {
            near[a].push((b, weight));
            near[b].push((a, weight));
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
        let [flat, rest] = [true, false].map(|is_flat| axes.iter().copied().filter(|axis| (axis.0 <= FLAT * most) == is_flat).collect::<Vec<(f64, Vector)>>());
        let normal = if let [(_, normal)] = flat[..] { Some(normal) } else { None };
        let mut inverse = [[0.0; 3]; 3];
        for (value, axis) in rest {
            for (row, x) in inverse.iter_mut().zip(axis) {
                *row = add(*row, scale(axis, x / value));
            }
        }
        Spread { places, known, free, order, near, middle, inverse, normal }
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

    /// The middle of the known nodes and the normal of the plane that they are in, if they are in one
    pub fn plane(&self) -> Option<(Vector, Vector)> {
        Some((self.middle, self.normal?))
    }

    /// The affine function that takes the known nodes to some places best. If they lie in a plane, what is off it stays as far off it as things grow in it,
    /// or `part` times as far.
    pub fn moved(&self, places: &[Vector], part: f64) -> impl Fn(Vector) -> Vector + use<> {
        let affine = self.affine(places);
        let (middle, normal) = (self.middle, self.normal);
        let off = normal.map_or([0.0; 3], |normal| {
            let any = if normal[0].abs() < 0.6 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
            let one = unit(cross(any, normal)).expect("they aren't parallel");
            let start = affine(middle);
            let [a, b] = [one, cross(normal, one)].map(|way| sub(affine(add(middle, way)), start));
            let across = cross(a, b);
            let size = length(across);
            if size > 0.0 { scale(across, 1.0 / size.sqrt()) } else { [0.0; 3] }
        });
        move |place| add(affine(place), scale(off, normal.map_or(0.0, |normal| part * dot(normal, sub(place, middle)))))
    }

    /// Fills in the values at all nodes that aren't known. `noise` is what doesn't count beside them. The first three are lengths, and they change no
    /// more steeply than they need to.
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
        self.even_all(&self.near, &mut rest, EVEN * most);
        let steep = |rest: &Values<N>, a: usize, b: usize| {
            let far = distance(self.places[a], self.places[b]);
            let by = (0..N.min(3)).map(|k| (rest[a][k] - rest[b][k]).powi(2)).sum::<f64>().sqrt();
            if far > 0.0 { by / far } else { 0.0 }
        };
        let most_steep = |rest: &Values<N>| self.free.iter().flat_map(|&a| self.near[a].iter().map(move |&(b, _)| (a, b))).fold(0.0f64, |most, (a, b)| most.max(steep(rest, a, b)));
        let is_steep = most_steep(&rest) > STEEP;
        for &node in &self.free {
            for k in 0..N {
                values[node][k] += rest[node][k];
            }
        }
        if !is_steep {
            return;
        }
        // From here on with the affine part, since what is on top of it may add to it.
        let mut near = self.near.clone();
        let whole = most_steep(values);
        for _ in 0..ROUNDS {
            for (a, own) in near.iter_mut().enumerate() {
                for (other, first) in own.iter_mut().zip(&self.near[a]) {
                    // Where hardly anything changes, neighbours still draw a little.
                    let wanted = first.1 * (steep(values, a, other.0) / whole).powi(2).max(1e-4);
                    other.1 = other.1.powf(1.0 - FOLLOW) * wanted.powf(FOLLOW);
                }
            }
            self.even_all(&near, values, EVEN * most);
        }
    }

    /// Makes each free value the weighted mean of its neighbours', beginning at what it is.
    fn even_all<const N: usize>(&self, near: &Near, values: &mut Values<N>, close: f64) {
        let weights: Vec<f64> = near.iter().map(|near| near.iter().map(|other| other.1).sum()).collect();
        for k in 0..N {
            let own = self.even(near, &weights, &values.iter().map(|values| values[k]).collect::<Vec<f64>>(), close);
            for (&node, value) in self.free.iter().zip(own) {
                values[node][k] = value;
            }
        }
    }

    /// The free values, by conjugate gradients
    fn even(&self, near: &Near, weights: &[f64], values: &[f64], close: f64) -> Vec<f64> {
        let count = self.free.len();
        // Each node's weights times itself, less what its neighbours have
        let times = |x: &[f64]| -> Vec<f64> {
            self.free.iter().enumerate().map(|(k, &node)| {
                let others: f64 = near[node].iter().filter_map(|&(other, weight)| Some(weight * x[self.order[other]?])).sum();
                weights[node] * x[k] - others
            }).collect()
        };
        let product = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(a, b)| a * b).sum::<f64>();
        // How far each one is from the mean, times its weights
        let mut rest: Vec<f64> = self.free.iter()
            .map(|&node| near[node].iter().map(|&(other, weight)| weight * values[other]).sum::<f64>() - weights[node] * values[node])
            .collect();
        let mut x: Vec<f64> = self.free.iter().map(|&node| values[node]).collect();
        let close: Vec<f64> = self.free.iter().map(|&node| close * weights[node].min(1.0)).collect();
        let weigh = |rest: &[f64]| -> Vec<f64> { rest.iter().zip(&self.free).map(|(rest, &node)| rest / weights[node]).collect() };
        let mut ahead = weigh(&rest);
        let mut way = ahead.clone();
        let mut size = product(&rest, &ahead);
        for _ in 0..4 * count + 50 {
            if rest.iter().zip(&close).all(|(rest, close)| rest.abs() <= *close) {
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
