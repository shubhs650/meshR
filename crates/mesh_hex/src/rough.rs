//! A rough mesh of the sides of a sweep, which tells how good its elements will be before there are any. `docs/algorithms/walls.md` has the measures.

use std::collections::BTreeMap;

use arena::Id;
use fault::{Fault, INTERNAL, Subject};
use geom_api::vector::{Vector, add, between, distance, dot, length, scale, sub};
use geom_api::{Edge, Vertex};
use mesh_surface::Outline;

use crate::columns::{Columns, climb};
use crate::counts::{Counts, Rules, Wishes, count};
use crate::faces::Cell;
use crate::strain::{LEAN, PINCH, SLANT, UNEVEN};
use crate::sweep::Sweep;
use crate::view::View;

/// The mesh has no more cells than about this many.
const MOST_CELLS: f64 = 20_000.0;

/// How many columns of a wall are compared with others
const PLACES: usize = 64;

struct Rough<'v, 'g> {
    view: &'v View<'g>,
    points: Vec<Vector>,
    vertices: BTreeMap<Id<Vertex>, u32>,
    /// The nodes of each edge in the order of its class
    strung: BTreeMap<Id<Edge>, Vec<u32>>,
}

/// A column of a wall, and which part of it is below each of its nodes
struct Column {
    points: Vec<Vector>,
    parts: Vec<f64>,
    long: f64,
}

/// How badly the elements at the walls of a sweep and between them will be shaped, with elements of about some size: up to 1 is good enough. A fault says that no numbers fit.
pub fn strain_of_walls(view: &View, sweep: &Sweep, size: f64) -> Result<f64, Fault> {
    let area: f64 = sweep.bands().map(|band| view.geometry.area(band.face).value).sum();
    let size = size.max((area / MOST_CELLS).sqrt());
    let long = |edge: Id<Edge>| view.geometry.length(edge).value;
    let counts = count(view.geometry, &Wishes::Even(size, &long), std::slice::from_ref(sweep), &Rules::default())?;
    let mut rough = Rough { view, points: Vec::new(), vertices: BTreeMap::new(), strung: BTreeMap::new() };
    let mut slant = 0.0f64;
    let mut walls: Vec<Vec<Column>> = Vec::new();
    for wall in &sweep.walls {
        let mut cells: Vec<Cell> = Vec::new();
        for band in &wall.bands {
            match &band.outline {
                Outline::Corners(sides) => {
                    let nodes = sides.each_ref().map(|side| counts.along(view.geometry, side, false).into_iter().map(|at| rough.node(&counts, at)).collect::<Vec<u32>>());
                    rough.add_between_sides(&nodes, &mut cells);
                }
                Outline::Rings([low, _]) => {
                    let low = counts.along(view.geometry, low, true);
                    let high: Vec<u32> = low.iter().map(|&(edge, k)| {
                        let pair = sweep.rungs.iter().find(|pair| pair.edges[0] == edge).expect("both rings are paired");
                        rough.node(&counts, (pair.edges[1], counts.across(pair, k)))
                    }).collect();
                    let low: Vec<u32> = low.into_iter().map(|at| rough.node(&counts, at)).collect();
                    rough.add_between_rings([&low, &high], &counts.rows(0, band.face), &mut cells);
                }
            }
        }
        slant = cells.iter().map(|cell| rough.off_square(cell)).fold(slant, f64::max);
        let mut columns = Columns::new();
        let starts = wall.low.iter().flat_map(|step| rough.strung[&step.0].windows(2)).map(|pair| [pair[0], pair[1]]);
        climb(&cells, starts, &mut columns).ok_or_else(|| {
            Fault::new(INTERNAL, Subject::Face(wall.bands[0].face.number()), String::from("the rough cells on the sides of its body aren't in columns"))
        })?;
        walls.push(columns.values().map(|column| Column::new(column.iter().map(|&node| rough.points[node as usize]).collect())).collect());
    }
    let long = || walls.iter().flatten().map(|column| column.long);
    let uneven = long().fold(0.0, f64::max) / long().fold(f64::INFINITY, f64::min);
    let some: Vec<Vec<&Column>> = walls.iter().map(|columns| columns.iter().step_by(columns.len().div_ceil(PLACES)).collect()).collect();
    let (pinch, tilt) = apart(&some);
    Ok((lean(&some) / LEAN).max(slant.max(tilt) / SLANT).max((uneven - 1.0) / (UNEVEN - 1.0)).max((pinch - 1.0) / (PINCH - 1.0)))
}

