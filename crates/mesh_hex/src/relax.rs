//! Moves nodes inside of bodies where elements are bad, as where layers run into a side at a small angle, and then those on faces and edges too, along these. All nodes around such a place
//! move together, so that a fold can open (Garanzha et al. 2021).

use std::collections::{BTreeMap, BTreeSet, HashMap};

use arena::Id;
use fault::Fault;
use geom_api::vector::{Vector, add, between, cross, distance, dot, length, scale, sub};
use geom_api::{Body, Edge, Face, Geometry, Vertex};
use skin::{Middles, Skin, Spot};

use crate::Bent;
use crate::faces::Cell;
use crate::layers::{Brick, Filled};

/// Where a corner has a smaller scaled Jacobian than this, nodes around it are moved.
const GOOD: f64 = 0.3;
/// The same for nodes on faces and edges
const GOOD_BESIDE: f64 = 0.5;
/// How often nodes on faces and edges are moved at most, and what a round has to be worth for another one
const SLIDES: usize = 8;
const LITTLE: f64 = 0.01;
/// How much more of the volume between the elements' sides and the surface of a solid may be lost, as a part of what was lost before, and how often a round is halved for that
const LOOSE: f64 = 0.05;
/// The mean distance between sides and the surface, as a part of their length, up to which it doesn't matter. In second order equal arcs of 25 degrees have as much, and straight sides of a twentieth of a degree.
const CLOSE: f64 = 8e-5;
const HALVES: usize = 3;
/// Scaled Jacobians that differ by less are the same.
const SAME: f64 = 1e-6;
/// The least determinant of an element as a part of its mean one, below which it must not get worse
const UNEVEN: f64 = 0.1;
/// How often places where elements are turned over between their corners are looked for
const FOLDS: usize = 5;
/// What a corner of the right shape counts
const SQUARE: f64 = 3.0;
/// A side that is shorter than this part of the longest one at the same corner has no length to keep, and should get this part of that one.
const NONE: f64 = 1e-6;
const THIN: f64 = 0.01;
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
/// sides should keep. The volume of the sides has the sign of `way`.
struct Corner {
    sides: [[u32; 2]; 3],
    bends: [Vector; 3],
    lengths: [f64; 3],
    way: f64,
    is_wedge: bool,
    /// Whether it is the same corner as another one, with straight sides
    is_again: bool,
}

impl Corner {
    fn sides(&self, at: &dyn Fn(u32) -> Vector) -> [Vector; 3] {
        [0, 1, 2].map(|k| add(sub(at(self.sides[k][1]), at(self.sides[k][0])), self.bends[k]))
    }

    fn scaled_jacobian(&self, at: &dyn Fn(u32) -> Vector) -> f64 {
        self.way * scaled_volume(self.sides(at), self.is_wedge)
    }

    fn energy(&self, sides: [Vector; 3], softness: f64) -> (f64, f64, [Vector; 3]) {
        energy(sides, self.lengths, self.way, softness)
    }
}

/// The lengths that three sides should keep: those that they have. One without any gets a part of the longest one: where a hole in each end of a shaft has a straight wall, both rims of the wall are at the same places halfway between the ends, and nothing can be made as long as 0.
fn wished(lengths: [f64; 3]) -> [f64; 3] {
    let longest = lengths.into_iter().fold(f64::MIN_POSITIVE, f64::max);
    lengths.map(|own| if own > NONE * longest { own } else { THIN * longest })
}

/// The volume of three sides, each made as long as 1: 1 for a cube, and made 1 for a wedge with equal sides
fn scaled_volume([a, b, c]: [Vector; 3], is_wedge: bool) -> f64 {
    let most = if is_wedge { 0.75f64.sqrt() } else { 1.0 };
    dot(cross(a, b), c) / (length(a) * length(b) * length(c)).max(f64::MIN_POSITIVE) / most
}

/// How far three sides are from square ones with the wished lengths: the sum of the squares of its map over the volume to the power 2/3, where the
/// volume is kept above 0 with some softness. Its change with each side comes with it. In a triangle the three corners pull alike, and it gets equal sides.
fn energy(sides: [Vector; 3], lengths: [f64; 3], way: f64, softness: f64) -> (f64, f64, [Vector; 3]) {
    let [a, b, c] = [0, 1, 2].map(|k| scale(sides[k], 1.0 / lengths[k]));
    let volume = way * dot(cross(a, b), c);
    let root = (softness * softness + volume * volume).sqrt();
    // The same as (volume + root) / 2, without a difference of nearly equal numbers
    let kept = if volume > 0.0 { (volume + root) / 2.0 } else { softness * softness / (2.0 * (root - volume)) };
    let squares = dot(a, a) + dot(b, b) + dot(c, c);
    let shrink = kept.powf(-2.0 / 3.0);
    let by_volume = -2.0 / 3.0 * squares * shrink * way / root;
    let change = |own: Vector, area: Vector| add(scale(own, 2.0 * shrink), scale(area, by_volume));
    let changes = [change(a, cross(b, c)), change(b, cross(c, a)), change(c, cross(a, b))];
    (squares * shrink, volume, [0, 1, 2].map(|k| scale(changes[k], 1.0 / lengths[k])))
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
            corners.push(Corner { sides: others.map(|other| [node, other]), bends, lengths: [1.0; 3], way, is_wedge: count == 3, is_again: false });
        }
    }
    corners
}

