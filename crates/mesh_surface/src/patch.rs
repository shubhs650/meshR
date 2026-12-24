//! The triangles of one face, on the true surface.

use std::cmp::Ordering;
use std::collections::BinaryHeap;
use std::ops::Range;

use arena::Id;
use fault::Fault;
use geom_api::vector::{Vector, add, cross, distance, dot, length, scale, sub, unit};
use geom_api::{Face, Geometry};
use size_field::Sizes;

use crate::flat::{NONE, after, before};

#[derive(Clone, Debug)]
pub(crate) struct Node {
    pub at: Vector,
    /// None where the surface has a tip
    pub normal: Option<Vector>,
    pub uv: [f64; 2],
    /// The wanted length of edges here
    pub size: f64,
    /// The skin's number, for nodes that it has already. Those never move.
    pub number: Option<u32>,
}

pub(crate) struct Patch {
    face: Id<Face>,
    pub nodes: Vec<Node>,
    /// Counterclockwise around the normal. Side k is opposite corner k. A dead one has `NONE` as its first corner.
    pub cells: Vec<[u32; 3]>,
    /// `4 * neighbour + its side`, or `NONE`
    across: Vec<[u32; 3]>,
    /// For each node, a triangle that has it, or `NONE`
    some: Vec<u32>,
    /// How often a triangle has changed
    age: Vec<u32>,
    dead: Vec<u32>,
    /// The nodes of tips with rings of nodes around them, and the distance of those
    tips: Vec<(u32, f64)>,
    /// The nodes of those rings, which stay
    rings: Range<u32>,
}

/// The least cosine between a triangle's normal and the surface's at a corner: 60 degrees
const ALONG: f64 = 0.5;

/// The same for triangles that are much larger than wanted: 12 degrees
pub(crate) const CLOSELY: f64 = 0.978_147_600_733_805_6;

/// The cosine of the most that a surface may turn between the ends of a side that is longer than wanted: 60 degrees, the most that `turn` can
/// ask for
pub(crate) const TURN: f64 = 0.5 - 1e-9;

/// How many times the wanted size is much larger
pub(crate) const LARGE: f64 = 3.0;

/// A triangle is large enough if the radius of its circle is at most this much of the wanted size. An even one has 0.577.
const RADIUS: f64 = 0.7;

/// How close a new node may come to others, in wanted sizes
const ROOM: f64 = 0.6;

/// The quality of a triangle that rounding could turn over
const FLAT: f64 = 1e-6;

/// How many triangles meet at a tip
const AT_TIP: usize = 8;

/// How many rounds of moving nodes there are
const ROUNDS: usize = 8;

/// Of a triangle that waits, the largest first
struct Waiting {
    ratio: f64,
    cell: u32,
    age: u32,
}

impl Ord for Waiting {
    fn cmp(&self, other: &Waiting) -> Ordering {
        self.ratio.total_cmp(&other.ratio).then(other.cell.cmp(&self.cell)).then(self.age.cmp(&other.age))
    }
}
impl PartialOrd for Waiting {
    fn partial_cmp(&self, other: &Waiting) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl PartialEq for Waiting {
    fn eq(&self, other: &Waiting) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}
impl Eq for Waiting {}

impl Patch {
    /// A fixed side has no neighbour from here on, even if the face goes on behind it.
    pub fn new(face: Id<Face>, nodes: Vec<Node>, cells: Vec<[u32; 3]>, across: Vec<[u32; 3]>, fixed: Vec<[bool; 3]>) -> Patch {
        let mut some = vec![NONE; nodes.len()];
        for (number, corners) in cells.iter().enumerate() {
            for &node in corners {
                some[node as usize] = number as u32;
            }
        }
        let age = vec![0; cells.len()];
        let mut patch = Patch { face, nodes, cells, across, some, age, dead: Vec::new(), tips: Vec::new(), rings: 0..0 };
        for (cell, fixed) in fixed.iter().enumerate() {
            for k in 0..3 {
                if fixed[k] {
                    patch.across[cell][k] = NONE;
                }
            }
        }
        patch
    }

    pub fn is_alive(&self, cell: u32) -> bool {
        self.cells[cell as usize][0] != NONE
    }

    fn corners(&self, cell: u32) -> [Vector; 3] {
        self.cells[cell as usize].map(|node| self.nodes[node as usize].at)
    }

