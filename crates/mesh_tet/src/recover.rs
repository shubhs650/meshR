//! Makes the tetrahedra have every edge and triangle of the skin.

use std::collections::{BinaryHeap, VecDeque};

use arena::Id;
use exact::{Axis, Point, turn};
use fault::{Fault, INTERNAL, Reason, Subject};
use geom_api::{Body, Geometry};
use geom_api::vector::{Vector, add, between, cross, distance, dot, length, scale, sub, unit};
use mesh_core::Frame;
use skin::{Skin, Triangle, Turn};

use crate::flips::{LARGEST_RING, best_fill};
use crate::inside::{before, deepest};
use crate::material::OPEN_SKIN;
use crate::rows::{Rows, sorted};
use crate::table::Table;
use crate::tets::{BOX, Found, NONE, Ring, Tets};

/// Flips and new nodes on the skin don't bring back one of its edges or triangles.
pub const NOT_RECOVERED: Reason = Reason("boundary-not-recovered");
/// Two parts of the skin pass through each other.
pub const SKIN_CROSSES: Reason = Reason("skin-crosses");
/// Two nodes of the skin are in one place.
pub const COINCIDENT: Reason = Reason("coincident-nodes");

/// The skin's triangles are so large that a node on the true curve or surface would fold them.
pub const TOO_COARSE: Reason = Reason("skin-too-coarse");


/// What recovery had to do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Recovery {
    pub missing_edges: usize,
    pub missing_triangles: usize,
    /// Nodes added to the skin
    pub splits: usize,
    /// Nodes added beside it
    pub inner: usize,
}

struct SkinEdge {
    nodes: [u32; 2],
    /// The first of its uses, or none if it has been split
    first: u32,
    segment: u32,
    is_there: bool,
    /// Whether nodes were added beside it
    has_company: bool,
    /// How often the skin gave it up to follow the tetrahedra
    gone: u32,
    /// The skin's pair of triangles whose common side it is, if that may still be the other diagonal
    pair: u32,
}

struct Work<'a> {
    geometry: &'a dyn Geometry,
    /// The bodies behind and before each face
    sides: Vec<[Option<Id<Body>>; 2]>,
    skin: Skin,
    tets: Tets,
    /// The skin's number of each node of `tets`, or none
    names: Vec<u32>,
    /// The number in `tets` of each node of the skin
    numbers: Vec<u32>,
    table: Table,
    edges: Vec<SkinEdge>,
    /// A use of an edge is 3 times a triangle, plus the place where the edge starts. This is the next use of the same edge.
    next_use: Vec<u32>,
    is_wall: Vec<bool>,
    /// Whether Delaunay's rule holds for the triangle and those beside it in the same flat place
    is_settled: Vec<bool>,
    /// Those on curves of the geometry first, and then the longest
    missing_edges: BinaryHeap<(bool, u64, u32)>,
    missing_triangles: Vec<u32>,
    list: Vec<u32>,
    ring: Ring,
    report: Recovery,
    most_splits: usize,
    dice: u64,
}

/// How many nodes a skin of so many may get before recovery gives up. Long narrow strips need a node for each of their widths, which is often more than the skin had. On a large
/// skin that many mean that something is wrong, and there it would take minutes to find out.
fn most_splits(nodes: usize) -> usize {
    (5_000 + 3 * nodes).min(20_000).max(1_000 + nodes / 10)
}

/// A node is pushed by 1 step of the grid at first, and by twice as many each time, so often at most
const PUSHES: usize = 12;

/// So often may an edge of the skin give way to follow the tetrahedra. More would only be going back and forth.
const FOLLOWS: u32 = 12;

/// A tetrahedron with less than this part of the volume of a box as long as its longest edge is flat
const ROUNDED: f64 = 1e-6;

/// How many flips that gain nothing are worth a try for one edge or triangle
const SIDEWAYS: usize = 20;

/// Whether the lines from a to b and from c to d in a plane pass through each other
fn crosses([a, b, c, d]: [[f64; 2]; 4]) -> bool {
    let side = |[px, py]: [f64; 2], [qx, qy]: [f64; 2], [rx, ry]: [f64; 2]| (qx - px) * (ry - py) - (qy - py) * (rx - px);
    side(a, b, c) * side(a, b, d) < 0.0 && side(c, d, a) * side(c, d, b) < 0.0
}

/// Also gives the number in the tetrahedra of each node of the skin.
pub(crate) fn recover(geometry: &dyn Geometry, skin: Skin) -> Result<(Skin, Tets, Vec<u32>, Recovery), Fault> {
    let mut tets = Tets::whole_grid();
    for &point in &skin.nodes {
        tets.add_node(point);
    }
    if let Err([one, other]) = tets.insert_all(BOX) {
        return Err(coincident(&skin, one, other));
    }
    let count = skin.triangles.len();
    let triangles = skin.triangles.clone();
    let given = skin.nodes.len();
    let mut work = Work {
        geometry,
        sides: geometry.topology().all_sides(),
        names: (0..BOX).map(|_| NONE).chain(0..skin.nodes.len() as u32).collect(),
        numbers: (BOX..BOX + skin.nodes.len() as u32).collect(),
        skin,
        tets,
        table: Table::for_about(3 * count / 2),
        edges: Vec::with_capacity(3 * count / 2),
        next_use: vec![NONE; 3 * count],
        is_wall: vec![false; count],
        is_settled: vec![false; count],
        missing_edges: BinaryHeap::new(),
        missing_triangles: Vec::new(),
        list: Vec::new(),
        ring: Ring::default(),
        report: Recovery::default(),
        most_splits: 1_000 + given / 10,
        dice: 1,
    };
    let mut done = work.start().and_then(|()| work.finish());
    if done.is_err() && work.report.splits == work.most_splits && find_crossing(&work.tets, &triangles).is_none() {
        // Nothing is wrong with the skin, so more nodes may do.
        work.most_splits = most_splits(given);
        done = work.finish();
    }
    if let Err(fault) = done.and_then(|()| work.peel()) {
        // A skin that crosses itself fails in many ways. This is the one that helps.
        let is_vague = fault.reason == NOT_RECOVERED || fault.reason == TOO_COARSE;
        let found = if is_vague { find_crossing(&work.tets, &triangles) } else { None };
        return Err(found.map_or(fault, |(edge, face)| work.crossing(edge, face)));
    }
    Ok((work.skin, work.tets, work.numbers, work.report))
}

/// The first edge of the triangles that passes through one of them or touches it. An edge that lies inside of a triangle
/// isn't found, but then others that lead there are, as the skin is closed.
fn find_crossing(tets: &Tets, triangles: &[Triangle]) -> Option<([u32; 2], [u32; 3])> {
    let nodes_of = |triangle: &Triangle| triangle.nodes.map(|node| node + BOX);
    let range = |nodes: &[u32], axis: fn(Point) -> i64| {
        let all = || nodes.iter().map(|&node| axis(tets.node(node)));
        [all().min().unwrap_or(0), all().max().unwrap_or(0)]
    };
    let mut faces: Vec<([i64; 2], [u32; 3])> = triangles.iter().map(nodes_of).map(|nodes| (range(&nodes, Point::x), nodes)).collect();
    faces.sort_unstable();
    let widest = faces.iter().map(|&([low, high], _)| high - low).max()?;
    let mut edges: Vec<[u32; 2]> = triangles
        .iter()
        .map(nodes_of)
        .flat_map(|[a, b, c]| [[a, b], [b, c], [c, a]])
        .map(|[a, b]| [a.min(b), a.max(b)])
        .collect();
    edges.sort_unstable();
    edges.dedup();
    for edge in edges {
        let [low, high] = range(&edge, Point::x);
        let first = faces.partition_point(|&([start, _], _)| start < low - widest);
        for &([start, end], face) in &faces[first..] {
            if start > high {
                break;
            }
            let is_apart = |axis: fn(Point) -> i64| {
                let ([low, high], [start, end]) = (range(&edge, axis), range(&face, axis));
                end < low || high < start
            };
            if end >= low && !is_apart(Point::y) && !is_apart(Point::z) && touches(tets, edge, face) {
                return Some((edge, face));
            }
        }
    }
    None
}

