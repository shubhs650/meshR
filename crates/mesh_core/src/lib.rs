//! The mesh that every generator fills and every writer reads: nodes on the exact grid, elements of any mixture of
//! shapes, their tags, and who is whose neighbour.
//!
//! It stores shapes and never a solver's names. Those belong to the writers.

mod adjacency;
mod constraint;
mod frame;
mod mesh;
mod shape;

pub use adjacency::{Neighbours, Side};
pub use constraint::{Hold, Link, PointMass, Reach, Spring, Tie};
pub use frame::{Frame, OFF_GRID};
pub use mesh::{Block, Corner, Entity, Facet, Group, Joint, MATERIAL, Measure, Mesh, Region, Segment};
pub use section::{Profile, Section};
pub use shape::{SHAPES, Shape};
