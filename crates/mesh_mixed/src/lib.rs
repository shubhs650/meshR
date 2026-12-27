//! Joins what several generators made into one mesh. `docs/algorithms/mixed.md` has the methods.

mod groups;
mod links;
mod near;
mod overlaps;
mod parts;
mod pyramids;
mod taken;
mod ties;

pub use groups::groups;
pub use links::{LINK_TOO_COARSE, Linked, Point, Sprung, link, link_sizes, points};
pub use near::{Near, on_triangle};
pub use overlaps::{Overlap, overlaps};
pub use parts::{Parts, Sets};
pub use pyramids::{NO_PYRAMID, pyramids, shape_of, shape_of_pyramid};
pub use taken::Taken;
pub use ties::{Tied, middles, tie};