/// The same, and once more with straight sides where sides bend, so that elements of second order are good by both. In a thin curved layer that can't be, so corners that are turned over with straight sides don't count.
fn corners_twice(nodes: &[Vec<u32>; 2], bends: &HashMap<[u32; 2], Vector>, at: &dyn Fn(u32) -> Vector) -> Vec<Corner> {
    let mut all = corners(nodes, bends);
    if !bends.is_empty() {
        let again = corners(nodes, &HashMap::new()).into_iter().map(|corner| Corner { is_again: true, ..corner });
        all.extend(again.filter(|corner| corner.scaled_jacobian(at) > 0.0));
    }
    all
}

/// A place in an element: how the element goes on there in its three directions. Each is a sum of sides between two nodes, with what each of these counts, and what bent sides add.
struct Place {
    sides: [Vec<([u32; 2], f64)>; 3],
    bends: [Vector; 3],
    lengths: [f64; 3],
    is_wedge: bool,
}

impl Place {
    fn sides(&self, at: &dyn Fn(u32) -> Vector) -> [Vector; 3] {
        [0, 1, 2].map(|k| self.sides[k].iter().fold(self.bends[k], |sum, &([from, to], part)| add(sum, scale(sub(at(to), at(from)), part))))
    }
}

/// How many steps from one side of an element to the other its determinant is looked at in
const GRID: usize = 4;

/// What the corners of an end of an element and the sides after each of them count at a place in it, each with how that changes with the two coordinates there. A side bends by `x (1 - x)` times how much it does.
fn counting(count: usize, [x, y]: [f64; 2]) -> [[[f64; 3]; 4]; 2] {
    const NONE: [f64; 3] = [0.0; 3];
    if count == 3 {
        let z = 1.0 - x - y;
        return [[[-1.0, -1.0, z], [1.0, 0.0, x], [0.0, 1.0, y], NONE], [[z - x, -x, z * x], [y, x, x * y], [-y, z - y, y * z], NONE]];
    }
    let (a, b, along, up) = (1.0 - x, 1.0 - y, x * (1.0 - x), y * (1.0 - y));
    let (by_x, by_y) = (1.0 - 2.0 * x, 1.0 - 2.0 * y);
    [
        [[-b, -a, a * b], [b, -x, x * b], [y, x, x * y], [-y, a, a * y]],
        [[by_x * b, -along, along * b], [up, by_y * x, up * x], [by_x * y, along, along * y], [-up, by_y * a, up * a]],
    ]
}

/// The corners of an element and how its sides bend, with the first corner at any one
struct Shape {
    count: usize,
    nodes: [[u32; 4]; 2],
    /// By its end, those from each corner to the next one, and the upright ones
    around: [[Vector; 4]; 2],
    upright: [Vector; 4],
}

impl Shape {
    fn of(brick: &[Vec<u32>; 2], bends: &HashMap<[u32; 2], Vector>, turn: usize) -> Shape {
        let count = brick[0].len();
        let node = |end: usize, k: usize| brick[end][(k + turn) % count];
        let bend = |a: u32, b: u32| if bends.is_empty() { [0.0; 3] } else { bends.get(&[a.min(b), a.max(b)]).copied().unwrap_or([0.0; 3]) };
        let all = [0, 1, 2, 3];
        Shape {
            count, nodes: [0, 1].map(|end| all.map(|k| node(end, k))), around: [0, 1].map(|end| all.map(|k| bend(node(end, k), node(end, k + 1)))),
            upright: all.map(|k| bend(node(0, k), node(1, k))),
        }
    }

    /// How the place at some coordinates changes with each of them, for corners at some places
    fn sides(&self, corners: &[[Vector; 4]; 2], [x, y, z]: [f64; 3]) -> [Vector; 3] {
        let [of_corners, of_sides] = counting(self.count, [x, y]);
        let [ground, arch] = [[1.0 - z, z], [z * (1.0 - z), 1.0 - 2.0 * z]];
        let mut sides = [[0.0; 3]; 3];
        for k in 0..self.count {
            for (way, side) in sides.iter_mut().enumerate() {
                let [by_corner, by_side] = [of_corners[k][way], of_sides[k][way]];
                for end in [0, 1] {
                    let part = if way < 2 { ground[end] } else if end == 0 { -1.0 } else { 1.0 };
                    *side = add(*side, add(scale(corners[end][k], part * by_corner), scale(self.around[end][k], part * by_side)));
                }
                *side = add(*side, scale(self.upright[k], arch[way / 2] * by_corner));
            }
        }
        sides
    }

