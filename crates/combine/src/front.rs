//! Nodes in rows from the skin inwards

use std::collections::{BTreeMap, HashSet, VecDeque};

use fault::{Fault, Subject, TOO_MANY};
use geom_api::vector::{Vector, add, cross, dot, length, scale, sub, unit};
use mesh_tet::{Found, Tets, Volume};
use size_field::Sizes;
use skin::Spot;

use crate::grid::{Grid, grids};
use crate::{on_grid, steps};

/// Three directions that are square to each other, and how far the next node is along each
#[derive(Clone, Copy)]
struct Axes {
    ways: [Vector; 3],
    far: [f64; 3],
    /// How many nodes it is from the skin, or 0 in a row that goes through a wall
    depth: usize,
}

/// Rows go through walls of up to so many of them,
const WALL: usize = 4;
/// if the cosine between the normals of both sides is at least this. That's 8 degrees.
const EVEN: f64 = 0.99;
/// Two nodes are too close if the second one is within this part of a step from the first along all three axes.
const APART: f64 = 0.7;
/// A node keeps this part of a step away from walls.
const HEIGHT: f64 = 0.5;
/// Walls are up to this many steps thick if their rows are to end at the other side.
const THROUGH: f64 = 12.0;
/// A row goes on with its own step as long as the wanted size is within this factor of it.
const ALIKE: f64 = 1.4;

struct Front<'a> {
    tets: &'a mut Tets,
    places: Vec<Vector>,
    axes: Vec<Option<Axes>>,
    star: Vec<u32>,
}

