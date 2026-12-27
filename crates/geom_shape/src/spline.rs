//! B-spline curves and surfaces, with weights or not

use std::simd::f64x4;
use std::sync::Arc;

use geom_api::vector::Vector;

/// (wx, wy, wz, w)
type Weighted = [f64; 4];

/// One parameter's degree and knots
#[derive(Clone, Debug, PartialEq)]
struct Knots {
    degree: usize,
    /// In order, each as often as it counts. There are `degree + 1` more than control points.
    values: Arc<Vec<f64>>,
}

/// So many functions, those of degree 7, need no memory of their own.
const FEW: usize = 8;

/// Room for the basis functions that aren't zero at a parameter, each with its first two derivatives
struct Room {
    few: [[f64; 3]; FEW],
    many: Vec<[f64; 3]>,
}

impl Room {
    fn new() -> Room {
        Room { few: [[0.0; 3]; FEW], many: Vec::new() }
    }
}

#[inline]
fn add_scaled(sum: &mut f64x4, part: f64, point: f64x4) {
    *sum += f64x4::splat(part) * point;
}

impl Knots {
    /// None if they don't fit a number of control points or don't grow.
    fn new(degree: usize, values: Vec<f64>, points: usize) -> Option<Knots> {
        let fits = degree >= 1 && points > degree && values.len() == points + degree + 1;
        let grows = values.windows(2).all(|pair| pair[0] <= pair[1]) && values.iter().all(|value| value.is_finite());
        // A knot that counts more often would leave a gap in the curve.
        let holds = fits && (1..points).all(|k| values[k] < values[k + degree]);
        (grows && holds && values[degree] < values[points]).then_some(Knots { degree, values: Arc::new(values) })
    }

    fn range(&self) -> [f64; 2] {
        [self.values[self.degree], self.values[self.values.len() - 1 - self.degree]]
    }

    /// Each knot in the range once
    fn breaks(&self) -> Vec<f64> {
        let mut breaks = self.values[self.degree..self.values.len() - self.degree].to_vec();
        breaks.dedup();
        breaks
    }

    /// The place of the first function that isn't zero at a parameter, and the values of all of those
    fn basis<'a>(&self, t: f64, room: &'a mut Room) -> (usize, &'a [[f64; 3]]) {
        let (p, knots) = (self.degree, &self.values);
        let points = knots.len() - p - 1;
        // The last span that starts at t or before it, and isn't empty
        let mut span = knots[p + 1..points].partition_point(|&knot| knot <= t) + p;
        while knots[span] == knots[span + 1] {
            span -= 1;
        }
        // This is where most of the time goes, so it seldom asks for memory.
        let count = p + 1;
        let values = if count <= FEW {
            &mut room.few[..count]
        } else {
            room.many.resize(count, [0.0; 3]);
            &mut room.many[..]
        };
        // The knots at which the function k of degree d lives start at k in `ends`, for the largest d.
        let ends = &knots[span + 1 - p..=span + p];
        // The d + 1 functions of degree d start at span - d.
        values[0][0] = 1.0;
        for d in 1..=p {
            // What the derivatives start from
            let place = if d == p { 1 } else if d + 1 == p { 2 } else { 0 };
            if place > 0 {
                values[..d].iter_mut().for_each(|value| value[place] = value[0]);
            }
            let mut carried = 0.0;
            for (value, (low, high)) in values.iter_mut().zip(ends[p - d..p].iter().zip(&ends[p..p + d])) {
                // The function k of degree d - 1 lives from `low` on, and its share goes to two of degree d.
                let part = (t - low) / (high - low);
                let old = value[0];
                value[0] = carried + (1.0 - part) * old;
                carried = part * old;
            }
            values[d][0] = carried;
        }
        // Makes derivatives of the functions of degree d, from those of degree d - 1 or their derivatives.
        let mut derive = |place: usize, d: usize| {
            let mut carried = 0.0;
            for (value, (low, high)) in values.iter_mut().zip(ends[p - d..p].iter().zip(&ends[p..p + d])) {
                let part = d as f64 * value[place] / (high - low);
                value[place] = carried - part;
                carried = part;
            }
            values[d][place] = carried;
        };
        derive(1, p);
        if p >= 2 {
            derive(2, p - 1);
            derive(2, p);
        }
        (span - p, values)
    }
}

/// What is left of a file's knots and control points where more knots are equal than a curve can use. A piece that is too short for the file's
/// digits comes out like that.
pub struct Kept {
    pub knots: Vec<f64>,
    /// The control points that count
    pub places: Vec<usize>,
    /// Pairs of them between which the curve jumps. Only the first of each is in `places`, so they have to be in one place.
    pub jumps: Vec<[usize; 2]>,
}

