//! Finds what is wrong with a model or too small to mesh, and changes it: in steps that are recorded, say what they changed, and can be
//! taken back. `docs/algorithms/preparation.md` has the methods.
//!
//! `Work` holds a model with its named groups and the steps so far. A step either does what it says or changes nothing, and refuses with a
//! reason.

mod diagnose;
mod features;
mod fillets;
mod repair;
mod sew;
mod standing;
mod work;

pub use diagnose::{CREASED_SURFACE, Finding, Limits, crease, diagnose, ridge};
pub use features::Kind;
pub use standing::Standing;
pub use sew::zip;
pub use work::{Change, Group, Loose, Named, Tied, Touched, Work};

use fault::Reason;

/// The change would remove an entity that a group holds.
pub const GROUP_LOST: Reason = Reason("group-lost");
/// The change would make one of an entity that a group holds and one that it doesn't.
pub const GROUP_MIXED: Reason = Reason("group-mixed");
/// A solid would have less than no volume.
pub const INSIDE_OUT: Reason = Reason("inside-out");
/// The entities don't have the form that the step can take away.
pub const NOT_REMOVABLE: Reason = Reason("not-removable");
/// The faces beside a gap don't come together within the tolerance.
pub const NOT_SEWN: Reason = Reason("not-sewn");
