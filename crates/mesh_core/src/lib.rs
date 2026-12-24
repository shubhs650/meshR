//! The mesh that every generator fills and every writer reads: nodes on the exact grid, elements of any mixture of
//! shapes, their tags, and who is whose neighbour.
//!
//! It stores shapes and never a solver's names. Those belong to the writers.

mod adjacency;
mod frame;
mod mesh;
mod profile;
mod shape;

pub use adjacency::{Neighbours, Side};
pub use frame::{Frame, OFF_GRID};
pub use mesh::{Block, Corner, Entity, Facet, Group, Joint, MATERIAL, Measure, Mesh, Region, Section, Segment};
pub use profile::Profile;
pub use shape::{SHAPES, Shape};
