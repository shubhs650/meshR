//! Curves and surfaces: points, derivatives and nearest points. `docs/algorithms/shapes.md` has the methods.

mod basic;
mod crossing;
mod curve;
mod place;
mod spline;
mod surface;

pub use basic::{Basic, Kind, angle_of, full_turn};
pub use crossing::{Crossing, Onto, Straight, across, corner, meets};
pub use curve::{Curve, Path, Piece, along_bezier, bezier};
pub use place::Place;
pub use spline::{Kept, SplineCurve, SplineSurface, kept};
pub use surface::{Fan, Free, Raised, Surface, Swept, Turned};