    /// Four times the root of 3 times the area over the sum of the squares of the sides: 1 for an even triangle, and 0 for a
    /// flat one or one that doesn't look along the surface
    fn quality(&self, [a, b, c]: [u32; 3]) -> f64 {
        self.quality_at([a, b, c], [a, b, c].map(|node| self.nodes[node as usize].at))
    }

    fn quality_at(&self, nodes: [u32; 3], [a, b, c]: [Vector; 3]) -> f64 {
        let (u, v, w) = (sub(b, a), sub(c, a), sub(c, b));
        let normal = cross(u, v);
        let doubled = length(normal);
        let along = nodes.iter().filter_map(|&k| self.nodes[k as usize].normal).all(|n| dot(n, normal) > ALONG * doubled);
        if !along || doubled == 0.0 {
            return 0.0;
        }
        2.0 * 3.0f64.sqrt() * doubled / (dot(u, u) + dot(v, v) + dot(w, w))
    }

    fn link(&mut self, cell: u32, side: usize, code: u32) {
        self.across[cell as usize][side] = code;
        if code != NONE {
            self.across[code as usize / 4][code as usize % 4] = 4 * cell + side as u32;
        }
    }

    fn put(&mut self, cell: u32, corners: [u32; 3]) {
        self.cells[cell as usize] = corners;
        self.age[cell as usize] += 1;
        for node in corners {
            self.some[node as usize] = cell;
        }
    }

    fn new_cell(&mut self) -> u32 {
        if let Some(cell) = self.dead.pop() {
            return cell;
        }
        self.cells.push([NONE; 3]);
        self.across.push([NONE; 3]);
        self.age.push(0);
        self.cells.len() as u32 - 1
    }

    fn kill(&mut self, cell: u32) {
        self.cells[cell as usize] = [NONE; 3];
        self.age[cell as usize] += 1;
        self.dead.push(cell);
    }

    fn corner(&self, cell: u32, node: u32) -> usize {
        self.cells[cell as usize].iter().position(|&n| n == node).expect("the triangle has the node")
    }

    /// The triangles around a node, counterclockwise, with its corner in each. For a node on the boundary, all from one end to
    /// the other, and `false`.
    pub(crate) fn around(&self, node: u32, ring: &mut Vec<(u32, usize)>) -> bool {
        ring.clear();
        let first = self.some[node as usize];
        let (mut cell, mut corner) = (first, self.corner(first, node));
        loop {
            ring.push((cell, corner));
            let code = self.across[cell as usize][after(corner)];
            if code == NONE {
                break;
            }
            (cell, corner) = (code / 4, after(code as usize % 4));
            if cell == first {
                return true;
            }
        }
        // The other way from the first one
        let (mut cell, mut corner) = (first, self.corner(first, node));
        let mut others = Vec::new();
        loop {
            let code = self.across[cell as usize][before(corner)];
            if code == NONE {
                break;
            }
            (cell, corner) = (code / 4, before(code as usize % 4));
            others.push((cell, corner));
        }
        others.reverse();
        others.append(ring);
        *ring = others;
        false
    }

    fn are_joined(&self, a: u32, b: u32, ring: &mut Vec<(u32, usize)>) -> bool {
        self.around(a, ring);
        ring.iter().any(|&(cell, _)| self.cells[cell as usize].contains(&b))
    }

    fn flip(&mut self, cell: u32, side: usize) -> u32 {
        let code = self.across[cell as usize][side];
        let (other, corner) = (code / 4, code as usize % 4);
        let (here, there) = (self.cells[cell as usize], self.cells[other as usize]);
        let (outside, beyond) = (self.across[cell as usize], self.across[other as usize]);
        let [a, b, c, d] = [here[side], here[after(side)], here[before(side)], there[corner]];
        self.put(cell, [a, b, d]);
        self.put(other, [a, d, c]);
        self.link(cell, 0, beyond[after(corner)]);
        self.link(cell, 2, outside[before(side)]);
        self.link(other, 0, beyond[before(corner)]);
        self.link(other, 1, outside[after(side)]);
        self.link(cell, 1, 4 * other + 2);
        other
    }

