//! Writers, and a reader of our own format. Each writer maps the mesh's shapes to what its format calls them, and says so if it can't.

mod abaqus;
mod groups;
mod joined;
mod native;
mod put;
mod read;
mod sections;
mod vtk;

pub use abaqus::{NUMBER_TOO_LONG, abaqus};
pub use groups::{BAD_NAME, check_name};
pub use native::native;
pub use read::{NOT_A_MESH, read_native};
pub use sections::Solver;
pub use vtk::vtk;
