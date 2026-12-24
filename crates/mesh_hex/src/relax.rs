//! Moves nodes inside of bodies where elements are bad, as where layers run into a side at a small angle. All nodes around such a place move together, so
//! that a fold can open (Garanzha et al. 2021).

use std::collections::{BTreeMap, BTreeSet, HashMap};

use fault::Fault;
use geom_api::vector::{Vector, add, between, cross, dot, length, scale, sub};
use skin::{Middles, Skin, Spot};

use crate::layers::{Brick, Filled};

/// Where a corner has a smaller scaled Jacobian than this, nodes around it are moved.
const GOOD: f64 = 0.3;
/// How many elements further
const RINGS: usize = 4;
/// How often lengths are evened out along each row
const EVENER: usize = 4;
/// How many steps are remembered for the next one
const MEMORY: usize = 8;
/// The most steps with one softness, and how often it is changed
const STEPS: usize = 40;
const ROUNDS: usize = 40;
/// A round that lowers the sum by less than this part ends the work, if no element is turned over.
const WORTH: f64 = 1e-3;

/// A corner of an element: its node, the ends of the sides that leave it, of which the first two are in the same end of the sweep, and the lengths that these
/// sides should have. The volume of the sides has the sign of `way`.
struct Corner {
    node: u32,
    others: [u32; 3],
    bends: [Vector; 3],
    lengths: [f64; 3],
    way: f64,
    is_wedge: bool,
}

impl Corner {
    fn sides(&self, at: &dyn Fn(u32) -> Vector) -> [Vector; 3] {
        let own = at(self.node);
        [0, 1, 2].map(|k| add(sub(at(self.others[k]), own), self.bends[k]))
    }

    /// The volume of its sides, each made as long as 1: 1 for a cube, and made 1 for a wedge with equal sides
    fn scaled_jacobian(&self, at: &dyn Fn(u32) -> Vector) -> f64 {
        let [a, b, c] = self.sides(at);
        let most = if self.is_wedge { 0.75f64.sqrt() } else { 1.0 };
        self.way * dot(cross(a, b), c) / (length(a) * length(b) * length(c)).max(f64::MIN_POSITIVE) / most
    }

    /// The sides as seen from a corner of the right shape, where they are three units square to each other
    fn seen(&self, sides: [Vector; 3]) -> [Vector; 3] {
        let [a, b, c] = [0, 1, 2].map(|k| scale(sides[k], 1.0 / self.lengths[k]));
        // The sides of a triangle have 60 degrees between them.
        let b = if self.is_wedge { scale(sub(scale(b, 2.0), a), THIRD) } else { b };
        [a, b, c]
    }

    /// How far the corner is from the right shape: the sum of the squares of its map over the volume to the power 2/3, where the volume is kept above 0 with
    /// some softness. Its change with each side comes with it.
    fn energy(&self, sides: [Vector; 3], softness: f64) -> (f64, f64, [Vector; 3]) {
        let [a, b, c] = self.seen(sides);
        let volume = self.way * dot(cross(a, b), c);
        let root = (softness * softness + volume * volume).sqrt();
        // The same as (volume + root) / 2, without a difference of nearly equal numbers
        let kept = if volume > 0.0 { (volume + root) / 2.0 } else { softness * softness / (2.0 * (root - volume)) };
        let squares = dot(a, a) + dot(b, b) + dot(c, c);
        let shrink = kept.powf(-2.0 / 3.0);
        let by_volume = -2.0 / 3.0 * squares * shrink * self.way / root;
        let change = |own: Vector, area: Vector| add(scale(own, 2.0 * shrink), scale(area, by_volume));
        let (by_a, by_b, by_c) = (change(a, cross(b, c)), change(b, cross(c, a)), change(c, cross(a, b)));
        let (by_a, by_b) = if self.is_wedge { (sub(by_a, scale(by_b, THIRD)), scale(by_b, 2.0 * THIRD)) } else { (by_a, by_b) };
        let changes = [by_a, by_b, by_c];
        (squares * shrink, volume, [0, 1, 2].map(|k| scale(changes[k], 1.0 / self.lengths[k])))
    }
}