    /// The places at which an element is looked at
    fn grid(&self) -> Vec<[f64; 3]> {
        let ground = (0..=GRID).flat_map(|i| (0..=GRID).map(move |j| (i, j))).filter(|&(i, j)| self.count == 4 || i + j <= GRID);
        ground.flat_map(|(i, j)| (0..=GRID).map(move |k| [i, j, k].map(|k| k as f64 / GRID as f64))).collect()
    }

    fn determinant(&self, corners: &[[Vector; 4]; 2], place: [f64; 3]) -> f64 {
        let [a, b, c] = self.sides(corners, place);
        dot(cross(a, b), c)
    }

    fn place(&self, [x, y, z]: [f64; 3]) -> Place {
        let ends = |side: [usize; 2], part: f64| [(0, 1.0 - z), (1, z)].map(|(end, by)| (side.map(|k| self.nodes[end][k]), part * by));
        let both = |one: ([usize; 2], f64), other: ([usize; 2], f64)| [ends(one.0, one.1), ends(other.0, other.1)].concat();
        let [of_corners, _] = counting(self.count, [x, y]);
        let along = if self.count == 3 { ends([0, 1], 1.0).to_vec() } else { both(([0, 1], 1.0 - y), ([3, 2], y)) };
        let up = if self.count == 3 { ends([0, 2], 1.0).to_vec() } else { both(([0, 3], 1.0 - x), ([1, 2], x)) };
        let upright = (0..self.count).map(|k| ([self.nodes[0][k], self.nodes[1][k]], of_corners[k][2])).collect();
        Place { sides: [along, up, upright], bends: self.sides(&[[[0.0; 3]; 4]; 2], [x, y, z]), lengths: [1.0; 3], is_wedge: self.count == 3 }
    }
}

/// The places of an element where it is turned over, by its determinant. In a wedge each of them comes three times, since the way from one corner of a triangle to the others isn't better than from the next one.
fn folds(brick: &[Vec<u32>; 2], bends: &HashMap<[u32; 2], Vector>, at: &dyn Fn(u32) -> Vector) -> Vec<Place> {
    let shape = Shape::of(brick, bends, 0);
    let corners = shape.nodes.map(|end| end.map(at));
    let mut found = Vec::new();
    for [x, y, z] in shape.grid() {
        if shape.determinant(&corners, [x, y, z]) <= 0.0 {
            found.push(shape.place([x, y, z]));
            if shape.count == 3 {
                // The same place by the coordinates from the other two corners
                let last = 1.0 - x - y;
                found.extend([(1, [y, last, z]), (2, [last, x, z])].map(|(turn, own)| Shape::of(brick, bends, turn).place(own)));
            }
        }
    }
    found
}

/// The least determinant within an element as a part of its mean one
fn evenness(brick: &[Vec<u32>; 2], bends: &HashMap<[u32; 2], Vector>, at: &dyn Fn(u32) -> Vector) -> f64 {
    let shape = Shape::of(brick, bends, 0);
    let corners = shape.nodes.map(|end| end.map(at));
    let all: Vec<f64> = shape.grid().into_iter().map(|place| shape.determinant(&corners, place)).collect();
    let (least, sum) = all.iter().fold((f64::INFINITY, 0.0), |(least, sum), &own| (least.min(own), sum + own));
    least * all.len() as f64 / sum.max(f64::MIN_POSITIVE)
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
    /// Their nodes are numbers of free places, and those from there on are fixed ones.
    corners: Vec<Corner>,
    /// Places in elements that count like corners
    within: Vec<Place>,
    number: HashMap<u32, u32>,
    fixed: Vec<Vector>,
    /// In which directions each free place may move
    ways: Vec<Free>,
}

/// In which directions a node may move
#[derive(Clone, Copy, Debug)]
enum Free {
    All,
    /// Square to this direction, on a face
    Across(Vector),
    /// Along this direction, on an edge
    Along(Vector),
}

impl Free {
    fn of(self, way: Vector) -> Vector {
        match self {
            Free::All => way,
            Free::Across(normal) => sub(way, scale(normal, dot(way, normal))),
            Free::Along(tangent) => scale(tangent, dot(way, tangent)),
        }
    }
}

impl Sum {
    /// `free` has the nodes that may move.
    fn new(free: &[u32]) -> Sum {
        Sum { corners: Vec::new(), within: Vec::new(), number: free.iter().zip(0..).map(|(&node, number)| (node, number)).collect(), fixed: Vec::new(), ways: vec![Free::All; free.len()] }
    }

    /// The number of a node. `at` has its place.
    fn number(&mut self, node: u32, at: &dyn Fn(u32) -> Vector) -> u32 {
        *self.number.entry(node).or_insert_with(|| {
            self.fixed.push(at(node));
            (self.ways.len() + self.fixed.len() - 1) as u32
        })
    }

