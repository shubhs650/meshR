//! Moves nodes inside of bodies where elements are bad, as where layers run into a side at a small angle. All nodes around such a place move together, so
//! that a fold can open (Garanzha et al. 2021).

use std::collections::{BTreeMap, BTreeSet, HashMap};

use arena::Id;
use fault::Fault;
use geom_api::vector::{Vector, add, between, cross, distance, dot, length, scale, sub};
use geom_api::{Face, Geometry};
use skin::{Middles, Skin, Spot};

use crate::faces::Cell;
use crate::layers::{Brick, Filled};

/// Where a corner has a smaller scaled Jacobian than this, nodes around it are moved.
const GOOD: f64 = 0.3;
/// What a corner of the right shape counts
const SQUARE: f64 = 3.0;
/// How many elements further
const RINGS: usize = 4;
/// How many steps are remembered for the next one
const MEMORY: usize = 8;
/// The most steps with one softness, and how often it is changed
const STEPS: usize = 40;
const ROUNDS: usize = 40;
/// The same while elements are turned over, since the softness falls slowly then
const ROUNDS_TURNED: usize = 200;
/// A round that lowers the sum by less than this part ends the work, if no element is turned over.
const WORTH: f64 = 1e-3;
/// In the end what each corner counts is taken to these powers, one after the other, so that the worst corners count more and more.
const POWERS: [f64; 3] = [2.0, 4.0, 8.0];

/// A corner of an element: its sides, each from one node to another, of which the first two are in the same end of the sweep, and the lengths that these
/// sides should keep. The volume of the sides has the sign of `way`. Between two corners of an element, some sides begin at one of them and some at the other.
struct Corner {
    sides: [[u32; 2]; 3],
    bends: [Vector; 3],
    lengths: [f64; 3],
    way: f64,
    is_wedge: bool,
}

impl Corner {
    fn sides(&self, at: &dyn Fn(u32) -> Vector) -> [Vector; 3] {
        [0, 1, 2].map(|k| add(sub(at(self.sides[k][1]), at(self.sides[k][0])), self.bends[k]))
    }

    /// The volume of its sides, each made as long as 1: 1 for a cube, and made 1 for a wedge with equal sides
    fn scaled_jacobian(&self, at: &dyn Fn(u32) -> Vector) -> f64 {
        let [a, b, c] = self.sides(at);
        let most = if self.is_wedge { 0.75f64.sqrt() } else { 1.0 };
        self.way * dot(cross(a, b), c) / (length(a) * length(b) * length(c)).max(f64::MIN_POSITIVE) / most
    }

    /// How far the corner is from a square one with sides of the wished lengths: the sum of the squares of its map over the volume to the power 2/3, where the
    /// volume is kept above 0 with some softness. Its change with each side comes with it. In a triangle the three corners pull alike, and it gets equal sides.
    fn energy(&self, sides: [Vector; 3], softness: f64) -> (f64, f64, [Vector; 3]) {
        let [a, b, c] = [0, 1, 2].map(|k| scale(sides[k], 1.0 / self.lengths[k]));
        let volume = self.way * dot(cross(a, b), c);
        let root = (softness * softness + volume * volume).sqrt();
        // The same as (volume + root) / 2, without a difference of nearly equal numbers
        let kept = if volume > 0.0 { (volume + root) / 2.0 } else { softness * softness / (2.0 * (root - volume)) };
        let squares = dot(a, a) + dot(b, b) + dot(c, c);
        let shrink = kept.powf(-2.0 / 3.0);
        let by_volume = -2.0 / 3.0 * squares * shrink * self.way / root;
        let change = |own: Vector, area: Vector| add(scale(own, 2.0 * shrink), scale(area, by_volume));
        let changes = [change(a, cross(b, c)), change(b, cross(c, a)), change(c, cross(a, b))];
        (squares * shrink, volume, [0, 1, 2].map(|k| scale(changes[k], 1.0 / self.lengths[k])))
    }
}

/// The corners of an element, with places for their lengths
fn corners(nodes: &[Vec<u32>; 2], bends: &HashMap<[u32; 2], Vector>) -> Vec<Corner> {
    let count = nodes[0].len();
    let mut corners = Vec::new();
    for (end, way) in [(0, 1.0), (1, -1.0)] {
        for k in 0..count {
            let node = nodes[end][k];
            let others = [nodes[end][(k + 1) % count], nodes[end][(k + count - 1) % count], nodes[1 - end][k]];
            let bends = others.map(|other| bends.get(&[node.min(other), node.max(other)]).copied().unwrap_or([0.0; 3]));
            corners.push(Corner { sides: others.map(|other| [node, other]), bends, lengths: [1.0; 3], way, is_wedge: count == 3 });
        }
    }
    corners
}

