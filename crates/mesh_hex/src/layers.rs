//! Fills the bodies between the cells of their faces

use std::collections::{BTreeMap, HashMap};

use fault::{Fault, INTERNAL, Reason, Subject};
use geom_api::vector::{Vector, add, between, distance, sub};
use geom_api::{Body, Face, Geometry};
use skin::{Middles, Skin, Spot};

use arena::Id;

use crate::faces::{Cell, Faces};
use crate::spread::{Sides, Spread, sides_of};
use crate::sweep::Sweep;

/// The cells of source and target don't belong together, since other bodies ask for something else on one of them.
pub const ENDS_DISAGREE: Reason = Reason("ends-disagree");

/// An element: the nodes of its lower end, turning counterclockwise as seen from the upper one, and those above them
#[derive(Clone)]
pub struct Brick {
    pub low: Cell,
    pub high: Cell,
    pub body: Id<Body>,
}

/// The cells of a face by their sides
pub struct Net<'a> {
    cells: &'a [Cell],
    pub beside: HashMap<[u32; 2], [usize; 2]>,
}

const NONE: usize = usize::MAX;

pub fn side(a: u32, b: u32) -> [u32; 2] {
    [a.min(b), a.max(b)]
}

impl<'a> Net<'a> {
    pub fn new(cells: &'a [Cell]) -> Net<'a> {
        let mut beside = HashMap::new();
        for (number, cell) in cells.iter().enumerate() {
            for k in 0..cell.len() {
                let own = beside.entry(side(cell[k], cell[(k + 1) % cell.len()])).or_insert([NONE; 2]);
                own[if own[0] == NONE { 0 } else { 1 }] = number;
            }
        }
        Net { cells, beside }
    }

    /// The cell on the other side of a side
    pub fn next(&self, a: u32, b: u32, from: usize) -> Option<usize> {
        let [one, other] = *self.beside.get(&side(a, b))?;
        let next = if one == from { other } else { one };
        (next != NONE).then_some(next)
    }

    /// The nodes of a cell from one of its sides on, away from that side: for `a`, `b` those next to them, in the same order
    pub fn beyond(&self, cell: usize, a: u32, b: u32) -> Option<Vec<u32>> {
        let nodes = &self.cells[cell];
        let count = nodes.len();
        let at = nodes.iter().position(|&node| node == a)?;
        // The others in turn, beginning after `b`
        if nodes[(at + 1) % count] == b {
            Some((2..count).map(|k| nodes[(at + k) % count]).collect())
        } else if nodes[(at + count - 1) % count] == b {
            Some((2..count).map(|k| nodes[(at + count - k) % count]).collect())
        } else {
            None
        }
    }
}

/// Finds which node of one net is which of another one, from those at the boundary. Gives false if the nets differ.
fn matched(one: &Net, other: &Net, known: &mut BTreeMap<u32, u32>) -> bool {
    if one.cells.len() != other.cells.len() {
        return false;
    }
    let mut partner = vec![NONE; one.cells.len()];
    let mut queue: Vec<(usize, usize)> = Vec::new();
    let start = |a: u32, b: u32, known: &BTreeMap<u32, u32>| Some([*known.get(&a)?, *known.get(&b)?]);
    for (number, cell) in one.cells.iter().enumerate() {
        for k in 0..cell.len() {
            let (a, b) = (cell[k], cell[(k + 1) % cell.len()]);
            // Only sides at the boundary have one cell in both.
            if one.next(a, b, number).is_none() && partner[number] == NONE {
                let Some([c, d]) = start(a, b, known) else { return false };
                let Some(&[own, NONE]) = other.beside.get(&side(c, d)) else { return false };
                partner[number] = own;
                queue.push((number, own));
            }
        }
    }
    if queue.is_empty() {
        // Closed surfaces: the first one has been given its cells by the other.
        partner = (0..one.cells.len()).collect();
        return one.cells.iter().zip(other.cells).all(|(cell, own)| {
            cell.len() == own.len() && cell.iter().all(|node| known.get(node).is_some_and(|node| own.contains(node)))
        }) && partner.len() == other.cells.len();
    }
    while let Some((number, own)) = queue.pop() {
        let cell = &one.cells[number];
        let count = cell.len();
        if other.cells[own].len() != count {
            return false;
        }
        // From a side that is known to all its nodes
        let Some((k, [c, d])) = (0..count).find_map(|k| Some((k, start(cell[k], cell[(k + 1) % count], known)?))) else { return false };
        let Some(rest) = other.beyond(own, c, d) else { return false };
        for (j, &node) in rest.iter().enumerate() {
            if *known.entry(cell[(k + 2 + j) % count]).or_insert(node) != node {
                return false;
            }
        }
        for k in 0..count {
            let (a, b) = (cell[k], cell[(k + 1) % count]);
            let Some([c, d]) = start(a, b, known) else { return false };
            match (one.next(a, b, number), other.next(c, d, own)) {
                (None, None) => {}
                (Some(next), Some(beyond)) if partner[next] == NONE => {
                    partner[next] = beyond;
                    queue.push((next, beyond));
                }
                (Some(next), Some(beyond)) if partner[next] == beyond => {}
                _ => return false,
            }
        }
    }
    true
}

/// All bodies filled, with the places of middle nodes inside if they are wanted
#[derive(Clone)]
pub struct Filled {
    pub bricks: Vec<Brick>,
    /// The middles of sides inside of bodies
    pub inside: HashMap<[u32; 2], Vector>,
}

/// Values that are spread for each layer: how far a node is off the line between its ends, and at which part of it
type Off = [f64; 4];

struct Fill<'a> {
    sweep: &'a Sweep,
    /// Of the sweep
    number: usize,
    /// The nodes of the source, and the column above each
    columns: Vec<Vec<u32>>,
    spread: Spread,
    is_rim: Vec<bool>,
    layers: usize,
}

