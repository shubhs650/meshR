//! Shows that two curved triangles meet only in what they share. `docs/algorithms/curved-tets.md` has the method.
//!
//! A direction is looked for in floating point. It counts only if exact integers agree.

use crate::curved::GAUSS;

type Steps = [i64; 3];
type Vector = [f64; 3];

/// A curved triangle by its control points: 6 for one of degree 2, and 10 for one of degree 3, in the order of `keys`. With two sets of them, it is
/// one that moves from the first to the second.
#[derive(Clone, Copy)]
pub(crate) struct Bezier<const T: usize, const N: usize> {
    pub points: [[Steps; N]; T],
}

/// How often each corner counts in each control point: the corners a, b and c, then what is between them, along ab, bc and ca, and the
/// middle
fn keys(count: usize) -> &'static [[u8; 3]] {
    const TWO: [[u8; 3]; 6] = [[2, 0, 0], [0, 2, 0], [0, 0, 2], [1, 1, 0], [0, 1, 1], [1, 0, 1]];
    const THREE: [[u8; 3]; 10] =
        [[3, 0, 0], [0, 3, 0], [0, 0, 3], [2, 1, 0], [1, 2, 0], [0, 2, 1], [0, 1, 2], [1, 0, 2], [2, 0, 1], [1, 1, 1]];
    match count {
        3 => &[[1, 0, 0], [0, 1, 0], [0, 0, 1]],
        6 => &TWO,
        _ => &THREE,
    }
}

/// The control points between which a triangle's derivative goes, at each control point of the derivative: one for each corner
fn between(count: usize) -> &'static [[usize; 3]] {
    if count == 6 { &[[0, 3, 5], [3, 1, 4], [5, 4, 2]] } else { &[[0, 3, 8], [4, 1, 5], [7, 6, 2], [3, 4, 9], [9, 5, 6], [8, 9, 7]] }
}

/// The parts of a triangle by the places of their corners: twice how much each corner of the whole counts there
const PARTS: [[[i64; 3]; 3]; 4] = [
    [[2, 0, 0], [1, 1, 0], [1, 0, 1]],
    [[1, 1, 0], [0, 2, 0], [0, 1, 1]],
    [[1, 0, 1], [0, 1, 1], [0, 0, 2]],
    [[1, 1, 0], [0, 1, 1], [1, 0, 1]],
];

/// How often a triangle is cut in four at most. The numbers grow by a factor of 4 each time, or of 8 if it is of degree 3, and still fit.
const DEEPEST: u32 = 6;
/// Parts that a facet was cut into to compare them with each other are cut again there, so the numbers can grow further than that. What gets too large to be cut counts as not shown.
const LARGEST: i64 = i64::MAX / 16;
/// How many pairs of parts to look at before giving up
const BUDGET: usize = 4000;
/// Steps towards a direction
const TRIES: usize = 40;

/// The distance of `w` from `v` along a shared edge, in parts that can be halved
const WHOLE: u32 = 1 << 16;

/// A part of a facet, with its corners' places along what the two facets share
#[derive(Clone, Copy)]
struct Part<const T: usize, const N: usize> {
    shape: Bezier<T, N>,
    marks: [Option<u32>; 3],
}

impl<const T: usize, const N: usize> Bezier<T, N> {
    /// Whether the numbers of its parts would still fit, and the differences between them
    fn can_be_cut(&self) -> bool {
        self.points.iter().flatten().flatten().all(|at| (-LARGEST..=LARGEST).contains(at))
    }

    /// The last set
    pub fn last(&self) -> &[Steps; N] {
        &self.points[T - 1]
    }

    /// The area of the last one, in units of its control points. It has a root in it, which no rule integrates exactly: facets that bend like those
    /// of a good mesh are off by less than a hundred-thousandth, and nearly creased ones by more.
    pub fn area(&self, by: &Measure<N>) -> f64 {
        self.sum(by, &|_, normal| dot(normal, normal).sqrt())
    }

    /// Six times the signed volume between the last one and a point
    pub fn cone(&self, by: &Measure<N>, top: Steps) -> f64 {
        2.0 * self.sum(by, &|at, normal| dot(along(at, -1.0, float(top)), normal))
    }

