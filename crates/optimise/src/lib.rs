//! Raises the worst tetrahedra by flips and by moving nodes inside. `docs/algorithms/optimise.md` describes the method.

mod shape;
mod smooth;
mod swap;

pub use shape::{quality, sines, uphill};

use geom_api::vector::Vector;
use mesh_tet::{Ring, Tets, Volume};

/// What to aim for
#[derive(Clone, Copy, Debug)]
pub struct Goals {
    /// Elements whose smallest or largest angle is closer than this to 0 or 180 degrees are worked on.
    pub angle: f64,
    /// How often at most to go through all of them
    pub rounds: usize,
}

impl Default for Goals {
    fn default() -> Goals {
        Goals { angle: 30.0, rounds: 12 }
    }
}

/// What was done
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Outcome {
    pub swaps: usize,
    pub moves: usize,
    pub rounds: usize,
    /// The smallest sine of an angle between two faces, before and after
    pub worst: [f64; 2],
}

struct Work<'a> {
    tets: &'a mut Tets,
    /// Nodes below this one are on the skin, and stay where they are.
    first_inside: u32,
    goal: f64,
    ring: Ring,
    star: Vec<u32>,
    places: Vec<[Vector; 3]>,
}

/// An element to work on, if it is still there
#[derive(Clone, Copy)]
struct Bad {
    quality: f64,
    tet: u32,
    corners: [u32; 4],
}

/// Improves the elements until they are as good as the goal, or nothing here makes them better. The worst never gets worse,
/// and nodes and triangles of the skin stay as they are.
pub fn optimise(volume: &mut Volume, goals: Goals) -> Outcome {
    let first_inside = volume.skin.nodes.len() as u32;
    let mut work = Work {
        tets: &mut volume.tets,
        first_inside,
        goal: goals.angle.to_radians().sin(),
        ring: Ring::default(),
        star: Vec::new(),
        places: Vec::new(),
    };
    let mut outcome = Outcome::default();
    let mut bad = work.all_bad();
    outcome.worst[0] = bad.first().map_or(work.goal, |bad| bad.quality);
    for node in first_inside..work.tets.nodes().len() as u32 {
        outcome.moves += work.centre(node) as usize;
    }
    while outcome.rounds < goals.rounds {
        bad = work.all_bad();
        let (swaps, moves) = (outcome.swaps, outcome.moves);
        for &bad in &bad {
            if work.tets.corners(bad.tet) != bad.corners {
                continue;
            }
            if work.swap(bad.tet) {
                outcome.swaps += 1;
                continue;
            }
            for node in bad.corners {
                if node >= first_inside && work.smooth(node) {
                    outcome.moves += 1;
                    if work.quality_of(bad.corners) >= work.goal {
                        break;
                    }
                }
            }
        }
        outcome.rounds += 1;
        if (outcome.swaps, outcome.moves) == (swaps, moves) {
            break;
        }
    }
    outcome.worst[1] = work.all_bad().first().map_or(work.goal, |bad| bad.quality);
    outcome
}

impl Work<'_> {
    #[inline]
    fn place(&self, node: u32) -> Vector {
        let point = self.tets.node(node);
        [point.x() as f64, point.y() as f64, point.z() as f64]
    }

    #[inline]
    fn quality_of(&self, corners: [u32; 4]) -> f64 {
        quality(corners.map(|node| self.place(node)))
    }

    /// All elements below the goal, the worst first
    fn all_bad(&self) -> Vec<Bad> {
        let mut all: Vec<Bad> = self
            .tets
            .all()
            .map(|tet| {
                let corners = self.tets.corners(tet);
                Bad { quality: self.quality_of(corners), tet, corners }
            })
            .filter(|bad| bad.quality < self.goal)
            .collect();
        all.sort_unstable_by(|one, other| one.quality.total_cmp(&other.quality).then(one.tet.cmp(&other.tet)));
        all
    }
}