/// The tangent of the angle by which a layer leans at the most between two columns: how much higher it is at the one than at the other, both as parts of the way up, for how far these are apart
fn lean(walls: &[Vec<&Column>]) -> f64 {
    let all: Vec<&Column> = walls.iter().flatten().copied().collect();
    let mut most = 0.0f64;
    for (k, one) in all.iter().enumerate() {
        for other in &all[k + 1..] {
            for layer in 1..one.points.len() - 1 {
                let off = (one.parts[layer] - other.parts[layer]).abs() * 0.5 * (one.long + other.long);
                let far = distance(one.points[layer], other.points[layer]);
                most = most.max(off / (far * far - off * off).max(1e-6 * far * far).sqrt());
            }
        }
    }
    most
}

/// How many times as far apart two walls are at one layer as at another, at the most, where they are the closest to each other at an end or halfway; and by how many degrees the way
/// from the one to the other is off a right angle with them there
fn apart(walls: &[Vec<&Column>]) -> (f64, f64) {
    let (mut pinch, mut tilt) = (1.0f64, 0.0f64);
    for (k, wall) in walls.iter().enumerate() {
        for others in walls.iter().enumerate().filter(|other| other.0 != k).map(|other| other.1) {
            for one in wall {
                let last = one.points.len() - 1;
                for layer in [0, last / 2, last] {
                    let near = |other: &&&Column| distance(one.points[layer], other.points[layer]);
                    let Some(other) = others.iter().min_by(|a, b| near(a).total_cmp(&near(b))) else { continue };
                    let far = one.points.iter().zip(&other.points).map(|(&a, &b)| distance(a, b));
                    let [least, most] = far.fold([f64::INFINITY, 0.0f64], |[least, most], far| [least.min(far), most.max(far)]);
                    pinch = pinch.max(most / least);
                    // The source and the target have their own measure.
                    if layer > 0 && layer < last {
                        let way = sub(other.points[layer], one.points[layer]);
                        for (column, sign) in [(one, 1.0), (other, -1.0)] {
                            let up = [layer - 1, layer].map(|below| sub(column.points[below + 1], column.points[below]));
                            tilt = up.into_iter().map(|up| (sign * dot(up, way) / (length(up) * length(way))).clamp(-1.0, 1.0).asin().to_degrees().abs()).fold(tilt, f64::max);
                        }
                    }
                }
            }
        }
    }
    (pinch, tilt)
}

impl Column {
    fn new(points: Vec<Vector>) -> Column {
        let mut sums = vec![0.0];
        for pair in points.windows(2) {
            sums.push(sums[sums.len() - 1] + distance(pair[0], pair[1]));
        }
        let long = sums[sums.len() - 1];
        Column { points, parts: sums.into_iter().map(|sum| sum / long).collect(), long }
    }
}

impl Rough<'_, '_> {
    fn add(&mut self, point: Vector) -> u32 {
        self.points.push(point);
        self.points.len() as u32 - 1
    }