/// 1 over the root of 3
const THIRD: f64 = 0.577_350_269_189_625_8;

/// The corners of an element, with places for their lengths
fn corners(nodes: &[Vec<u32>; 2], bends: &HashMap<[u32; 2], Vector>) -> Vec<Corner> {
    let count = nodes[0].len();
    let mut corners = Vec::new();
    for (end, way) in [(0, 1.0), (1, -1.0)] {
        for k in 0..count {
            let node = nodes[end][k];
            let others = [nodes[end][(k + 1) % count], nodes[end][(k + count - 1) % count], nodes[1 - end][k]];
            let bends = others.map(|other| bends.get(&[node.min(other), node.max(other)]).copied().unwrap_or([0.0; 3]));
            corners.push(Corner { node, others, bends, lengths: [1.0; 3], way, is_wedge: count == 3 });
        }
    }
    corners
}

/// For sides with a middle node, what comes on top of the straight way to the other end in their direction at an end: four times what the middle is off
/// the straight side, the same at both ends
fn bends(skin: &Skin, filled: &Filled, truth: &Middles) -> HashMap<[u32; 2], Vector> {
    let mut bends = HashMap::new();
    for Brick { low, high, .. } in &filled.bricks {
        let count = low.len();
        let sides = (0..count).flat_map(|k| [[low[k], low[(k + 1) % count]], [high[k], high[(k + 1) % count]], [low[k], high[k]]]);
        for [a, b] in sides.map(|[a, b]| [a.min(b), a.max(b)]) {
            bends.entry([a, b]).or_insert_with(|| {
                let straight = between(skin.position(a), skin.position(b), 0.5);
                let middle = truth.find(a, b).or_else(|| filled.inside.get(&[a, b]).copied()).unwrap_or(straight);
                scale(sub(middle, straight), 4.0)
            });
        }
    }
    bends
}

/// How long the sides of elements should be: as long as those across from them on average, and those across from these. So a row that is squeezed at one place
/// gets its usual height there. Gives the length for each side.
fn lengths(bricks: &[[Vec<u32>; 2]], used: &[usize], points: &[Vector]) -> HashMap<[u32; 2], f64> {
    let key = |a: u32, b: u32| [a.min(b), a.max(b)];
    // Sides of an element that are across from each other
    let mut rows: Vec<Vec<[u32; 2]>> = Vec::new();
    for &brick in used {
        let [low, high] = &bricks[brick];
        let count = low.len();
        rows.push((0..count).map(|k| key(low[k], high[k])).collect());
        if count == 4 {
            rows.extend((0..2).map(|k| [k, k + 2].iter().flat_map(|&k| [low, high].map(|ring| key(ring[k], ring[(k + 1) % 4]))).collect()));
        } else {
            rows.extend((0..3).map(|k| [low, high].map(|ring| key(ring[k], ring[(k + 1) % 3])).to_vec()));
        }
    }
    let far = |[a, b]: [u32; 2]| length(sub(points[a as usize], points[b as usize])).max(f64::MIN_POSITIVE).ln();
    let mut lengths: HashMap<[u32; 2], f64> = rows.iter().flatten().map(|&side| (side, far(side))).collect();
    for _ in 0..EVENER {
        let mut sums: HashMap<[u32; 2], (f64, f64)> = HashMap::new();
        for row in &rows {
            let mean = row.iter().map(|side| lengths[side]).sum::<f64>() / row.len() as f64;
            for &side in row {
                let sum = sums.entry(side).or_insert((0.0, 0.0));
                *sum = (sum.0 + mean, sum.1 + 1.0);
            }
        }
        for (side, (sum, count)) in sums {
            lengths.insert(side, sum / count);
        }
    }
    lengths.into_iter().map(|(side, own)| (side, own.exp())).collect()
}

/// The sum over all corners, for places of the free nodes
struct Sum {
    corners: Vec<Corner>,
    /// Which of the unknown places a node has, if any
    number: HashMap<u32, usize>,
    fixed: HashMap<u32, Vector>,
}

