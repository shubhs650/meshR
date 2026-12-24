//! Chooses how each solid is meshed, and says why. `docs/algorithms/planner.md` has the rules.
//!
//! Nothing here meshes anything. What comes out are the steps and shapes that a user could have asked for.

mod bodies;
mod fill;
mod shape;

pub use bodies::{Action, Planned, plan_bodies};
pub use fill::{Filled, fill, fill_otherwise};
pub use shape::{BESIDE, Choice, Method, SLENDER, THIN, WALLS};