    /// The point of the last one with these parts of its corners, and how it moves from the first corner's towards the second's and the
    /// third's
    pub fn at(&self, place: Vector) -> [Vector; 3] {
        let (points, places) = (self.last(), between(N));
        let degree = if N == 6 { 2.0 } else { 3.0 };
        let mix = |all: &mut dyn Iterator<Item = Vector>, keys: &[[u8; 3]]| {
            all.zip(keys).fold([0.0; 3], |sum, (way, key)| {
                let whole = [1.0, 1.0, 2.0, 6.0][key.iter().sum::<u8>() as usize];
                let weight: f64 = (0..3).map(|k| place[k].powi(key[k] as i32) / [1.0, 1.0, 2.0, 6.0][key[k] as usize]).product();
                along(sum, whole * weight, way)
            })
        };
        let of_ways = keys(if N == 6 { 3 } else { 6 });
        let way = |to: usize| mix(&mut places.iter().map(|at| float(less(points[at[to]], points[at[0]]))), of_ways).map(|x| degree * x);
        [mix(&mut points.iter().map(|&point| float(point)), keys(N)), way(1), way(2)]
    }

    /// The least distance of a point from the last one, in units of its control points: of what is near ten places on it, so it may be a bit
    /// too much and never too little.
    pub fn distance(&self, point: Steps) -> f64 {
        let point = float(point);
        let mut best = (f64::INFINITY, [0.0; 3]);
        const CELLS: usize = 4;
        for i in 0..CELLS {
            for j in 0..CELLS - i {
                // The middles of a triangle's parts that stand upright
                let part = 1.0 / CELLS as f64;
                let (b, c) = ((i as f64 + 1.0 / 3.0) * part, (j as f64 + 1.0 / 3.0) * part);
                let mut place = [1.0 - b - c, b, c];
                for _ in 0..NEARER {
                    let [at, u, v] = self.at(place);
                    let off = along(point, -1.0, at);
                    let size = dot(off, off).sqrt();
                    if size < best.0 {
                        best = (size, place);
                    }
                    let Some(next) = towards(place, off, u, v) else { break };
                    place = next;
                }
            }
        }
        best.0
    }

    /// Adds a function of the place and the normal over the surface, where the normal is as long as the surface is large.
    fn sum(&self, by: &Measure<N>, of: &dyn Fn(Vector, Vector) -> f64) -> f64 {
        let points = self.last().map(float);
        by.places.iter().map(|(parts, weight)| {
            let mut sums = [[0.0; 3]; 3];
            for (point, part) in points.iter().zip(parts) {
                for (sum, part) in sums.iter_mut().zip(part) {
                    *sum = along(*sum, *part, *point);
                }
            }
            weight * of(sums[0], cross(sums[1], sums[2]))
        }).sum()
    }
}

/// What a triangle's control points count at the places of a rule: in the place, and in the ways from the first corner towards the second and the third. It is the same for
/// all triangles, and takes longer to find than one of them to measure.
pub(crate) struct Measure<const N: usize> {
    places: Vec<([[f64; 3]; N], f64)>,
}

impl<const N: usize> Measure<N> {
    pub fn new() -> Measure<N> {
        let mut parts = [[0.0; 3]; N];
        let mut places = Vec::new();
        for [s, one] in GAUSS {
            for [t, other] in GAUSS {
                for (k, part) in parts.iter_mut().enumerate() {
                    let mut alone = Bezier { points: [[[0; 3]; N]] };
                    alone.points[0][k][0] = 1;
                    *part = alone.at([1.0 - s, s * (1.0 - t), s * t]).map(|at| at[0]);
                }
                // The rule covers a triangle of half a unit, and the surface's part is half of the normal's length there.
                places.push((parts, one * other * s));
            }
        }
        Measure { places }
    }
}

/// Steps towards the nearest place, from each start
const NEARER: usize = 12;

