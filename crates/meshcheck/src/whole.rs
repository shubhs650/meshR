//! The sign of an element's determinant in all of it. `docs/algorithms/hex-check.md` has the method.
//!
//! A map is a polynomial in groups of coordinates that add up to 1 in each group: two for each direction of a hexahedron, and three in the
//! triangle of a wedge. Its control points are named by how often they have each coordinate.

type Vector = [f64; 3];

/// How often each coordinate counts
type Key = [u8; 6];

/// A shape of first or second order
pub(crate) struct Form {
    /// Each control point as a sum of nodes
    controls: Vec<Vec<(usize, f64)>>,
    /// The derivatives in three directions: two control points that each of their own lies between, and how often it counts
    ways: [Vec<(usize, usize, f64)>; 3],
    /// Which products of the first two add to which number of their product, and which of that with the third to the determinant
    cross: Vec<(usize, usize, usize)>,
    dot: Vec<(usize, usize, usize)>,
    crossed: usize,
    /// How often each coefficient counts
    over: Vec<f64>,
    /// The coefficients at the corners, with the corner's place among the nodes
    corners: Vec<(usize, usize)>,
    /// The control points of each part, if the element is cut in two along each edge, as sums of those of the whole
    parts: Vec<Vec<Vec<(usize, f64)>>>,
    /// The volume as a part of the mean coefficient
    share: f64,
}

/// What is known of an element's determinant
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Sign {
    /// Positive everywhere, with the least and the mean coefficient, and whether the element had to be cut to show it
    Positive { least: f64, mean: f64, is_cut: bool },
    /// Not positive at a corner, by its place among the nodes
    AtCorner(usize),
    /// Not positive at a point inside of an edge, a face or the element
    Inside,
    Unknown,
}

/// Rounding is off by less than a tenth of this, as a part of the largest product that the derivatives can have.
const ROUNDING: f64 = 1e-12;

/// How often an element is cut in eight before giving up
const DEEPEST: usize = 3;

const HEX: [[usize; 2]; 3] = [[0, 2], [2, 4], [4, 6]];
const WEDGE: [[usize; 2]; 2] = [[0, 3], [3, 5]];

/// The coordinate that is 1 at each corner, in each group
const HEX_CORNERS: [&[usize]; 8] = [&[0, 2, 4], &[1, 2, 4], &[1, 3, 4], &[0, 3, 4], &[0, 2, 5], &[1, 2, 5], &[1, 3, 5], &[0, 3, 5]];
const WEDGE_CORNERS: [&[usize]; 6] = [&[0, 3], &[1, 3], &[2, 3], &[0, 4], &[1, 4], &[2, 4]];

/// The directions of the derivatives, from one coordinate to another. They are right-handed.
const HEX_WAYS: [[usize; 2]; 3] = [[0, 1], [2, 3], [4, 5]];
const WEDGE_WAYS: [[usize; 2]; 3] = [[0, 1], [0, 2], [3, 4]];

/// The corners of each edge, in the order of the nodes in their middles
pub(crate) const HEX_EDGES: [[usize; 2]; 12] = [[0, 1], [1, 2], [2, 3], [3, 0], [4, 5], [5, 6], [6, 7], [7, 4], [0, 4], [1, 5], [2, 6], [3, 7]];
pub(crate) const WEDGE_EDGES: [[usize; 2]; 9] = [[0, 1], [1, 2], [2, 0], [3, 4], [4, 5], [5, 3], [0, 3], [1, 4], [2, 5]];

fn factorial(n: u8) -> f64 {
    (1..=n).map(|k| k as f64).product()
}

/// All keys whose counts add up to the degree of each group
fn keys(groups: &[[usize; 2]], degrees: &[u8]) -> Vec<Key> {
    let mut all = vec![[0; 6]];
    for (&[start, end], &degree) in groups.iter().zip(degrees) {
        for _ in 0..degree {
            all = all.iter().flat_map(|key| (start..end).map(move |k| more(*key, k))).collect();
        }
    }
    all.sort_unstable();
    all.dedup();
    all
}

fn more(mut key: Key, k: usize) -> Key {
    key[k] += 1;
    key
}

fn sum(one: Key, other: Key) -> Key {
    [0, 1, 2, 3, 4, 5].map(|k: usize| one[k] + other[k])
}