    /// Flips the side if the angles opposite of it add up to more than a half turn and the new triangles look along the
    /// surface. Returns the neighbour.
    fn settle_side(&mut self, cell: u32, side: usize, ring: &mut Vec<(u32, usize)>) -> Option<u32> {
        let code = self.across[cell as usize][side];
        if code == NONE {
            return None;
        }
        let here = self.cells[cell as usize];
        let [a, b, c] = [here[side], here[after(side)], here[before(side)]];
        let d = self.cells[code as usize / 4][code as usize % 4];
        let at = |node: u32| self.nodes[node as usize].at;
        let angle = |tip: u32| {
            let (u, v) = (sub(at(b), at(tip)), sub(at(c), at(tip)));
            (dot(u, v), length(cross(u, v)))
        };
        let ((cos_a, sin_a), (cos_d, sin_d)) = (angle(a), angle(d));
        // The sine of the sum, which is negative beyond a half turn
        let (sum, size) = (sin_a * cos_d + cos_a * sin_d, (sin_a + cos_a.abs()) * (sin_d + cos_d.abs()));
        if sum >= -1e-9 * size || self.quality([a, b, d]).min(self.quality([a, d, c])) <= FLAT || self.are_joined(a, d, ring) {
            return None;
        }
        if self.bends([a, b, d]) || self.bends([a, d, c]) {
            let worst = |one, other| self.along(one).min(self.along(other));
            if worst([a, b, d], [a, d, c]) < worst([a, b, c], [d, c, b]) {
                return None;
            }
        }
        Some(self.flip(cell, side))
    }

    /// Whether a triangle is much larger than wanted and doesn't look along the surface closely. The front would lose its way
    /// between such triangles.
    fn bends(&self, corners: [u32; 3]) -> bool {
        let [a, b, c] = corners.map(|node| &self.nodes[node as usize]);
        let longest = distance(a.at, b.at).max(distance(b.at, c.at)).max(distance(c.at, a.at));
        longest > LARGE * a.size.min(b.size).min(c.size) && self.along(corners) < CLOSELY
    }

    /// The least cosine between a triangle's normal and the surface's at its corners
    fn along(&self, corners: [u32; 3]) -> f64 {
        let [a, b, c] = corners.map(|node| self.nodes[node as usize].at);
        let Some(normal) = unit(cross(sub(b, a), sub(c, a))) else { return -1.0 };
        corners.iter().filter_map(|&k| self.nodes[k as usize].normal).map(|n| dot(n, normal)).fold(1.0, f64::min)
    }

    /// Flips from the open sides on, up to a limit that only rounding could reach.
    fn settle(&mut self, open: &mut Vec<(u32, usize)>, ring: &mut Vec<(u32, usize)>) {
        let mut left = 100 + 50 * open.len();
        while let Some((cell, side)) = open.pop() {
            if left == 0 || !self.is_alive(cell) {
                continue;
            }
            if let Some(other) = self.settle_side(cell, side, ring) {
                left -= 1;
                open.extend([(cell, 0), (cell, 2), (other, 0), (other, 1)]);
            }
        }
    }

    fn settle_all(&mut self) {
        let mut open: Vec<(u32, usize)> = (0..self.cells.len() as u32).flat_map(|cell| [(cell, 0), (cell, 1), (cell, 2)]).collect();
        self.settle(&mut open, &mut Vec::new());
    }

    pub(crate) fn size_at(&self, geometry: &dyn Geometry, sizes: &dyn Sizes, uv: [f64; 2]) -> Result<f64, Fault> {
        let on = geometry.on_face(self.face, uv);
        let size = sizes.on_face(self.face, &on);
        if size > 0.0 && size.is_finite() { Ok(size) } else { Err(crate::bad_size(self.face, on.point, size)) }
    }

    /// The radius of a triangle's circle, and its centre
    fn circle(&self, cell: u32) -> (f64, Vector) {
        let [a, b, c] = self.corners(cell);
        let (u, v) = (sub(b, a), sub(c, a));
        let normal = cross(u, v);
        let squared = dot(normal, normal);
        if squared == 0.0 {
            return (f64::INFINITY, a);
        }
        let to_centre = add(scale(cross(v, normal), dot(u, u)), scale(cross(normal, u), dot(v, v)));
        let to_centre = scale(to_centre, 0.5 / squared);
        (length(to_centre), add(a, to_centre))
    }

    /// The radius over the wanted size at the corners
    pub(crate) fn ratio(&self, cell: u32) -> f64 {
        let corners = self.cells[cell as usize];
        let size = corners.iter().map(|&node| self.nodes[node as usize].size).sum::<f64>() / 3.0;
        self.circle(cell).0 / size
    }

    fn is_done(&self, cell: u32) -> bool {
        self.ratio(cell) <= RADIUS || self.is_at_tip(cell)
    }

