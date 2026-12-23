//! Geometry in closed form: blocks, cylinders, cones, balls and rings, with cavities.
//!
//! It lets everything above it be tested with no CAD file, against volumes and areas that are known exactly.

mod curve;
mod model;
mod place;
mod shapes;
mod solid;
mod surface;

pub use model::{Model, NOT_WITHIN, Part};
pub use place::Place;
