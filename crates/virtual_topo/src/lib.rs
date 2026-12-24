//! Merges and splits edges and faces for meshing, and leaves their curves and surfaces as they are.
//!
//! Everything works on a `geom_model::Draft`, and refuses what it can't do before it changes anything. `Draft::finish` then measures the
//! result. `docs/algorithms/virtual-topology.md` has the rules.

mod edges;
mod faces;

pub use edges::{EdgeMerge, merge_edges, plan_edge_merge, split_edge, split_ring};
pub use faces::{FaceMerge, is_tip_or_pole, merge_faces, places, plan_face_merge, split_face};

use fault::Reason;
use geom_api::vector::Vector;

/// These entities can't become one, or this one can't be cut there.
pub const NOT_JOINABLE: Reason = Reason("not-joinable");

/// How far the new shape is from the old one at the most, and where
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Deviation {
    pub distance: f64,
    pub at: Vector,
}

impl Deviation {
    pub fn or(self, other: Deviation) -> Deviation {
        if other.distance > self.distance { other } else { self }
    }
}