/// The place on a triangle that is best for a surface as flat as it is here, or none if that is this one
fn towards(place: Vector, off: Vector, u: Vector, v: Vector) -> Option<Vector> {
    let (a, b, c) = (dot(u, u), dot(u, v), dot(v, v));
    let (p, q) = (dot(off, u), dot(off, v));
    let within = |s: f64, t: f64| s >= 0.0 && t >= 0.0 && s + t <= 1.0;
    let (s, t) = (place[1], place[2]);
    let size = a * c - b * b;
    let free = [s + (c * p - b * q) / size, t + (a * q - b * p) / size];
    let next = if size > 0.0 && within(free[0], free[1]) {
        free
    } else {
        // On one of the sides, where the square of the distance is least
        let left = |s2: f64, t2: f64| {
            let (ds, dt) = (s2 - s, t2 - t);
            a * ds * ds + 2.0 * b * ds * dt + c * dt * dt - 2.0 * (p * ds + q * dt)
        };
        let part = |over: f64, under: f64| if under > 0.0 { (over / under).clamp(0.0, 1.0) } else { 0.0 };
        // From (s0, t0) along (ds, dt)
        let on_side = |s0: f64, t0: f64, ds: f64, dt: f64| {
            let (es, et) = (s0 - s, t0 - t);
            let k = part(p * ds + q * dt - (a * es * ds + b * (es * dt + et * ds) + c * et * dt), a * ds * ds + 2.0 * b * ds * dt + c * dt * dt);
            [s0 + k * ds, t0 + k * dt]
        };
        let sides = [on_side(0.0, 0.0, 1.0, 0.0), on_side(0.0, 0.0, 0.0, 1.0), on_side(1.0, 0.0, -1.0, 1.0)];
        sides.into_iter().fold((f64::INFINITY, [s, t]), |best, at| { let left = left(at[0], at[1]); if left < best.0 { (left, at) } else { best } }).1
    };
    let moved = (next[0] - s).abs().max((next[1] - t).abs());
    if moved > 1e-13 { Some([1.0 - next[0] - next[1], next[0], next[1]]) } else { None }
}

/// How the control points of parts whose corners are given in eighths come from those of the whole, 64 or 512 times as large
pub(crate) struct Shrunk<const N: usize> {
    /// By the corners that move, as bits
    of: Vec<[[i64; N]; N]>,
}

impl<const N: usize> Shrunk<N> {
    pub fn new() -> Shrunk<N> {
        let of = (0..8u8).map(|moves| {
            let corners = [0, 1, 2].map(|k: usize| {
                let mut corner = [0i64; 3];
                corner[k] = 8;
                if moves >> k & 1 == 1 {
                    // A quarter of the way to the corners that stay, or to the others if none does
                    let to: Vec<usize> = (0..3).filter(|&j| j != k && (moves == 7 || moves >> j & 1 == 0)).collect();
                    corner[k] = 6;
                    to.iter().for_each(|&j| corner[j] = 2 / to.len() as i64);
                }
                corner
            });
            let mut rows = [[0; N]; N];
            for (row, key) in rows.iter_mut().zip(keys(N)) {
                *row = polar(&corners, key);
            }
            rows
        }).collect();
        Shrunk { of }
    }

    /// The part of a triangle that stays away from some of its corners by a quarter of its size
    pub fn cut<const T: usize>(&self, shape: &Bezier<T, N>, moves: [bool; 3]) -> Bezier<T, N> {
        let rows = &self.of[(0..3).map(|k| (moves[k] as usize) << k).sum::<usize>()];
        let whole: i64 = if N == 6 { 64 } else { 512 };
        Bezier {
            points: shape.points.map(|points| {
                let mut made = [[0; 3]; N];
                for (made, row) in made.iter_mut().zip(rows) {
                    *made = [0, 1, 2].map(|x| (points.iter().zip(row).map(|(point, factor)| factor * point[x]).sum::<i64>() + whole / 2).div_euclid(whole));
                }
                made
            }),
        }
    }
}

/// How often each control point counts in one of a part: the polynomial's polar form at the part's corners, each as often as the key says.
/// Each corner adds one to the degree.
fn polar<const N: usize>(corners: &[[i64; 3]; 3], key: &[u8; 3]) -> [i64; N] {
    let mut sums: Vec<([u8; 3], i64)> = vec![([0; 3], 1)];
    for (corner, &count) in corners.iter().zip(key) {
        for _ in 0..count {
            let longer = |&(before, factor): &([u8; 3], i64)| {
                [0, 1, 2].map(|k| {
                    let mut after = before;
                    after[k] += 1;
                    (after, factor * corner[k])
                })
            };
            sums = sums.iter().flat_map(longer).filter(|sum| sum.1 != 0).collect();
        }
    }
    let mut row = [0; N];
    for (key, factor) in sums {
        row[keys(N).iter().position(|other| *other == key).expect("all keys of the degree are there")] += factor;
    }
    row
}

/// How the control points of the four parts come from those of the whole, 4 or 8 times as large
struct Cuts<const N: usize> {
    of: [[[i64; N]; N]; 4],
}

impl<const N: usize> Cuts<N> {
    fn new() -> Cuts<N> {
        let keys = keys(N);
        let mut of = [[[0; N]; N]; 4];
        for (part, corners) in of.iter_mut().zip(&PARTS) {
            for (row, key) in part.iter_mut().zip(keys) {
                *row = polar(corners, key);
            }
        }
        Cuts { of }
    }