impl Front<'_> {
    /// How far it is from a node to a wall, if there is material in that direction and no wall before `most`, and the cosine between the direction and that wall's normal
    fn reach(&mut self, node: u32, way: Vector, most: f64) -> Option<(f64, f64)> {
        let from = self.places[node as usize];
        let mut star = std::mem::take(&mut self.star);
        self.tets.around_node(node, &mut star);
        let mut first = None;
        for &tet in &star {
            let corner = self.tets.place_of(tet, node).expect("it is one of the node's");
            let [p, q, r] = self.tets.face(tet, corner).map(|other| sub(self.places[other as usize], from));
            let whole = dot(cross(p, q), r);
            if whole == 0.0 {
                continue;
            }
            let parts = [dot(cross(way, q), r) / whole, dot(cross(p, way), r) / whole, dot(cross(p, q), way) / whole];
            let sum: f64 = parts.iter().sum();
            if sum > 0.0 && parts.iter().all(|&part| part >= -1e-9 * sum) {
                first = Some((tet, corner, 1.0 / sum));
                break;
            }
        }
        self.star = star;
        let (mut tet, mut corner, mut far) = first?;
        // Each step leaves a tetrahedron for the one behind the face that it meets first.
        for _ in 0..10_000 {
            if self.tets.is_shut(tet, corner) {
                let [a, b, c] = self.tets.face(tet, corner).map(|node| self.places[node as usize]);
                let normal = cross(sub(b, a), sub(c, a));
                return Some((far, dot(normal, way).abs() / length(normal)));
            }
            if far > most {
                return None;
            }
            let next = self.tets.near(tet, corner);
            let came = (next % 4) as usize;
            tet = next / 4;
            let mut best: Option<(f64, usize)> = None;
            for other in (0..4).filter(|&other| other != came) {
                let [a, b, c] = self.tets.face(tet, other).map(|node| self.places[node as usize]);
                // It looks at the corner across from it, so into the tetrahedron.
                let normal = cross(sub(b, a), sub(c, a));
                let along = dot(normal, way);
                if along < 0.0 {
                    let there = dot(normal, sub(a, from)) / along;
                    if best.is_none_or(|best| there < best.0) {
                        best = Some((there, other));
                    }
                }
            }
            let (there, other) = best?;
            (far, corner) = (there.max(far), other);
        }
        None
    }

    /// Adds a node if there is room for it.
    fn put(&mut self, from: u32, place: Vector, axes: Axes) -> bool {
        let Some(point) = on_grid(place) else { return false };
        let mut star = std::mem::take(&mut self.star);
        self.tets.around_node(from, &mut star);
        let start = star.first().copied();
        self.star = star;
        let Found::Tet(home) = self.tets.locate(point, start, true) else { return false };
        let place = steps(point);
        if self.tets.corners(home).iter().any(|&node| is_close(self.places[node as usize], place, &axes)) {
            return false;
        }
        let node = self.tets.add_node(point);
        if self.tets.dig(node, home) && self.has_room(place, &axes) {
            self.tets.fill(node);
            self.places.push(place);
            self.axes.push(Some(axes));
            return true;
        }
        self.tets.drop_last_node();
        false
    }

    /// Each node asks for six more, as long as it is one of the first `layers` from the skin.
    fn go_on(&mut self, waiting: &mut VecDeque<u32>, layers: usize, size_at: &dyn Fn(Vector) -> f64, limit: usize) -> Result<(), Fault> {
        while let Some(node) = waiting.pop_front() {
            let axes = self.axes[node as usize].expect("it was put there with some");
            let at = self.places[node as usize];
            for (axis, side) in [(0, 1.0), (0, -1.0), (1, 1.0), (1, -1.0), (2, 1.0), (2, -1.0)] {
                let depth = if axes.depth == 0 { 0 } else { axes.depth + usize::from(axis == 0) };
                let place = add(at, scale(axes.ways[axis], side * axes.far[axis]));
                let size = size_at(place);
                if !(size > 0.0) || depth > layers {
                    continue;
                }
                let far = axes.far.map(|far| if far > ALIKE * size || far < size / ALIKE { size } else { far });
                if self.put(node, place, Axes { far, depth, ..axes }) {
                    waiting.push_back(self.places.len() as u32 - 1);
                    self.check(limit)?;
                }
            }
        }
        Ok(())
    }

    fn check(&self, limit: usize) -> Result<(), Fault> {
        if self.tets.count() > limit {
            let detail = format!("hexahedra are made of tetrahedra here, and the wanted sizes need {} of these or more: the limit is {}", self.tets.count(), limit);
            return Err(Fault::new(TOO_MANY, Subject::Request, detail));
        }
        Ok(())
    }

    /// Lays the grids of the bodies between the nodes that are there, from those inwards. Where other sizes are wanted there is no grid.
    fn lay(&mut self, grids: &BTreeMap<u32, Grid>, seeds: Vec<u32>, size_at: &dyn Fn(Vector) -> f64, limit: usize) -> Result<(), Fault> {
        let mut known: HashSet<(u32, [i64; 3])> = HashSet::new();
        let mut waiting: VecDeque<(u32, u32, [i64; 3])> = VecDeque::new();
        for node in seeds {
            let mut star = std::mem::take(&mut self.star);
            self.tets.around_node(node, &mut star);
            let tag = star.first().map(|&tet| self.tets.tag(tet));
            self.star = star;
            let Some((tag, grid)) = tag.and_then(|tag| Some((tag, grids.get(&tag)?))) else { continue };
            let [x, y, z] = grid.before(self.places[node as usize]);
            for k in 0..8 {
                waiting.push_back((node, tag, [x + (k & 1), y + (k >> 1 & 1), z + (k >> 2)]));
            }
        }
        while let Some((from, tag, key)) = waiting.pop_front() {
            if !known.insert((tag, key)) {
                continue;
            }
            let grid = &grids[&tag];
            let place = grid.place(key);
            let size = size_at(place);
            if grid.far.iter().any(|&far| !(far <= ALIKE * size && size <= ALIKE * far)) {
                continue;
            }
            if self.put(from, place, Axes { ways: grid.ways, far: grid.far, depth: 1 }) {
                self.check(limit)?;
                let node = self.places.len() as u32 - 1;
                for (axis, side) in [(0, 1), (0, -1), (1, 1), (1, -1), (2, 1), (2, -1)] {
                    let mut next = key;
                    next[axis] += side;
                    waiting.push_back((node, tag, next));
                }
            }
        }
        Ok(())
    }

    fn has_room(&self, place: Vector, axes: &Axes) -> bool {
        let low = HEIGHT * axes.far.iter().copied().fold(f64::INFINITY, f64::min);
        self.tets.border().all(|(nodes, is_shut)| {
            let [a, b, c] = nodes.map(|node| self.places[node as usize]);
            if [a, b, c].iter().any(|&other| is_close(other, place, axes)) {
                return false;
            }
            let normal = cross(sub(b, a), sub(c, a));
            !is_shut || dot(normal, sub(place, a)) >= low * length(normal)
        })
    }
}

fn is_close(other: Vector, place: Vector, axes: &Axes) -> bool {
    let way = sub(other, place);
    (0..3).all(|k| dot(way, axes.ways[k]).abs() < APART * axes.far[k])
}

