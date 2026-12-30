//! The only way in which the rest of the engine reaches geometry.
//!
//! A backend gives a `Topology`, which says how bodies, faces, edges and vertices bound each other, and answers a few
//! questions about their shape. It never shows how it stores them.
//!
//! Rules that every backend keeps:
//!
//! - Lengths are in the model's units, and all entities of one kind are numbered from 0.
//! - A face has a normal, `du × dv`. Its loops keep the face on their left, as seen with the normal pointing at the eye.
//! - A shell says of each face whether that normal points out of the body. So the side of the material is known at
//!   every face, and nobody has to fill a body from outside to find its cavities.
//! - There are no seams. A closed surface is periodic: its parameters may run past their period, and an edge that
//!   closes on itself needs no vertex. An importer removes the seams of its files.

mod geometry;
mod places;
mod topology;
pub mod vector;
mod view;

pub use geometry::{CurvePoint, Extent, Geometry, OnCurve, OnSurface, Range, SurfacePoint, Where, is_tip};
pub use places::{located, place_of};
pub use topology::{ACROSS, Body, BodyKind, Edge, EdgeUse, Face, FaceUse, Loop, NORMALS_DISAGREE, OPEN_SHELL, Shell, Topology, Vertex};
pub use view::View;