impl Sum {
    fn at(&self, places: &[Vector], node: u32) -> Vector {
        self.number.get(&node).map_or_else(|| self.fixed[&node], |&number| places[number])
    }

    /// The sum, the least volume, and the change with each place
    fn value(&self, places: &[Vector], softness: f64) -> (f64, f64, Vec<Vector>) {
        let (mut sum, mut least, mut changes) = (0.0, f64::INFINITY, vec![[0.0; 3]; places.len()]);
        for corner in &self.corners {
            let (own, volume, by_side) = corner.energy(corner.sides(&|node| self.at(places, node)), softness);
            sum += own;
            least = least.min(volume);
            for (other, by) in corner.others.iter().zip(by_side) {
                if let Some(&number) = self.number.get(other) {
                    changes[number] = add(changes[number], by);
                }
                if let Some(&number) = self.number.get(&corner.node) {
                    changes[number] = sub(changes[number], by);
                }
            }
        }
        (sum, least, changes)
    }

    fn worst(&self, places: &[Vector]) -> f64 {
        self.corners.iter().map(|corner| corner.scaled_jacobian(&|node| self.at(places, node))).fold(f64::INFINITY, f64::min)
    }

    /// How stiffly each place is held if all corners have the right shape
    fn stiffness(&self, count: usize) -> Vec<f64> {
        let mut stiffness = vec![0.0; count];
        for corner in &self.corners {
            for (other, length) in corner.others.iter().zip(corner.lengths) {
                for node in [other, &corner.node] {
                    if let Some(&number) = self.number.get(node) {
                        stiffness[number] += 2.0 / (length * length);
                    }
                }
            }
        }
        stiffness
    }

    /// Lowers the sum by the method of Broyden, Fletcher, Goldfarb and Shanno with a short memory (Nocedal 1980). Gives the last sum and least volume.
    fn lower(&self, places: &mut Vec<Vector>, softness: f64, stiffness: &[f64]) -> (f64, f64) {
        let product = |a: &[Vector], b: &[Vector]| a.iter().zip(b).map(|(&a, &b)| dot(a, b)).sum::<f64>();
        let (mut sum, mut least, mut changes) = self.value(places, softness);
        // The last steps, by how much the changes differed after each, and 1 over the product of the two
        let mut memory: Vec<(Vec<Vector>, Vec<Vector>, f64)> = Vec::new();
        for _ in 0..STEPS {
            let mut way = changes.clone();
            let mut parts = Vec::new();
            for (step, turn, inverse) in memory.iter().rev() {
                let part = inverse * product(step, &way);
                way.iter_mut().zip(turn).for_each(|(way, &turn)| *way = sub(*way, scale(turn, part)));
                parts.push(part);
            }
            let ease = memory.last().map_or(1.0, |(_, turn, inverse)| {
                let own: f64 = turn.iter().zip(stiffness).map(|(&turn, stiffness)| dot(turn, turn) / stiffness).sum();
                1.0 / (inverse * own)
            });
            way.iter_mut().zip(stiffness).for_each(|(way, stiffness)| *way = scale(*way, ease / stiffness));
            for ((step, turn, inverse), part) in memory.iter().zip(parts.iter().rev()) {
                let back = inverse * product(turn, &way);
                way.iter_mut().zip(step).for_each(|(way, &step)| *way = add(*way, scale(step, part - back)));
            }
            let slope = product(&changes, &way);
            if !(slope > 0.0) {
                break;
            }
            let mut long = 1.0;
            let next = loop {
                let next: Vec<Vector> = places.iter().zip(&way).map(|(&place, &way)| sub(place, scale(way, long))).collect();
                let value = self.value(&next, softness);
                if value.0 <= sum - 1e-4 * long * slope {
                    break Some((next, value));
                }
                long *= 0.4;
                if long < 1e-6 {
                    break None;
                }
            };
            let Some((next, (lower, volume, after))) = next else { break };
            let step: Vec<Vector> = next.iter().zip(places.iter()).map(|(&next, &place)| sub(next, place)).collect();
            let turn: Vec<Vector> = after.iter().zip(&changes).map(|(&after, &before)| sub(after, before)).collect();
            let both = product(&step, &turn);
            if both > 0.0 {
                memory.push((step, turn, 1.0 / both));
                if memory.len() > MEMORY {
                    memory.remove(0);
                }
            }
            let is_little = sum - lower < 1e-2 * WORTH * sum;
            *places = next;
            (sum, least, changes) = (lower, volume, after);
            if is_little {
                break;
            }
        }
        (sum, least)
    }
}

