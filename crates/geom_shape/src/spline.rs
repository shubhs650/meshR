//! B-spline curves and surfaces, with weights or not

use geom_api::vector::Vector;

/// (wx, wy, wz, w)
type Weighted = [f64; 4];

/// One parameter's degree and knots
#[derive(Clone, Debug, PartialEq)]
struct Knots {
    degree: usize,
    /// In order, each as often as it counts. There are `degree + 1` more than control points.
    values: Vec<f64>,
}

/// The basis functions that aren't zero at a parameter, with two derivatives, and the first one's place
struct Basis {
    first: usize,
    count: usize,
    /// The functions, then their first derivatives, and then the second ones
    values: Vec<f64>,
}

impl Basis {
    fn rows(&self) -> [&[f64]; 3] {
        [0, 1, 2].map(|d| &self.values[d * self.count..(d + 1) * self.count])
    }
}

impl Knots {
    /// None if they don't fit a number of control points or don't grow.
    fn new(degree: usize, values: Vec<f64>, points: usize) -> Option<Knots> {
        let fits = degree >= 1 && points > degree && values.len() == points + degree + 1;
        let grows = values.windows(2).all(|pair| pair[0] <= pair[1]) && values.iter().all(|value| value.is_finite());
        // A knot that counts more often would leave a gap in the curve.
        let holds = fits && (1..points).all(|k| values[k] < values[k + degree]);
        (grows && holds && values[degree] < values[points]).then_some(Knots { degree, values })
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

    fn basis(&self, t: f64) -> Basis {
        let (p, knots) = (self.degree, &self.values);
        let points = knots.len() - p - 1;
        // The last span that starts at t or before it, and isn't empty
        let mut span = knots[p + 1..points].partition_point(|&knot| knot <= t) + p;
        while knots[span] == knots[span + 1] {
            span -= 1;
        }
        // This is where most of the time goes, so all rows share one place in memory.
        let count = p + 1;
        let mut values = vec![0.0; 3 * count];
        let (row, others) = values.split_at_mut(count);
        let (slopes, bends) = others.split_at_mut(count);
        // The d + 1 functions of degree d start at span - d.
        row[0] = 1.0;
        for d in 1..=p {
            if d == p {
                slopes.copy_from_slice(row);
            } else if d + 1 == p {
                bends.copy_from_slice(row);
            }
            let mut carried = 0.0;
            for k in 0..d {
                // The function k of degree d - 1 lives from `low` on, and its share goes to two of degree d.
                let (low, high) = (knots[span + 1 + k - d], knots[span + 1 + k]);
                let part = (t - low) / (high - low);
                let value = row[k];
                row[k] = carried + (1.0 - part) * value;
                carried = part * value;
            }
            row[d] = carried;
        }
        // Makes derivatives of the functions of degree d, from those of degree d - 1 or their derivatives.
        let derive = |values: &mut [f64], d: usize| {
            let mut carried = 0.0;
            for k in 0..d {
                let part = d as f64 * values[k] / (knots[span + 1 + k] - knots[span + 1 + k - d]);
                values[k] = carried - part;
                carried = part;
            }
            values[d] = carried;
        };
        derive(slopes, p);
        if p >= 2 {
            derive(bends, p - 1);
            derive(bends, p);
        }
        Basis { first: span - p, count, values }
    }
}

/// The point and derivatives of `at / w`, in the order 1, u, v, uu, uv, vv
fn divided(sums: [Weighted; 6]) -> [Vector; 6] {
    let [s, su, sv, suu, suv, svv] = sums;
    let w = s[3];
    let of = |f: &dyn Fn(usize) -> f64| [f(0) / w, f(1) / w, f(2) / w];
    let point = of(&|k| s[k]);
    let du = of(&|k| su[k] - su[3] * point[k]);
    let dv = of(&|k| sv[k] - sv[3] * point[k]);
    let duu = of(&|k| suu[k] - 2.0 * su[3] * du[k] - suu[3] * point[k]);
    let duv = of(&|k| suv[k] - su[3] * dv[k] - sv[3] * du[k] - suv[3] * point[k]);
    let dvv = of(&|k| svv[k] - 2.0 * sv[3] * dv[k] - svv[3] * point[k]);
    [point, du, dv, duu, duv, dvv]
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
    points: Vec<Weighted>,
}

impl SplineCurve {
    /// `knots` has each knot as often as it counts. None if the numbers don't fit each other.
    pub fn new(degree: usize, knots: Vec<f64>, points: &[Vector], weights: Option<&[f64]>) -> Option<SplineCurve> {
        Some(SplineCurve { knots: Knots::new(degree, knots, points.len())?, points: weighted(points, weights)? })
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
        let basis = self.knots.basis(t);
        let sums = basis.rows().map(|row| {
            let mut sum = [0.0; 4];
            for (value, point) in row.iter().zip(&self.points[basis.first..]) {
                for k in 0..4 {
                    sum[k] += value * point[k];
                }
            }
            sum
        });
        let [point, first, _, second, _, _] = divided([sums[0], sums[1], [0.0; 4], sums[2], [0.0; 4], [0.0; 4]]);
        [point, first, second]
    }