/// Leaves out each function that is zero everywhere, because all its knots are equal, and one of two at a knot where nothing else joins them. If all
/// knots are equal, those of a single piece are as good. None if the knots don't fit the number of points or don't grow.
pub fn kept(degree: usize, knots: &[f64], points: usize) -> Option<Kept> {
    if degree == 0 || points <= degree || knots.len() != points + degree + 1 || !knots.windows(2).all(|pair| pair[0] <= pair[1]) {
        return None;
    }
    if knots[0] == knots[knots.len() - 1] {
        let knots = (0..2 * degree + 2).map(|k| if k <= degree { 0.0 } else { 1.0 }).collect();
        return (points == degree + 1).then(|| Kept { knots, places: (0..points).collect(), jumps: Vec::new() });
    }
    let places: Vec<usize> = (0..points).filter(|&k| knots[k] < knots[k + degree + 1]).collect();
    // One knot goes with each function, the first of its own.
    let is_kept = |k: usize| k >= points || knots[k] < knots[k + degree + 1];
    let left: Vec<f64> = (0..knots.len()).filter(|&k| is_kept(k)).map(|k| knots[k]).collect();
    let mut all = Kept { knots: Vec::new(), places: Vec::new(), jumps: Vec::new() };
    for (k, &place) in places.iter().enumerate() {
        // Between the functions k - 1 and k, no other one reaches over the knot if it counts more often than the degree.
        let jumps = k > 0 && left[k] == left[k + degree];
        if jumps {
            all.jumps.push([places[k - 1], place]);
        } else {
            all.places.push(place);
            all.knots.push(left[k]);
        }
    }
    all.knots.extend(&left[places.len()..]);
    Some(all)
}

/// The point and derivatives of `at / w`, in the order 1, u, v, uu, uv, vv
fn divided([s, su, sv, suu, suv, svv]: [f64x4; 6]) -> [Vector; 6] {
    let weight = |sum: f64x4| f64x4::splat(sum[3]);
    let (w, two) = (weight(s), f64x4::splat(2.0));
    let point = s / w;
    let du = (su - weight(su) * point) / w;
    let dv = (sv - weight(sv) * point) / w;
    let duu = (suu - two * weight(su) * du - weight(suu) * point) / w;
    let duv = (suv - weight(su) * dv - weight(sv) * du - weight(suv) * point) / w;
    let dvv = (svv - two * weight(sv) * dv - weight(svv) * point) / w;
    [point, du, dv, duu, duv, dvv].map(|sum| {
        let [x, y, z, _] = sum.to_array();
        [x, y, z]
    })
}

fn weighted(points: &[Vector], weights: Option<&[f64]>) -> Option<Vec<Weighted>> {
    if weights.is_some_and(|weights| weights.len() != points.len() || weights.iter().any(|w| !(*w > 0.0 && w.is_finite()))) {
        return None;
    }
    if points.iter().flatten().any(|x| !x.is_finite()) {
        return None;
    }
    let weight = |k: usize| weights.map_or(1.0, |weights| weights[k]);
    Some(points.iter().enumerate().map(|(k, p)| [p[0] * weight(k), p[1] * weight(k), p[2] * weight(k), weight(k)]).collect())
}

#[derive(Clone, Debug, PartialEq)]
pub struct SplineCurve {
    knots: Knots,
    points: Arc<Vec<Weighted>>,
}

impl SplineCurve {
    /// `knots` has each knot as often as it counts. None if the numbers don't fit each other.
    pub fn new(degree: usize, knots: Vec<f64>, points: &[Vector], weights: Option<&[f64]>) -> Option<SplineCurve> {
        Some(SplineCurve { knots: Knots::new(degree, knots, points.len())?, points: Arc::new(weighted(points, weights)?) })
    }

    /// Straight from point to point, with a knot at each
    pub fn through(points: &[Vector]) -> Option<SplineCurve> {
        let count = points.len();
        let knots = [0].into_iter().chain(0..count).chain([count.max(1) - 1]).map(|k| k as f64).collect();
        SplineCurve::new(1, knots, points, None)
    }

    pub fn range(&self) -> [f64; 2] {
        self.knots.range()
    }

    pub fn breaks(&self) -> Vec<f64> {
        self.knots.breaks()
    }

    /// The point and two derivatives, for a parameter within the range
    pub fn at(&self, t: f64) -> [Vector; 3] {
        let mut room = Room::new();
        let (start, basis) = self.knots.basis(t, &mut room);
        let mut sums = [f64x4::splat(0.0); 3];
        for (values, point) in basis.iter().zip(&self.points[start..]) {
            let point = f64x4::from_array(*point);
            sums.iter_mut().zip(values).for_each(|(sum, &value)| add_scaled(sum, value, point));
        }
        let none = f64x4::splat(0.0);
        let [point, first, _, second, _, _] = divided([sums[0], sums[1], none, sums[2], none, none]);
        [point, first, second]
    }

