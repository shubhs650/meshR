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
use optimise::{Goals, optimise, quality};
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

/// A tetrahedron between elements shouldn't have a smaller sine of an angle between two faces: 11.5 degrees. The worst pyramids have 7 or 8.
const TOO_FLAT: f64 = 0.2;
/// How often to refine and improve the tetrahedra, at most. Two or three times mostly do.
const TRIES: usize = 6;
/// How many tetrahedra all tries after the first may have together. The second one always comes, since it takes the worst away. In a large mesh those after it cost more than they gain.
const AGAIN: usize = 1_000_000;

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

/// Rows of nodes, and the hexahedra, wedges and pyramids that were found among the tetrahedra between them
pub struct Rows {
    room: room::Room,
    nodes: usize,
}

impl Rows {
    /// Puts nodes in rows into a volume that has none inside but those of recovery, and looks for hexahedra and wedges among its tetrahedra. `cells` are the quadrilaterals
    /// of the skin, whose sides give the rows their directions, and `kept` are triangles that have to stay ones.
    pub fn new(mut volume: Volume, cells: &[[u32; 4]], kept: &[[u32; 3]], sizes: &dyn Sizes, options: Options) -> Result<Rows, Fault> {
        let nodes = front::fill(&mut volume, cells, sizes, options.limit)?;
        let quads = quads::quads(&volume);
        let found = find::cells(&volume, &quads);
        let (chosen, flat) = choose::select(&volume, &quads, found, kept);
        Ok(Rows { room: room::make(volume, &quads, chosen, &flat, options.rounds), nodes })
    }

    /// Refines and improves the rest of the volume. Where a tetrahedron is still too flat then, an element beside it gives way, and all of that is done again from the rows on. The best try counts.
    pub fn finish(mut self, sizes: &dyn Sizes, limit: usize) -> Result<(Volume, Outcome), Fault> {
        let (mut best, mut least) = self.once(sizes, limit)?;
        let mut flat = flat_ones(&best.0);
        let mut spent = 0;
        for _ in 1..TRIES {
            let corners: Vec<[Point; 4]> = flat.iter().map(|one| one.1).collect();
            if !self.room.relieve(&corners) {
                break;
            }
            // There is a good mesh already, so a try that needs too many elements only ends the search.
            let Ok((made, badness)) = self.once(sizes, limit) else { break };
            flat = flat_ones(&made.0);
            let count = made.0.tets.count();
            if badness < least {
                (best, least) = (made, badness);
            }
            spent += count;
            if spent + count > AGAIN {
                break;
            }
        }
        Ok(best)
    }

    /// One try, and how bad its flat tetrahedra are together
    fn once(&self, sizes: &dyn Sizes, limit: usize) -> Result<((Volume, Outcome), f64), Fault> {
        let mut made = self.volume();
        mesh_tet::refine(&mut made.0, sizes, mesh_tet::Options { limit })?;
        optimise(&mut made.0, Goals::default());
        let badness = flat_ones(&made.0).iter().map(|one| TOO_FLAT / one.0.max(1e-6) - 1.0).sum();
        Ok((made, badness))
    }

    /// The volume with those elements. The rest of it still has to be refined.
    pub fn volume(&self) -> (Volume, Outcome) {
        let (volume, [hexahedra, wedges, pyramids]) = self.room.result();
        (volume, Outcome { nodes: self.nodes, hexahedra, wedges, pyramids })
    }
}

/// Tetrahedra that are too flat, each with its smallest sine of an angle between two faces and its corners
fn flat_ones(volume: &Volume) -> Vec<(f64, [Point; 4])> {
    let tets = &volume.tets;
    let all = tets.all().map(|tet| tets.corners(tet).map(|node| tets.node(node)));
    all.map(|corners| (quality(corners.map(steps)), corners)).filter(|one| one.0 < TOO_FLAT).collect()
}

/// Takes hexahedra and wedges out of a volume at once.
pub fn combine(volume: &mut Volume, cells: &[[u32; 4]], kept: &[[u32; 3]], sizes: &dyn Sizes, options: Options) -> Result<Outcome, Fault> {
    let (made, outcome) = Rows::new(volume.clone(), cells, kept, sizes, options)?.volume();
    *volume = made;
    Ok(outcome)
}
