//! Shows that two curved triangles meet only in what they share. `docs/algorithms/curved-tets.md` has the method.
//!
//! A direction is looked for in floating point. It counts only if exact integers agree.

type Steps = [i64; 3];
type Vector = [f64; 3];

/// A curved triangle by its control points: the corners a, b and c, then those of the sides ab, bc and ca. The first set is for
/// straight sides and the second for the curved ones.
#[derive(Clone, Copy)]
pub(crate) struct Bezier {
    pub points: [[Steps; 6]; 2],
}

/// The place of the control point for each two corners
const BETWEEN: [[usize; 3]; 3] = [[0, 3, 5], [3, 1, 4], [5, 4, 2]];

/// How often a triangle is cut in four at most. The numbers grow by a factor of 4 each time and still fit.
const DEEPEST: u32 = 6;
/// How many pairs of parts to look at before giving up
const BUDGET: usize = 4000;
/// Steps towards a direction
const TRIES: usize = 40;

/// The distance of `w` from `v` along a shared edge, in parts that can be halved
const WHOLE: u32 = 1 << 16;

/// A part of a facet, with its corners' places along what the two facets share
#[derive(Clone, Copy)]
struct Part {
    shape: Bezier,
    marks: [Option<u32>; 3],
}

impl Bezier {
    /// The four parts between the middles, four times as large. The corners of a part are, by the numbers of the control points
    /// that they lie at: (a, ab, ca), (ab, b, bc), (ca, bc, c), (ab, bc, ca).
    fn cut(&self) -> [Bezier; 4] {
        let mut parts = [Bezier { points: [[[0; 3]; 6]; 2] }; 4];
        for (time, points) in self.points.iter().enumerate() {
            let mix = |weights: [(usize, i64); 4]| [0, 1, 2].map(|x| weights.iter().map(|&(k, weight)| weight * points[k][x]).sum::<i64>());
            let whole = |k| mix([(k, 4), (k, 0), (k, 0), (k, 0)]);
            let [a, b, c] = [0, 1, 2].map(whole);
            // On the triangle, in the middle of each side
            let middle = |p, side, q| mix([(p, 1), (side, 2), (q, 1), (p, 0)]);
            let [ab, bc, ca] = [middle(0, 3, 1), middle(1, 4, 2), middle(2, 5, 0)];
            let half = |corner, side| mix([(corner, 2), (side, 2), (corner, 0), (corner, 0)]);
            // Between the middles of the two sides at a corner
            let across = |corner| mix([(corner, 1), (3, 1), (4, 1), (5, 1)]);
            let [at_a, at_b, at_c] = [0, 1, 2].map(across);
            parts[0].points[time] = [a, ab, ca, half(0, 3), at_a, half(0, 5)];
            parts[1].points[time] = [ab, b, bc, half(1, 3), half(1, 4), at_b];
            parts[2].points[time] = [ca, bc, c, at_c, half(2, 4), half(2, 5)];
            parts[3].points[time] = [ab, bc, ca, at_b, at_c, at_a];
        }
        parts
    }
}

impl Part {
    fn cut(&self) -> [Part; 4] {
        let [a, b, c] = self.marks;
        let half = |one: Option<u32>, other: Option<u32>| Some((one? + other?) / 2);
        let (ab, bc, ca) = (half(a, b), half(b, c), half(c, a));
        let marks = [[a, ab, ca], [ab, b, bc], [ca, bc, c], [ab, bc, ca]];
        let shapes = self.shape.cut();
        [0, 1, 2, 3].map(|k| Part { shape: shapes[k], marks: marks[k] })
    }
}

/// Two parts whose corners have names, where equal names mean the same point
fn pair([one, other]: [&Bezier; 2], names: [[u32; 3]; 2]) -> [Part; 2] {
    let mut shared: Vec<u32> = names[0].iter().copied().filter(|name| names[1].contains(name)).collect();
    shared.sort_unstable();
    let mark = |name: u32| shared.iter().position(|&other| other == name).map(|place| place as u32 * WHOLE);
    [Part { shape: *one, marks: names[0].map(mark) }, Part { shape: *other, marks: names[1].map(mark) }]
}

