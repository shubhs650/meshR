//! Raises the worst tetrahedra by flips and by moving nodes inside. `docs/algorithms/optimise.md` describes the method.

mod add;
mod refill;
mod shape;
mod smooth;
mod swap;

pub use shape::{quality, sines, uphill};

use std::collections::BTreeSet;

use exact::Point;
use geom_api::vector::Vector;
use mesh_tet::{Ring, Tets, Volume};

/// What to aim for
#[derive(Clone, Copy, Debug)]
pub struct Goals {
    /// Elements whose smallest or largest angle is closer than this to 0 or 180 degrees are worked on.
    pub angle: f64,
    /// How often to go through all of them, and then through those near one below half of that angle, at most
    pub rounds: [usize; 2],
}

impl Default for Goals {
    fn default() -> Goals {
        Goals { angle: 30.0, rounds: [4, 12] }
    }
}

/// What was done
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Outcome {
    pub swaps: usize,
    pub moves: usize,
    /// Nodes added inside, and taken away
    pub nodes: [usize; 2],
    pub rounds: usize,
    /// The smallest sine of an angle between two faces, before and after
    pub worst: [f64; 2],
}

struct Work<'a> {
    tets: &'a mut Tets,
    /// Nodes below this one are on the skin, and stay where they are.
    first_inside: u32,
    goal: f64,
    /// A step of a node has to raise the worst sine by this.
    gain: f64,
    ring: Ring,
    star: Vec<u32>,
    places: Vec<[Vector; 3]>,
    /// The last round in which an element at each node changed
    changed: Vec<u32>,
    round: u32,
    /// How many tetrahedra the search for fillings may still look at. It is slow, and in thin places all elements are bad.
    budget: u64,
    /// The same for how many faces `dig_node` may still look at
    digs: u64,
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
    let count = volume.tets.count() as u64;
    let mut work = Work {
        tets: &mut volume.tets,
        first_inside,
        goal: goals.angle.to_radians().sin(),
        gain: 0.01,
        ring: Ring::default(),
        star: Vec::new(),
        places: Vec::new(),
        changed: Vec::new(),
        round: 1,
        budget: 500_000 + 50 * count,
        digs: 100_000 + 5 * count,
    };
    work.changed = vec![1; work.tets.nodes().len()];
    let mut outcome = Outcome::default();
    outcome.worst[0] = work.worst();
    for node in first_inside..work.tets.nodes().len() as u32 {
        outcome.moves += work.centre(node) as usize;
    }
    let half = (0.5 * goals.angle).to_radians().sin();
    while outcome.rounds < goals.rounds[0] + goals.rounds[1] {
        let mut bad = work.all_bad();
        if outcome.rounds >= goals.rounds[0] {
            // Going on with all of them helps little. The worst ones deserve more, along with those next to them.
            work.gain = 0.003;
            let is_worst = |bad: &&Bad| bad.quality < half;
            let near: BTreeSet<u32> = bad.iter().take_while(is_worst).flat_map(|bad| bad.corners).collect();
            bad.retain(|bad| bad.corners.iter().any(|node| near.contains(node)));
        }
        let done = (outcome.swaps, outcome.moves, outcome.nodes);
        for &bad in &bad {
            // Where nothing has changed since the last try, there is nothing to find.
            let last = bad.corners.iter().fold(0, |last, &node| last.max(work.changed[node as usize]));
            if last + 1 < work.round && outcome.rounds != goals.rounds[0] || work.tets.corners(bad.tet) != bad.corners {
                continue;
            }
            if work.swap(bad.tet) {
                outcome.swaps += 1;
                continue;
            }
            let mut has_moved = false;
            for node in bad.corners {
                if node >= first_inside && work.smooth(node) {
                    outcome.moves += 1;
                    has_moved = true;
                    if work.quality_of(bad.corners) >= work.goal {
                        break;
                    }
                }
            }
            if !has_moved && bad.quality < half && outcome.rounds >= goals.rounds[0] {
                if work.drop_node(bad.tet) || work.refill_without_node(bad.tet) {
                    outcome.nodes[1] += 1;
                } else if work.add_node(bad.tet) {
                    outcome.nodes[0] += 1;
                } else if work.refill(bad.tet) {
                    outcome.swaps += 1;
                } else if work.dig_node(bad.tet) {
                    outcome.nodes[0] += 1;
                }
            }
        }
        outcome.rounds += 1;
        work.round += 1;
        if (outcome.swaps, outcome.moves, outcome.nodes) == done {
            if outcome.rounds > goals.rounds[0] {
                break;
            }
            outcome.rounds = goals.rounds[0];
        }
    }
    outcome.worst[1] = work.worst();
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

    /// The nearest point of the grid
    fn on_grid(&self, place: Vector) -> Option<(Point, Vector)> {
        let [x, y, z] = place.map(|step| step.round());
        // The conversion turns what isn't a number into 0, and all that is too large into something off the grid.
        if !(x.is_finite() && y.is_finite() && z.is_finite()) {
            return None;
        }
        Point::new(x as i64, y as i64, z as i64).map(|point| (point, [x, y, z]))
    }

    fn note_change(&mut self, corners: [u32; 4]) {
        for node in corners {
            self.changed[node as usize] = self.round;
        }
    }

    fn worst(&self) -> f64 {
        self.tets.all().fold(f64::INFINITY, |worst, tet| worst.min(self.quality_of(self.tets.corners(tet))))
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
