//! Finds solids that touch, and lets them share faces or ties them. `docs/algorithms/touching.md` has the method.

mod contact;
mod ends;
mod meet;
mod overlay;
mod steps;
mod unite;

use fault::Reason;

pub use contact::{Contact, contacts, touching};
pub use ends::{End, Sections, ends};
pub use steps::{Side, check_joined, note_touching, share, tie, tolerance_of};
pub use unite::unite;

/// None of the solids touch in a face.
pub const NOTHING_TOUCHES: Reason = Reason("nothing-touches");
/// Two solids have material in the same place.
pub const BODIES_OVERLAP: Reason = Reason("bodies-overlap");
/// The lines of two faces that lie on each other can't be told apart, or don't divide them.
pub const TOUCH_UNCLEAR: Reason = Reason("touch-unclear");
/// Solids that are to be tied also hang together through others.
pub const STILL_JOINED: Reason = Reason("still-joined");
/// Solids touch, and nothing says whether they are joined.
pub const TOUCHING_BODIES: Reason = Reason("touching-bodies");