    /// Takes a corner in.
    fn take(&mut self, mut corner: Corner, at: &dyn Fn(u32) -> Vector) {
        corner.sides = corner.sides.map(|side| side.map(|node| self.number(node, at)));
        self.corners.push(corner);
    }

    /// Takes a place within an element in, whose sides should keep their lengths.
    fn take_within(&mut self, mut place: Place, at: &dyn Fn(u32) -> Vector) {
        place.lengths = wished([0, 1, 2].map(|k| place.sides[k].iter().map(|&([from, to], part)| part * distance(at(from), at(to))).sum()));
        place.sides.iter_mut().flatten().for_each(|side| side.0 = side.0.map(|node| self.number(node, at)));
        self.within.push(place);
    }

    fn at(&self, places: &[Vector], node: u32) -> Vector {
        let node = node as usize;
        if node < places.len() { places[node] } else { self.fixed[node - places.len()] }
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
                if let Some(change) = changes.get_mut(*to as usize) {
                    *change = add(*change, scale(by, more));
                }
                if let Some(change) = changes.get_mut(*from as usize) {
                    *change = sub(*change, scale(by, more));
                }
            }
        }
        for place in &self.within {
            let (own, volume, by_side) = energy(place.sides(&|node| self.at(places, node)), place.lengths, 1.0, softness);
            let more = (own / SQUARE).powf(power - 1.0);
            sum += own * more / power;
            least = least.min(volume);
            for (sides, by) in place.sides.iter().zip(by_side) {
                for &([from, to], part) in sides {
                    if let Some(change) = changes.get_mut(to as usize) {
                        *change = add(*change, scale(by, more * part));
                    }
                    if let Some(change) = changes.get_mut(from as usize) {
                        *change = sub(*change, scale(by, more * part));
                    }
                }
            }
        }
        changes.iter_mut().zip(&self.ways).for_each(|(change, free)| *change = free.of(*change));
        (sum, least, changes)
    }

    /// The least scaled Jacobian of the corners as they are, and with straight sides where theirs bend
    fn worst(&self, places: &[Vector]) -> [f64; 2] {
        let at = |node: u32| self.at(places, node);
        let mut worst = [f64::INFINITY; 2];
        for corner in &self.corners {
            let own = &mut worst[usize::from(corner.is_again)];
            *own = own.min(corner.scaled_jacobian(&at));
        }
        for place in &self.within {
            worst[0] = worst[0].min(scaled_volume(place.sides(&at), place.is_wedge));
        }
        worst
    }

    fn is_folded(&self, places: &[Vector]) -> bool {
        self.worst(places).iter().any(|&worst| worst <= 0.0)
    }

    /// Whether the worst corner is better at some places than at others, as it is or with straight sides, and by the other of the two no worse. If nothing can change it, the rest has to be better.
    fn is_better(&self, one: &[Vector], other: &[Vector]) -> bool {
        let [own, before] = [self.worst(one), self.worst(other)];
        let is_as_good = [0, 1].iter().all(|&k| own[k] >= before[k] - SAME);
        let sum = |places: &[Vector]| self.value(places, 0.0, POWERS[2]).0;
        is_as_good && ([0, 1].iter().any(|&k| own[k] > before[k] + SAME) || own.iter().all(|&own| own > 0.0) && sum(one) < sum(other))
    }

    /// How stiffly each place is held if all corners have the right shape
    fn stiffness(&self, count: usize) -> Vec<f64> {
        let mut stiffness = vec![0.0; count];
        let mut hold = |side: &[u32; 2], part: f64, length: f64| {
            for &node in side {
                if let Some(own) = stiffness.get_mut(node as usize) {
                    *own += 2.0 * part * part / (length * length);
                }
            }
        };
        for corner in &self.corners {
            corner.sides.iter().zip(corner.lengths).for_each(|(side, length)| hold(side, 1.0, length));
        }
        for place in &self.within {
            place.sides.iter().zip(place.lengths).for_each(|(sides, length)| sides.iter().for_each(|(side, part)| hold(side, *part, length)));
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
        // Where nothing is turned over, nothing has to be opened either.
        let mut softness = if self.value(first, 0.0, 1.0).1 > 0.0 { 0.0 } else { 1.0 };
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
        for power in POWERS {
            if self.is_folded(&places) {
                break;
            }
            let mut next = places.clone();
            self.lower(&mut next, 0.0, power, &stiffness);
            if self.is_better(&next, &places) {
                places = next;
            }
        }
        places
    }
}