    /// The four parts between the middles of the sides. The corners of a part are (a, ab, ca), (ab, b, bc), (ca, bc, c), (ab, bc, ca).
    fn cut<const T: usize>(&self, shape: &Bezier<T, N>) -> [Bezier<T, N>; 4] {
        [0, 1, 2, 3].map(|part: usize| Bezier {
            points: shape.points.map(|points| {
                let mut made = [[0; 3]; N];
                for (made, row) in made.iter_mut().zip(&self.of[part]) {
                    for (point, &factor) in points.iter().zip(row) {
                        for k in 0..3 {
                            made[k] += factor * point[k];
                        }
                    }
                }
                made
            }),
        })
    }
}

impl<const T: usize, const N: usize> Part<T, N> {
    fn cut(&self, cuts: &Cuts<N>) -> [Part<T, N>; 4] {
        let [a, b, c] = self.marks;
        let half = |one: Option<u32>, other: Option<u32>| Some((one? + other?) / 2);
        let (ab, bc, ca) = (half(a, b), half(b, c), half(c, a));
        let marks = [[a, ab, ca], [ab, b, bc], [ca, bc, c], [ab, bc, ca]];
        let shapes = cuts.cut(&self.shape);
        [0, 1, 2, 3].map(|k| Part { shape: shapes[k], marks: marks[k] })
    }
}

/// Two parts whose corners have names, where equal names mean the same point
fn pair<const T: usize, const N: usize>([one, other]: [&Bezier<T, N>; 2], names: [[u32; 3]; 2]) -> [Part<T, N>; 2] {
    let mut shared: Vec<u32> = names[0].iter().copied().filter(|name| names[1].contains(name)).collect();
    shared.sort_unstable();
    let mark = |name: u32| shared.iter().position(|&other| other == name).map(|place| place as u32 * WHOLE);
    [Part { shape: *one, marks: names[0].map(mark) }, Part { shape: *other, marks: names[1].map(mark) }]
}

/// Scratch space, since there are millions of pairs
pub(crate) struct Search<const T: usize, const N: usize> {
    cuts: Cuts<N>,
    ways: Vec<Steps>,
    units: Vec<Vector>,
    open: Vec<[Part<T, N>; 2]>,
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

impl<const T: usize, const N: usize> Search<T, N> {
    pub fn new() -> Search<T, N> {
        Search { cuts: Cuts::new(), ways: Vec::new(), units: Vec::new(), open: Vec::new() }
    }

    /// Whether a facet doesn't cross itself
    pub fn is_one_to_one(&mut self, facet: &Bezier<T, N>) -> bool {
        let mut open = vec![(*facet, 0)];
        while let Some((shape, depth)) = open.pop() {
            if turns(&[(&shape, [0, 1, 2])]) {
                continue;
            }
            if depth == DEEPEST || !shape.can_be_cut() {
                return false;
            }
            // The corners of the parts, with names for the corners and the middles of the sides
            let names = [[0, 3, 5], [3, 1, 4], [5, 4, 2], [3, 4, 5]];
            let parts = self.cuts.cut(&shape);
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

    /// Whether a point isn't on the triangle at any time. It has the units of the control points.
    pub fn misses(&mut self, point: Steps, facet: &Bezier<T, N>) -> bool {
        let growth = if N == 6 { 4 } else { 8 };
        let mut open = vec![(*facet, point, 0)];
        let mut looked = 0;
        while let Some((shape, point, depth)) = open.pop() {
            self.ways.clear();
            self.ways.extend(shape.points.iter().flatten().map(|&at| less(at, point)));
            looked += 1;
            if self.has_direction() {
                continue;
            }
            if depth == DEEPEST || looked > BUDGET || !shape.can_be_cut() || point.iter().any(|at| !(-LARGEST..=LARGEST).contains(at)) {
                return false;
            }
            let point = point.map(|at| growth * at);
            open.extend(self.cuts.cut(&shape).map(|part| (part, point, depth + 1)));
        }
        true
    }

    /// Whether two triangles meet only in the corners whose names they share, and in the side between two such corners
    pub fn are_apart(&mut self, shapes: [&Bezier<T, N>; 2], names: [[u32; 3]; 2]) -> bool {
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
                if looked + next.len() > BUDGET || size == deepest || !one.shape.can_be_cut() || !other.shape.can_be_cut() {
                    return false;
                }
                let others = other.cut(&self.cuts);
                for part in one.cut(&self.cuts) {
                    next.extend(others.iter().map(|&beside| [part, beside]));
                }
            }
            self.open = next;
            size *= 4;
        }
        true
    }