fn coincident(skin: &Skin, one: u32, other: u32) -> Fault {
    let (one, other) = (one.min(other).wrapping_sub(BOX), one.max(other) - BOX);
    let detail = format!("nodes {} and {} of the skin are in one place", one, other);
    Fault::new(COINCIDENT, Subject::Node(other), detail).at(skin.position(other))
}

/// An axis along which the triangle isn't seen edge-on
fn open_axis(a: Point, b: Point, c: Point) -> Axis {
    [Axis::X, Axis::Y, Axis::Z].into_iter().find(|&axis| turn(a, b, c, axis) != 0).expect("a face has an area")
}

/// Whether the part of the segment between its ends, which are nodes, touches the face. A face that has the segment as an
/// edge doesn't count.
fn touches(tets: &Tets, [a, b]: [u32; 2], face: [u32; 3]) -> bool {
    let (has_a, has_b) = (face.contains(&a), face.contains(&b));
    if has_a && has_b {
        return false;
    }
    if has_a || has_b {
        // It starts at a corner. If it isn't in the plane, that is all they share.
        let (from, to) = if has_a { (a, b) } else { (b, a) };
        let start = face.iter().position(|&node| node == from).expect("the face has it");
        let (x, y) = (face[(start + 1) % 3], face[(start + 2) % 3]);
        if tets.sign(from, x, y, to) != 0 {
            return false;
        }
        let [from, x, y, to] = [from, x, y, to].map(|node| tets.node(node));
        let axis = open_axis(from, x, y);
        let whole = turn(from, x, y, axis);
        return whole * turn(from, x, to, axis) >= 0 && whole * turn(from, to, y, axis) >= 0;
    }
    let [x, y, z] = face;
    let (at_a, at_b) = (tets.sign(x, y, z, a), tets.sign(x, y, z, b));
    if at_a * at_b > 0 {
        return false;
    }
    let same_way = |signs: [i32; 3]| signs.iter().all(|&s| s >= 0) || signs.iter().all(|&s| s <= 0);
    if (at_a, at_b) != (0, 0) {
        return same_way([tets.sign(a, b, x, y), tets.sign(a, b, y, z), tets.sign(a, b, z, x)]);
    }
    // All in one plane. The ends are nodes and can't be on the face, so the segment has to cross one of its edges.
    let [a, b, x, y, z] = [a, b, x, y, z].map(|node| tets.node(node));
    let axis = open_axis(x, y, z);
    [(x, y), (y, z), (z, x)].iter().any(|&(p, q)| {
        let (at_p, at_q) = (turn(a, b, p, axis), turn(a, b, q, axis));
        (at_p, at_q) != (0, 0) && at_p * at_q <= 0 && turn(p, q, a, axis) * turn(p, q, b, axis) <= 0
    })
}

/// Whether the edge `pq` passes through the inside of the triangle.
fn pierces(tets: &Tets, [a, b, c]: [u32; 3], p: u32, q: u32) -> bool {
    if [p, q].iter().any(|node| [a, b, c].contains(node)) || tets.sign(a, b, c, p) * tets.sign(a, b, c, q) >= 0 {
        return false;
    }
    let first = tets.sign(p, q, a, b);
    first != 0 && tets.sign(p, q, b, c) == first && tets.sign(p, q, c, a) == first
}

/// A change of a few tetrahedra
struct Change {
    old: Vec<u32>,
    new: Vec<[u32; 4]>,
}