    /// The two ends, if it is a straight line on which the parameter grows evenly
    pub fn straight(&self) -> Option<[Vector; 2]> {
        let [[ax, ay, az, a], [bx, by, bz, b]] = self.points[..] else { return None };
        (a == b).then(|| [[ax / a, ay / a, az / a], [bx / b, by / b, bz / b]])
    }

    pub fn map(&self, change: impl Fn(Vector) -> Vector) -> SplineCurve {
        SplineCurve { knots: self.knots.clone(), points: Arc::new(mapped(&self.points, change)) }
    }
}

fn mapped(points: &[Weighted], change: impl Fn(Vector) -> Vector) -> Vec<Weighted> {
    let moved = |[x, y, z, w]: Weighted| {
        let to = change([x / w, y / w, z / w]);
        [to[0] * w, to[1] * w, to[2] * w, w]
    };
    points.iter().map(|&point| moved(point)).collect()
}

#[derive(Clone, Debug, PartialEq)]
pub struct SplineSurface {
    knots: [Knots; 2],
    /// Those of the first u first
    points: Arc<Vec<Weighted>>,
    /// How many there are along v
    row: usize,
}

impl SplineSurface {
    /// `points[i][j]` belongs to the function i of u and j of v. None if the numbers don't fit each other.
    pub fn new(
        degrees: [usize; 2], knots: [Vec<f64>; 2], points: &[Vec<Vector>], weights: Option<&[Vec<f64>]>,
    ) -> Option<SplineSurface> {
        let row = points.first()?.len();
        if points.iter().any(|line| line.len() != row) || weights.is_some_and(|lines| lines.iter().any(|line| line.len() != row)) {
            return None;
        }
        let flat: Vec<f64> = weights.unwrap_or(&[]).iter().flatten().copied().collect();
        let all: Vec<Vector> = points.iter().flatten().copied().collect();
        let [u, v] = knots;
        let knots = [Knots::new(degrees[0], u, points.len())?, Knots::new(degrees[1], v, row)?];
        Some(SplineSurface { knots, points: Arc::new(weighted(&all, weights.map(|_| &flat[..]))?), row })
    }

    pub fn range(&self) -> [[f64; 2]; 2] {
        [self.knots[0].range(), self.knots[1].range()]
    }

    pub fn breaks(&self) -> [Vec<f64>; 2] {
        [self.knots[0].breaks(), self.knots[1].breaks()]
    }

    /// The point and the derivatives u, v, uu, uv and vv, for parameters within the ranges
    pub fn at(&self, uv: [f64; 2]) -> [Vector; 6] {
        let mut rooms = [Room::new(), Room::new()];
        let [of_u, of_v] = &mut rooms;
        let ((from_u, along_u), (from_v, along_v)) = (self.knots[0].basis(uv[0], of_u), self.knots[1].basis(uv[1], of_v));
        // Along v first, for each line of u that counts
        let mut sums = [f64x4::splat(0.0); 6];
        for (i, &[one, slope, bend]) in along_u.iter().enumerate() {
            let line = &self.points[(from_u + i) * self.row + from_v..];
            let [mut point, mut first, mut second] = [f64x4::splat(0.0); 3];
            for (&[one, slope, bend], at) in along_v.iter().zip(line) {
                let at = f64x4::from_array(*at);
                add_scaled(&mut point, one, at);
                add_scaled(&mut first, slope, at);
                add_scaled(&mut second, bend, at);
            }
            let [s, su, sv, suu, suv, svv] = &mut sums;
            add_scaled(s, one, point);
            add_scaled(su, slope, point);
            add_scaled(sv, one, first);
            add_scaled(suu, bend, point);
            add_scaled(suv, slope, first);
            add_scaled(svv, one, second);
        }
        divided(sums)
    }

    /// With u and v in each other's place, so the normal points the other way.
    pub fn turned_over(&self) -> SplineSurface {
        let lines = self.points.len() / self.row;
        let points = (0..self.row).flat_map(|j| (0..lines).map(move |i| (i, j))).map(|(i, j)| self.points[i * self.row + j]).collect::<Vec<Weighted>>();
        let [u, v] = self.knots.clone();
        SplineSurface { knots: [v, u], points: Arc::new(points), row: lines }
    }

    pub fn map(&self, change: impl Fn(Vector) -> Vector) -> SplineSurface {
        SplineSurface { points: Arc::new(mapped(&self.points, change)), ..self.clone() }
    }
}