    fn is_shown_apart(&mut self, one: &Part<T, N>, other: &Part<T, N>) -> bool {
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
    fn has_side(&mut self, one: &Part<T, N>, other: &Part<T, N>, shared: Option<(usize, usize)>) -> bool {
        self.ways.clear();
        for time in 0..T {
            let (from, to) = (&other.shape.points[time], &one.shape.points[time]);
            match shared {
                None => self.ways.extend(to.iter().flat_map(|&p| from.iter().map(move |&q| less(p, q)))),
                Some((i, j)) => {
                    self.ways.extend((0..N).filter(|&k| k != i).map(|k| less(to[k], to[i])));
                    self.ways.extend((0..N).filter(|&k| k != j).map(|k| less(from[j], from[k])));
                }
            }
        }
        self.has_direction()
    }

    /// Whether some direction has a positive product with all of `ways`
    fn has_direction(&mut self) -> bool {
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
fn is_beside<const T: usize, const N: usize>(one: &Bezier<T, N>, other: &Bezier<T, N>) -> bool {
    let range = |points: &[Steps; N], k: usize| {
        points.iter().fold((i64::MAX, i64::MIN), |(low, high), at| (low.min(at[k]), high.max(at[k])))
    };
    let is_less = |one: &Bezier<T, N>, other: &Bezier<T, N>, k: usize| (0..T).all(|time| range(&one.points[time], k).1 < range(&other.points[time], k).0);
    (0..3).any(|k| is_less(one, other, k) || is_less(other, one, k))
}

/// Whether one triangle, or two that share the side between their first two corners, are one to one. The numbers say which corners
/// are v, w and the third. The second one lies on the other side of the edge.
fn turns<const T: usize, const N: usize>(all: &[(&Bezier<T, N>, [usize; 3])]) -> bool {
    // The control points of the derivative, along the edge and across it
    let mut ways = [([0i64; 3], [0i64; 3]); 24];
    let mut count = 0;
    for (number, (shape, [v, w, third])) in all.iter().enumerate() {
        let side = if number == 0 { 1 } else { -1 };
        for points in &shape.points {
            for places in between(N) {
                let at = |j: usize| points[places[j]];
                let forward = less(at(*w), at(*v));
                let across = [0, 1, 2].map(|x| side * (2 * at(*third)[x] - at(*v)[x] - at(*w)[x]));
                ways[count] = (forward, across);
                count += 1;
            }
        }
    }
    if is_forward(&ways[..count], all.len()) {
        return true;
    }
    // The way across may be any that leads from the edge to that side. In thin facets that bend, the one at a right angle to the edge is better.
    let whole = |of: &dyn Fn(&(Steps, Steps)) -> Steps| ways[..count].iter().fold([0.0; 3], |sum, way| along(sum, 1.0, float(of(way))));
    let (forward, across) = (whole(&|way| way.0), whole(&|way| way.1));
    let lean = (-64.0 * dot(across, forward) / dot(forward, forward)).round();
    if !(lean.abs() >= 1.0 && lean.abs() <= 256.0) {
        return false;
    }
    for (forward, across) in ways[..count].iter_mut() {
        *across = [0, 1, 2].map(|x| 64 * across[x] + lean as i64 * forward[x]);
    }
    is_forward(&ways[..count], all.len())
}

/// Whether a matrix takes all ways along an edge and across it, in as many halves, to forward ones
fn is_forward(ways: &[(Steps, Steps)], halves: usize) -> bool {
    let count = ways.len();
    let sum = |all: &mut dyn Iterator<Item = Steps>| all.fold([0.0; 3], |sum, way| along(sum, 1.0, float(way)));
    let Some(edge) = unit(sum(&mut ways.iter().map(|way| way.0))) else { return false };
    let edge_length = ways.iter().map(|way| dot(float(way.0), edge)).sum::<f64>() / count as f64;
    // Across the edge, between the two
    let mut across = [0.0; 3];
    for half in ways.chunks(count / halves) {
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
    let mut made = [[0.0; 4]; 24];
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

/// How much the row for the direction along the edge counts. Needles lean by many times their height, and need little of it. Those that bend by many
/// times their height, like the end of a thin pipe, need much.
const WEIGHTS: [f64; 20] = [1.0, 0.3, 0.1, 3.0, 10.0, 0.03, 0.01, 30.0, 100.0, 1e3, 1e4, 1e5, 1e6, 1e7, 1e-3, 1e-4, 1e-5, 1e-6, 1e-7, 1e8];

/// Rows of a matrix are rounded to parts of this, 2^45. The derivatives are below 2^62, so the products fit with room.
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