    /// Puts a ring of nodes around each tip, and keeps others out. Triangles of even shape would go around it in threes, with sides
    /// that turn by 120 degrees, however small they are.
    fn ring_tips(&mut self, geometry: &dyn Geometry, sizes: &dyn Sizes) -> Result<(), Fault> {
        let (mut open, mut ring) = (Vec::new(), Vec::new());
        let ranges = geometry.face_range(self.face);
        let (first, face) = (self.nodes.len() as u32, self.face);
        for tip in 0..first {
            let Node { at: end, normal: None, uv: [u, v], size, .. } = self.nodes[tip as usize] else { continue };
            let Some(period) = ranges[0].period else { continue };
            let far = if (v - ranges[1].low).abs() < (v - ranges[1].high).abs() { ranges[1].high } else { ranges[1].low };
            let place = |k: usize, part: f64| [u + period * k as f64 / AT_TIP as f64, v + part * (far - v)];
            let point = |uv: [f64; 2]| geometry.on_face(face, uv).point;
            // Where neighbours in the ring are as far apart as wanted, but not past the middle of the face
            let (mut low, mut high) = (0.0, 0.4);
            for _ in 0..40 {
                let part = (low + high) / 2.0;
                if distance(point(place(0, part)), point(place(1, part))) < size { low = part } else { high = part }
            }
            for k in 0..AT_TIP {
                let on = geometry.project_to_face(self.face, point(place(k, high)));
                let Some(near) = self.walk(self.some[tip as usize], on.point) else { continue };
                let size = self.size_at(geometry, sizes, on.uv)?;
                let normal = Some(geometry.on_face(self.face, on.uv).normal);
                if self.is_free(near, on.point, 0.3 * size) {
                    self.insert(near, Node { at: on.point, normal, uv: on.uv, size, number: None }, &mut open, &mut ring);
                }
            }
            self.tips.push((tip, distance(point(place(0, high)), end)));
        }
        self.rings = first..self.nodes.len() as u32;
        Ok(())
    }

    /// Walks from a triangle to the one that has a point nearby. None if the boundary is in the way.
    pub(crate) fn walk(&self, start: u32, to: Vector) -> Option<u32> {
        let mut cell = start;
        let mut came = NONE;
        for step in 0..500 {
            let at = self.corners(cell);
            let normal = cross(sub(at[1], at[0]), sub(at[2], at[0]));
            let out = (0..3).map(|k| (k + step) % 3).find(|&k| {
                let (a, b) = (at[after(k)], at[before(k)]);
                self.across[cell as usize][k] / 4 != came && dot(cross(sub(b, a), sub(to, a)), normal) < 0.0
            });
            let Some(side) = out else { return Some(cell) };
            let code = self.across[cell as usize][side];
            if code == NONE {
                return None;
            }
            (came, cell) = (cell, code / 4);
        }
        None
    }

    /// Adds a node into a triangle and flips around it. False, and no change, if a new triangle would be bad.
    pub(crate) fn insert(&mut self, cell: u32, node: Node, open: &mut Vec<(u32, usize)>, ring: &mut Vec<(u32, usize)>) -> bool {
        let old = self.cells[cell as usize];
        let outside = self.across[cell as usize];
        let number = self.nodes.len() as u32;
        let at = node.at;
        self.nodes.push(node);
        let part = |k: usize| [number, old[after(k)], old[before(k)]];
        // On a side, one part is flat. It goes with the first flip, if there is a neighbour.
        let qualities = [0, 1, 2].map(|k| self.quality(part(k)));
        let worst = (0..3).min_by(|&j, &k| qualities[j].total_cmp(&qualities[k])).expect("there are three");
        if qualities[worst] < 0.05 {
            let code = outside[worst];
            if code == NONE {
                self.nodes.pop();
                return false;
            }
            // Both triangles at that side are cut in two instead. The halves may be thinner, but not flat.
            let tip = self.cells[code as usize / 4][code as usize % 4];
            let thinnest = self.quality(old).min(self.quality(self.cells[code as usize / 4]));
            let (b, c) = (old[after(worst)], old[before(worst)]);
            let others = [part(after(worst)), part(before(worst)), [number, tip, c], [number, b, tip]];
            let is_good = others.iter().all(|&corners| {
                self.quality_at(corners, corners.map(|k| if k == number { at } else { self.nodes[k as usize].at })) > thinnest.min(0.05) / 5.0
            });
            if !is_good {
                self.nodes.pop();
                return false;
            }
            self.some.push(cell);
            // Three parts, of which the flat one goes at once
            let parts = self.split(cell, number, old, outside);
            let other = self.flip(parts[worst], 0);
            open.clear();
            for &part in &parts {
                open.push((part, self.corner(part, number)));
            }
            open.push((other, self.corner(other, number)));
        } else {
            self.some.push(cell);
            let parts = self.split(cell, number, old, outside);
            open.clear();
            open.extend(parts.map(|part| (part, 0)));
        }
        // Flips keep the new node as corner 0, and only sides opposite to it can be bad.
        self.settle(open, ring);
        true
    }

