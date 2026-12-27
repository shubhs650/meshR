//! Hexahedra and wedges among tetrahedra, where no sweep goes: nodes in rows from the skin inwards, and tetrahedra that fill a cell together become one element.
//! `docs/algorithms/combine.md` describes the method and its limits.

mod choose;
mod find;
mod front;
mod grid;
mod measure;
mod quads;
mod room;
mod tops;

use exact::Point;
use fault::Fault;
use geom_api::vector::Vector;
use mesh_tet::Volume;
use size_field::Sizes;

#[derive(Clone, Copy, Debug)]
pub struct Options {
    /// The most elements that a mesh may have
    pub limit: usize,
    /// So many times all pyramids are placed anew after some elements have given way, and so many times more the tetrahedra are improved before. Later on only few change, so
    /// from then on one element after another gives way.
    pub rounds: usize,
}

impl Options {
    pub fn up_to(limit: usize) -> Options {
        Options { limit, rounds: 12 }
    }
}

/// What came of it
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Outcome {
    /// Nodes that the front put inside
    pub nodes: usize,
    pub hexahedra: usize,
    pub wedges: usize,
    pub pyramids: usize,
}

pub(crate) fn steps(point: Point) -> Vector {
    [point.x() as f64, point.y() as f64, point.z() as f64]
}

pub(crate) fn on_grid(place: Vector) -> Option<Point> {
    let [x, y, z] = place.map(|step| step.round());
    if x.is_finite() && y.is_finite() && z.is_finite() { Point::new(x as i64, y as i64, z as i64) } else { None }
}

/// Puts nodes in rows into a volume that has none inside but those of recovery, and takes hexahedra and wedges out of its tetrahedra. `cells` are the quadrilaterals
/// of the skin, whose sides give the rows their directions, and `kept` are triangles that have to stay ones. The rest of the volume still has to be refined.
pub fn combine(volume: &mut Volume, cells: &[[u32; 4]], kept: &[[u32; 3]], sizes: &dyn Sizes, options: Options) -> Result<Outcome, Fault> {
    let nodes = front::fill(volume, cells, sizes, options.limit)?;
    let quads = quads::quads(volume);
    let found = find::cells(volume, &quads);
    let (chosen, flat) = choose::select(volume, &quads, found, kept);
    let [hexahedra, wedges, pyramids] = room::take(volume, &quads, chosen, &flat, options.rounds);
    Ok(Outcome { nodes, hexahedra, wedges, pyramids })
}