impl Sum {
    /// Does the same for nodes of which some are on faces and edges. They move in the planes and along the lines that touch these where they are, and go back to the faces and edges after
    /// each round. `fits` says of places for all of them whether they may go there.
    fn slide(&mut self, geometry: &dyn Geometry, first: &[Vector], mut spots: Vec<Spot>, fits: &dyn Fn(&Sum, &[Vector], &[Spot]) -> bool) -> (Vec<Vector>, Vec<Spot>) {
        let mut places = first.to_vec();
        for _ in 0..SLIDES {
            self.ways = spots.iter().map(|spot| match *spot {
                Spot::Face(face, uv) => Free::Across(geometry.on_face(face, uv).normal),
                Spot::Edge(edge, t) => {
                    let first = geometry.on_edge(edge, t).first;
                    Free::Along(scale(first, 1.0 / length(first).max(f64::MIN_POSITIVE)))
                }
                Spot::Inside | Spot::Vertex(_) => Free::All,
            }).collect();
            let far = self.open(&places);
            let back = |part: f64| -> (Vec<Vector>, Vec<Spot>) {
                far.iter().zip(&places).zip(&spots).map(|((&far, &place), &spot)| (if part < 1.0 { add(place, scale(sub(far, place), part)) } else { far }, spot)).map(|(place, spot)| match spot {
                    Spot::Face(face, _) => {
                        let near = geometry.project_to_face(face, place);
                        (near.point, Spot::Face(face, near.uv))
                    }
                    Spot::Edge(edge, _) => {
                        let near = geometry.project_to_edge(edge, place);
                        (near.point, Spot::Edge(edge, near.t))
                    }
                    Spot::Inside | Spot::Vertex(_) => (place, spot),
                }).unzip()
            };
            let found = (0..=HALVES).map(|times| back(0.5f64.powi(times as i32))).find(|(next, on)| fits(self, next, on));
            let Some((next, on)) = found.filter(|next| self.is_better(&next.0, &places)) else { break };
            let [after, before] = [self.worst(&next), self.worst(&places)];
            let worth = [0, 1].iter().filter(|&&k| after[k].is_finite()).map(|&k| after[k] - before[k]).fold(0.0, f64::max);
            (places, spots) = (next, on);
            if worth < LITTLE || spots.iter().all(|spot| matches!(spot, Spot::Inside)) {
                break;
            }
        }
        (places, spots)
    }
}

/// A straight line between two nodes along a face or an edge that bends. It lies off the surface in its middle, and what is lost there of the volume must not grow much.
struct Chord {
    /// The end where the surface is looked at, and the other one
    ends: [u32; 2],
    solid: usize,
    /// How much of its bend a side with a middle node gave up, from 0 to 1
    given: f64,
}

/// The chords of solids of which some elements are bad. Bodies that share nodes count as one, since most are the pieces of a solid that was cut, and one of them may lose what another one gains.
struct Chords<'g> {
    geometry: &'g dyn Geometry,
    /// The middle nodes' way is lost otherwise than a straight side.
    is_second: bool,
    all: Vec<Chord>,
    /// Those that begin or end at a node
    at: HashMap<u32, Vec<usize>>,
    /// By the body, the least number of one in the same solid
    solids: Vec<usize>,
    /// By the solid, how much more may be lost
    left: Vec<f64>,
}

/// By the body, the least number of one that is joined to it by nodes, also through others
fn joined(filled: &Filled, bodies: usize, nodes: usize) -> Vec<usize> {
    let mut solids: Vec<usize> = (0..bodies).collect();
    let mut first: Vec<Option<usize>> = vec![None; nodes];
    let root = |solids: &[usize], mut body: usize| {
        while solids[body] != body {
            body = solids[body];
        }
        body
    };
    for brick in &filled.bricks {
        for &node in brick.low.iter().chain(&brick.high) {
            let other = *first[node as usize].get_or_insert(brick.body.index());
            if other != brick.body.index() {
                let [one, other] = [brick.body.index(), other].map(|body| root(&solids, body));
                solids[one.max(other)] = one.min(other);
            }
        }
    }
    (0..bodies).map(|body| root(&solids, body)).collect()
}