impl Work<'_> {
    /// The skin's triangle in the numbers of `tets`
    fn triangle(&self, number: u32) -> [u32; 3] {
        self.skin.triangles[number as usize].nodes.map(|node| self.numbers[node as usize])
    }

    /// What to call a node in a message: its number in the skin, if it has one
    fn name(&self, node: u32) -> u32 {
        self.names[node as usize]
    }

    fn frame(&self) -> &Frame {
        &self.skin.frame
    }

    fn position(&self, node: u32) -> [f64; 3] {
        self.frame().position(self.tets.node(node))
    }

    /// Whether the edge is one of the skin's that is there already, so that no flip may take it away
    fn is_locked(&self, a: u32, b: u32) -> bool {
        self.table.get(a, b).is_some_and(|edge| {
            let edge = &self.edges[edge as usize];
            edge.first != NONE && edge.is_there
        })
    }

    /// The entry of an edge, made if it isn't there
    fn edge(&mut self, a: u32, b: u32) -> u32 {
        if let Some(edge) = self.table.get(a, b) {
            return edge;
        }
        let edge = self.edges.len() as u32;
        self.edges.push(SkinEdge { nodes: [a.min(b), a.max(b)], first: NONE, segment: NONE, is_there: false, has_company: false, gone: 0, pair: NONE });
        self.table.add(a, b, edge);
        edge
    }

    fn add_uses(&mut self, triangle: u32) {
        let nodes = self.triangle(triangle);
        for k in 0..3 {
            let edge = self.edge(nodes[k], nodes[(k + 1) % 3]);
            let entry = &mut self.edges[edge as usize];
            self.next_use[3 * triangle as usize + k] = entry.first;
            entry.first = 3 * triangle + k as u32;
        }
    }

    fn drop_uses(&mut self, triangle: u32) {
        let nodes = self.triangle(triangle);
        for k in 0..3 {
            let gone = 3 * triangle + k as u32;
            let edge = self.edge(nodes[k], nodes[(k + 1) % 3]);
            let after = self.next_use[gone as usize];
            let entry = &mut self.edges[edge as usize];
            if entry.first == gone {
                entry.first = after;
                continue;
            }
            let mut place = entry.first;
            while self.next_use[place as usize] != gone {
                place = self.next_use[place as usize];
            }
            self.next_use[place as usize] = after;
        }
    }

    /// Finds which edges and triangles are there already.
    fn start(&mut self) -> Result<(), Fault> {
        let count = self.skin.triangles.len() as u32;
        for number in 0..count {
            let [a, b, c] = self.triangle(number);
            if a == b || b == c || c == a {
                let detail = format!("triangle {} of the skin has a node twice", number);
                return Err(Fault::new(INTERNAL, Subject::Node(self.name(a)), detail).at(self.position(a)));
            }
            self.add_uses(number);
        }
        for edge in &self.edges {
            if self.next_use[edge.first as usize] == NONE {
                let [a, b] = edge.nodes;
                let detail = format!("only one triangle has the edge between nodes {} and {}", self.name(a), self.name(b));
                let middle = between(self.position(a), self.position(b), 0.5);
                return Err(Fault::new(OPEN_SKIN, Subject::Node(self.name(a)), detail).at(middle));
            }
        }
        for number in 0..self.skin.segments.len() {
            let [a, b] = self.skin.segments[number].nodes.map(|node| self.numbers[node as usize]);
            let edge = self.edge(a, b);
            self.edges[edge as usize].segment = number as u32;
        }
        for number in 0..self.skin.pairs.len() {
            let [a, _, c, _] = self.skin.pairs[number].map(|node| self.numbers[node as usize]);
            let edge = self.edge(a, c);
            self.edges[edge as usize].pair = number as u32;
        }

        let nodes = self.tets.home.len();
        let edges = Rows::new(nodes, self.edges.len(), |edge| (self.edges[edge as usize].nodes[0], self.edges[edge as usize].nodes[1]));
        let triangles = Rows::new(nodes, count as usize, |number| sorted(self.triangle(number)));
        for tet in 0..self.tets.slots() {
            if self.tets.is_empty_slot(tet) {
                continue;
            }
            let corners = self.tets.corners(tet);
            for (a, b) in [(0, 1), (0, 2), (0, 3), (1, 2), (1, 3), (2, 3)] {
                let (a, b) = (corners[a].min(corners[b]), corners[a].max(corners[b]));
                if let Some(edge) = edges.of(a, b).next() {
                    self.edges[edge as usize].is_there = true;
                }
            }
            for corner in 0..4 {
                let (lowest, others) = sorted(self.tets.face(tet, corner));
                if let Some(number) = triangles.of(lowest, others).next() {
                    self.is_wall[number as usize] = true;
                    self.tets.set_wall(tet, corner, true);
                }
            }
        }
        for edge in (0..self.edges.len() as u32).filter(|&edge| !self.edges[edge as usize].is_there).collect::<Vec<u32>>() {
            self.miss(edge);
        }
        self.missing_triangles = (0..count).rev().filter(|&number| !self.is_wall[number as usize]).collect();
        self.report.missing_edges = self.missing_edges.len();
        self.report.missing_triangles = self.missing_triangles.len();
        Ok(())
    }

    fn miss(&mut self, edge: u32) {
        let SkinEdge { nodes: [a, b], segment, .. } = self.edges[edge as usize];
        self.missing_edges.push((segment != NONE, distance(self.position(a), self.position(b)).to_bits(), edge));
    }

    fn finish(&mut self) -> Result<(), Fault> {
        loop {
            if let Some((_, _, edge)) = self.missing_edges.pop() {
                let entry = &self.edges[edge as usize];
                if entry.first == NONE && entry.segment == NONE || entry.is_there {
                    continue;
                }
                if self.turn_pair(edge) {
                    continue;
                }
                if self.flip_in_edge(self.edges[edge as usize].nodes)? {
                    self.edges[edge as usize].is_there = true;
                } else if self.follow(edge) {
                    self.miss(edge);
                } else if self.add_beside(edge)? {
                    self.miss(edge);
                } else if self.fill_beside(self.edges[edge as usize].nodes)? {
                    self.edges[edge as usize].is_there = true;
                } else {
                    self.miss(edge);
                    self.divide(edge)?;
                }
            } else if let Some(number) = self.missing_triangles.pop() {
                if self.is_wall[number as usize] {
                    continue;
                }
                if !self.flip_in_triangle(number)? {
                    let nodes = self.triangle(number);
                    let edges = [0, 1, 2].map(|k: usize| self.edge(nodes[k], nodes[(k + 1) % 3]));
                    if edges.into_iter().any(|edge| self.turn_pair(edge)) {
                        continue;
                    }
                    let size = |k: usize| distance(self.position(nodes[k]), self.position(nodes[(k + 1) % 3]));
                    let sizes = [size(0), size(1), size(2)];
                    let longest = (0..3).fold(0, |best, k| if sizes[k] > sizes[best] { k } else { best });
                    let edge = self.edge(nodes[longest], nodes[(longest + 1) % 3]);
                    self.missing_triangles.push(number);
                    self.divide(edge)?;
                }
            } else {
                return Ok(());
            }
        }
    }

    /// Leaves flat tetrahedra outside that lie on a face with two of their sides. Four nodes in one plane may be off it by rounding, and with the
    /// skin's diagonal between them one way and the other one inside, nothing but such an element fits there. The skin takes the diagonal inside.
    fn peel(&mut self) -> Result<(), Fault> {
        let mut open: Vec<u32> = self.tets.all().collect();
        while let Some(tet) = open.pop() {
            if self.tets.is_empty_slot(tet) || !self.is_flat(tet) {
                continue;
            }
            let walls: Vec<usize> = (0..4).filter(|&corner| self.tets.is_wall(tet, corner)).collect();
            let [one, other] = walls[..] else { continue };
            // The common side of the two walls is between the corners across from the others.
            let corners = self.tets.corners(tet);
            let [a, b] = [0, 1, 2, 3].into_iter().filter(|&k| k != one && k != other).map(|k| corners[k]).collect::<Vec<u32>>()[..] else { continue };
            let edge = self.edge(a, b);
            let users = self.users(edge);
            let is_face = |of: &u32| self.sides[self.skin.triangles[*of as usize / 3].face.index()].contains(&None);
            if !users.iter().all(is_face) || !self.is_inside(users[0] / 3, tet) {
                continue;
            }
            let Some((nodes, _)) = self.other_diagonal(edge) else { continue };
            self.turn(edge, [users[1] / 3, users[0] / 3], nodes);
            // The new triangles are its other two sides, and what is behind those may be flat as well.
            self.finish()?;
            open.extend((0..4).filter(|corner| ![one, other].contains(corner)).map(|corner| self.tets.near(tet, corner) / 4));
        }
        Ok(())
    }

    /// Whether the tetrahedron at a triangle of the skin is on the side where the body is, of a face with one body
    fn is_inside(&self, number: u32, tet: u32) -> bool {
        let nodes = self.triangle(number);
        let top = self.tets.corners(tet).into_iter().find(|node| !nodes.contains(node));
        let [_, before] = self.sides[self.skin.triangles[number as usize].face.index()];
        top.is_some_and(|top| (self.tets.sign(nodes[0], nodes[1], nodes[2], top) > 0) == before.is_some())
    }

    /// Whether the tetrahedron is as flat as only rounding makes them
    fn is_flat(&self, tet: u32) -> bool {
        let [a, b, c, d] = self.tets.corners(tet).map(|node| self.tets.node(node)).map(|at| [at.x() as f64, at.y() as f64, at.z() as f64]);
        let (u, v, w) = (sub(b, a), sub(c, a), sub(d, a));
        let long = [u, v, w, sub(c, b), sub(d, b), sub(d, c)].into_iter().map(|side| dot(side, side)).fold(0.0, f64::max);
        dot(u, cross(v, w)).abs() < ROUNDED * long * long.sqrt()
    }

    fn has_edge(&mut self, a: u32, b: u32) -> bool {
        let mut list = std::mem::take(&mut self.list);
        self.tets.around_node(a, &mut list);
        let has = list.iter().any(|&tet| self.tets.corners(tet).contains(&b));
        self.list = list;
        has
    }

    /// If the edge is the common side of a pair of triangles that is still whole, takes the pair's other diagonal instead, once. False if it can't.
    fn turn_pair(&mut self, edge: u32) -> bool {
        let pair = std::mem::replace(&mut self.edges[edge as usize].pair, NONE);
        if pair == NONE {
            return false;
        }
        let [a, b, c, d] = self.skin.pairs[pair as usize];
        let [one, other] = self.users(edge)[..] else { return false };
        // Another turn or a new node beside it may have given its triangles other corners.
        let across = [one, other].map(|of| self.skin.triangles[of as usize / 3].nodes[(of as usize + 2) % 3]);
        if across != [b, d] && across != [d, b] {
            return false;
        }
        self.turn(edge, [one / 3, other / 3], [a, b, c, d]);
        self.skin.pairs[pair as usize] = [b, c, d, a];
        true
    }

    /// The uses of an edge: 3 times a triangle, plus the place in it where the edge starts
    fn users(&self, edge: u32) -> Vec<u32> {
        let mut users = Vec::new();
        let mut place = self.edges[edge as usize].first;
        while place != NONE {
            users.push(place);
            place = self.next_use[place as usize];
        }
        users
    }

    /// Two triangles take the other diagonal of the quadrilateral that they make, from b to d in place of a to c. These are numbers of the skin.
    fn turn(&mut self, edge: u32, [one, other]: [u32; 2], [a, b, c, d]: [u32; 4]) {
        for (number, nodes) in [(one, [b, c, d]), (other, [b, d, a])] {
            if std::mem::replace(&mut self.is_wall[number as usize], false) {
                self.open_wall(number);
            }
            self.drop_uses(number);
            self.skin.triangles[number as usize].nodes = nodes;
        }
        self.edges[edge as usize].is_there = false;
        self.add_uses(one);
        self.add_uses(other);
        self.missing_triangles.extend([one, other]);
        let [b, d] = [b, d].map(|node| self.numbers[node as usize]);
        let turned = self.edge(b, d);
        self.edges[turned as usize].is_there = self.has_edge(b, d);
        if !self.edges[turned as usize].is_there {
            self.miss(turned);
        }
    }

    /// Makes room for an edge that flips don't bring back. One of the geometry gets a node in its middle. One within a face was only somebody's choice.
    /// If the face is flat there, Delaunay's rule makes a better one. If the edge's middle is so close to an edge of the geometry that new triangles would be
    /// ever flatter, that edge gets the node instead.
    fn divide(&mut self, edge: u32) -> Result<(), Fault> {
        let users = self.users(edge);
        if self.edges[edge as usize].segment != NONE || users.len() != 2 {
            return self.split(edge);
        }
        if self.settle(vec![edge]) {
            return Ok(());
        }
        let [a, b] = self.edges[edge as usize].nodes.map(|node| self.position(node));
        let middle = between(a, b, 0.5);
        let mut nearest = (0.0, edge);
        for side in self.sides_of(users[0] / 3).into_iter().chain(self.sides_of(users[1] / 3)) {
            if side == edge || self.edges[side as usize].segment == NONE {
                continue;
            }
            let [to_p, to_q] = self.edges[side as usize].nodes.map(|node| sub(self.position(node), middle));
            let cos = dot(to_p, to_q) / (length(to_p) * length(to_q));
            if cos < nearest.0 {
                nearest = (cos, side);
            }
        }
        self.split(nearest.1)
    }

    /// In a flat place, the nodes of the skin are off the plane by rounding, and there may be flat tetrahedra on top of each other between them. All of their diagonals are
    /// there, but flips can't bring another one, as nothing has room. So the skin takes the lowest ones, below which the elements of the body begin: this looks for the
    /// one of those that crosses the edge closest to one of its ends, and turns diagonals of the skin until it has that. False if there is none.
    fn follow(&mut self, edge: u32) -> bool {
        let Some(&[one, _]) = self.users(edge).first_chunk::<2>() else { return false };
        if self.skin.is_shared || self.edges[edge as usize].segment != NONE || self.edges[edge as usize].gone >= FOLLOWS {
            return false;
        }
        let face = self.skin.triangles[one as usize / 3].face;
        let [behind, before] = self.sides[face.index()];
        let [a, c] = self.edges[edge as usize].nodes;
        let from = self.position(a);
        let up = self.geometry.on_face(face, self.geometry.project_to_face(face, from).uv).normal;
        let along = sub(self.position(c), from);
        // The place in the plane, seen from in front, and how high above it
        let (u, v) = (along, cross(up, along));
        let place = |work: &Work, node: u32| { let at = sub(work.position(node), from); [dot(at, u), dot(at, v), dot(at, up)] };
        let off = 1e-9 * length(along) + self.geometry.looseness(face);
        let is_flat = |work: &Work, node: u32| work.name(node) != NONE && { let [x, y, z] = place(work, node); z.abs() <= off + 1e-9 * (x.abs() + y.abs()) / length(along) };
        if self.users(edge).into_iter().any(|of| !self.triangle(of / 3).into_iter().all(|node| is_flat(self, node))) {
            return false;
        }
        let inside = if behind.is_some() || before.is_none() { -1.0 } else { 1.0 };
        let mut list = std::mem::take(&mut self.list);
        let mut found = None;
        for (at, to) in [(a, c), (c, a)] {
            self.tets.around_node(at, &mut list);
            for &tet in &list {
                let others: Vec<u32> = self.tets.corners(tet).into_iter().filter(|&node| node != at).collect();
                let (flat, top): (Vec<u32>, Vec<u32>) = others.into_iter().partition(|&node| is_flat(self, node));
                let (&[p, q], &[top]) = (&flat[..], &top[..]) else { continue };
                if inside * place(self, top)[2] > 0.0 && crosses([at, to, p, q].map(|node| { let [x, y, _] = place(self, node); [x, y] })) {
                    found = Some([p, q]);
                }
            }
            if found.is_some() {
                break;
            }
        }
        self.list = list;
        let Some([p, q]) = found else { return false };

        // All edges of the skin that cross it, from this one on to both sides
        let crossing = |work: &Work, edge: u32| {
            let [x, y] = work.edges[edge as usize].nodes;
            crosses([x, y, p, q].map(|node| { let [x, y, _] = place(work, node); [x, y] }))
        };
        let mut all = vec![edge];
        let mut k = 0;
        while k < all.len() {
            for of in self.users(all[k]) {
                for side in self.sides_of(of / 3) {
                    if !all.contains(&side) && crossing(self, side) {
                        all.push(side);
                    }
                }
            }
            k += 1;
        }
        // Each turn takes one away, or makes it cross another way (Sloan 1993).
        let (mut left, mut waits) = (100 + 20 * all.len(), 0);
        let mut open = VecDeque::from(all);
        while let Some(edge) = open.pop_front() {
            let users = self.users(edge);
            let Some((corners, _)) = self.other_diagonal(edge) else {
                open.push_back(edge);
                waits += 1;
                if waits > open.len() {
                    break;
                }
                continue;
            };
            self.turn(edge, [users[1] / 3, users[0] / 3], corners);
            left -= 1;
            let new = self.edge(self.numbers[corners[1] as usize], self.numbers[corners[3] as usize]);
            if crossing(self, new) {
                open.push_back(new);
            }
            waits = 0;
            if left == 0 {
                break;
            }
        }
        let entry = &mut self.edges[edge as usize];
        entry.gone += 1;
        entry.first == NONE
    }

    fn sides_of(&mut self, number: u32) -> [u32; 3] {
        let [a, b, c] = self.triangle(number);
        [self.edge(a, b), self.edge(b, c), self.edge(c, a)]
    }

    /// Takes other diagonals beside these edges, in the flat places there, until Delaunay's rule holds. False if nothing changes.
    fn settle(&mut self, mut open: Vec<u32>) -> bool {
        let mut has_changed = false;
        while let Some(edge) = open.pop() {
            let users = self.users(edge);
            let [one, other] = users[..] else { continue };
            let Some((corners, turn)) = self.other_diagonal(edge) else { continue };
            let face = self.skin.triangles[one as usize / 3].face;
            if turn.off > 1e-9 * turn.longest + self.geometry.looseness(face) {
                continue;
            }
            let numbers = [one / 3, other / 3];
            if turn.is_better() {
                self.turn(edge, [numbers[1], numbers[0]], corners);
                has_changed = true;
            } else if numbers.iter().all(|&number| self.is_settled[number as usize]) {
                continue;
            }
            for number in numbers {
                self.is_settled[number as usize] = true;
                open.extend(self.sides_of(number).into_iter().filter(|&side| side != edge));
            }
        }
        has_changed
    }

    /// For an edge between two triangles of one face: a, b, c, and d for the quadrilateral that they make, where the edge is from a to c. None if they
    /// can't take the other diagonal.
    fn other_diagonal(&self, edge: u32) -> Option<([u32; 4], Turn)> {
        let [one, other] = self.users(edge)[..] else { return None };
        let [first, second] = [one, other].map(|of| self.skin.triangles[of as usize / 3]);
        if self.skin.is_shared || self.edges[edge as usize].segment != NONE || first.face != second.face {
            return None;
        }
        // As seen from outside: one is a, c, d and the other c, a, b.
        let [a, c, d] = [0, 1, 2].map(|k| first.nodes[(one as usize + k) % 3]);
        let b = second.nodes[(other as usize + 2) % 3];
        let is_known = self.table.get(self.numbers[b as usize], self.numbers[d as usize]).is_some_and(|edge| self.edges[edge as usize].first != NONE);
        let turn = skin::turn([a, b, c, d].map(|node| self.skin.position(node)))?;
        if is_known { None } else { Some(([a, b, c, d], turn)) }
    }

    /// Takes away what crosses the edge. False if that doesn't work out.
    fn flip_in_edge(&mut self, edge: [u32; 2]) -> Result<bool, Fault> {
        let mut sideways = 0;
        loop {
            if self.has_edge(edge[0], edge[1]) {
                return Ok(true);
            }
            let faces = self.touched_faces(edge);
            let (gain, change) = match self.best_for_edge(edge, &faces)? {
                Some(best) => best,
                None => return Ok(false),
            };
            // Where nothing makes it better, something else at least may open a way.
            if gain == 0 {
                sideways += 1;
                if sideways > SIDEWAYS {
                    return Ok(false);
                }
            }
            if !self.tets.replace(&change.old, &change.new) {
                return Err(self.lost(edge, "a flip doesn't fit"));
            }
        }
    }

    /// Adds a node on either side of the edge's triangles, where a good mesh would have one anyway. This takes long elements
    /// away that lie flat on the skin and leave no room for flips. False if there is none to add, or that was done before.
    fn add_beside(&mut self, edge: u32) -> Result<bool, Fault> {
        let SkinEdge { nodes: [a, b], first, has_company, .. } = self.edges[edge as usize];
        if has_company {
            return Ok(false);
        }
        self.edges[edge as usize].has_company = true;
        let mut up = [0.0; 3];
        let mut place = first;
        while place != NONE {
            let [p, q, r] = self.triangle(place / 3).map(|node| self.position(node));
            up = add(up, unit(cross(sub(q, p), sub(r, p))).unwrap_or([0.0; 3]));
            place = self.next_use[place as usize];
        }
        let Some(up) = unit(up) else { return Ok(false) };
        let (from, to) = (self.position(a), self.position(b));
        let (middle, long) = (between(from, to, 0.5), distance(from, to));
        let mut has_added = false;
        for side in [1.0, -1.0] {
            for part in [0.6, 0.3, 0.15] {
                let height = part * long;
                let Ok(point) = self.frame().snap(add(middle, scale(up, side * height))) else { continue };
                let Found::Tet(home) = self.tets.locate(point, Some(self.tets.home[a as usize]), true) else { continue };
                let place = self.frame().position(point);
                let is_near = |work: &Work, nodes: &[u32]| {
                    nodes.iter().any(|&node| distance(work.position(node), place) < 0.5 * height)
                };
                if is_near(self, &self.tets.corners(home)) {
                    continue;
                }
                let node = self.tets.add_node(point);
                if !self.tets.dig(node, home) || self.tets.border().any(|(face, _)| is_near(self, &face)) {
                    self.tets.drop_last_node();
                    continue;
                }
                self.names.push(NONE);
                self.fill_hole(node);
                self.report.inner += 1;
                has_added = true;
                break;
            }
        }
        Ok(has_added)
    }

    /// If one edge alone is in the way, with both ends of ours around it, fills the space on either side of ours without
    /// it. Where the nodes around don't allow that, it takes a new one, which is on no skin.
    fn fill_beside(&mut self, [a, b]: [u32; 2]) -> Result<bool, Fault> {
        let faces = self.touched_faces([a, b]);
        for (tet, corner) in faces {
            let face = self.tets.face(tet, corner);
            for k in 0..3 {
                let (p, q) = (face[k], face[(k + 1) % 3]);
                if self.is_locked(p, q) || !self.tets.ring(tet, p, q, &mut self.ring) {
                    continue;
                }
                let place = |node: u32| self.ring.nodes.iter().position(|&other| other == node);
                let (Some(at_a), Some(at_b)) = (place(a), place(b)) else { continue };
                let old = self.ring.tets.clone();
                let mut around = self.ring.nodes.clone();
                around.rotate_left(at_a);
                let cut = (at_b + around.len() - at_a) % around.len();
                let mut other: Vec<u32> = around[cut..].to_vec();
                other.push(a);
                around.truncate(cut + 1);
                let count = self.tets.nodes().len();
                let mut new = Vec::new();
                if self.fill_side(p, q, &around, &mut new) && self.fill_side(p, q, &other, &mut new) {
                    if !self.tets.replace(&old, &new) {
                        return Err(self.lost([a, b], "a filled ring doesn't fit"));
                    }
                    self.report.inner += self.tets.nodes().len() - count;
                    return Ok(true);
                }
                while self.tets.nodes().len() > count {
                    self.tets.drop_last_node();
                    self.names.pop();
                }
            }
        }
        Ok(false)
    }

    /// Fills the space between the edge `pq`'s ends and a polygon, which turns counterclockwise seen from q.
    fn fill_side(&mut self, p: u32, q: u32, polygon: &[u32], new: &mut Vec<[u32; 4]>) -> bool {
        let count = polygon.len();
        if count < 3 {
            return false;
        }
        if count <= LARGEST_RING {
            let mut triangles = Vec::new();
            let rate = |i, j, k| {
                let cells = Tets::over_and_under(p, q, [i, j, k].map(|place: usize| polygon[place]));
                if cells.iter().all(|&tet| self.tets.is_positive(tet)) { Some(()) } else { None }
            };
            if best_fill(count, (), rate, |_, _| (), |_, _| false, &mut triangles).is_some() {
                new.extend(triangles.iter().flat_map(|places| Tets::over_and_under(p, q, places.map(|k| polygon[k]))));
                return true;
            }
        }
        // The point that is furthest from all faces of the border, so that others find room later
        let sides = (0..count).flat_map(|k| {
            let (u, v) = (polygon[k], polygon[(k + 1) % count]);
            [[p, u, v], [q, v, u]]
        });
        let Some(point) = self.deepest(p, sides) else { return false };
        let node = self.tets.add_node(point);
        let sides = (0..count).map(|k| (polygon[k], polygon[(k + 1) % count]));
        let cells: Vec<[u32; 4]> = sides.flat_map(|(u, v)| [[p, u, v, node], [q, v, u, node]]).collect();
        if !cells.iter().all(|&tet| self.tets.is_positive(tet)) {
            self.tets.drop_last_node();
            return false;
        }
        self.names.push(NONE);
        new.extend(cells);
        true
    }

    /// The point that is furthest from the planes of the faces, whose corners turn counterclockwise seen from there. `near` is a node close by.
    fn deepest(&self, near: u32, faces: impl Iterator<Item = [u32; 3]>) -> Option<Point> {
        let origin = self.position(near);
        let mut reach = 0.0f64;
        let mut halves = Vec::new();
        for face in faces {
            let corners = face.map(|node| sub(self.position(node), origin));
            reach = corners.iter().fold(reach, |most, &corner| most.max(length(corner)));
            halves.push(before(corners)?);
        }
        let (point, depth) = deepest(&halves, 2.0 * reach)?;
        if depth > 0.0 { self.frame().snap(add(origin, point)).ok() } else { None }
    }

    fn lost(&self, [a, b]: [u32; 2], what: &str) -> Fault {
        let detail = format!("at the edge from node {} to {} of the skin: {}", self.name(a), self.name(b), what);
        Fault::new(INTERNAL, Subject::Node(self.name(a)), detail).at(self.position(a))
    }

    /// Each face that the edge passes through or touches between its ends, once
    fn touched_faces(&mut self, edge: [u32; 2]) -> Vec<(u32, usize)> {
        let mut open = std::mem::take(&mut self.list);
        self.tets.around_node(edge[0], &mut open);
        let mut known = open.clone();
        known.sort_unstable();
        let mut faces = Vec::new();
        while let Some(tet) = open.pop() {
            for corner in 0..4 {
                let near = self.tets.near(tet, corner);
                if near == NONE || !touches(&self.tets, edge, self.tets.face(tet, corner)) {
                    continue;
                }
                if tet < near / 4 {
                    faces.push((tet, corner));
                } else {
                    faces.push((near / 4, (near % 4) as usize));
                }
                if let Err(place) = known.binary_search(&(near / 4)) {
                    known.insert(place, near / 4);
                    open.push(near / 4);
                }
            }
        }
        self.list = open;
        faces.sort_unstable();
        faces.dedup();
        faces
    }

    /// The change after which the edge touches the fewest faces, and how many less than now. If none has less, one of those
    /// that make no difference, by chance.
    fn best_for_edge(&mut self, edge: [u32; 2], faces: &[(u32, usize)]) -> Result<Option<(i32, Change)>, Fault> {
        let mut best: Option<(i32, Change)> = None;
        let mut equal = 0;
        let mut tried: Vec<[u32; 2]> = Vec::new();
        for &(tet, corner) in faces {
            let face = self.tets.face(tet, corner);
            if self.tets.is_wall(tet, corner) {
                return Err(self.crossing(edge, face));
            }
            if let Some((old, new)) = self.tets.three_for_two(tet, corner) {
                let near = self.tets.near(tet, corner);
                let (top, bottom) = (self.tets.corners(tet)[corner], self.tets.corners(near / 4)[(near % 4) as usize]);
                let after = face.iter().filter(|&&node| touches(&self.tets, edge, [top, bottom, node])).count() as i32;
                if self.is_better(best.as_ref().map(|best| best.0), 1 - after, &mut equal) {
                    best = Some((1 - after, Change { old: old.to_vec(), new: new.to_vec() }));
                }
            }
            for k in 0..3 {
                let (p, q) = (face[k], face[(k + 1) % 3]);
                let pair = [p.min(q), p.max(q)];
                if tried.contains(&pair) {
                    continue;
                }
                tried.push(pair);
                if self.is_locked(p, q) || !self.tets.ring(tet, p, q, &mut self.ring) || self.ring.nodes.len() > LARGEST_RING {
                    continue;
                }
                let (tets, ring) = (&self.tets, &self.ring);
                let before = ring.nodes.iter().filter(|&&node| touches(tets, edge, [p, q, node])).count() as i32;
                let touch = |face: [u32; 3]| touches(tets, edge, face) as i32;
                let count = ring.nodes.len();
                let mut triangles = Vec::new();
                let after = best_fill(
                    count,
                    0,
                    |i, j, k| {
                        let [x, y, z] = [i, j, k].map(|place| ring.nodes[place]);
                        if !Tets::over_and_under(p, q, [x, y, z]).iter().all(|&tet| tets.is_positive(tet)) {
                            return None;
                        }
                        let chord = if k - i == count - 1 { 0 } else { touch([x, z, p]) + touch([x, z, q]) };
                        Some(touch([x, y, z]) + chord)
                    },
                    |one, two| one + two,
                    |one, two| one < two,
                    &mut triangles,
                );
                let Some(after) = after else { continue };
                if self.is_better(best.as_ref().map(|best| best.0), before - after, &mut equal) {
                    let ring = &self.ring;
                    let nodes = triangles.iter().map(|places| places.map(|k| ring.nodes[k]));
                    let new = nodes.flat_map(|nodes| Tets::over_and_under(p, q, nodes)).collect();
                    best = Some((before - after, Change { old: ring.tets.clone(), new }));
                }
            }
        }
        Ok(best)
    }

    /// Whether a change with this gain is to be taken instead of the best so far. Among those that gain nothing, each has the
    /// same chance.
    fn is_better(&mut self, best: Option<i32>, gain: i32, equal: &mut u32) -> bool {
        if gain != 0 || best.is_some_and(|best| best > 0) {
            return gain > 0 && best.is_none_or(|best| gain > best);
        }
        *equal += 1;
        self.chance(*equal) == 0
    }

    /// A number below `count`, the same in each run
    fn chance(&mut self, count: u32) -> u32 {
        self.dice = self.dice.wrapping_mul(0x5851_f42d_4c95_7f2d).wrapping_add(0x1405_7b7e_f767_814f);
        ((self.dice >> 33) % count as u64) as u32
    }

    fn crossing(&self, [a, b]: [u32; 2], face: [u32; 3]) -> Fault {
        let nodes = face.map(|node| self.name(node));
        let detail = format!("the edge from node {} to {} passes through the triangle of nodes {:?}", self.name(a), self.name(b), nodes);
        Fault::new(SKIN_CROSSES, Subject::Node(self.name(a)), detail).at(self.position(a))
    }

    /// Finds the face of the triangle, all of whose edges are there, after taking away the edges that pass through it.
    fn flip_in_triangle(&mut self, number: u32) -> Result<bool, Fault> {
        let nodes = self.triangle(number);
        let mut sideways = 0;
        loop {
            // The space around its first edge: the triangle is a face there, or an edge across passes through it.
            let [a, b, c] = nodes;
            let mut list = std::mem::take(&mut self.list);
            self.tets.around_node(a, &mut list);
            let mut first = None;
            for &tet in &list {
                let corners = self.tets.corners(tet);
                if !corners.contains(&b) {
                    continue;
                }
                if corners.contains(&c) {
                    let corner = corners.iter().position(|node| !nodes.contains(node)).expect("four corners");
                    self.tets.set_wall(tet, corner, true);
                    self.is_wall[number as usize] = true;
                    self.list = list;
                    return Ok(true);
                }
                let mut others = corners.into_iter().filter(|&node| node != a && node != b);
                let (Some(x), Some(y)) = (others.next(), others.next()) else { continue };
                if pierces(&self.tets, nodes, x, y) {
                    first = Some((tet, x, y));
                }
            }
            let Some(first) = first else {
                // The edges are gone after all: an insertion took one.
                for k in 0..3 {
                    let (p, q) = (nodes[k], nodes[(k + 1) % 3]);
                    if !self.has_edge(p, q) {
                        return Err(self.lost([p, q], "it isn't there any more"));
                    }
                }
                // A node lies in the triangle, exactly in its plane.
                let Some(node) = self.lies_in(nodes, &list) else {
                    self.list = list;
                    return Err(self.lost([a, b], "nothing passes through its triangle"));
                };
                self.list = list;
                if self.name(node) != NONE {
                    let detail = format!("it lies in the triangle of nodes {:?}", nodes.map(|node| self.name(node)));
                    return Err(Fault::new(SKIN_CROSSES, Subject::Node(self.name(node)), detail).at(self.position(node)));
                }
                if self.push_away(node, nodes) {
                    continue;
                }
                return Ok(false);
            };
            self.list = list;
            if !self.clear_triangle(nodes, first)? {
                sideways += 1;
                if sideways > SIDEWAYS || !self.shrink_ring(nodes, first) {
                    return Ok(false);
                }
            }
        }
    }

    /// The node in the plane of the triangle abc that has a tetrahedron with a and b on the side of c. `around` are the tetrahedra around a. As all three
    /// edges of the triangle are there, and no edges cross, it lies in the triangle.
    fn lies_in(&self, [a, b, c]: [u32; 3], around: &[u32]) -> Option<u32> {
        around.iter().map(|&tet| self.tets.corners(tet)).filter(|corners| corners.contains(&b)).find_map(|corners| {
            let mut others = corners.into_iter().filter(|&node| node != a && node != b);
            let (x, y) = (others.next()?, others.next()?);
            [(x, y), (y, x)].into_iter().find(|&(node, beside)| {
                self.tets.sign(a, b, c, node) == 0 && self.tets.sign(a, b, c, beside) == self.tets.sign(a, b, node, beside)
            }).map(|(node, _)| node)
        })
    }

    /// Moves one of our own nodes that lies in a triangle a little out of its plane. False if there is no room.
    fn push_away(&mut self, node: u32, triangle: [u32; 3]) -> bool {
        let mut list = std::mem::take(&mut self.list);
        self.tets.around_node(node, &mut list);
        let old = self.tets.node(node);
        let mut has_moved = self.push_from(node, old, triangle, &list);
        // A node that is as close to another edge as rounding goes can't leave the plane there, but further inside it can.
        if !has_moved {
            let faces: Vec<[u32; 3]> = list.iter().map(|&tet| self.tets.face(tet, self.tets.place_of(tet, node).expect("a corner"))).collect();
            has_moved = self.deepest(node, faces.into_iter()).is_some_and(|inside| self.push_from(node, inside, triangle, &list));
        }
        if !has_moved {
            self.tets.move_node(node, old);
        }
        self.list = list;
        has_moved
    }

    /// Tries places close to `from` for the node, first of all this one itself, until one is out of the triangle's plane and all tetrahedra
    /// around the node are positive.
    fn push_from(&mut self, node: u32, from: Point, [a, b, c]: [u32; 3], around: &[u32]) -> bool {
        let steps = (0..6 * PUSHES).map(|way| {
            let by = (1i64 << (way / 6)) * if way % 2 == 0 { 1 } else { -1 };
            [0, 1, 2].map(|k| if k == way / 2 % 3 { by } else { 0 })
        });
        for [x, y, z] in std::iter::once([0; 3]).chain(steps) {
            let Some(point) = Point::new(from.x() + x, from.y() + y, from.z() + z) else { continue };
            self.tets.move_node(node, point);
            if self.tets.sign(a, b, c, node) != 0 && around.iter().all(|&tet| self.tets.is_positive(self.tets.corners(tet))) {
                return true;
            }
        }
        false
    }

    /// Takes away one of the edges that pass through the triangle, if one can go.
    fn clear_triangle(&mut self, nodes: [u32; 3], first: (u32, u32, u32)) -> Result<bool, Fault> {
        let mut known = vec![[first.1.min(first.2), first.1.max(first.2)]];
        let mut open = std::collections::VecDeque::from([first]);
        while let Some((tet, p, q)) = open.pop_front() {
            if self.is_locked(p, q) {
                return Err(self.crossing([p, q], nodes));
            }
            let is_whole = self.tets.ring(tet, p, q, &mut self.ring);
            if is_whole && self.ring.nodes.len() <= LARGEST_RING {
                let (tets, ring) = (&self.tets, &self.ring);
                let count = ring.nodes.len();
                let mut triangles = Vec::new();
                let fill = best_fill(
                    count,
                    (),
                    |i, j, k| {
                        let [x, y, z] = [i, j, k].map(|place| ring.nodes[place]);
                        let is_fine = Tets::over_and_under(p, q, [x, y, z]).iter().all(|&tet| tets.is_positive(tet))
                            && (k - i == count - 1 || !pierces(tets, nodes, x, z));
                        if is_fine { Some(()) } else { None }
                    },
                    |_, _| (),
                    |_, _| false,
                    &mut triangles,
                );
                if fill.is_some() {
                    let ring = std::mem::take(&mut self.ring);
                    let is_done = self.tets.refill(p, q, &ring, &triangles);
                    self.ring = ring;
                    return if is_done { Ok(true) } else { Err(self.lost([p, q], "a flip doesn't fit")) };
                }
            }
            for (place, &tet) in self.ring.tets.iter().enumerate() {
                let node = self.ring.nodes[place];
                for end in [p, q] {
                    let pair = [end.min(node), end.max(node)];
                    if !known.contains(&pair) && pierces(&self.tets, nodes, end, node) {
                        known.push(pair);
                        open.push_back((tet, end, node));
                    }
                }
            }
        }
        Ok(false)
    }

    /// Flips one of the faces around an edge that passes through the triangle, so that it has one tetrahedron less, if that
    /// brings no new edge through the triangle.
    fn shrink_ring(&mut self, nodes: [u32; 3], (tet, p, q): (u32, u32, u32)) -> bool {
        if !self.tets.ring(tet, p, q, &mut self.ring) {
            return false;
        }
        let (mut best, mut equal) = (None, 0);
        for place in 0..self.ring.tets.len() {
            let tet = self.ring.tets[place];
            let corner = self.tets.place_of(tet, self.ring.nodes[place]).expect("a corner");
            let Some(flip) = self.tets.three_for_two(tet, corner) else { continue };
            let [_, _, bottom, top] = flip.1[0];
            if !pierces(&self.tets, nodes, bottom, top) {
                equal += 1;
                if self.chance(equal) == 0 {
                    best = Some(flip);
                }
            }
        }
        best.is_some_and(|(old, new)| self.tets.replace(&old, &new))
    }

    /// Puts a node on the true curve or surface in the middle of the edge, and splits all that has the edge.
    fn split(&mut self, edge: u32) -> Result<(), Fault> {
        let [a, b] = self.edges[edge as usize].nodes;
        let first = self.edges[edge as usize].first;
        if self.report.splits == self.most_splits {
            let detail = format!("{} new nodes on the skin weren't enough to bring all of it back", self.report.splits);
            return Err(Fault::new(NOT_RECOVERED, Subject::Node(self.name(a)), detail).at(self.position(a)));
        }
        self.report.splits += 1;
        let segment = self.edges[edge as usize].segment;
        let new = if segment != NONE {
            self.skin.add_on_segment(self.geometry, self.skin.segments[segment as usize], 0.5)?
        } else {
            let face = self.skin.triangles[first as usize / 3].face;
            let mut place = first;
            while place != NONE {
                if self.skin.triangles[place as usize / 3].face != face {
                    return Err(self.lost([a, b], "it is between two faces and on no edge of the geometry"));
                }
                place = self.next_use[place as usize];
            }
            self.skin.add_on_face(self.geometry, face, self.skin.middle(self.name(a), self.name(b)))?
        };
        // One of our own nodes beside the skin may be in that very place. Then it becomes the skin's.
        let point = self.skin.nodes[new as usize];
        let ours = match self.tets.locate(point, Some(self.tets.home[a as usize]), false) {
            Found::Tet(tet) => self.tets.corners(tet).into_iter().find(|&corner| self.tets.node(corner) == point),
            Found::Blocked => None,
        };
        let ours = ours.filter(|&corner| corner >= BOX && self.name(corner) == NONE);
        let node = match ours {
            Some(node) => {
                self.names[node as usize] = new;
                node
            }
            None => {
                self.names.push(new);
                self.tets.add_node(point)
            }
        };
        self.numbers.push(node);

        // The triangles at the edge become two each, and are walls no longer.
        let mut users = Vec::new();
        let mut place = first;
        while place != NONE {
            users.push((place / 3, (place % 3) as usize));
            place = self.next_use[place as usize];
        }
        for &(number, start) in &users {
            // Seen along the old triangle's normal, the new ones must not turn over.
            let [from, to, top] = [0, 1, 2].map(|k| self.position(self.triangle(number)[(start + k) % 3]));
            let at = self.position(node);
            let normal = cross(sub(to, from), sub(top, from));
            let is_folded = [[from, at, top], [at, to, top]]
                .iter()
                .any(|&[a, b, c]| dot(cross(sub(b, a), sub(c, a)), normal) < 0.05 * dot(normal, normal));
            if is_folded {
                let detail = String::from("a node on the true curve or surface folds the skin, which is too coarse here");
                return Err(Fault::new(TOO_COARSE, Subject::Node(self.name(a)), detail).at(at));
            }
        }
        for &(number, _) in &users {
            if self.is_wall[number as usize] {
                self.is_wall[number as usize] = false;
                self.open_wall(number);
            }
        }
        self.edges[edge as usize].is_there = false;
        let mut around_new = Vec::new();
        for (number, start) in users {
            self.drop_uses(number);
            let Triangle { nodes, face } = self.skin.triangles[number as usize];
            let (from, to, top) = (nodes[start], nodes[(start + 1) % 3], nodes[(start + 2) % 3]);
            self.skin.triangles[number as usize].nodes = [from, new, top];
            self.skin.triangles.push(Triangle { nodes: [new, to, top], face });
            self.is_wall.push(false);
            self.is_settled.push(self.is_settled[number as usize]);
            self.next_use.extend([NONE; 3]);
            let other = self.skin.triangles.len() as u32 - 1;
            self.add_uses(number);
            self.add_uses(other);
            self.missing_triangles.extend([number, other]);
            around_new.extend([[to, top], [top, from]].map(|side| side.map(|node| self.numbers[node as usize])));
        }
        if segment != NONE {
            let [from, to] = self.skin.segments[segment as usize].nodes;
            let mut rest = self.skin.segments[segment as usize];
            self.skin.segments[segment as usize].nodes = [from, new];
            rest.nodes = [new, to];
            self.skin.segments.push(rest);
            self.edges[edge as usize].segment = NONE;
            let one = self.edge(self.numbers[from as usize], node);
            self.edges[one as usize].segment = segment;
            let two = self.edge(node, self.numbers[to as usize]);
            self.edges[two as usize].segment = self.skin.segments.len() as u32 - 1;
        }
        if ours.is_none() {
            self.insert(node, a)?;
        }

        // Which edges of the new node are there
        let mut list = std::mem::take(&mut self.list);
        self.tets.around_node(node, &mut list);
        let mut around: Vec<u32> = list.iter().flat_map(|&tet| self.tets.corners(tet)).collect();
        self.list = list;
        around.sort_unstable();
        around.dedup();
        for edge in (0..self.edges.len()).rev() {
            let [p, q] = self.edges[edge].nodes;
            // The new ones are the last.
            if p != node && q != node {
                break;
            }
            self.edges[edge].is_there = around.binary_search(&(p ^ q ^ node)).is_ok();
            if !self.edges[edge].is_there {
                self.miss(edge as u32);
            }
        }
        let around_new = around_new.into_iter().map(|[p, q]| self.edge(p, q)).collect();
        self.settle(around_new);
        Ok(())
    }

    fn open_wall(&mut self, number: u32) {
        let nodes = self.triangle(number);
        let mut list = std::mem::take(&mut self.list);
        self.tets.around_node(nodes[0], &mut list);
        for &tet in &list {
            let corners = self.tets.corners(tet);
            if nodes.iter().all(|node| corners.contains(node)) {
                let corner = corners.iter().position(|node| !nodes.contains(node)).expect("four corners");
                self.tets.set_wall(tet, corner, false);
                break;
            }
        }
        self.list = list;
    }

    /// Inserts a new node of the skin close to another one, and notes which of the skin's edges this takes away.
    fn insert(&mut self, node: u32, close: u32) -> Result<(), Fault> {
        let point = self.tets.node(node);
        let Found::Tet(tet) = self.tets.locate(point, Some(self.tets.home[close as usize]), false) else {
            return Err(self.lost([close, node], "a point of the surface is outside of the grid"));
        };
        if let Some(same) = self.tets.corners(tet).into_iter().find(|&corner| self.tets.node(corner) == point) {
            // Another node of the skin lies on this edge or triangle.
            let name = self.name(same);
            let detail = format!("node {} of the skin lies on an edge or a triangle that doesn't have it", name);
            return Err(Fault::new(SKIN_CROSSES, Subject::Node(name), detail).at(self.position(same)));
        }
        if !self.tets.dig(node, tet) {
            let detail = String::from("a new node on the skin lies on another part of it, or almost");
            return Err(Fault::new(NOT_RECOVERED, Subject::Node(self.name(close)), detail).at(self.position(node)));
        }
        self.fill_hole(node);
        Ok(())
    }

    /// Fills the hole around the node, and notes which of the skin's edges this takes away.
    fn fill_hole(&mut self, node: u32) {
        let mut inner: Vec<u32> = Vec::new();
        for &tet in self.tets.hole() {
            let corners = self.tets.corners(tet);
            for one in 0..4 {
                for other in 0..one {
                    if let Some(edge) = self.table.get(corners[one], corners[other]) {
                        if self.edges[edge as usize].is_there {
                            inner.push(edge);
                        }
                    }
                }
            }
        }
        inner.sort_unstable();
        inner.dedup();
        for (face, _) in self.tets.border() {
            for k in 0..3 {
                if let Some(edge) = self.table.get(face[k], face[(k + 1) % 3]) {
                    if let Ok(place) = inner.binary_search(&edge) {
                        inner.remove(place);
                    }
                }
            }
        }
        for edge in inner {
            self.edges[edge as usize].is_there = false;
            if self.edges[edge as usize].first != NONE || self.edges[edge as usize].segment != NONE {
                self.miss(edge);
            }
        }
        self.tets.fill(node);
    }
}