/// What the determinant of an element depends on halfway between two corners: a side between them, and one of the other sides from each. A wedge has the same ones as at its corners along the sides of its triangles.
fn halfway(nodes: &[Vec<u32>; 2]) -> Vec<Corner> {
    let count = nodes[0].len();
    let corner = |sides, way| Corner { sides, bends: [[0.0; 3]; 3], lengths: [1.0; 3], way, is_wedge: count == 3 };
    let mut corners = Vec::new();
    for k in 0..count {
        let up = |k: usize, end: usize| [nodes[end][k % count], nodes[1 - end][k % count]];
        let next = |end: usize, k: usize, step: usize| [nodes[end][k % count], nodes[end][(k + step) % count]];
        for (end, way) in [(0, 1.0), (1, -1.0)] {
            // Up the edge between the ends, with the next side from one of them and the last one from the other
            corners.push(corner([next(end, k, 1), next(1 - end, k, count - 1), up(k, end)], way));
            if count == 4 {
                corners.push(corner([next(end, k, 1), next(end, k, 3), up(k + 1, end)], way));
                corners.push(corner([next(end, k, 1), next(end, k + 1, 1), up(k, end)], way));
            }
        }
    }
    corners
}

/// Whether an element with straight sides is turned over somewhere, by its determinant at places on it
fn is_folded(nodes: &[Vec<u32>; 2], at: &dyn Fn(u32) -> Vector) -> bool {
    const STEPS: usize = 4;
    let [low, high] = [0, 1].map(|end| nodes[end].iter().map(|&node| at(node)).collect::<Vec<Vector>>());
    let part = |k: usize| k as f64 / STEPS as f64;
    let is_wedge = low.len() == 3;
    (0..=STEPS).any(|i| (0..=if is_wedge { STEPS - i } else { STEPS }).any(|j| {
        let (x, y) = (part(i), part(j));
        // How the place in an end changes with x and y, and the place itself
        let within = |end: &[Vector]| match end[..] {
            [a, b, c] => [sub(b, a), sub(c, a), add(a, add(scale(sub(b, a), x), scale(sub(c, a), y)))],
            _ => {
                let [a, b, c, d] = [0, 1, 2, 3].map(|k| end[k]);
                [between(sub(b, a), sub(c, d), y), between(sub(d, a), sub(c, b), x), between(between(a, b, x), between(d, c, x), y)]
            }
        };
        let [[low_x, low_y, below], [high_x, high_y, above]] = [&low, &high].map(|end| within(end));
        (0..=STEPS).any(|k| dot(cross(between(low_x, high_x, part(k)), between(low_y, high_y, part(k))), sub(above, below)) <= 0.0)
    }))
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

    /// The sum with what each corner counts taken to a power, the least volume, and the change with each place. A corner of the right shape pulls at its nodes alike with any power.
    fn value(&self, places: &[Vector], softness: f64, power: f64) -> (f64, f64, Vec<Vector>) {
        let (mut sum, mut least, mut changes) = (0.0, f64::INFINITY, vec![[0.0; 3]; places.len()]);
        for corner in &self.corners {
            let (own, volume, by_side) = corner.energy(corner.sides(&|node| self.at(places, node)), softness);
            let more = (own / SQUARE).powf(power - 1.0);
            sum += own * more / power;
            least = least.min(volume);
            for ([from, to], by) in corner.sides.iter().zip(by_side) {
                if let Some(&number) = self.number.get(to) {
                    changes[number] = add(changes[number], scale(by, more));
                }
                if let Some(&number) = self.number.get(from) {
                    changes[number] = sub(changes[number], scale(by, more));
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
            for (side, length) in corner.sides.iter().zip(corner.lengths) {
                for node in side {
                    if let Some(&number) = self.number.get(node) {
                        stiffness[number] += 2.0 / (length * length);
                    }
                }
            }
        }
        stiffness
    }

    /// Lowers the sum by the method of Broyden, Fletcher, Goldfarb and Shanno with a short memory (Nocedal 1980). Gives the last sum and least volume.
    fn lower(&self, places: &mut Vec<Vector>, softness: f64, power: f64, stiffness: &[f64]) -> (f64, f64) {
        let product = |a: &[Vector], b: &[Vector]| a.iter().zip(b).map(|(&a, &b)| dot(a, b)).sum::<f64>();
        let (mut sum, mut least, mut changes) = self.value(places, softness, power);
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
                let value = self.value(&next, softness, power);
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

impl Sum {
    /// Places where no element is turned over and the shapes are the best, beginning at some others
    fn open(&self, first: &[Vector]) -> Vec<Vector> {
        let stiffness = self.stiffness(first.len());
        let mut places = first.to_vec();
        let mut softness = 1.0;
        for round in 0..ROUNDS_TURNED {
            // The sum grows as the softness shrinks, so only two with the same one tell how much a round was worth.
            let before = self.value(&places, softness, 1.0).0;
            let (own, least) = self.lower(&mut places, softness, 1.0, &stiffness);
            // Garanzha's rule: the softness shrinks with the progress made, and slowly while elements are turned over. Once none is, half of it at least goes in each round.
            let progress = (1.0 - own / before).max(if least > 0.0 { 0.5 } else { 0.1 });
            let root = (softness * softness + least * least).sqrt();
            softness *= if least < 0.0 { 1.0 - progress * root / (least.abs() + root) } else { 1.0 - progress };
            if least > 0.0 && (before - own < WORTH * own && softness < 0.1 * least || round + 1 >= ROUNDS) {
                break;
            }
        }
        // A sum may be least with one bad corner among many good ones.
        let mut worst = self.worst(&places);
        for power in POWERS {
            if worst <= 0.0 {
                break;
            }
            let mut next = places.clone();
            self.lower(&mut next, 0.0, power, &stiffness);
            let after = self.worst(&next);
            if after > worst {
                (places, worst) = (next, after);
            }
        }
        places
    }
}

/// Does the same for cells of a face, which turn counterclockwise as seen with its normal towards the eye. Each corner counts as one of an element with an upright side of its own.
/// `long` says how long the side between two nodes should be.
pub fn open_face(geometry: &dyn Geometry, skin: &mut Skin, face: Id<Face>, cells: &[Cell], long: &dyn Fn(u32, u32) -> f64) -> Result<(), Fault> {
    let nodes: BTreeSet<u32> = cells.iter().flatten().copied().collect();
    let free: Vec<u32> = nodes.iter().copied().filter(|&node| matches!(skin.spots[node as usize], Spot::Face(..))).collect();
    let up: HashMap<u32, Vector> = nodes.iter().map(|&node| (node, geometry.on_face(face, geometry.project_to_face(face, skin.position(node)).uv).normal)).collect();
    let mut corners = Vec::new();
    for cell in cells {
        for (k, &node) in cell.iter().enumerate() {
            let [next, last] = [1, cell.len() - 1].map(|step| cell[(k + step) % cell.len()]);
            let lengths = [long(node, next), long(node, last), 1.0];
            corners.push(Corner { sides: [next, last, node].map(|other| [node, other]), bends: [[0.0; 3], [0.0; 3], up[&node]], lengths, way: 1.0, is_wedge: cell.len() == 3 });
        }
    }
    let sum = Sum {
        corners, number: free.iter().enumerate().map(|(number, &node)| (node, number)).collect(), fixed: nodes.iter().map(|&node| (node, skin.position(node))).collect(),
    };
    let first: Vec<Vector> = free.iter().map(|&node| skin.position(node)).collect();
    for (&node, place) in free.iter().zip(sum.open(&first)) {
        let on = geometry.project_to_face(face, place);
        skin.nodes[node as usize] = skin.frame.snap(on.point)?;
        skin.spots[node as usize] = Spot::Face(face, on.uv);
    }
    Ok(())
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
    let number: HashMap<u32, usize> = free.iter().enumerate().map(|(number, &node)| (node, number)).collect();
    let mut sum = Sum { corners: used.iter().flat_map(|&brick| corners(&bricks[brick], &bends)).collect(), number, fixed: HashMap::new() };
    let long = |corner: &mut Corner| corner.lengths = corner.sides.map(|side| distance(points[side[0] as usize], points[side[1] as usize]).max(f64::MIN_POSITIVE));
    for corner in &mut sum.corners {
        long(corner);
        sum.fixed.extend(corner.sides.iter().flatten().map(|&node| (node, points[node as usize])));
    }
    let first: Vec<Vector> = free.iter().map(|&node| points[node as usize]).collect();
    let mut places = sum.open(&first);
    // Elements may be turned over between corners that are all right. Then what is halfway between these counts too.
    let folded: Vec<usize> = used.iter().copied().filter(|&brick| is_folded(&bricks[brick], &|node| sum.at(&places, node))).collect();
    if !folded.is_empty() && sum.worst(&places) > 0.0 {
        let mut more: Vec<Corner> = folded.iter().flat_map(|&brick| halfway(&bricks[brick])).collect();
        more.iter_mut().for_each(long);
        sum.corners.append(&mut more);
        places = sum.open(&places);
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