/// How often a key counts in Bernstein's form
fn count(groups: &[[usize; 2]], key: &Key) -> f64 {
    groups.iter().map(|&[start, end]| {
        let own = &key[start..end];
        factorial(own.iter().sum()) / own.iter().map(|&n| factorial(n)).product::<f64>()
    }).product()
}

fn place(all: &[Key], key: Key) -> usize {
    all.binary_search(&key).expect("all keys of the degree are there")
}

/// Products of two polynomials: the places of both factors, and of the key to which each product adds
fn products(one: &[Key], other: &[Key], made: &[Key]) -> Vec<(usize, usize, usize)> {
    (0..one.len()).flat_map(|i| (0..other.len()).map(move |j| (i, j, place(made, sum(one[i], other[j]))))).collect()
}

/// The parts of a group of coordinates that is halved, by twice the coordinates of their corners
fn halves(size: usize) -> Vec<Vec<Vec<u8>>> {
    if size == 2 {
        return vec![vec![vec![2, 0], vec![1, 1]], vec![vec![1, 1], vec![0, 2]]];
    }
    vec![
        vec![vec![2, 0, 0], vec![1, 1, 0], vec![1, 0, 1]],
        vec![vec![1, 1, 0], vec![0, 2, 0], vec![0, 1, 1]],
        vec![vec![1, 0, 1], vec![0, 1, 1], vec![0, 0, 2]],
        vec![vec![1, 1, 0], vec![0, 1, 1], vec![1, 0, 1]],
    ]
}