/// `middles` are those on the surface, for elements of second order.
pub fn fill(geometry: &dyn Geometry, faces: &mut Faces, sweeps: &[Sweep], middles: Option<&Middles>) -> Result<Filled, Fault> {
    let mut filled = Filled { bricks: Vec::new(), inside: HashMap::new() };
    for (number, sweep) in sweeps.iter().enumerate() {
        fill_one(geometry, faces, sweep, number, middles, &mut filled)?;
    }
    Ok(filled)
}

fn fill_one(
    geometry: &dyn Geometry, faces: &mut Faces, sweep: &Sweep, number: usize, middles: Option<&Middles>, filled: &mut Filled,
) -> Result<(), Fault> {
    let layers = faces.counts.layers[number];
    let internal = |subject: Subject, detail: String| Err(Fault::new(INTERNAL, subject, detail));

    // The source's nodes and the one above each
    let mut above: BTreeMap<u32, u32> = BTreeMap::new();
    let mut cells: Vec<Cell> = Vec::new();
    for &[from, to] in &sweep.caps {
        let mut known = faces.opposite(geometry, (number, sweep), true, from);
        if known.is_empty() {
            // Closed surfaces with no edge: one of them got its cells from the other.
            for (cell, own) in faces.cells[from.index()].iter().zip(&faces.cells[to.index()]) {
                let is_turned = outward(geometry, sweep, from) == outward(geometry, sweep, to);
                for (k, &node) in cell.iter().enumerate() {
                    known.insert(node, own[if is_turned { cell.len() - 1 - k } else { k }]);
                }
            }
        }
        if !matched(&Net::new(&faces.cells[from.index()]), &Net::new(&faces.cells[to.index()]), &mut known) {
            let detail = format!("its cells aren't those of face {} across from it, since other bodies ask for others there", to.number());
            return Err(Fault::new(ENDS_DISAGREE, Subject::Face(from.number()), detail));
        }
        for (node, own) in known {
            if *above.entry(node).or_insert(own) != own {
                return internal(Subject::Node(node), format!("two nodes are above it, {} and {}", own, above[&node]));
            }
        }
        // As seen from inside, which is from above
        let is_turned = outward(geometry, sweep, from);
        cells.extend(faces.cells[from.index()].iter().map(|cell| {
            let mut own = cell.clone();
            if is_turned {
                own.reverse();
            }
            own
        }));
    }
    let nodes: Vec<u32> = above.keys().copied().collect();
    let place = |node: u32| nodes.binary_search(&node).expect("the node is one of the source");

    let mut columns: Vec<Vec<u32>> = nodes.iter().map(|&node| vec![node]).collect();
    climb(faces, sweep, &nodes, &mut columns)?;
    faces.columns[number].iter().for_each(|(&node, column)| columns[place(node)].clone_from(column));
    let is_rim: Vec<bool> = columns.iter().map(|column| column.len() > 1).collect();
    for (column, node) in columns.iter().zip(&nodes) {
        if column.len() > 1 && (column.len() != layers + 1 || column[layers] != above[node]) {
            return internal(Subject::Node(*node), format!("the way up the side has {} steps in place of {}, or ends elsewhere", column.len() - 1, layers));
        }
    }

    let places: Vec<Vector> = nodes.iter().map(|&node| faces.skin.position(node)).collect();
    let sides = sides_of(&places, cells.iter().map(|cell| cell.iter().map(|&node| place(node)).collect()));
    let spread = Spread::new(places.clone(), &is_rim, &sides);
    let tops: Vec<Vector> = nodes.iter().map(|node| faces.skin.position(above[node])).collect();
    let height = places.iter().zip(&tops).map(|(&low, &high)| distance(low, high)).sum::<f64>() / nodes.len() as f64;
    let fill = Fill { sweep, number, columns, spread, is_rim, layers };
    fill.finish(faces, &cells, &sides, [&places, &tops], &above, &nodes, height, middles, filled)
}