    /// A node of an edge, by its place in the edge's class
    fn node(&mut self, counts: &Counts, (edge, k): (Id<Edge>, usize)) -> u32 {
        if !self.strung.contains_key(&edge) {
            let (places, strand) = (counts.places(edge), self.view.strand(edge));
            let last = places.len() - 1;
            let ends = self.view.geometry.topology().edges[edge].ends;
            let is_back = places[0] > places[last];
            let mut own: Vec<u32> = Vec::with_capacity(places.len());
            for (place, &part) in places.iter().enumerate() {
                let vertex = ends.filter(|_| place == 0 || place == last).map(|ends| ends[if (place == 0) == is_back { 1 } else { 0 }]);
                let known = vertex.and_then(|vertex| self.vertices.get(&vertex).copied());
                let node = match known {
                    Some(node) => node,
                    None if ends.is_none() && place == last => own[0],
                    None => self.add(strand.point(part)),
                };
                if let Some(vertex) = vertex {
                    self.vertices.insert(vertex, node);
                }
                own.push(node);
            }
            self.strung.insert(edge, own);
        }
        self.strung[&edge][k]
    }

    /// The parts of a side that are before each of its nodes
    fn parts(&self, side: &[u32]) -> Vec<f64> {
        Column::new(side.iter().map(|&node| self.points[node as usize]).collect()).parts
    }

    /// Cells between four sides, each in the direction of the loop, whose nodes are between those of the sides (Coons)
    fn add_between_sides(&mut self, [low, right, high, left]: &[Vec<u32>; 4], cells: &mut Vec<Cell>) {
        let back = |side: &[u32]| side.iter().rev().copied().collect::<Vec<u32>>();
        let (high, left) = (back(high), back(left));
        let (wide, tall) = (low.len(), right.len());
        let [below, above, before, behind] = [low, &high, &left, right].map(|side| self.parts(side));
        let at = |rough: &Rough, node: u32| rough.points[node as usize];
        let corners = [low[0], low[wide - 1], high[0], high[wide - 1]].map(|node| at(self, node));
        let mut rows: Vec<Vec<u32>> = vec![low.clone()];
        for j in 1..tall - 1 {
            let mut row = vec![left[j]];
            for i in 1..wide - 1 {
                let (x, y) = (i as f64 / (wide - 1) as f64, j as f64 / (tall - 1) as f64);
                let (u, v) = (below[i] + (above[i] - below[i]) * y, before[j] + (behind[j] - before[j]) * x);
                let across = between(at(self, left[j]), at(self, right[j]), u);
                let up = between(at(self, low[i]), at(self, high[i]), v);
                let plain = between(between(corners[0], corners[1], u), between(corners[2], corners[3], u), v);
                row.push(self.add(sub(add(across, up), plain)));
            }
            row.push(right[j]);
            rows.push(row);
        }
        rows.push(high);
        for pair in rows.windows(2) {
            cells.extend((1..wide).map(|i| vec![pair[0][i - 1], pair[0][i], pair[1][i], pair[1][i - 1]]));
        }
    }

    /// Cells between two rings, each with a node for one of the other, and rows at some parts of the way
    fn add_between_rings(&mut self, [low, high]: [&[u32]; 2], parts: &[f64], cells: &mut Vec<Cell>) {
        let mut rows: Vec<Vec<u32>> = vec![low.to_vec()];
        for &part in &parts[1..parts.len() - 1] {
            rows.push(low.iter().zip(high).map(|(&a, &b)| self.add(between(self.points[a as usize], self.points[b as usize], part))).collect());
        }
        rows.push(high.to_vec());
        let count = low.len();
        for pair in rows.windows(2) {
            cells.extend((0..count).map(|i| [i, (i + 1) % count]).map(|[i, next]| vec![pair[0][i], pair[0][next], pair[1][next], pair[1][i]]));
        }
    }

    /// By how many degrees the corners of a cell are off right ones, at most
    fn off_square(&self, cell: &[u32]) -> f64 {
        let count = cell.len();
        (0..count).map(|k| {
            let [before, at, after] = [k + count - 1, k, k + 1].map(|k| self.points[cell[k % count] as usize]);
            let (a, b) = (sub(before, at), sub(after, at));
            (dot(a, b) / (length(a) * length(b))).clamp(-1.0, 1.0).asin().to_degrees().abs()
        }).fold(0.0, f64::max)
    }
}
