//! Straight segments, full circles, and the curves in which two cylinders at a right angle meet.

use std::f64::consts::TAU;

use geom_api::vector::{Vector, add, distance, dot, scale, sub};
use geom_api::{CurvePoint, OnCurve, Range};

use crate::place::Place;
use crate::surface::{angle_of, full_turn};

#[derive(Clone, Copy, Debug)]
pub enum Curve {
    /// t is the length from the start. `direction` has length 1.
    Segment { start: Vector, direction: Vector, length: f64 },
    /// Around the place's z. t is the angle.
    Circle { place: Place, radius: f64 },
    /// Where a cylinder of radius `radius` around the place's z leaves one of radius `around`, whose axis runs along y
    /// at a distance of `offset` from the place's origin, towards -x. t is the angle around z. Of the two such curves
    /// this is the one with positive z. `|offset| + radius` is less than `around`.
    Saddle { place: Place, radius: f64, offset: f64, around: f64 },
}

/// How many pieces a saddle is cut into to look for the nearest point
const PIECES: usize = 48;

impl Curve {
    pub fn range(&self) -> Range {
        match self {
            Curve::Segment { length, .. } => Range { low: 0.0, high: *length, period: None },
            Curve::Circle { .. } | Curve::Saddle { .. } => full_turn(),
        }
    }

    pub fn at(&self, t: f64) -> CurvePoint {
        match self {
            Curve::Segment { start, direction, .. } => {
                CurvePoint { point: add(*start, scale(*direction, t)), first: *direction, second: [0.0; 3] }
            }
            Curve::Circle { place, radius } => {
                let (s, c) = (radius * t.sin(), radius * t.cos());
                CurvePoint {
                    point: place.point([c, s, 0.0]),
                    first: place.direction([-s, c, 0.0]),
                    second: place.direction([-c, -s, 0.0]),
                }
            }
            Curve::Saddle { place, radius, offset, around } => {
                let (s, c) = (radius * t.sin(), radius * t.cos());
                // The distance from the other axis along x, and the height z with z² + away² = around². Its derivatives
                // come from those of this equation.
                let away = offset + c;
                let height = ((around - away) * (around + away)).sqrt();
                let first = away * s / height;
                let second = (away * c - s * s - first * first) / height;
                CurvePoint {
                    point: place.point([c, s, height]),
                    first: place.direction([-s, c, first]),
                    second: place.direction([-c, -s, second]),
                }
            }
        }
    }

    /// Follows the distance down from each piece of the curve whose middle is nearer than those beside it.
    fn nearest(&self, point: Vector) -> f64 {
        let step = TAU / PIECES as f64;
        let away = |t: f64| distance(self.at(t).point, point);
        // Half of the slope of the squared distance
        let slope = |t: f64| {
            let at = self.at(t);
            dot(sub(at.point, point), at.first)
        };
        let samples: Vec<f64> = (0..PIECES).map(|k| away(step * k as f64)).collect();
        let (mut best, mut least) = (0.0, f64::INFINITY);
        for k in 0..PIECES {
            let (before, after) = (samples[(k + PIECES - 1) % PIECES], samples[(k + 1) % PIECES]);
            if samples[k] > before || samples[k] > after {
                continue;
            }
            // The lowest point is on the side to which the distance falls. Newton's steps stay between low and high.
            let middle = step * k as f64;
            let (mut low, mut high) = if slope(middle) > 0.0 { (middle - step, middle) } else { (middle, middle + step) };
            let mut t = middle;
            for _ in 0..60 {
                let at = self.at(t);
                let gap = sub(at.point, point);
                let (fall, bend) = (dot(gap, at.first), dot(at.first, at.first) + dot(gap, at.second));
                if fall > 0.0 { high = high.min(t) } else { low = low.max(t) }
                let newton = t - fall / bend;
                let next = if bend > 0.0 && newton >= low && newton <= high { newton } else { (low + high) / 2.0 };
                let moved = (next - t).abs();
                t = next;
                if moved < 1e-16 * TAU {
                    break;
                }
            }
            for t in [t, middle] {
                let found = away(t);
                if found < least {
                    (best, least) = (t, found);
                }
            }
        }
        let best = if best < 0.0 { best + TAU } else { best };
        if best >= TAU { 0.0 } else { best }
    }

    pub fn project(&self, point: Vector) -> OnCurve {
        let t = match self {
            Curve::Segment { start, direction, length } => dot(sub(point, *start), *direction).max(0.0).min(*length),
            Curve::Circle { place, .. } => {
                let [x, y, _] = place.local(point);
                angle_of(x, y)
            }
            Curve::Saddle { .. } => self.nearest(point),
        };
        let at = self.at(t).point;
        OnCurve { t, point: at, distance: distance(at, point) }
    }
}