fn outward(geometry: &dyn Geometry, sweep: &Sweep, face: Id<Face>) -> bool {
    geometry.topology().sides(face)[0] == Some(sweep.body)
}

/// Follows the cells of bands from the source up to the target, for each node at a rim.
fn climb(faces: &Faces, sweep: &Sweep, nodes: &[u32], columns: &mut [Vec<u32>]) -> Result<(), Fault> {
    for rim in &sweep.rims {
        // The sides that the next band begins with, by their nodes at the source
        let mut front: BTreeMap<[u32; 2], [u32; 2]> = BTreeMap::new();
        for (step, bands) in rim.steps.iter().enumerate() {
            let mut next: BTreeMap<[u32; 2], [u32; 2]> = BTreeMap::new();
            // Upper nodes with their columns. Neighbours find the same.
            let mut grown: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
            for band in bands {
                let net = Net::new(faces.net(band.face));
                let low = match &band.outline {
                    mesh_surface::Outline::Corners([low, ..]) | mesh_surface::Outline::Rings([low, _]) => low,
                };
                for edge in low.iter().map(|own| own.0) {
                    for pair in faces.strung[edge.index()].windows(2) {
                        let broken = || Fault::new(INTERNAL, Subject::Face(band.face.number()), String::from("its cells aren't in columns"));
                        let start = if step == 0 { [pair[0], pair[1]] } else {
                            let own = front.get(&side(pair[0], pair[1])).ok_or_else(broken)?;
                            // The nodes at the source, in the order of this pair
                            if front_order(columns, nodes, own, pair) { *own } else { [own[1], own[0]] }
                        };
                        let (mut a, mut b) = (pair[0], pair[1]);
                        let mut ways = [Vec::new(), Vec::new()];
                        let mut cell = net.beside.get(&side(a, b)).ok_or_else(broken)?[0];
                        loop {
                            let ahead = net.beyond(cell, a, b).filter(|ahead| ahead.len() == 2).ok_or_else(broken)?;
                            // Those after `b` come first.
                            let (c, d) = (ahead[1], ahead[0]);
                            ways[0].push(c);
                            ways[1].push(d);
                            (a, b) = (c, d);
                            match net.next(a, b, cell) {
                                Some(other) => cell = other,
                                None => break,
                            }
                        }
                        next.insert(side(a, b), start);
                        for (start, way) in start.into_iter().zip(ways) {
                            if let Some(known) = grown.insert(start, way.clone()) {
                                if known != way {
                                    return Err(broken());
                                }
                            }
                        }
                    }
                }
            }
            for (start, way) in grown {
                columns[nodes.binary_search(&start).expect("the node is one of the source")].extend(way);
            }
            front = next;
        }
    }
    Ok(())
}

/// Whether the column of the first of two nodes ends at the first node of a pair
fn front_order(columns: &[Vec<u32>], nodes: &[u32], own: &[u32; 2], pair: &[u32]) -> bool {
    let column = &columns[nodes.binary_search(&own[0]).expect("the node is one of the source")];
    column[column.len() - 1] == pair[0]
}

