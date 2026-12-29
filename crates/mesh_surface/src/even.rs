//! Moves the inner nodes of finished cells so that their worst corners get better. Along the edges of the face, the angles are those with the true curve,
//! since a side of a second-order element bends with it.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::f64::consts::TAU;

use arena::Id;
use fault::Fault;
use geom_api::vector::{Vector, add, cross, distance, dot, length, scale, sub, unit};
use geom_api::{Edge, Face, Geometry};
use skin::{Skin, Spot};

/// Corners this good are left alone: the sine of their angle.
const GOOD: f64 = 0.75;
/// No goal is lower than this.
const LEAST: f64 = 0.05;
/// Up to this many times as long as wide, a cell loses nothing.
const LONG: f64 = 4.0;
const ROUNDS: usize = 30;
/// How far a node may move at once, as parts of its shortest side
const STEPS: [f64; 4] = [0.4, 0.15, 0.05, 0.015];
const WAYS: usize = 8;

struct Net<'a> {
    cells: &'a [Vec<u32>],
    points: HashMap<u32, Vector>,
    normals: HashMap<u32, Vector>,
    /// The direction of an edge at the first of two nodes, towards the second one
    along: BTreeMap<[u32; 2], Vector>,
    /// The nodes at the tips of cones, where the face has no normal
    tips: Vec<u32>,
}

impl Net<'_> {
    fn way(&self, from: u32, to: u32) -> Vector {
        self.along.get(&[from, to]).copied().unwrap_or_else(|| sub(self.points[&to], self.points[&from]))
    }

    /// The least sine of the angles of a cell, less if one side is far shorter than another. A triangle with equal sides has 1.
    fn worth(&self, cell: usize) -> f64 {
        let nodes = &self.cells[cell];
        let count = nodes.len();
        let most = if count == 3 { 0.75f64.sqrt() } else { 1.0 };
        let sides = (0..count).map(|k| distance(self.points[&nodes[k]], self.points[&nodes[(k + 1) % count]]));
        let [short, long] = sides.fold([f64::INFINITY, 0.0], |[short, long], side| [side.min(short), side.max(long)]);
        let sine = (0..count).map(|k| {
            let (at, next, last) = (nodes[k], nodes[(k + 1) % count], nodes[(k + count - 1) % count]);
            let (a, b) = (self.way(at, next), self.way(at, last));
            let up = if self.tips.contains(&at) { unit(add(self.normals[&next], self.normals[&last])).unwrap_or([0.0; 3]) } else { self.normals[&at] };
            dot(cross(a, b), up) / (length(a) * length(b)).max(f64::MIN_POSITIVE) / most
        }).fold(1.0, f64::min);
        // What is turned over stays the worst.
        if sine > 0.0 { sine * (LONG * short / long).min(1.0) } else { sine }
    }
}