/// Improves bad elements by moving nodes inside. Middles go along by half of what their ends move, and `truth` has those on the surface if there are any.
pub fn relax(skin: &mut Skin, filled: &mut Filled, truth: Option<&Middles>) -> Result<(), Fault> {
    let bends = truth.map_or_else(HashMap::new, |truth| bends(skin, filled, truth));
    let bricks: Vec<[Vec<u32>; 2]> = filled.bricks.iter().map(|brick| [brick.low.clone(), brick.high.clone()]).collect();
    let points: Vec<Vector> = (0..skin.nodes.len()).map(|node| skin.position(node as u32)).collect();
    let is_bad = |brick: &[Vec<u32>; 2]| corners(brick, &bends).iter().any(|corner| corner.scaled_jacobian(&|node| points[node as usize]) < GOOD);
    let mut around: HashMap<u32, Vec<usize>> = HashMap::new();
    for (number, brick) in bricks.iter().enumerate() {
        for &node in brick.iter().flatten().filter(|&&node| matches!(skin.spots[node as usize], Spot::Inside)) {
            around.entry(node).or_default().push(number);
        }
    }
    let mut near: BTreeSet<usize> = (0..bricks.len()).filter(|&number| is_bad(&bricks[number])).collect();
    let mut free: BTreeSet<u32> = BTreeSet::new();
    for _ in 0..RINGS {
        free = near.iter().flat_map(|&brick| bricks[brick].iter().flatten()).copied().filter(|node| around.contains_key(node)).collect();
        near = free.iter().flat_map(|node| &around[node]).copied().collect();
    }
    if free.is_empty() {
        return Ok(());
    }
    let used: Vec<usize> = near.into_iter().collect();
    let lengths = lengths(&bricks, &used, &points);
    let number: HashMap<u32, usize> = free.iter().enumerate().map(|(number, &node)| (node, number)).collect();
    let mut sum = Sum { corners: used.iter().flat_map(|&brick| corners(&bricks[brick], &bends)).collect(), number, fixed: HashMap::new() };
    for corner in &mut sum.corners {
        corner.lengths = corner.others.map(|other| lengths[&[corner.node.min(other), corner.node.max(other)]]);
        sum.fixed.insert(corner.node, points[corner.node as usize]);
    }
    let first: Vec<Vector> = free.iter().map(|&node| points[node as usize]).collect();
    let stiffness = sum.stiffness(first.len());
    let mut places = first.clone();
    let mut softness = 1.0;
    let mut before = f64::INFINITY;
    for _ in 0..ROUNDS {
        let (own, least) = sum.lower(&mut places, softness, &stiffness);
        // Garanzha's rule: the softness shrinks with the progress made, and slowly while elements are turned over.
        let progress = (1.0 - own / before).max(0.1);
        let root = (softness * softness + least * least).sqrt();
        softness *= if least < 0.0 { 1.0 - progress * root / (least.abs() + root) } else { 1.0 - progress };
        if least > 0.0 && before - own < WORTH * own && softness < 0.1 * least {
            break;
        }
        before = own;
    }
    if sum.worst(&places) <= sum.worst(&first) {
        return Ok(());
    }
    let mut moved: BTreeMap<u32, Vector> = BTreeMap::new();
    for ((&node, &place), &from) in free.iter().zip(&places).zip(&first) {
        skin.nodes[node as usize] = skin.frame.snap(place)?;
        moved.insert(node, sub(place, from));
    }
    for (ends, middle) in &mut filled.inside {
        for node in ends {
            if let Some(&by) = moved.get(node) {
                *middle = add(*middle, scale(by, 0.5));
            }
        }
    }
    Ok(())
}