impl<'g> Chords<'g> {
    /// `bad` has the numbers of the elements that may change.
    fn new(geometry: &'g dyn Geometry, skin: &Skin, filled: &Filled, bad: &BTreeSet<usize>, bent: Option<&Bent>) -> Chords<'g> {
        let topology = geometry.topology();
        let count = topology.bodies.len();
        let mut chords = Chords { geometry, is_second: bent.is_some(), all: Vec::new(), at: HashMap::new(), solids: Vec::new(), left: vec![0.0; count] };
        if bad.is_empty() {
            return chords;
        }
        chords.solids = joined(filled, count, skin.nodes.len());
        let used: BTreeSet<usize> = bad.iter().map(|&brick| chords.solids[filled.bricks[brick].body.index()]).collect();
        // The sides with both nodes on faces, edges or vertices, by their solid
        let mut sides: BTreeMap<[u32; 2], usize> = BTreeMap::new();
        let is_beside = |node: u32| !matches!(skin.spots[node as usize], Spot::Inside);
        for brick in &filled.bricks {
            let solid = chords.solids[brick.body.index()];
            if !used.contains(&solid) {
                continue;
            }
            let count = brick.low.len();
            for k in 0..count {
                let next = (k + 1) % count;
                for [a, b] in [[brick.low[k], brick.low[next]], [brick.high[k], brick.high[next]], [brick.low[k], brick.high[k]]] {
                    if is_beside(a) && is_beside(b) {
                        sides.insert([a.min(b), a.max(b)], solid);
                    }
                }
            }
        }
        let mut given: HashMap<[u32; 2], f64> = HashMap::new();
        for (middles, &([a, b], far)) in bent.iter().flat_map(|(middles, off, _)| off.iter().map(move |own| (middles, own))) {
            let kept = distance(middles.get(a, b), between(skin.position(a), skin.position(b), 0.5));
            given.insert([a.min(b), a.max(b)], if far > 0.0 { far / (far + kept) } else { 0.0 });
        }
        // Where a cut's face between two pieces is, one of them has what the other one lacks.
        let is_within: Vec<bool> = topology.all_sides().into_iter().map(|sides| sides.iter().all(Option::is_some)).collect();
        let mut borders: HashMap<Id<Face>, (BTreeSet<Id<Edge>>, BTreeSet<Id<Vertex>>)> = HashMap::new();
        for ([a, b], solid) in sides {
            for ends in [[a, b], [b, a]] {
                let [spot, other] = ends.map(|node| skin.spots[node as usize]);
                let is_along = match spot {
                    Spot::Face(face, _) if !is_within[face.index()] => {
                        let (edges, vertices) = borders.entry(face).or_insert_with(|| {
                            let edges: BTreeSet<Id<Edge>> = topology.faces[face].loops.iter().flat_map(|own| &own.edges).map(|step| step.edge).collect();
                            let ends = edges.iter().filter_map(|&edge| topology.edges[edge].ends).flatten().collect();
                            (edges, ends)
                        });
                        match other {
                            Spot::Face(there, _) => there == face,
                            Spot::Edge(edge, _) => edges.contains(&edge),
                            Spot::Vertex(vertex) => vertices.contains(&vertex),
                            Spot::Inside => false,
                        }
                    }
                    Spot::Edge(edge, _) => match other {
                        Spot::Edge(there, _) => there == edge,
                        Spot::Vertex(vertex) => topology.edges[edge].ends.is_some_and(|ends| ends.contains(&vertex)),
                        Spot::Inside | Spot::Face(..) => false,
                    },
                    Spot::Inside | Spot::Vertex(_) | Spot::Face(..) => false,
                };
                if is_along {
                    let number = chords.all.len();
                    ends.into_iter().for_each(|node| chords.at.entry(node).or_default().push(number));
                    chords.all.push(Chord { ends, solid, given: given.get(&[a, b]).copied().unwrap_or(0.0) });
                }
            }
        }
        for solid in used {
            let own: Vec<usize> = (0..chords.all.len()).filter(|&number| chords.all[number].solid == solid).collect();
            let lost = chords.lost(&own, &|node| (skin.position(node), skin.spots[node as usize]));
            let squares: f64 = own.iter().map(|&number| chords.all[number].ends).map(|[a, b]| distance(skin.position(a), skin.position(b)).powi(2)).sum();
            chords.left[solid] = (CLOSE * squares - lost).max(LOOSE * lost);
        }
        chords
    }

    /// Those at some nodes
    fn beside(&self, nodes: &[u32]) -> Vec<usize> {
        let own: BTreeSet<usize> = nodes.iter().filter_map(|node| self.at.get(node)).flatten().copied().collect();
        own.into_iter().collect()
    }

    /// The areas between some of the lines and the surface, for places of the nodes. `off` is how far the other end is off the line that touches the surface at the first one. Between an
    /// arc of an angle a and its chord there is off * long / 6, as off is long * a / 2. Between the arc and a parabola through its middle there is a 120th of off³ / long, and of the first area
    /// as much comes on top as the middle gave way.
    fn lost(&self, own: &[usize], at: &dyn Fn(u32) -> (Vector, Spot)) -> f64 {
        own.iter().map(|&number| {
            let [(from, spot), (to, _)] = self.all[number].ends.map(at);
            let way = sub(to, from);
            let off = match spot {
                Spot::Face(face, uv) => dot(way, self.geometry.on_face(face, uv).normal).abs(),
                Spot::Edge(edge, t) => {
                    let first = self.geometry.on_edge(edge, t).first;
                    let along = scale(first, 1.0 / length(first).max(f64::MIN_POSITIVE));
                    length(sub(way, scale(along, dot(way, along))))
                }
                Spot::Inside | Spot::Vertex(_) => 0.0,
            };
            let long = length(way);
            let straight = off * long / 6.0;
            if self.is_second { straight * self.all[number].given + off.powi(3) / long.max(f64::MIN_POSITIVE) / 120.0 } else { straight }
        }).sum()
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
            corners.push(Corner { sides: [next, last, node].map(|other| [node, other]), bends: [[0.0; 3], [0.0; 3], up[&node]], lengths, way: 1.0, is_wedge: cell.len() == 3, is_again: false });
        }
    }
    let mut sum = Sum::new(&free);
    corners.into_iter().for_each(|corner| sum.take(corner, &|node| skin.position(node)));
    let first: Vec<Vector> = free.iter().map(|&node| skin.position(node)).collect();
    for (&node, place) in free.iter().zip(sum.open(&first)) {
        let on = geometry.project_to_face(face, place);
        skin.nodes[node as usize] = skin.frame.snap(on.point)?;
        skin.spots[node as usize] = Spot::Face(face, on.uv);
    }
    Ok(())
}

