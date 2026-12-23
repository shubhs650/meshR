//! Fills a closed skin with tetrahedra. `docs/algorithms/tet-mesh.md` describes the method and its limits.

mod flips;
mod material;
mod order;
mod recover;
mod table;
mod tets;
mod volume;

pub use flips::{LARGEST_RING, best_fill};
pub use material::{OPEN_SKIN, SIDES_DISAGREE};
pub use order::insertion_order;
pub use recover::{COINCIDENT, NOT_RECOVERED, Recovery, SKIN_CROSSES, TOO_COARSE};
pub use tets::{ACROSS, EDGES, Found, NONE, Ring, Tets};
pub use volume::Volume;

use exact::Point;
use fault::Fault;
use geom_api::Geometry;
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

/// Tetrahedra between the nodes of the skin alone
pub fn fill_skin(geometry: &dyn Geometry, skin: Skin) -> Result<Volume, Fault> {
    let (skin, mut tets, numbers, recovery) = recover::recover(geometry, skin)?;
    material::keep_material(geometry, &skin, &mut tets, &numbers)?;
    Ok(Volume { skin, tets, recovery })
}