    fn split(&mut self, cell: u32, number: u32, old: [u32; 3], outside: [u32; 3]) -> [u32; 3] {
        let parts = [cell, self.new_cell(), self.new_cell()];
        for k in 0..3 {
            self.put(parts[k], [number, old[after(k)], old[before(k)]]);
            self.link(parts[k], 0, outside[k]);
        }
        for k in 0..3 {
            self.link(parts[k], 1, 4 * parts[after(k)] + 2);
        }
        parts
    }

    pub(crate) fn face(&self) -> Id<Face> {
        self.face
    }

    /// `4 * neighbour + its side`, or `NONE`
    pub(crate) fn neighbour(&self, cell: u32, side: usize) -> u32 {
        self.across[cell as usize][side]
    }

    pub(crate) fn is_at_tip(&self, cell: u32) -> bool {
        self.tips.iter().any(|&(tip, _)| self.cells[cell as usize].contains(&tip))
    }

    /// How many sides cut across a bend, such as a fillet from one rim to the other. No node finds room beside them, since a triangle of that node
    /// and the side would look away from the surface.
    pub(crate) fn shortcuts(&self) -> usize {
        let is_shortcut = |a: &Node, b: &Node| {
            let turn = a.normal.zip(b.normal).map_or(1.0, |(a, b)| dot(a, b));
            turn < TURN && distance(a.at, b.at) > a.size.max(b.size)
        };
        let sides = (0..self.cells.len() as u32).filter(|&cell| self.is_alive(cell)).flat_map(|cell| [0, 1, 2].map(|side| (cell, side)));
        sides.filter(|&(cell, side)| self.neighbour(cell, side) != NONE).filter(|&(cell, side)| {
            let corners = self.cells[cell as usize].map(|node| &self.nodes[node as usize]);
            is_shortcut(corners[after(side)], corners[before(side)])
        }).count()
    }

    /// What comes before any new node but those around tips
    pub(crate) fn prepare(&mut self, geometry: &dyn Geometry, sizes: &dyn Sizes) -> Result<(), Fault> {
        for node in 0..self.nodes.len() {
            self.nodes[node].size = self.size_at(geometry, sizes, self.nodes[node].uv)?;
        }
        self.settle_all();
        self.ring_tips(geometry, sizes)
    }

    /// Adds nodes until the triangles have the wanted sizes.
    pub fn refine(&mut self, geometry: &dyn Geometry, sizes: &dyn Sizes) -> Result<(), Fault> {
        self.prepare(geometry, sizes)?;
        let mut heap = BinaryHeap::new();
        for cell in 0..self.cells.len() as u32 {
            self.wait(cell, &mut heap);
        }
        let (mut open, mut ring) = (Vec::new(), Vec::new());
        self.advance(geometry, sizes, &mut heap, &mut open, &mut ring)?;
        // A face without a boundary has nothing to start from, and a front can get stuck between triangles that bend. So give
        // large triangles that are left a side of the right length.
        let mut large: Vec<(f64, u32, u32)> = (0..self.cells.len() as u32)
            .filter(|&cell| self.is_alive(cell) && !self.is_done(cell))
            .map(|cell| (self.ratio(cell), cell, self.age[cell as usize]))
            .collect();
        large.sort_unstable_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        for (cell, age, corner) in large.into_iter().flat_map(|(_, cell, age)| [0, 1, 2].map(|corner| (cell, age, corner))) {
            if self.age[cell as usize] != age {
                continue;
            }
            let Some((node, near)) = self.seed(geometry, sizes, cell, corner)? else { continue };
            if self.insert(near, node, &mut open, &mut ring) {
                self.expect_around(self.nodes.len() as u32 - 1, &mut heap, &mut ring);
                self.advance(geometry, sizes, &mut heap, &mut open, &mut ring)?;
            }
        }
        Ok(())
    }