/// The part of the corner's cube times the determinant that has to be left where one of them gains and the other one loses
const TRADED: f64 = 0.95;

/// How bad the elements at some nodes are
#[derive(Clone)]
pub struct Worst {
    /// The least scaled Jacobian of a corner as it is and with straight sides, or 0 if an element is turned over
    corners: [f64; 2],
    /// The least determinant within an element as a part of its mean one
    evenness: f64,
}

impl Worst {
    /// `truth` has the middles of sides on the surface for elements of second order. Only some elements may count.
    pub fn of(skin: &Skin, filled: &Filled, truth: Option<&Middles>, counts: &dyn Fn(&Brick) -> bool) -> Worst {
        let bends = truth.map_or_else(HashMap::new, |truth| bends(skin, filled, truth));
        let bricks = filled.bricks.iter().filter(|brick| counts(brick)).map(|brick| [brick.low.clone(), brick.high.clone()]);
        let at = |node: u32| skin.position(node);
        let mut worst = Worst { corners: [f64::INFINITY; 2], evenness: f64::INFINITY };
        for brick in bricks {
            for corner in corners_twice(&brick, &bends, &at) {
                let own = &mut worst.corners[usize::from(corner.is_again)];
                *own = own.min(corner.scaled_jacobian(&at));
            }
            let evenness = evenness(&brick, &bends, &at);
            if evenness <= 0.0 {
                worst.corners[0] = worst.corners[0].min(0.0);
            }
            worst.evenness = worst.evenness.min(evenness);
        }
        worst
    }

    /// The worse one of both
    pub fn corner(&self) -> f64 {
        self.corners[0].min(self.corners[1])
    }

    /// Whether these are no worse than others. Corners come first. Determinants matter where they are small, and elsewhere they may lose about three times as much as the corners gain.
    pub fn is_as_good(&self, other: &Worst) -> bool {
        let both = |own: &Worst| own.corner().max(0.0).powi(3) * own.evenness.max(0.0);
        self.corner() >= other.corner() - SAME && self.evenness >= other.evenness.min(UNEVEN) - SAME && both(self) >= TRADED * both(other)
    }

    /// Whether these are better than others by an amount, and by no measure worse
    pub fn is_better(&self, other: &Worst, by: f64) -> bool {
        self.is_as_good(other) && self.corner() > other.corner() + by && self.corners.iter().zip(other.corners).all(|(own, other)| *own >= other - SAME)
    }
}

