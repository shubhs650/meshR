//! Joins what several generators made into one mesh. `docs/algorithms/mixed.md` has the methods.

mod groups;
mod near;
mod parts;
mod taken;
mod ties;

pub use groups::groups;
pub use near::Near;
pub use parts::{Sets, parts};
pub use taken::Taken;
pub use ties::{Tied, middles, tie};
