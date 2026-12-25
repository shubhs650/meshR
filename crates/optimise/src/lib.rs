//! Raises the worst tetrahedra by flips and by moving nodes inside. `docs/algorithms/optimise.md` describes the method.

mod add;
mod refill;
mod shape;
mod smooth;
mod swap;

pub use shape::{parts, quality, uphill};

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
    /// Whether smaller gains do where all is close to flat
    takes_little: bool,
    ring: Ring,
    star: Vec<u32>,
    places: Vec<[Vector; 3]>,
    /// Counts the changes.
    clock: u64,
    /// When an element at each node changed last
    changed: Vec<u64>,
    /// When `smooth` last found no better place for each node
    settled: Vec<u64>,
    /// How many tetrahedra the search for fillings may still look at. It is slow, and in thin places all elements are bad. The second number is for flat elements alone.
    budgets: [u64; 2],
    /// The same for how many faces `dig_node` may still look at
    digs: [u64; 2],
    /// Which of the two numbers counts now
    purse: usize,
    /// How many elements the last rounds may still try. In a body thinner than its triangles are wide most elements are bad, and stay so.
    tries: u64,
}

/// An element to work on, if it is still there
#[derive(Clone, Copy)]
struct Bad {
    quality: f64,
    tet: u32,
    corners: [u32; 4],
}

/// The checker refuses an element that is a little worse than this.
const FLAT: f64 = 1e-5;
/// Where an element is worse than this, nothing around it may reach the usual gains.
const THIN: f64 = 2e-3;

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
        takes_little: false,
        ring: Ring::default(),
        star: Vec::new(),
        places: Vec::new(),
        clock: 1,
        changed: Vec::new(),
        settled: Vec::new(),
        // What is merely bad mustn't take all steps away from what the checker refuses.
        budgets: [500_000 + 50 * count, 5_000_000 + 100 * count],
        digs: [100_000 + 5 * count, 2_000_000 + 50 * count],
        purse: 0,
        tries: 500_000 + count,
    };
    work.changed = vec![1; work.tets.nodes().len()];
    let mut outcome = Outcome::default();
    outcome.worst[0] = work.worst();
    for node in first_inside..work.tets.nodes().len() as u32 {
        outcome.moves += work.centre(node) as usize;
    }
    // When the round before this one began
    let mut before = 0;
    // When all that depends on nothing but the elements at an element's nodes was tried on it, by its place
    let mut tried: Vec<u64> = Vec::new();
    let half = (0.5 * goals.angle).to_radians().sin();
    while outcome.rounds < goals.rounds[0] + goals.rounds[1] {
        let mut bad = work.all_bad();
        if outcome.rounds >= goals.rounds[0] {
            // Going on with all of them helps little. The worst ones deserve more, along with those next to them.
            if work.gain != 0.003 {
                work.gain = 0.003;
                work.settled.clear();
                tried.clear();
            }
            let limit = if work.tries > 0 { half } else { THIN };
            let near: BTreeSet<u32> = bad.iter().take_while(|bad| bad.quality < limit).flat_map(|bad| bad.corners).collect();
            bad.retain(|bad| bad.corners.iter().any(|node| near.contains(node)));
            work.tries = work.tries.saturating_sub(bad.len() as u64);
        }
        let done = (outcome.swaps, outcome.moves, outcome.nodes);
        let start = work.clock;
        let is_last_part = outcome.rounds >= goals.rounds[0];
        for &bad in &bad {
            // Where nothing has changed since the last try, there is nothing to find.
            let last = bad.corners.iter().fold(0, |last, &node| last.max(work.changed[node as usize]));
            if last <= before && outcome.rounds != goals.rounds[0] || work.tets.corners(bad.tet) != bad.corners {
                continue;
            }
            tried.resize(tried.len().max(bad.tet as usize + 1), 0);
            let is_new = tried[bad.tet as usize] < last;
            // Its quality is from the start of the round.
            let is_worst = bad.quality < half;
            work.purse = usize::from(bad.quality < FLAT);
            let mut has_changed = work.improve(bad, is_new, is_worst && is_last_part, &mut outcome);
            if !has_changed && is_last_part && bad.quality < THIN {
                // A little is better than nothing, but only where nothing else helps: after it, what helps more may not go any longer.
                work.takes_little = true;
                has_changed = work.improve(bad, is_new, true, &mut outcome);
                work.takes_little = false;
            }
            if !has_changed && (is_worst || !is_last_part) {
                tried[bad.tet as usize] = work.clock;
            }
        }
        outcome.rounds += 1;
        before = start;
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

    /// Tries on one element what may help, the cheapest first, until something does. `is_new` says that something at its nodes has changed since the last time, and
    /// `with_nodes` allows more elements and what is slow.
    fn improve(&mut self, bad: Bad, is_new: bool, with_nodes: bool, outcome: &mut Outcome) -> bool {
        if is_new && self.swap(bad.tet) {
            outcome.swaps += 1;
            return true;
        }
        let mut has_changed = false;
        for node in bad.corners {
            if node >= self.first_inside && self.smooth(node) {
                outcome.moves += 1;
                has_changed = true;
                if self.quality_of(bad.corners) >= self.goal {
                    break;
                }
            }
        }
        if has_changed || !with_nodes {
            return has_changed;
        }
        if is_new && self.drop_node(bad.tet) || self.refill_without_node(bad.tet) {
            outcome.nodes[1] += 1;
        } else if is_new && self.add_node(bad.tet) {
            outcome.nodes[0] += 1;
        } else if self.refill(bad.tet) {
            outcome.swaps += 1;
        } else if self.dig_node(bad.tet) {
            outcome.nodes[0] += 1;
        } else {
            return false;
        }
        true
    }

    /// How much a change has to raise the worst sine to be worth it. In a layer of a ten-thousandth of its width no sine is above 1e-4, and what is flat there
    /// still has to go.
    #[inline]
    fn step(&self, worst: f64, usual: f64) -> f64 {
        if self.takes_little { usual.min(1e-6 + 0.1 * worst.abs()) } else { usual }
    }

    fn note_change(&mut self, corners: [u32; 4]) {
        self.clock += 1;
        for node in corners {
            self.changed[node as usize] = self.clock;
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
