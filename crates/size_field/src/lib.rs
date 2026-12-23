//! How long the edges of elements should be, at any point.

use geom_api::vector::Vector;

/// What generators ask. A size is positive, and changes slowly enough for elements to follow.
pub trait Sizes {
    fn at(&self, point: Vector) -> f64;
}

/// The same everywhere
pub struct Uniform(pub f64);

impl Sizes for Uniform {
    fn at(&self, _point: Vector) -> f64 {
        self.0
    }
}
