//! How long the edges of elements should be, at any point.

mod field;

pub use field::{Field, Source};

use arena::Id;
use geom_api::vector::Vector;
use geom_api::{CurvePoint, Edge, Face, SurfacePoint};

/// What generators ask. A size is positive, and changes slowly enough for elements to follow.
pub trait Sizes: Sync {
    fn at(&self, point: Vector) -> f64;

    /// For a point of an edge, where a rule may know more than for a point in space
    fn on_edge(&self, _edge: Id<Edge>, at: &CurvePoint) -> f64 {
        self.at(at.point)
    }

    fn on_face(&self, _face: Id<Face>, at: &SurfacePoint) -> f64 {
        self.at(at.point)
    }

    /// How long a segment of an edge may be at a point of it if only its own rules count, whatever is beside it
    fn along_edge(&self, edge: Id<Edge>, at: &CurvePoint) -> f64 {
        self.on_edge(edge, at)
    }
}

/// The same everywhere
#[derive(Clone, Copy, Debug)]
pub struct Uniform(pub f64);

impl Sizes for Uniform {
    fn at(&self, _point: Vector) -> f64 {
        self.0
    }
}
