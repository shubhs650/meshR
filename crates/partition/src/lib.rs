//! Cuts solids along surfaces, so that each piece can be swept. The pieces share the new faces. `docs/algorithms/cut.md` and
//! `docs/algorithms/layers.md` have the method.

mod around;
mod beside;
mod between;
mod decompose;
mod follow;
mod layers;
mod lines;
mod overlap;
mod pieces;
mod rims;
mod ruled;
mod steps;

use fault::Reason;
use geom_shape::Surface;

pub use decompose::{Judge, Lacking, NO_CUTS, WORK, cut_corners, decompose};
pub use layers::cut_layers;
pub use overlap::{NOTHING_OVERLAPS, OVERLAP_UNCLEAR, keep_overlaps, part_overlaps};
pub use pieces::cut;
pub use ruled::ruled;
pub use steps::{cut_along, cut_around, cut_from, cut_through};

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
    /// Edges and vertices of the draft. Only the parts of the surface that touch some of them are used, or all if there are none.
    pub edges: Vec<usize>,
    pub vertices: Vec<usize>,
    /// If there are any, a part has to touch one of these edges too, so that it leads from the first ones to them.
    pub towards: Vec<usize>,
    /// Whether the surface ends where its parameters do. Others go on.
    pub ends: bool,
}

impl Cut {
    /// All through a solid
    pub fn through(surface: Surface) -> Cut {
        Cut { surface, edges: Vec::new(), vertices: Vec::new(), towards: Vec::new(), ends: false }
    }

    fn is_everywhere(&self) -> bool {
        self.edges.is_empty() && self.vertices.is_empty()
    }
}
