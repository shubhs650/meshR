//! Cuts solids along surfaces, so that each piece can be swept. The pieces share the new faces. `docs/algorithms/cut.md` has the method.

mod follow;
mod lines;
mod pieces;

use fault::Reason;
use geom_shape::Surface;

pub use pieces::cut;

/// The surface doesn't go through the solid.
pub const NOTHING_TO_CUT: Reason = Reason("nothing-to-cut");
/// The same piece would be on both sides of a new face.
pub const NOT_PARTED: Reason = Reason("not-parted");
/// The surface touches the solid somewhere, or a line on a face can't be followed.
pub const CUT_UNCLEAR: Reason = Reason("cut-unclear");

/// Where to cut
#[derive(Clone, Debug)]
pub struct Cut {
    pub surface: Surface,
    /// Edges of the draft. Only the parts of the surface that touch them are used, or all if there are none.
    pub from: Vec<usize>,
}