/// Scratch space, since there are millions of pairs
#[derive(Default)]
pub(crate) struct Search {
    ways: Vec<Steps>,
    units: Vec<Vector>,
    open: Vec<[Part; 2]>,
}

fn less(a: Steps, b: Steps) -> Steps {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn float(a: Steps) -> Vector {
    a.map(|at| at as f64)
}

fn dot(a: Vector, b: Vector) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: Vector, b: Vector) -> Vector {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn along(a: Vector, by: f64, b: Vector) -> Vector {
    [a[0] + by * b[0], a[1] + by * b[1], a[2] + by * b[2]]
}

fn unit(a: Vector) -> Option<Vector> {
    let size = dot(a, a).sqrt();
    if size > 0.0 { Some(a.map(|at| at / size)) } else { None }
}

/// The direction in integers of up to 2^20
fn rounded(a: Vector) -> Option<Steps> {
    let most = a.iter().fold(0.0f64, |most, at| most.max(at.abs()));
    if most > 0.0 && most.is_finite() { Some(a.map(|at| (at / most * 1048576.0).round() as i64)) } else { None }
}

fn exact_dot(a: Steps, b: Steps) -> i128 {
    (0..3).map(|k| a[k] as i128 * b[k] as i128).sum()
}

impl Search {
    /// Whether a facet doesn't cross itself
    pub fn is_one_to_one(&mut self, facet: &Bezier) -> bool {
        let mut open = vec![(*facet, 0)];
        while let Some((shape, depth)) = open.pop() {
            if turns(&[(&shape, [0, 1, 2])]) {
                continue;
            }
            if depth == DEEPEST {
                return false;
            }
            // The corners of the parts, named by the control points at them
            let names = [[0, 3, 5], [3, 1, 4], [5, 4, 2], [3, 4, 5]];
            let parts = shape.cut();
            for one in 0..4 {
                for other in 0..one {
                    if !self.are_apart([&parts[one], &parts[other]], [names[one], names[other]]) {
                        return false;
                    }
                }
                open.push((parts[one], depth + 1));
            }
        }
        true
    }

    /// Whether two triangles meet only in the corners whose names they share, and in the side between two such corners
    pub fn are_apart(&mut self, shapes: [&Bezier; 2], names: [[u32; 3]; 2]) -> bool {
        self.open.clear();
        self.open.push(pair(shapes, names));
        let deepest = 4usize.pow(DEEPEST);
        let mut size = 1;
        let mut looked = 0;
        // Breadth first, so that the size of the parts is known
        while !self.open.is_empty() {
            let mut next = Vec::new();
            for number in 0..self.open.len() {
                let [one, other] = self.open[number];
                looked += 1;
                if self.is_shown_apart(&one, &other) {
                    continue;
                }
                if looked + next.len() > BUDGET || size == deepest {
                    return false;
                }
                let others = other.cut();
                for part in one.cut() {
                    next.extend(others.iter().map(|&beside| [part, beside]));
                }
            }
            self.open = next;
            size *= 4;
        }
        true
    }

    fn is_shown_apart(&mut self, one: &Part, other: &Part) -> bool {
        let mut shared = [(0, 0); 3];
        let mut count = 0;
        for (i, mark) in one.marks.iter().enumerate() {
            for (j, beside) in other.marks.iter().enumerate() {
                if mark.is_some() && mark == beside {
                    shared[count] = (i, j);
                    count += 1;
                }
            }
        }
        match count {
            0 => is_beside(&one.shape, &other.shape) || self.has_side(one, other, None),
            1 => self.has_side(one, other, Some(shared[0])),
            2 => {
                let [(p, r), (q, s), _] = shared;
                // The third corner of each
                turns(&[(&one.shape, [p, q, 3 - p - q]), (&other.shape, [r, s, 3 - r - s])])
            }
            _ => false,
        }
    }

    /// Whether some direction has a positive product with every way that has to go forward
    fn has_side(&mut self, one: &Part, other: &Part, shared: Option<(usize, usize)>) -> bool {
        self.ways.clear();
        for time in 0..2 {
            let (from, to) = (&other.shape.points[time], &one.shape.points[time]);
            match shared {
                None => self.ways.extend(to.iter().flat_map(|&p| from.iter().map(move |&q| less(p, q)))),
                Some((i, j)) => {
                    self.ways.extend((0..6).filter(|&k| k != i).map(|k| less(to[k], to[i])));
                    self.ways.extend((0..6).filter(|&k| k != j).map(|k| less(from[j], from[k])));
                }
            }
        }
        self.units.clear();
        for &way in &self.ways {
            let Some(unit) = unit(float(way)) else { return false };
            self.units.push(unit);
        }
        // Towards the point of their hull that is nearest to 0: with each step, the one that is furthest behind joins the few
        // that the last point lies between.
        let mut at = [0.0; 3];
        for &unit in &self.units {
            at = along(at, 1.0 / self.units.len() as f64, unit);
        }
        let mut corners: Vec<Vector> = Vec::with_capacity(4);
        for _ in 0..TRIES {
            let (mut least, mut worst) = (f64::INFINITY, [0.0; 3]);
            for &unit in &self.units {
                let product = dot(at, unit);
                if product < least {
                    (least, worst) = (product, unit);
                }
            }
            if least > 0.0 && rounded(at).is_some_and(|n| self.ways.iter().all(|&way| exact_dot(n, way) > 0)) {
                return true;
            }
            if corners.contains(&worst) || corners.len() == 4 {
                return false;
            }
            corners.push(worst);
            at = nearest(&mut corners);
            if dot(at, at) < 1e-20 {
                return false;
            }
        }
        false
    }
}

/// The point nearest to 0 between up to four points. Only those that it lies between are kept.
fn nearest(corners: &mut Vec<Vector>) -> Vector {
    let mut best = (f64::INFINITY, [0.0; 3], 0u32);
    let mut look = |at: Vector, set: u32| {
        let size = dot(at, at);
        if size < best.0 {
            best = (size, at, set);
        }
    };
    let count = corners.len();
    for i in 0..count {
        look(corners[i], 1 << i);
        for j in 0..i {
            let side = along(corners[j], -1.0, corners[i]);
            let part = -dot(corners[i], side) / dot(side, side);
            if part > 0.0 && part < 1.0 {
                look(along(corners[i], part, side), 1 << i | 1 << j);
            }
            for k in 0..j {
                let [p, q, r] = [corners[i], corners[j], corners[k]];
                let normal = cross(along(q, -1.0, p), along(r, -1.0, p));
                let size = dot(normal, normal);
                let foot = normal.map(|n| n * dot(normal, p) / size);
                // On the inner side of all three sides. If they are on one line, this is false.
                let is_within = [(p, q), (q, r), (r, p)]
                    .iter()
                    .all(|&(from, to)| dot(cross(along(to, -1.0, from), along(foot, -1.0, from)), normal) > 0.0);
                if is_within {
                    look(foot, 1 << i | 1 << j | 1 << k);
                }
            }
        }
    }
    let mut number = 0;
    corners.retain(|_| {
        number += 1;
        best.2 >> (number - 1) & 1 == 1
    });
    best.1
}

/// Whether a plane across one of the axes separates them, which is quick to see
fn is_beside(one: &Bezier, other: &Bezier) -> bool {
    let range = |points: &[Steps; 6], k: usize| {
        points.iter().fold((i64::MAX, i64::MIN), |(low, high), at| (low.min(at[k]), high.max(at[k])))
    };
    (0..3).any(|k| {
        let [(a, b), (c, d)] = [0, 1].map(|time| range(&one.points[time], k));
        let [(e, f), (g, h)] = [0, 1].map(|time| range(&other.points[time], k));
        (b < e && d < g) || (f < a && h < c)
    })
}

/// Whether one triangle, or two that share the side between their first two corners, are one to one. The numbers say which corners
/// are v, w and the third. The second one lies on the other side of the edge.
fn turns(all: &[(&Bezier, [usize; 3])]) -> bool {
    // The derivative at each corner, along the edge and across it
    let mut ways = [([0i64; 3], [0i64; 3]); 12];
    let mut count = 0;
    for (number, (shape, [v, w, third])) in all.iter().enumerate() {
        let side = if number == 0 { 1 } else { -1 };
        for points in &shape.points {
            for k in [*v, *w, *third] {
                let at = |j: usize| points[BETWEEN[k][j]];
                let forward = less(at(*w), at(*v));
                let across = [0, 1, 2].map(|x| side * (2 * at(*third)[x] - at(*v)[x] - at(*w)[x]));
                ways[count] = (forward, across);
                count += 1;
            }
        }
    }
    let ways = &ways[..count];
    let sum = |all: &mut dyn Iterator<Item = Steps>| all.fold([0.0; 3], |sum, way| along(sum, 1.0, float(way)));
    let Some(edge) = unit(sum(&mut ways.iter().map(|way| way.0))) else { return false };
    let edge_length = ways.iter().map(|way| dot(float(way.0), edge)).sum::<f64>() / count as f64;
    // Across the edge, between the two
    let mut across = [0.0; 3];
    for half in ways.chunks(6) {
        let mean = sum(&mut half.iter().map(|way| way.1));
        let Some(way) = unit(along(mean, -dot(mean, edge), edge)) else { return false };
        across = along(across, 1.0, way);
    }
    let Some(across) = unit(across) else { return false };
    let mean = sum(&mut ways.iter().map(|way| way.1)).map(|at| at / count as f64);
    let (slant, width) = (dot(mean, edge), dot(mean, across));
    if !(edge_length > 0.0 && width > 0.0) {
        return false;
    }
    // The rows of a matrix that takes the mean derivative to the identity
    let first = along(edge, -slant / width, across).map(|at| at / edge_length);
    let second = across.map(|at| at / width);
    // What it makes of each derivative: its diagonal, and what is beside that in the first row and in the second one
    let mut made = [[0.0; 4]; 12];
    for (made, &(forward, across)) in made.iter_mut().zip(ways) {
        let (forward, across) = (float(forward), float(across));
        *made = [dot(first, forward), dot(second, across), dot(first, across), dot(second, forward)];
    }
    WEIGHTS.into_iter().any(|weight| {
        let is_near = made[..count].iter().all(|&[a, b, c, d]| a > 0.0 && b > 0.0 && 4.1 * weight * a * b > (weight * c + d).powi(2));
        if !is_near {
            return false;
        }
        let first = first.map(|at| at * weight);
        let most = first.iter().chain(&second).fold(0.0f64, |most, at| most.max(at.abs()));
        let row = |way: Vector| way.map(|at| (at / most * FINE).round() as i64);
        let (first, second) = (row(first), row(second));
        ways.iter().all(|&(forward, across)| {
            is_positive(
                exact_dot(first, forward),
                exact_dot(second, across),
                exact_dot(first, across) + exact_dot(second, forward),
            )
        })
    })
}

/// How much the row for the direction along the edge counts. Needles lean by many times their height, and need little of it.
const WEIGHTS: [f64; 10] = [1.0, 0.3, 0.1, 0.03, 0.01, 1e-3, 1e-4, 1e-5, 1e-6, 1e-7];

/// Rows of a matrix are rounded to parts of this, 2^45. The derivatives are below 2^53, so the products fit with room.
const FINE: f64 = 35184372088832.0;

/// Whether the symmetric matrix with `a` and `b` on its diagonal and half of `c` beside it is positive definite. If the numbers
/// are large, it may say no for a matrix that barely is.
fn is_positive(a: i128, b: i128, c: i128) -> bool {
    if a <= 0 || b <= 0 {
        return false;
    }
    // Rounded so that the products fit, and never in favour of yes
    let bits = 128 - a.max(b).max(c.abs()).leading_zeros();
    let shift = bits.saturating_sub(60);
    let (a, b, c) = (a >> shift, b >> shift, (c.abs() >> shift) + if shift > 0 { 1 } else { 0 });
    4 * a * b > c * c
}
