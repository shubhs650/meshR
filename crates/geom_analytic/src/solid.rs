//! Which points a solid holds. This knows nothing of faces, so tests can compare the two.

use geom_api::vector::{Vector, length, sub};

use crate::place::Place;

#[derive(Clone, Debug)]
pub enum Solid {
    /// From the place's origin to `size`
    Block { place: Place, size: Vector },
    /// From the place's origin up to `height`. The radius is `radius + slope * z`.
    Cone { place: Place, radius: f64, slope: f64, height: f64 },
    Ball { centre: Vector, radius: f64 },
    Ring { place: Place, major: f64, minor: f64 },
    Without(Box<Solid>, Box<Solid>),
    /// Two solids as one. Where they only touch, `excess` is 0, so they have to overlap.
    With(Box<Solid>, Box<Solid>),
}

impl Solid {
    /// Negative inside, zero on the boundary and positive outside. Its size is at most the distance to the boundary.
    pub fn excess(&self, point: Vector) -> f64 {
        match self {
            Solid::Block { place, size } => {
                let at = place.local(point);
                let mut most = f64::NEG_INFINITY;
                for k in 0..3 {
                    most = most.max(-at[k]).max(at[k] - size[k]);
                }
                most
            }
            Solid::Cone { place, radius, slope, height } => {
                let [x, y, z] = place.local(point);
                let side = ((x * x + y * y).sqrt() - (radius + slope * z)) / (1.0 + slope * slope).sqrt();
                side.max(-z).max(z - height)
            }
            Solid::Ball { centre, radius } => length(sub(point, *centre)) - radius,
            Solid::Ring { place, major, minor } => {
                let [x, y, z] = place.local(point);
                let away = (x * x + y * y).sqrt() - major;
                (away * away + z * z).sqrt() - minor
            }
            Solid::Without(whole, hole) => whole.excess(point).max(-hole.excess(point)),
            Solid::With(one, other) => one.excess(point).min(other.excess(point)),
        }
    }
}
