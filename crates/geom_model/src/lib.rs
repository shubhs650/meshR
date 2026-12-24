//! Models made of surfaces with loops of curves, which answer as `geom_api` asks and can be changed.
//!
//! A `Draft` holds vertices, edges, faces and bodies while they change. `Draft::finish` measures each face, checks that everything
//! still fits together, and gives a `Model`. `Model::draft` leads back. `docs/algorithms/step-import.md` has the integrals.

mod draft;
mod finish;
mod integrals;
mod model;
mod trace;

pub use draft::{Draft, DraftBody, DraftEdge, DraftFace, DraftVertex, joined, turn_around};
pub use finish::{EDGE_OFF_SURFACE, Finished, LOOPS_REVERSED, OPEN_FACE, Origins, is_near, is_tip};
pub use integrals::length_of;
pub use trace::{Stretch, Trace};
pub use model::{FaceShape, Model, around, diagonal};