    /// The two ends, if it is a straight line on which the parameter grows evenly
    pub fn straight(&self) -> Option<[Vector; 2]> {
        let [[ax, ay, az, a], [bx, by, bz, b]] = self.points[..] else { return None };
        (a == b).then(|| [[ax / a, ay / a, az / a], [bx / b, by / b, bz / b]])
    }

    pub fn map(&self, change: impl Fn(Vector) -> Vector) -> SplineCurve {
        SplineCurve { knots: self.knots.clone(), points: mapped(&self.points, change) }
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
    points: Vec<Weighted>,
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
        Some(SplineSurface { knots, points: weighted(&all, weights.map(|_| &flat[..]))?, row })
    }

    pub fn range(&self) -> [[f64; 2]; 2] {
        [self.knots[0].range(), self.knots[1].range()]
    }

    pub fn breaks(&self) -> [Vec<f64>; 2] {
        [self.knots[0].breaks(), self.knots[1].breaks()]
    }

    /// The point and the derivatives u, v, uu, uv and vv, for parameters within the ranges
    pub fn at(&self, uv: [f64; 2]) -> [Vector; 6] {
        let [u, v] = [self.knots[0].basis(uv[0]), self.knots[1].basis(uv[1])];
        // Along v first, for each line of u that counts
        let mut sums = [[0.0; 4]; 6];
        let (along_u, along_v) = (u.rows(), v.rows());
        for i in 0..u.count {
            let line = &self.points[(u.first + i) * self.row + v.first..];
            let mut along = [[0.0; 4]; 3];
            for j in 0..v.count {
                for (sum, values) in along.iter_mut().zip(along_v) {
                    for k in 0..4 {
                        sum[k] += values[j] * line[j][k];
                    }
                }
            }
            for (sum, [du, dv]) in sums.iter_mut().zip([[0, 0], [1, 0], [0, 1], [2, 0], [1, 1], [0, 2]]) {
                for k in 0..4 {
                    sum[k] += along_u[du][i] * along[dv][k];
                }
            }
        }
        divided(sums)
    }

    /// With u and v in each other's place, so the normal points the other way.
    pub fn turned_over(&self) -> SplineSurface {
        let lines = self.points.len() / self.row;
        let points = (0..self.row).flat_map(|j| (0..lines).map(move |i| (i, j))).map(|(i, j)| self.points[i * self.row + j]).collect();
        let [u, v] = self.knots.clone();
        SplineSurface { knots: [v, u], points, row: lines }
    }

    pub fn map(&self, change: impl Fn(Vector) -> Vector) -> SplineSurface {
        SplineSurface { points: mapped(&self.points, change), ..self.clone() }
    }
}