    /// Goes on from the triangles that wait until none is left.
    fn advance(
        &mut self, geometry: &dyn Geometry, sizes: &dyn Sizes, heap: &mut BinaryHeap<Waiting>, open: &mut Vec<(u32, usize)>,
        ring: &mut Vec<(u32, usize)>,
    ) -> Result<(), Fault> {
        while let Some(Waiting { cell, age, .. }) = heap.pop() {
            if self.age[cell as usize] != age || !self.is_alive(cell) {
                continue;
            }
            let Some((node, near)) = self.place_for(geometry, sizes, cell)? else { continue };
            if self.insert(near, node, open, ring) {
                self.expect_around(self.nodes.len() as u32 - 1, heap, ring);
            }
        }
        Ok(())
    }

    /// Lists the triangles around a new node, and those that can start from one of them.
    fn expect_around(&self, node: u32, heap: &mut BinaryHeap<Waiting>, ring: &mut Vec<(u32, usize)>) {
        self.around(node, ring);
        for &(cell, corner) in ring.iter() {
            self.wait(cell, heap);
            // The other sides are those of the ring's triangles.
            let code = self.across[cell as usize][corner];
            if code != NONE && self.is_done(cell) {
                self.wait(code / 4, heap);
            }
        }
    }

    /// Whether a point is far enough from the corners of a triangle and of its neighbours, and from the boundary there
    pub(crate) fn is_free(&self, cell: u32, point: Vector, room: f64) -> bool {
        let is_free = |cell: u32| {
            let at = self.corners(cell);
            at.iter().all(|&corner| distance(corner, point) > room) && (0..3).all(|k| {
                let (a, b) = (at[after(k)], at[before(k)]);
                let doubled = length(cross(sub(b, a), sub(point, a)));
                self.across[cell as usize][k] != NONE || doubled > 0.5 * room * distance(a, b)
            })
        };
        let is_far = |&(tip, reach): &(u32, f64)| distance(self.nodes[tip as usize].at, point) > 1.1 * reach;
        self.tips.iter().all(is_far) && is_free(cell) && self.across[cell as usize].iter().all(|&code| code == NONE || is_free(code / 4))
    }

    /// A node at the wanted distance from a corner of a large triangle, towards the middle of the side there
    pub(crate) fn seed(
        &self, geometry: &dyn Geometry, sizes: &dyn Sizes, cell: u32, corner: usize,
    ) -> Result<Option<(Node, u32)>, Fault> {
        let at = self.corners(cell);
        let first = &self.nodes[self.cells[cell as usize][corner] as usize];
        let Some(way) = unit(sub(scale(add(at[after(corner)], at[before(corner)]), 0.5), first.at)) else { return Ok(None) };
        let on = geometry.project_to_face(self.face, add(first.at, scale(way, first.size)));
        let Some(near) = self.walk(cell, on.point) else { return Ok(None) };
        let size = self.size_at(geometry, sizes, on.uv)?;
        if !self.is_free(near, on.point, ROOM * size) {
            return Ok(None);
        }
        let normal = Some(geometry.on_face(self.face, on.uv).normal);
        Ok(Some((Node { at: on.point, normal, uv: on.uv, size, number: None }, near)))
    }

    /// Puts a triangle on the list if it is too large and has a side to start from.
    fn wait(&self, cell: u32, heap: &mut BinaryHeap<Waiting>) {
        if !self.is_alive(cell) {
            return;
        }
        let ratio = self.ratio(cell);
        if ratio > RADIUS && self.start_side(cell).is_some() {
            heap.push(Waiting { ratio, cell, age: self.age[cell as usize] });
        }
    }

    /// The shortest side of a triangle that is on the boundary, has a neighbour which is done, or has the wanted length
    fn start_side(&self, cell: u32) -> Option<usize> {
        let at = self.corners(cell);
        let span = |k: usize| distance(at[after(k)], at[before(k)]);
        let size = self.nodes[self.cells[cell as usize][0] as usize].size;
        let ready = (0..3).filter(|&k| {
            let code = self.across[cell as usize][k];
            code == NONE || self.is_done(code / 4) || (span(k) - size).abs() < 0.2 * size
        });
        ready.min_by(|&j, &k| span(j).total_cmp(&span(k)))
    }