/// The directions at a node on a face, of which the first is the normal
fn start(places: &[Vector], node: u32, normal: Vector, cells: &[[u32; 4]], around: &[u32]) -> Option<Axes> {
    let at = places[node as usize];
    let normal = unit(normal)?;
    let mut sum = [0.0; 2];
    let mut base: Option<[Vector; 2]> = None;
    let (mut far, mut count) = (0.0, 0.0);
    for &cell in around {
        let cell = cells[cell as usize];
        let k = cell.iter().position(|&other| other == node)?;
        for other in [cell[(k + 1) % 4], cell[(k + 3) % 4]] {
            let way = sub(places[other as usize], at);
            let flat = sub(way, scale(normal, dot(way, normal)));
            let [u, v] = match base {
                Some(base) => base,
                None => {
                    let u = unit(flat)?;
                    [u, cross(normal, u)]
                }
            };
            base = Some([u, v]);
            let turn = 4.0 * dot(flat, v).atan2(dot(flat, u));
            (sum[0], sum[1]) = (sum[0] + turn.cos(), sum[1] + turn.sin());
            (far, count) = (far + length(way), count + 1.0);
        }
    }
    let [u, v] = base?;
    let turn = sum[1].atan2(sum[0]) / 4.0;
    let one = add(scale(u, turn.cos()), scale(v, turn.sin()));
    Some(Axes { ways: [normal, one, cross(normal, one)], far: [far / count; 3], depth: 1 })
}

/// Fills all bodies with nodes, row by row from the skin's faces.
pub(crate) fn fill(volume: &mut Volume, cells: &[[u32; 4]], sizes: &dyn Sizes, limit: usize) -> Result<usize, Fault> {
    let frame = volume.skin.frame.clone();
    let places: Vec<Vector> = volume.tets.nodes().iter().map(|&point| steps(point)).collect();
    let first = places.len();
    let mut normals = vec![[0.0; 3]; volume.skin.nodes.len()];
    for triangle in &volume.skin.triangles {
        let [a, b, c] = triangle.nodes.map(|node| places[node as usize]);
        let normal = cross(sub(b, a), sub(c, a));
        for node in triangle.nodes {
            normals[node as usize] = add(normals[node as usize], normal);
        }
    }
    let mut around: Vec<Vec<u32>> = vec![Vec::new(); normals.len()];
    for (number, cell) in cells.iter().enumerate() {
        cell.iter().for_each(|&node| around[node as usize].push(number as u32));
    }
    let grids = grids(volume, sizes);
    let mut front = Front { tets: &mut volume.tets, axes: vec![None; first], places, star: Vec::new() };
    let size_at = |place: Vector| -> f64 { on_grid(place).map_or(0.0, |point| sizes.at(frame.position(point)) / frame.step()) };
    front.check(limit)?;
    let mut waiting: VecDeque<u32> = VecDeque::new();
    for node in 0..normals.len() as u32 {
        if !matches!(volume.skin.spots[node as usize], Spot::Face(..)) || around[node as usize].is_empty() {
            continue;
        }
        let Some(axes) = start(&front.places, node, normals[node as usize], cells, &around[node as usize]) else { continue };
        let own = axes.far[0];
        for side in [1.0, -1.0] {
            let way = scale(axes.ways[0], side);
            let at = front.places[node as usize];
            let size = size_at(add(at, scale(way, 0.5 * own))).min(ALIKE * own);
            if !(size > 0.0) {
                continue;
            }
            let (far, depth) = match front.reach(node, way, THROUGH * size) {
                Some((thick, even)) => match mesh_line::rows(thick / size) {
                    1 => continue,
                    rows => (thick / rows as f64, usize::from(rows > WALL || even < EVEN)),
                },
                None => (size, 1),
            };
            let axes = Axes { far: [far, axes.far[1], axes.far[2]], depth, ..axes };
            if front.put(node, add(at, scale(way, far)), axes) {
                waiting.push_back(front.places.len() as u32 - 1);
            }
        }
    }
    // One row, and all that go through walls. Then the grid, and rows again where it doesn't reach.
    front.go_on(&mut waiting, 1, &size_at, limit)?;
    front.lay(&grids, (first as u32..front.places.len() as u32).collect(), &size_at, limit)?;
    waiting = (first as u32..front.places.len() as u32).collect();
    front.go_on(&mut waiting, usize::MAX, &size_at, limit)?;
    Ok(front.places.len() - first)
}