impl<'a> Net<'a> {
    fn new(geometry: &dyn Geometry, skin: &Skin, face: Id<Face>, cells: &'a [Vec<u32>], by_edge: &[Vec<[u32; 2]>]) -> Net<'a> {
        let normal = |point: Vector| {
            let on = geometry.project_to_face(face, point);
            geometry.on_face(face, on.uv).normal
        };
        let nodes: BTreeSet<u32> = cells.iter().flatten().copied().collect();
        let points: HashMap<u32, Vector> = nodes.iter().map(|&node| (node, skin.position(node))).collect();
        let normals = points.iter().map(|(&node, &point)| (node, normal(point))).collect();
        let topology = geometry.topology();
        let is_tip = |node: &u32| matches!(skin.spots[*node as usize], Spot::Vertex(vertex) if topology.faces[face].points.contains(&vertex));
        let mut net = Net { cells, points, normals, along: BTreeMap::new(), tips: nodes.iter().copied().filter(is_tip).collect() };
        let edges: BTreeSet<Id<Edge>> = topology.faces[face].loops.iter().flat_map(|ring| &ring.edges).map(|step| step.edge).collect();
        for edge in edges {
            for &[a, b] in &by_edge[edge.index()] {
                for [from, to] in [[a, b], [b, a]] {
                    if let (Some(&start), Some(&end)) = (net.points.get(&from), net.points.get(&to)) {
                        let first = geometry.on_edge(edge, geometry.project_to_edge(edge, start).t).first;
                        net.along.insert([from, to], if dot(first, sub(end, start)) < 0.0 { scale(first, -1.0) } else { first });
                    }
                }
            }
        }
        net
    }
}

/// What the cells of a face are worth: 1 for a square, and nothing or less for one that is flat or turned over
pub fn worths(geometry: &dyn Geometry, skin: &Skin, face: Id<Face>, cells: &[Vec<u32>], by_edge: &[Vec<[u32; 2]>]) -> Vec<f64> {
    let net = Net::new(geometry, skin, face, cells, by_edge);
    (0..cells.len()).map(|cell| net.worth(cell)).collect()
}

/// How often all nodes inside a face go to the middle of those beside them, at most
const SWEEPS: usize = 300;

/// Lays the cells of a face out anew if some are flat or turned over: each node inside goes to the middle of those beside it, over and over. On a flat face
/// that is convex no cell folds then. It says whether the worst cell got better, and changes nothing if not.
pub fn untangle(geometry: &dyn Geometry, skin: &mut Skin, face: Id<Face>, cells: &[Vec<u32>], by_edge: &[Vec<[u32; 2]>]) -> Result<bool, Fault> {
    let worst = |skin: &Skin| worths(geometry, skin, face, cells, by_edge).into_iter().fold(1.0, f64::min);
    let before = worst(skin);
    if before > 0.0 {
        return Ok(false);
    }
    let mut beside: BTreeMap<u32, BTreeSet<u32>> = BTreeMap::new();
    for cell in cells {
        for (k, &node) in cell.iter().enumerate().filter(|(_, node)| matches!(skin.spots[**node as usize], Spot::Face(..))) {
            beside.entry(node).or_default().extend([1, cell.len() - 1].map(|step| cell[(k + step) % cell.len()]));
        }
    }
    let mut points: HashMap<u32, Vector> = cells.iter().flatten().map(|&node| (node, skin.position(node))).collect();
    let [low, high] = [f64::min as fn(f64, f64) -> f64, f64::max].map(|further| [0, 1, 2].map(|k| points.values().map(|point| point[k]).reduce(further).unwrap_or(0.0)));
    let close = 1e-5 * distance(low, high);
    for _ in 0..SWEEPS {
        let mut far = 0.0f64;
        for (node, others) in &beside {
            let mean = scale(others.iter().fold([0.0; 3], |sum, other| add(sum, points[other])), 1.0 / others.len() as f64);
            let place = geometry.project_to_face(face, mean).point;
            far = far.max(distance(place, points[node]));
            points.insert(*node, place);
        }
        if far <= close {
            break;
        }
    }
    let old: Vec<(usize, _, _)> = beside.keys().map(|&node| node as usize).map(|node| (node, skin.nodes[node], skin.spots[node])).collect();
    for &node in beside.keys() {
        let on = geometry.project_to_face(face, points[&node]);
        skin.nodes[node as usize] = skin.frame.snap(on.point)?;
        skin.spots[node as usize] = Spot::Face(face, on.uv);
    }
    if worst(skin) > before {
        return Ok(true);
    }
    for (node, point, spot) in old {
        skin.nodes[node] = point;
        skin.spots[node] = spot;
    }
    Ok(false)
}

/// Improves the cells of a face, which turn counterclockwise as seen with its normal towards the eye. `by_edge` has the segments of each edge. Cells
/// that are worth as much as their `goal`, or are good without one, are left alone.
pub fn even(geometry: &dyn Geometry, skin: &mut Skin, face: Id<Face>, cells: &[Vec<u32>], by_edge: &[Vec<[u32; 2]>], goals: Option<&[f64]>) -> Result<(), Fault> {
    let mut net = Net::new(geometry, skin, face, cells, by_edge);
    let goal = |cell: usize| goals.map_or(GOOD, |goals| goals[cell].clamp(LEAST, GOOD));
    let mut around: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
    for (number, cell) in cells.iter().enumerate() {
        for &node in cell {
            if matches!(skin.spots[node as usize], Spot::Face(..)) {
                around.entry(node).or_default().push(number);
            }
        }
    }
    for _ in 0..ROUNDS {
        let mut is_done = true;
        for (&node, own) in &around {
            let worst = |net: &Net| own.iter().map(|&cell| net.worth(cell) / goal(cell)).fold(1.0, f64::min);
            let now = worst(&net);
            if now >= 1.0 {
                continue;
            }
            let (at, up) = (net.points[&node], net.normals[&node]);
            let beside: Vec<Vector> = own.iter().flat_map(|&cell| {
                let nodes = &cells[cell];
                let place = nodes.iter().position(|&other| other == node).expect("it is a corner of its cells");
                [1, nodes.len() - 1].map(|step| nodes[(place + step) % nodes.len()])
            }).map(|other| net.points[&other]).collect();
            let near = beside.iter().map(|&other| distance(other, at)).fold(f64::INFINITY, f64::min);
            let Some(x) = beside.iter().find_map(|&other| unit(cross(cross(up, sub(other, at)), up))) else { continue };
            let y = cross(up, x);
            let mean = scale(beside.iter().fold([0.0; 3], |sum, &other| add(sum, other)), 1.0 / beside.len() as f64);
            let ways = STEPS.iter().flat_map(|step| (0..WAYS).map(move |k| (step * near, TAU * k as f64 / WAYS as f64)));
            let goals: Vec<Vector> = std::iter::once(mean).chain(ways.map(|(far, turn)| add(at, add(scale(x, far * turn.cos()), scale(y, far * turn.sin()))))).collect();
            let mut best = (now + 1e-4, None);
            for goal in goals {
                let on = geometry.project_to_face(face, goal);
                net.points.insert(node, on.point);
                net.normals.insert(node, geometry.on_face(face, on.uv).normal);
                let worth = worst(&net);
                if worth > best.0 {
                    best = (worth, Some((on.point, net.normals[&node])));
                }
            }
            let (point, normal) = best.1.unwrap_or((at, up));
            is_done &= best.1.is_none();
            net.points.insert(node, point);
            net.normals.insert(node, normal);
        }
        if is_done {
            break;
        }
    }
    for &node in around.keys() {
        let on = geometry.project_to_face(face, net.points[&node]);
        skin.nodes[node as usize] = skin.frame.snap(on.point)?;
        skin.spots[node as usize] = Spot::Face(face, on.uv);
    }
    Ok(())
}