    /// Where a triangle that is too large should get a node, and the triangle that holds that place
    fn place_for(&self, geometry: &dyn Geometry, sizes: &dyn Sizes, cell: u32) -> Result<Option<(Node, u32)>, Fault> {
        let (radius, centre) = self.circle(cell);
        let at = self.corners(cell);
        let mut wanted = Vec::new();
        if let Some(side) = self.start_side(cell) {
            let (a, b) = (at[after(side)], at[before(side)]);
            let middle = scale(add(a, b), 0.5);
            let half = distance(a, b) / 2.0;
            let corners = self.cells[cell as usize];
            let size = (self.nodes[corners[after(side)] as usize].size + self.nodes[corners[before(side)] as usize].size) / 2.0;
            // The third corner of a triangle whose other sides have the wanted size, but never a flat or a needle-like one
            let side_length = size.max(1.15 * half).min(4.0 * half);
            let height = (side_length * side_length - half * half).sqrt();
            let normal = cross(sub(at[1], at[0]), sub(at[2], at[0]));
            if let (Some(up), true) = (unit(cross(normal, sub(b, a))), radius.is_finite()) {
                let to_centre = dot(sub(centre, middle), up);
                // Beyond the centre, it would be closer to another node.
                let height = if to_centre > 0.0 { height.min(to_centre) } else { height };
                wanted.push(add(middle, scale(up, height)));
            }
        }
        if radius.is_finite() {
            wanted.push(centre);
        }
        for point in wanted {
            let on = geometry.project_to_face(self.face, point);
            let Some(near) = self.walk(cell, on.point) else { continue };
            let size = self.size_at(geometry, sizes, on.uv)?;
            if self.is_free(near, on.point, ROOM * size) {
                let normal = Some(geometry.on_face(self.face, on.uv).normal);
                return Ok(Some((Node { at: on.point, normal, uv: on.uv, size, number: None }, near)));
            }
        }
        // Between large triangles that bend, the way to those places can get lost. The middle of a side is always there.
        let span = |k: usize| distance(at[after(k)], at[before(k)]);
        let inner = (0..3).filter(|&k| self.across[cell as usize][k] != NONE);
        let Some(side) = inner.max_by(|&j, &k| span(j).total_cmp(&span(k))) else { return Ok(None) };
        let on = geometry.project_to_face(self.face, scale(add(at[after(side)], at[before(side)]), 0.5));
        let size = self.size_at(geometry, sizes, on.uv)?;
        let beside = self.across[cell as usize][side] / 4;
        if !self.is_free(cell, on.point, ROOM * size) || !self.is_free(beside, on.point, ROOM * size) {
            return Ok(None);
        }
        let normal = Some(geometry.on_face(self.face, on.uv).normal);
        Ok(Some((Node { at: on.point, normal, uv: on.uv, size, number: None }, cell)))
    }

    /// Whether the node is still there, isn't on an edge and isn't next to a tip
    pub(crate) fn may_move(&self, node: u32) -> bool {
        self.nodes[node as usize].number.is_none() && self.some[node as usize] != NONE && !self.rings.contains(&node)
    }

    /// Moves nodes, flips, and takes away those that are in the way.
    pub fn improve(&mut self, geometry: &dyn Geometry, sizes: &dyn Sizes) -> Result<(), Fault> {
        let (mut ring, mut open) = (Vec::new(), Vec::new());
        for round in 0..ROUNDS {
            if round % 2 == 0 {
                self.thin_out(&mut ring);
            }
            for node in 0..self.nodes.len() as u32 {
                if !self.may_move(node) {
                    continue;
                }
                self.around(node, &mut ring);
                self.relax(geometry, sizes, node, &ring)?;
                // Around a moved node, both kinds of sides may be bad now.
                open.clear();
                for &(cell, corner) in &ring {
                    open.push((cell, corner));
                    open.push((cell, after(corner)));
                }
                self.settle(&mut open, &mut ring);
            }
        }
        Ok(())
    }

    /// The worst triangle around a node, if it were elsewhere
    fn worst_at(&self, ring: &[(u32, usize)], at: Vector) -> f64 {
        ring.iter()
            .map(|&(cell, corner)| {
                let corners = self.cells[cell as usize];
                let mut places = corners.map(|k| self.nodes[k as usize].at);
                places[corner] = at;
                self.quality_at(corners, places)
            })
            .fold(1.0, f64::min)
    }