impl Fill<'_> {
    /// Adds the nodes between both ends, the elements, and the middles of sides inside.
    fn finish(
        mut self, faces: &mut Faces, cells: &[Cell], sides: &Sides, [lows, tops]: [&[Vector]; 2], above: &BTreeMap<u32, u32>,
        nodes: &[u32], height: f64, middles: Option<&Middles>, filled: &mut Filled,
    ) -> Result<(), Fault> {
        let count = nodes.len();
        let layers = self.layers;
        // For each half layer, the parts and what nodes are off. Full layers have even numbers.
        let even: Vec<f64> = (0..=2 * layers).map(|k| k as f64 / (2 * layers) as f64).collect();
        let parts = if self.sweep.is_closed() { self.wall_parts(faces) } else { even };
        let mut offs: Vec<Vec<Off>> = Vec::with_capacity(2 * layers + 1);
        for half in 0..=2 * layers {
            let mut own = vec![[0.0, 0.0, 0.0, parts[half]]; count];
            let is_needed = half % 2 == 0 || middles.is_some();
            if half > 0 && half < 2 * layers && is_needed {
                for k in (0..count).filter(|&k| self.is_rim[k]) {
                    own[k] = self.off(&faces.skin, k, half, [lows[k], tops[k]], middles);
                }
                self.spread.over(&mut own, 1e-9 * height);
            } else if half == 2 * layers {
                own.iter_mut().for_each(|own| own[3] = 1.0);
            }
            offs.push(own);
        }
        let at = |low: Vector, high: Vector, off: Off| add(between(low, high, off[3]), [off[0], off[1], off[2]]);
        for k in (0..count).filter(|&k| !self.is_rim[k]) {
            for layer in 1..layers {
                let place = at(lows[k], tops[k], offs[2 * layer][k]);
                let node = faces.skin.add_node(place, Spot::Inside)?;
                self.columns[k].push(node);
            }
            self.columns[k].push(above[&nodes[k]]);
        }
        let place = |node: u32| nodes.binary_search(&node).expect("the node is one of the source");
        for layer in 0..layers {
            for cell in cells {
                let [low, high] = [layer, layer + 1].map(|layer| cell.iter().map(|&node| self.columns[place(node)][layer]).collect::<Cell>());
                filled.bricks.push(Brick { low, high, body: self.sweep.body });
            }
        }
        let Some(middles) = middles else { return Ok(()) };
        let mean = |a: Off, b: Off| [0, 1, 2, 3].map(|k| (a[k] + b[k]) / 2.0);
        for &[a, b] in sides.keys() {
            let ends = [0, layers].map(|layer| middles.get(self.columns[a][layer], self.columns[b][layer]));
            for layer in 1..layers {
                let (c, d) = (self.columns[a][layer], self.columns[b][layer]);
                let off = mean(offs[2 * layer][a], offs[2 * layer][b]);
                filled.inside.entry(side(c, d)).or_insert(at(ends[0], ends[1], off));
            }
        }
        for k in (0..count).filter(|&k| !self.is_rim[k]) {
            for layer in 0..layers {
                let place = at(lows[k], tops[k], offs[2 * layer + 1][k]);
                filled.inside.insert(side(self.columns[k][layer], self.columns[k][layer + 1]), place);
            }
        }
        Ok(())
    }

    /// The parts of the way through a wall without a rim, in half layers
    fn wall_parts(&self, faces: &Faces) -> Vec<f64> {
        let rows = faces.counts.rows(self.number, self.sweep.caps[0][0]);
        (0..=2 * self.layers).map(|half| (rows[half / 2] + rows[half.div_ceil(2)]) / 2.0).collect()
    }

    /// How a node of a rim is off the line between the ends of its column, with the part of the column's length that is behind
    fn off(&self, skin: &Skin, k: usize, half: usize, [low, high]: [Vector; 2], middles: Option<&Middles>) -> Off {
        let column = &self.columns[k];
        let at = |layer: usize| skin.position(column[layer]);
        let mut sums = vec![0.0];
        for layer in 0..self.layers {
            sums.push(sums[layer] + distance(at(layer), at(layer + 1)));
        }
        let (layer, whole) = (half / 2, sums[self.layers]);
        let (place, part) = if half % 2 == 0 {
            (at(layer), sums[layer] / whole)
        } else {
            // Across an outline within the side, there is no such cell on the surface.
            let middle = middles.and_then(|middles| middles.find(column[layer], column[layer + 1])).unwrap_or_else(|| between(at(layer), at(layer + 1), 0.5));
            (middle, (sums[layer] + sums[layer + 1]) / 2.0 / whole)
        };
        let [x, y, z] = sub(place, between(low, high, part));
        [x, y, z, part]
    }
}