impl Form {
    pub fn new(is_hex: bool, is_second_order: bool) -> Form {
        let degree = if is_second_order { 2 } else { 1 };
        let (groups, corners, edges, ways): (&'static [[usize; 2]], &[&[usize]], &[[usize; 2]], _) =
            if is_hex { (&HEX, &HEX_CORNERS, &HEX_EDGES, HEX_WAYS) } else { (&WEDGE, &WEDGE_CORNERS, &WEDGE_EDGES, WEDGE_WAYS) };
        let whole = vec![degree; groups.len()];
        let all = keys(groups, &whole);

        // The middles take part where all corners do that have only coordinates of the key: those of an edge, a face or the whole element.
        let control = |key: &Key| -> Vec<(usize, f64)> {
            let own: Vec<usize> = (0..corners.len()).filter(|&k| corners[k].iter().all(|&at| key[at] > 0)).collect();
            let (at_corner, between) = match own.len() {
                1 => (1.0, 0.0),
                2 => (-0.5, 2.0),
                4 => (-0.75, 1.0),
                _ => (-0.625, 0.5),
            };
            let middles = (0..edges.len()).filter(|&k| edges[k].iter().all(|end| own.contains(end))).map(|k| (corners.len() + k, between));
            own.iter().map(|&k| (k, at_corner)).chain(middles.filter(|_| own.len() > 1)).collect()
        };

        let group_of = |k: usize| groups.iter().position(|&[start, end]| start <= k && k < end).expect("each coordinate has a group");
        let less = |k: usize| {
            let mut degrees = whole.clone();
            degrees[group_of(k)] -= 1;
            degrees
        };
        let lower = ways.map(|way| keys(groups, &less(way[0])));
        let own_ways = [0, 1, 2].map(|k: usize| {
            let [from, to] = ways[k];
            lower[k].iter().map(|key| (place(&all, more(*key, from)), place(&all, more(*key, to)), count(groups, key))).collect::<Vec<_>>()
        });
        let add = |one: &[u8], other: &[u8]| -> Vec<u8> { one.iter().zip(other).map(|(a, b)| a + b).collect() };
        let twice = add(&less(ways[0][0]), &less(ways[1][0]));
        let (crossed, made) = (keys(groups, &twice), keys(groups, &add(&twice, &less(ways[2][0]))));

        // A corner has the whole degree in one coordinate of each group.
        let degree_of = |key: &Key, k: usize| key[groups[group_of(k)][0]..groups[group_of(k)][1]].iter().sum::<u8>();
        let at_corners = (0..corners.len()).map(|corner| {
            let is_there = |key: &Key| corners[corner].iter().all(|&k| key[k] == degree_of(key, k));
            (made.iter().position(is_there).expect("each corner has a coefficient"), corner)
        }).collect();

        // One choice of a part for each group
        let mut choices: Vec<Vec<Vec<Vec<u8>>>> = vec![Vec::new()];
        for &[start, end] in groups {
            choices = choices.iter().flat_map(|before| halves(end - start).into_iter().map(move |part| [before.clone(), vec![part]].concat())).collect();
        }
        let part = |choice: &Vec<Vec<Vec<u8>>>| -> Vec<Vec<(usize, f64)>> {
            all.iter().map(|key| {
                let mut sums: Vec<(Key, f64)> = vec![([0; 6], 1.0)];
                for (number, &[start, end]) in groups.iter().enumerate() {
                    for k in start..end {
                        for _ in 0..key[k] {
                            let corner = &choice[number][k - start];
                            let longer = |&(before, factor): &(Key, f64)| -> Vec<(Key, f64)> {
                                (start..end).filter(|&j| corner[j - start] > 0).map(|j| (more(before, j), factor * corner[j - start] as f64 / 2.0)).collect()
                            };
                            sums = sums.iter().flat_map(longer).collect();
                        }
                    }
                }
                sums.into_iter().map(|(key, factor)| (place(&all, key), factor)).collect()
            }).collect()
        };

        let factor = (degree as f64).powi(3);
        Form {
            controls: all.iter().map(control).collect(),
            ways: own_ways,
            cross: products(&lower[0], &lower[1], &crossed),
            dot: products(&crossed, &lower[2], &made),
            crossed: crossed.len(),
            over: made.iter().map(|key| count(groups, key)).collect(),
            corners: at_corners,
            parts: choices.iter().map(part).collect(),
            share: if groups.len() == 3 { factor } else { factor / 2.0 },
        }
    }

    /// Of the control points. The bound is on what rounding can do to them.
    fn coefficients(&self, points: &[Vector], made: &mut Vec<f64>) -> f64 {
        let mut most = 1.0;
        let ways = [0, 1, 2].map(|k: usize| {
            let mut longest = 0.0f64;
            let way: Vec<Vector> = self.ways[k].iter().map(|&(from, to, times)| {
                let by = [0, 1, 2].map(|x: usize| points[to][x] - points[from][x]);
                longest = longest.max(by.iter().map(|x| x * x).sum::<f64>());
                by.map(|x| x * times)
            }).collect();
            most *= longest.sqrt();
            way
        });
        let mut crossed = vec![[0.0; 3]; self.crossed];
        for &(i, j, at) in &self.cross {
            let ([a, b, c], [d, e, f]) = (ways[0][i], ways[1][j]);
            let sum = &mut crossed[at];
            sum[0] += b * f - c * e;
            sum[1] += c * d - a * f;
            sum[2] += a * e - b * d;
        }
        made.clear();
        made.resize(self.over.len(), 0.0);
        for &(i, j, at) in &self.dot {
            let ([a, b, c], [d, e, f]) = (crossed[i], ways[2][j]);
            made[at] += a * d + b * e + c * f;
        }
        made.iter_mut().zip(&self.over).for_each(|(sum, over)| *sum /= over);
        ROUNDING * most
    }

    /// The control points of an element whose nodes are given in steps from one of them
    pub fn points(&self, nodes: &[Vector]) -> Vec<Vector> {
        mix(&self.controls, nodes)
    }

    /// The sign of the determinant of an element with these control points, and its volume
    pub fn sign(&self, points: &[Vector]) -> (Sign, f64) {
        let mut made = Vec::with_capacity(self.over.len());
        let bound = self.coefficients(points, &mut made);
        let mean = made.iter().sum::<f64>() / made.len() as f64;
        let volume = mean * self.share;
        if let Some(&(_, corner)) = self.corners.iter().find(|corner| made[corner.0] <= bound) {
            return (Sign::AtCorner(corner), volume);
        }
        let mut least = made.iter().fold(f64::INFINITY, |least, &at| least.min(at));
        if least > bound {
            return (Sign::Positive { least, mean, is_cut: false }, volume);
        }
        least = f64::INFINITY;
        let mut open = vec![points.to_vec()];
        for round in 1..=DEEPEST {
            let mut next = Vec::new();
            for whole in &open {
                for part in &self.parts {
                    let points = mix(part, whole);
                    let bound = self.coefficients(&points, &mut made);
                    if self.corners.iter().any(|corner| made[corner.0] <= bound) {
                        return (Sign::Inside, volume);
                    }
                    let lowest = made.iter().fold(f64::INFINITY, |least, &at| least.min(at));
                    if lowest > bound {
                        // Each cut halves the derivatives in all three directions.
                        least = least.min(lowest * 8f64.powi(round as i32));
                    } else {
                        next.push(points);
                    }
                }
            }
            open = next;
            if open.is_empty() {
                return (Sign::Positive { least, mean, is_cut: true }, volume);
            }
        }
        (Sign::Unknown, volume)
    }
}

/// The sign of the determinant of a pyramid with these corners, the last one at its top, and its volume. Its map draws a bilinear base
/// together towards the top. So its determinant is that of the base and the way to the top, times the square of what is left of the base's
/// size, and that is what this is about.
pub(crate) fn pyramid(nodes: &[Vector]) -> (Sign, f64) {
    let less = |p: Vector, q: Vector| [p[0] - q[0], p[1] - q[1], p[2] - q[2]];
    let cross = |p: Vector, q: Vector| [p[1] * q[2] - p[2] * q[1], p[2] * q[0] - p[0] * q[2], p[0] * q[1] - p[1] * q[0]];
    let size = |p: Vector| (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
    let corner = |u: usize, v: usize| nodes[[[0, 3], [1, 2]][u][v]];
    let along = [0, 1].map(|v: usize| less(corner(1, v), corner(0, v)));
    let across = [0, 1].map(|u: usize| less(corner(u, 1), corner(u, 0)));
    let up = |u: usize, v: usize| less(nodes[4], corner(u, v));
    // The sums of products by how often each has the second end, in both directions
    let mut sums = [[0.0; 3]; 3];
    for i in 0..2 {
        for j in 0..2 {
            let normal = cross(along[j], across[i]);
            for u in 0..2 {
                for v in 0..2 {
                    let up = up(u, v);
                    sums[i + u][j + v] += normal[0] * up[0] + normal[1] * up[1] + normal[2] * up[2];
                }
            }
        }
    }
    let longest = |all: &[Vector]| all.iter().map(|&way| size(way)).fold(0.0, f64::max);
    let bound = ROUNDING * longest(&along) * longest(&across) * longest(&[up(0, 0), up(0, 1), up(1, 0), up(1, 1)]);
    let mut made = [0, 1, 2].map(|i: usize| [0, 1, 2].map(|j: usize| sums[i][j] / ([1.0, 2.0, 1.0][i] * [1.0, 2.0, 1.0][j])));
    let mean = made.iter().flatten().sum::<f64>() / 9.0;
    let volume = mean / 3.0;
    for (corner, [i, j]) in [[0, 0], [2, 0], [2, 2], [0, 2]].into_iter().enumerate() {
        if made[i][j] <= bound {
            return (Sign::AtCorner(corner), volume);
        }
    }
    let lowest = |of: &[[f64; 3]; 3]| of.iter().flatten().fold(f64::INFINITY, |least, &at| least.min(at));
    let mut least = lowest(&made);
    if least > bound {
        return (Sign::Positive { least, mean, is_cut: false }, volume);
    }
    // In four, as often as an element is cut in eight
    least = f64::INFINITY;
    let halves = |[a, b, c]: [f64; 3]| [[a, (a + b) / 2.0, (a + 2.0 * b + c) / 4.0], [(a + 2.0 * b + c) / 4.0, (b + c) / 2.0, c]];
    let turned = |of: [[f64; 3]; 3]| [0, 1, 2].map(|i: usize| [0, 1, 2].map(|j: usize| of[j][i]));
    let mut open = vec![made];
    for _ in 1..=DEEPEST {
        let mut next = Vec::new();
        for whole in open {
            let rows = whole.map(halves);
            for part in 0..4 {
                let columns = turned(rows.map(|row| row[part % 2])).map(halves);
                made = turned(columns.map(|column| column[part / 2]));
                if [made[0][0], made[0][2], made[2][0], made[2][2]].iter().any(|&at| at <= bound) {
                    return (Sign::Inside, volume);
                }
                if lowest(&made) > bound { least = least.min(lowest(&made)) } else { next.push(made) }
            }
        }
        open = next;
        if open.is_empty() {
            return (Sign::Positive { least, mean, is_cut: true }, volume);
        }
    }
    (Sign::Unknown, volume)
}

/// Sums of points
fn mix(sums: &[Vec<(usize, f64)>], points: &[Vector]) -> Vec<Vector> {
    let one = |sum: &Vec<(usize, f64)>| sum.iter().fold([0.0; 3], |at, &(k, by)| [0, 1, 2].map(|x: usize| at[x] + by * points[k][x]));
    sums.iter().map(one).collect()
}