    fn relax(&mut self, geometry: &dyn Geometry, sizes: &dyn Sizes, node: u32, ring: &[(u32, usize)]) -> Result<(), Fault> {
        let (mut sum, mut total) = ([0.0; 3], 0.0);
        for &(cell, _) in ring {
            let [a, b, c] = self.corners(cell);
            let size = self.cells[cell as usize].iter().map(|&k| self.nodes[k as usize].size).sum::<f64>() / 3.0;
            let weight = length(cross(sub(b, a), sub(c, a))) / (size * size * size * size);
            sum = add(sum, scale(add(add(a, b), c), weight / 3.0));
            total += weight;
        }
        if !(total > 0.0 && total.is_finite()) {
            return Ok(());
        }
        let old = self.nodes[node as usize].clone();
        let now = self.worst_at(ring, old.at);
        let goal = scale(sum, 1.0 / total);
        for part in [1.0, 0.4] {
            let on = geometry.project_to_face(self.face, add(old.at, scale(sub(goal, old.at), part)));
            let normal = Some(geometry.on_face(self.face, on.uv).normal);
            self.nodes[node as usize] = Node { at: on.point, normal, uv: on.uv, ..old };
            let then = self.worst_at(ring, on.point);
            // Good triangles may get a little worse, so that the bad ones find room.
            if then > now || then > 0.75 {
                self.nodes[node as usize].size = self.size_at(geometry, sizes, on.uv)?;
                return Ok(());
            }
        }
        self.nodes[node as usize] = old;
        Ok(())
    }

    /// Takes away nodes with three or four neighbours, and those much closer to another than wanted, if that helps.
    fn thin_out(&mut self, ring: &mut Vec<(u32, usize)>) {
        for node in 0..self.nodes.len() as u32 {
            if !self.may_move(node) {
                continue;
            }
            self.around(node, ring);
            let here = &self.nodes[node as usize];
            let others: Vec<u32> = ring.iter().map(|&(cell, corner)| self.cells[cell as usize][after(corner)]).collect();
            let near = |other: u32| distance(here.at, self.nodes[other as usize].at) / here.size;
            let is_close = others.iter().any(|&other| near(other) < 0.5);
            if others.len() > 4 && !is_close {
                continue;
            }
            let now = self.worst_at(ring, here.at);
            // All others become corners of the triangles that this one leaves.
            let mut best = (now, NONE);
            for &other in &others {
                let worst = ring
                    .iter()
                    .map(|&(cell, corner)| {
                        let mut corners = self.cells[cell as usize];
                        if corners.contains(&other) {
                            return 1.0;
                        }
                        corners[corner] = other;
                        self.quality(corners)
                    })
                    .fold(1.0, f64::min);
                if worst > best.0 {
                    best = (worst, other);
                }
            }
            if best.1 != NONE && self.is_simple(best.1, &others) {
                self.collapse(node, best.1, &ring.clone());
            }
        }
    }

    /// Whether a node has only its two neighbours in a ring of others, so that merging the ring's middle with it makes no
    /// double sides
    fn is_simple(&self, node: u32, others: &[u32]) -> bool {
        let mut ring = Vec::new();
        self.around(node, &mut ring);
        let mut seen: Vec<u32> = ring.iter().flat_map(|&(cell, _)| self.cells[cell as usize]).collect();
        seen.sort_unstable();
        seen.dedup();
        seen.iter().filter(|&&k| k != node && others.contains(&k)).count() == 2
    }

    /// Merges a node with one of its neighbours.
    fn collapse(&mut self, node: u32, into: u32, ring: &[(u32, usize)]) {
        for &(cell, corner) in ring {
            let corners = self.cells[cell as usize];
            if !corners.contains(&into) {
                let mut corners = corners;
                corners[corner] = into;
                self.put(cell, corners);
            }
        }
        for &(cell, corner) in ring {
            let corners = self.cells[cell as usize];
            if !corners.contains(&node) {
                continue;
            }
            // What is across the two other sides becomes neighbours.
            let gone = self.corner(cell, into);
            let (one, two) = (self.across[cell as usize][corner], self.across[cell as usize][gone]);
            let third = corners[3 - corner - gone];
            if one != NONE {
                self.across[one as usize / 4][one as usize % 4] = two;
                self.some[third as usize] = one / 4;
                self.some[into as usize] = one / 4;
            }
            if two != NONE {
                self.across[two as usize / 4][two as usize % 4] = one;
                self.some[third as usize] = two / 4;
                self.some[into as usize] = two / 4;
            }
            self.kill(cell);
        }
        self.some[node as usize] = NONE;
    }
}