/// Improves bad elements by moving nodes inside, and those on faces and edges along these if `slides`. Middles inside go along by half of what their ends move, and `bent` has those on
/// the surface if there are any. Gives the nodes that were moved.
pub fn relax(geometry: &dyn Geometry, skin: &mut Skin, filled: &mut Filled, bent: Option<&Bent>, slides: bool) -> Result<BTreeSet<u32>, Fault> {
    let truth = bent.map(|bent| &bent.0);
    let bends = truth.map_or_else(HashMap::new, |truth| bends(skin, filled, truth));
    let bricks: Vec<[Vec<u32>; 2]> = filled.bricks.iter().map(|brick| [brick.low.clone(), brick.high.clone()]).collect();
    let points: Vec<Vector> = (0..skin.nodes.len()).map(|node| skin.position(node as u32)).collect();
    let good = if slides { GOOD_BESIDE } else { GOOD };
    let at = |node: u32| points[node as usize];
    // Straight sides count as well where the surface may give way, since there the bent ones could take the shape from them.
    let all = |brick: &[Vec<u32>; 2]| if slides { corners_twice(brick, &bends, &at) } else { corners(brick, &bends) };
    let is_bad = |brick: &[Vec<u32>; 2]| all(brick).iter().any(|corner| corner.scaled_jacobian(&at) < good);
    let can_move = |node: u32| match skin.spots[node as usize] {
        Spot::Inside => true,
        Spot::Face(..) | Spot::Edge(..) => slides,
        Spot::Vertex(_) => false,
    };
    let mut around: HashMap<u32, Vec<usize>> = HashMap::new();
    for (number, brick) in bricks.iter().enumerate() {
        for &node in brick.iter().flatten().filter(|&&node| can_move(node)) {
            around.entry(node).or_default().push(number);
        }
    }
    let mut near: BTreeSet<usize> = (0..bricks.len()).filter(|&number| is_bad(&bricks[number])).collect();
    let mut free: BTreeSet<u32> = BTreeSet::new();
    for _ in 0..RINGS {
        free = near.iter().flat_map(|&brick| bricks[brick].iter().flatten()).copied().filter(|node| around.contains_key(node)).collect();
        near = free.iter().flat_map(|node| &around[node]).copied().collect();
    }
    // Places that share no free node are taken one by one, so that one that can't get better doesn't keep the others from it.
    let mut moved: BTreeMap<u32, Vector> = BTreeMap::new();
    let mut chords = slides.then(|| Chords::new(geometry, skin, filled, &near, bent));
    while let Some(&node) = free.first() {
        let (mut own, mut used, mut waiting) = (BTreeSet::from([node]), BTreeSet::new(), vec![node]);
        while let Some(node) = waiting.pop() {
            for &brick in around[&node].iter().filter(|&&brick| used.insert(brick)) {
                waiting.extend(bricks[brick].iter().flatten().copied().filter(|&other| free.contains(&other) && own.insert(other)));
            }
        }
        free.retain(|node| !own.contains(node));
        let own: Vec<u32> = own.into_iter().collect();
        let mut sum = Sum::new(&own);
        for mut corner in used.iter().flat_map(|&brick| all(&bricks[brick])) {
            corner.lengths = wished(corner.sides.map(|[from, to]| distance(at(from), at(to))));
            sum.take(corner, &at);
        }
        let first: Vec<Vector> = own.iter().map(|&node| at(node)).collect();
        let spots: Vec<Spot> = own.iter().map(|&node| skin.spots[node as usize]).collect();
        let lines = chords.as_ref().map_or_else(Vec::new, |chords| chords.beside(&own));
        let lost = |places: &[Vector], spots: &[Spot]| chords.as_ref().map_or(0.0, |chords| chords.lost(&lines, &|node| match own.binary_search(&node) {
            Ok(number) => (places[number], spots[number]),
            Err(_) => (at(node), skin.spots[node as usize]),
        }));
        // Nothing holds nodes back where an element has to be opened.
        let solid = chords.as_ref().zip(used.first()).map_or(0, |(chords, &brick)| chords.solids[filled.bricks[brick].body.index()]);
        let before = lost(&first, &spots);
        let most = if sum.is_folded(&first) { f64::INFINITY } else { before + chords.as_ref().map_or(0.0, |chords| chords.left[solid].max(0.0)) };
        // Corners may get better while the middle of a bent side comes close to the side across from it.
        let bent: Vec<usize> = if truth.is_some() { used.iter().copied().filter(|&brick| corners(&bricks[brick], &bends).iter().any(|corner| corner.bends.iter().any(|&bend| bend != [0.0; 3]))).collect() } else { Vec::new() };
        let even = |sum: &Sum, places: &[Vector]| bent.iter().map(|&brick| evenness(&bricks[brick], &bends, &|node| sum.at(places, sum.number[&node]))).fold(f64::INFINITY, f64::min);
        let least = even(&sum, &first).min(UNEVEN) - SAME;
        let fits = |sum: &Sum, places: &[Vector], spots: &[Spot]| lost(places, spots) <= most && (bent.is_empty() || even(sum, places) >= least);
        let (mut places, mut spots) = sum.slide(geometry, &first, spots, &fits);
        // Elements may be turned over between corners that are all right. Then such places count like corners too.
        for _ in 0..FOLDS {
            let folds: Vec<Place> = used.iter().flat_map(|&brick| folds(&bricks[brick], &bends, &|node| sum.at(&places, sum.number[&node]))).collect();
            if folds.is_empty() || sum.is_folded(&places) {
                break;
            }
            folds.into_iter().for_each(|place| sum.take_within(place, &at));
            (places, spots) = sum.slide(geometry, &places, spots, &fits);
        }
        // Nodes on the surface are where the sizes want them, and are left there if the worst corner gains nothing.
        let least = |places: &[Vector]| sum.worst(places).into_iter().fold(f64::INFINITY, f64::min);
        let [now, then] = [least(&places), least(&first)];
        if slides && now < then + LITTLE && (then > 0.0 || now <= 0.0) {
            continue;
        }
        let after = lost(&places, &spots);
        if let Some(chords) = &mut chords {
            chords.left[solid] -= after - before;
        }
        for (((&node, &place), &from), spot) in own.iter().zip(&places).zip(&first).zip(spots).filter(|(((_, place), from), _)| place != from) {
            skin.nodes[node as usize] = skin.frame.snap(place)?;
            skin.spots[node as usize] = spot;
            moved.insert(node, sub(place, from));
        }
    }
    for (ends, middle) in &mut filled.inside {
        for node in ends {
            if let Some(&by) = moved.get(node) {
                *middle = add(*middle, scale(by, 0.5));
            }
        }
    }
    Ok(moved.into_keys().collect())
}
