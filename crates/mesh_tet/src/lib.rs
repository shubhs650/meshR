//! Fills a closed skin with tetrahedra. `docs/algorithms/tet-mesh.md` describes the method and its limits.

mod flips;
mod inside;
mod material;
mod order;
mod recover;
mod refine;
mod rows;
mod table;
mod tets;
mod volume;

pub use flips::{LARGEST_RING, best_fill};
pub use inside::{Half, before, deepest};
pub use material::{OPEN_SKIN, SIDES_DISAGREE};
pub use order::insertion_order;
pub use recover::{COINCIDENT, NOT_RECOVERED, Recovery, SKIN_CROSSES, TOO_COARSE};
pub use fault::TOO_MANY;
pub use refine::BAD_SIZE;
pub use tets::{ACROSS, EDGES, Found, NONE, Ring, Tets};
pub use volume::{Cell, GONE, SKIN_FOLDS, Volume};

use exact::Point;
use fault::Fault;
use geom_api::Geometry;
use size_field::Sizes;
use skin::Skin;

/// The Delaunay tetrahedra of the points within the whole grid. Point k is node k + 8. The error names two points in one
/// place.
pub fn delaunay(points: &[Point]) -> Result<Tets, [u32; 2]> {
    let mut tets = Tets::whole_grid();
    for &point in points {
        tets.add_node(point);
    }
    tets.insert_all(8)?;
    Ok(tets)
}

/// What the caller may choose
#[derive(Clone, Copy, Debug)]
pub struct Options {
    /// The most elements that a mesh may have. More are `too-many-elements`, before memory runs out.
    pub limit: usize,
}

impl Default for Options {
    fn default() -> Options {
        Options { limit: 50_000_000 }
    }
}

/// Fills each body with tetrahedra of the wanted sizes. All triangles of the skin are among their faces, though some may have
/// been split. `optimise` should come next.
pub fn fill(geometry: &dyn Geometry, skin: Skin, sizes: &dyn Sizes, options: Options) -> Result<Volume, Fault> {
    let mut volume = fill_skin(geometry, skin)?;
    refine(&mut volume, sizes, options)?;
    Ok(volume)
}

/// Adds nodes until tetrahedra have the wanted sizes.
pub fn refine(volume: &mut Volume, sizes: &dyn Sizes, options: Options) -> Result<(), Fault> {
    let frame = volume.skin.frame.clone();
    refine::refine(&frame, &mut volume.tets, volume.held.len() as u32, sizes, options.limit).map(|_| ())
}

/// Tetrahedra between the nodes of the skin alone, and those few inside that recovery needs
pub fn fill_skin(geometry: &dyn Geometry, skin: Skin) -> Result<Volume, Fault> {
    let (skin, mut tets, numbers, recovery) = recover::recover(geometry, skin)?;
    material::keep_material(geometry, &skin, &mut tets, &numbers)?;
    let held = vec![true; skin.nodes.len()];
    Ok(Volume { skin, tets, recovery, cells: Vec::new(), held })
}
