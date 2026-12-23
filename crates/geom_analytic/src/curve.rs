//! Straight segments and full circles.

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
}

impl Curve {
    pub fn range(&self) -> Range {
        match self {
            Curve::Segment { length, .. } => Range { low: 0.0, high: *length, period: None },
            Curve::Circle { .. } => full_turn(),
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
        }
    }

    pub fn project(&self, point: Vector) -> OnCurve {
        let t = match self {
            Curve::Segment { start, direction, length } => dot(sub(point, *start), *direction).max(0.0).min(*length),
            Curve::Circle { place, .. } => {
                let [x, y, _] = place.local(point);
                angle_of(x, y)
            }
        };
        let at = self.at(t).point;
        OnCurve { t, point: at, distance: distance(at, point) }
    }
}
