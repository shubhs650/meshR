//! Tetrahedra and who is next to whom, on the exact grid.

use exact::{Point, in_sphere_moved, orient};

use crate::order::insertion_order;

/// No node, no tetrahedron, no neighbour.
pub const NONE: u32 = u32::MAX;

/// The three corners of the face across from each corner. They turn counterclockwise seen from that corner, so
/// replacing the corner by a point p leaves `orient(face, p) > 0` exactly if p is on its side.
pub const ACROSS: [[usize; 3]; 4] = [[1, 3, 2], [0, 2, 3], [0, 3, 1], [0, 1, 2]];

/// The two corners of each edge, and the two others, so that `[a, b, c, d]` is an even permutation of the corners.
pub const EDGES: [[usize; 4]; 6] = [[0, 1, 2, 3], [0, 2, 3, 1], [0, 3, 1, 2], [1, 2, 0, 3], [1, 3, 2, 0], [2, 3, 0, 1]];

/// Tells the borders of a hole from the rest while its tetrahedra are being replaced.
const NEW: u32 = 1 << 31;

/// Tetrahedra that fit together. Each has positive volume. Slots are used again, so some may be empty.
#[derive(Clone)]
pub struct Tets {
    pub(crate) nodes: Vec<Point>,
    corners: Vec<[u32; 4]>,
    /// Across from corner k: 4 times the neighbour, plus the corner of the neighbour that looks back
    near: Vec<[u32; 4]>,
    /// Bit k: the face across from corner k is a wall, which no change goes through
    walls: Vec<u8>,
    /// Whatever the owner wants to know of each. A replacement inherits it.
    pub(crate) tags: Vec<u32>,
    free: Vec<u32>,
    /// One tetrahedron of each node, or none
    pub(crate) home: Vec<u32>,
    marks: Vec<u32>,
    epoch: u32,
    last: u32,
    steps: u32,
    // Working space of `insert` and `replace`
    hole: Vec<u32>,
    border: Vec<Border>,
    made: Vec<[u32; 4]>,
    slots: Vec<u32>,
}

#[derive(Clone, Copy)]
struct Border {
    nodes: [u32; 3],
    /// The tetrahedron inside, and which of its faces this is
    inside: u32,
    outside: u32,
    is_wall: bool,
}

/// Where a walk ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Found {
    /// The tetrahedron holds the point, on its border or inside.
    Tet(u32),
    /// A wall or the end of the mesh is in the way.
    Blocked,
}

/// The nodes of the box come first.
pub(crate) const BOX: u32 = 8;

/// The tetrahedra around an edge. `nodes[i]`, `nodes[i + 1]` and the edge's two ends are the corners of `tets[i]`. They
/// turn counterclockwise seen from the edge's second end.
#[derive(Clone, Debug, Default)]
pub struct Ring {
    pub tets: Vec<u32>,
    pub nodes: Vec<u32>,
}

fn coordinates(point: Point) -> [i64; 3] {
    [point.x(), point.y(), point.z()]
}

/// Decides between nodes on one sphere. All nodes have different ranks, which depend on nothing but the node's number, but
/// close numbers don't have close ranks. If they had, a lattice numbered in rows would get the same diagonal in all squares
/// of a wall. Where the skin has the other one, all of them would be missing. The box's corners keep the lowest ranks in
/// their order, as the first tetrahedra are made for that.
#[inline]
fn rank(node: u32) -> u32 {
    if node < BOX {
        return node;
    }
    // Each step has an inverse for numbers below 2^31, and there are fewer nodes than that.
    let mixed = (node ^ node >> 15).wrapping_mul(0x9E37_79B1) & 0x7FFF_FFFF;
    0x8000_0000 | mixed ^ mixed >> 13
}

impl Tets {
    /// Without any tetrahedron
    pub fn new() -> Tets {
        Tets {
            nodes: Vec::new(),
            corners: Vec::new(),
            near: Vec::new(),
            walls: Vec::new(),
            tags: Vec::new(),
            free: Vec::new(),
            home: Vec::new(),
            marks: Vec::new(),
            epoch: 0,
            last: 0,
            steps: 0,
            hole: Vec::new(),
            border: Vec::new(),
            made: Vec::new(),
            slots: Vec::new(),
        }
    }

    /// The whole grid, as five tetrahedra on nodes 0 to 7, its corners.
    pub fn whole_grid() -> Tets {
        let mut tets = Tets::new();
        let at = |k: u32, axis: u32| if k >> axis & 1 == 1 { exact::LIMIT } else { -exact::LIMIT };
        for k in 0..8 {
            tets.add_node(Point::new(at(k, 0), at(k, 1), at(k, 2)).expect("the corners are on the grid"));
        }
        // Four corners of the cube that don't share an edge, and a tetrahedron at each of the others
        let cells = [[0, 3, 5, 6], [1, 5, 3, 0], [2, 3, 6, 0], [4, 6, 5, 0], [7, 3, 5, 6]];
        for cell in cells {
            let cell = tets.turned(cell).expect("no cell is flat");
            tets.push(cell, 0);
        }
        tets.link_all();
        tets
    }

    pub fn add_node(&mut self, point: Point) -> u32 {
        self.nodes.push(point);
        self.home.push(NONE);
        self.nodes.len() as u32 - 1
    }

    /// Takes back the last node, which has to be in no tetrahedron.
    pub fn drop_last_node(&mut self) {
        self.nodes.pop();
        self.home.pop();
    }

    /// The corners in an order with positive volume, or none if there is no such order.
    fn turned(&self, cell: [u32; 4]) -> Option<[u32; 4]> {
        let [a, b, c, d] = cell;
        match self.sign(a, b, c, d) {
            0 => None,
            1 => Some(cell),
            _ => Some([b, a, c, d]),
        }
    }

    pub fn nodes(&self) -> &[Point] {
        &self.nodes
    }

    #[inline]
    pub fn node(&self, node: u32) -> Point {
        self.nodes[node as usize]
    }

    /// How many slots there are, empty ones included
    pub fn slots(&self) -> u32 {
        self.corners.len() as u32
    }

    pub fn count(&self) -> usize {
        self.corners.len() - self.free.len()
    }

    #[inline]
    pub fn is_empty_slot(&self, tet: u32) -> bool {
        self.corners[tet as usize][0] == NONE
    }

    pub fn all(&self) -> impl Iterator<Item = u32> + '_ {
        (0..self.slots()).filter(|&tet| !self.is_empty_slot(tet))
    }

    #[inline]
    pub fn corners(&self, tet: u32) -> [u32; 4] {
        self.corners[tet as usize]
    }

    #[inline]
    pub fn tag(&self, tet: u32) -> u32 {
        self.tags[tet as usize]
    }

    /// 4 times the tetrahedron across from corner k, plus the place there of the corner that looks back. Or none.
    #[inline]
    pub fn near(&self, tet: u32, corner: usize) -> u32 {
        self.near[tet as usize][corner]
    }

    #[inline]
    pub fn is_wall(&self, tet: u32, corner: usize) -> bool {
        self.walls[tet as usize] >> corner & 1 == 1
    }

    /// Whether the face across from corner k is a wall, or has nothing behind it
    #[inline]
    pub fn is_shut(&self, tet: u32, corner: usize) -> bool {
        self.is_wall(tet, corner) || self.near(tet, corner) == NONE
    }

    /// Makes the face a wall or not, from both sides.
    pub fn set_wall(&mut self, tet: u32, corner: usize, is_wall: bool) {
        let mut set = |tet: u32, corner: usize| {
            let bits = &mut self.walls[tet as usize];
            *bits = *bits & !(1 << corner) | (is_wall as u8) << corner;
        };
        set(tet, corner);
        let other = self.near[tet as usize][corner];
        if other != NONE {
            set(other / 4, (other % 4) as usize);
        }
    }

    /// The face across from corner k, counterclockwise seen from that corner
    #[inline]
    pub fn face(&self, tet: u32, corner: usize) -> [u32; 3] {
        let corners = self.corners[tet as usize];
        ACROSS[corner].map(|k| corners[k])
    }

    #[inline]
    pub fn sign(&self, a: u32, b: u32, c: u32, d: u32) -> i32 {
        orient(self.node(a), self.node(b), self.node(c), self.node(d))
    }

    /// Whether the sphere through the corners holds the node. Never undecided.
    #[inline]
    fn holds(&self, tet: u32, node: u32) -> bool {
        let [a, b, c, d] = self.corners[tet as usize];
        let points = [self.node(a), self.node(b), self.node(c), self.node(d), self.node(node)];
        in_sphere_moved(points, [a, b, c, d, node].map(rank)) > 0
    }

    #[inline]
    fn is_within(&self, tet: u32, node: u32, reach: f64) -> bool {
        let [x, y, z] = coordinates(self.node(node));
        reach == f64::INFINITY
            || self.corners[tet as usize].iter().any(|&corner| {
                let [p, q, r] = coordinates(self.node(corner));
                let (p, q, r) = ((p - x) as f64, (q - y) as f64, (r - z) as f64);
                p * p + q * q + r * r <= reach * reach
            })
    }

    pub fn place_of(&self, tet: u32, node: u32) -> Option<usize> {
        self.corners[tet as usize].iter().position(|&corner| corner == node)
    }

    fn push(&mut self, corners: [u32; 4], tag: u32) -> u32 {
        let tet = match self.free.pop() {
            Some(tet) => {
                self.corners[tet as usize] = corners;
                self.near[tet as usize] = [NONE; 4];
                self.walls[tet as usize] = 0;
                self.tags[tet as usize] = tag;
                tet
            }
            None => {
                assert!(self.corners.len() < 1 << 29, "a mesh has less than 2^29 tetrahedra");
                self.corners.push(corners);
                self.near.push([NONE; 4]);
                self.walls.push(0);
                self.tags.push(tag);
                self.marks.push(0);
                self.corners.len() as u32 - 1
            }
        };
        for corner in corners {
            self.home[corner as usize] = tet;
        }
        tet
    }

    fn drop_slot(&mut self, tet: u32) {
        self.corners[tet as usize] = [NONE; 4];
        self.free.push(tet);
    }

    /// Finds all neighbours anew. Faces that don't match stay without one.
    fn link_all(&mut self) {
        let mut faces: Vec<([u32; 3], u32)> = Vec::with_capacity(4 * self.count());
        for tet in self.all() {
            for corner in 0..4 {
                let mut face = self.face(tet, corner);
                face.sort_unstable();
                faces.push((face, 4 * tet + corner as u32));
            }
        }
        faces.sort_unstable();
        for pair in faces.windows(2) {
            if pair[0].0 == pair[1].0 {
                self.link(pair[0].1, pair[1].1);
            }
        }
    }

    #[inline]
    fn link(&mut self, one: u32, other: u32) {
        self.near[(one / 4) as usize][(one % 4) as usize] = other;
        if other != NONE {
            self.near[(other / 4) as usize][(other % 4) as usize] = one;
        }
    }

    fn next_epoch(&mut self) -> u32 {
        if self.epoch >= u32::MAX - 4 {
            self.marks.fill(0);
            self.epoch = 0;
        }
        self.epoch += 2;
        self.epoch
    }

    /// Walks towards the point, starting at `from`, or where the last insertion was.
    pub fn locate(&mut self, point: Point, from: Option<u32>, stops_at_walls: bool) -> Found {
        let mut tet = from.unwrap_or(self.last);
        if self.is_empty_slot(tet) {
            tet = self.all().next().expect("a mesh has a tetrahedron");
        }
        let mut came_from = NONE;
        'walk: loop {
            // Starting with another face each time gets the walk out of any circle.
            self.steps = self.steps.wrapping_mul(0x9e37_79b1).wrapping_add(0x7f4a_7c15);
            let first = (self.steps >> 30) as usize;
            for k in 0..4 {
                let corner = (first + k) % 4;
                let next = self.near[tet as usize][corner];
                if next == came_from && came_from != NONE {
                    continue;
                }
                let [a, b, c] = self.face(tet, corner);
                if orient(self.node(a), self.node(b), self.node(c), point) < 0 {
                    if next == NONE || (stops_at_walls && self.is_wall(tet, corner)) {
                        return Found::Blocked;
                    }
                    came_from = 4 * tet + corner as u32;
                    tet = next / 4;
                    continue 'walk;
                }
            }
            return Found::Tet(tet);
        }
    }

    /// Prepares the insertion of a node that is in no tetrahedron yet and lies in `tet`: finds the hole to make for it, which
    /// is as large as the Delaunay property asks and walls allow. Changes nothing yet. False if there is no such hole.
    /// `hole` and `border` tell about it, and `fill` goes through with it.
    pub fn dig(&mut self, node: u32, tet: u32) -> bool {
        self.dig_near(node, tet, f64::INFINITY)
    }

    /// The same, but leaves out tetrahedra without any corner within `reach`, in steps of the grid. Where many nodes are on
    /// one sphere, flat tetrahedra between them would let the hole run all around it.
    pub fn dig_near(&mut self, node: u32, tet: u32, reach: f64) -> bool {
        let is_inside = self.next_epoch();
        let is_tested = is_inside + 1;
        self.hole.clear();
        self.hole.push(tet);
        self.marks[tet as usize] = is_inside;
        let mut next = 0;
        while next < self.hole.len() {
            let tet = self.hole[next];
            next += 1;
            for corner in 0..4 {
                let other = self.near[tet as usize][corner];
                if other == NONE || self.is_wall(tet, corner) || self.marks[(other / 4) as usize] >= is_inside {
                    continue;
                }
                let other = other / 4;
                if self.is_within(other, node, reach) && self.holds(other, node) {
                    self.marks[other as usize] = is_inside;
                    self.hole.push(other);
                } else {
                    self.marks[other as usize] = is_tested;
                }
            }
        }
        // Without walls, and if the mesh is Delaunay, the first look finds nothing to mend.
        while !self.find_border(node, is_inside) {
            if self.hole.is_empty() {
                return false;
            }
        }
        true
    }

    /// Inserts all nodes from `first` on, in the order that is fastest. The error names two in one place.
    pub(crate) fn insert_all(&mut self, first: u32) -> Result<(), [u32; 2]> {
        for node in insertion_order(&self.nodes[first as usize..], first) {
            let point = self.node(node);
            let Found::Tet(tet) = self.locate(point, None, false) else { unreachable!("the grid holds every point") };
            if let Some(same) = self.corners(tet).into_iter().find(|&corner| self.node(corner) == point) {
                return Err([same.min(node), same.max(node)]);
            }
            assert!(self.dig(node, tet), "a Delaunay hole is star-shaped");
            self.fill(node);
        }
        Ok(())
    }

    /// The tetrahedra that `fill` will replace
    pub fn hole(&self) -> &[u32] {
        &self.hole
    }

    /// The faces around the hole, counterclockwise seen from inside, and whether each is shut
    pub fn border(&self) -> impl Iterator<Item = ([u32; 3], bool)> + '_ {
        self.border.iter().map(|border| (border.nodes, border.is_wall || border.outside == NONE))
    }

    /// Lists the border of the hole. If the node can't see a face of it, the tetrahedron there leaves the hole, along with
    /// all that this cuts off, and the answer is false. If nothing is left, the hole is empty.
    fn find_border(&mut self, node: u32, is_inside: u32) -> bool {
        self.border.clear();
        let point = self.node(node);
        let mut is_seen = true;
        for place in 0..self.hole.len() {
            let tet = self.hole[place];
            for corner in 0..4 {
                let outside = self.near[tet as usize][corner];
                let is_wall = self.is_wall(tet, corner);
                if outside != NONE && !is_wall && self.marks[(outside / 4) as usize] == is_inside {
                    continue;
                }
                let nodes = self.face(tet, corner);
                let [a, b, c] = nodes.map(|node| self.node(node));
                if orient(a, b, c, point) <= 0 {
                    // Its neighbours are looked at again below.
                    is_seen = false;
                    self.marks[tet as usize] = is_inside + 1;
                    break;
                }
                self.border.push(Border { nodes, inside: 4 * tet + corner as u32, outside, is_wall });
            }
        }
        // No node can be lost inside of the hole. The spheres of the tetrahedra around it would all hold the new node p, though
        // they go through the lost one, v. With v at the origin, the sphere of one with corners e1, e2, e3 has the centre c where
        // 2 c·e = |e|², so 2 c·e > 0 for each of the three. It holds p if |p|² < 2 c·p. But -p points into one of these
        // tetrahedra, so it is a sum of positive parts of its e, and there 2 c·p < 0.
        if is_seen {
            return true;
        }
        // Keep what still hangs together with the first one.
        let first = self.hole[0];
        if self.marks[first as usize] != is_inside {
            self.hole.clear();
            return false;
        }
        let fresh = self.next_epoch();
        let old = std::mem::take(&mut self.hole);
        self.hole.push(first);
        self.marks[first as usize] = fresh;
        let mut next = 0;
        while next < self.hole.len() {
            let tet = self.hole[next];
            next += 1;
            for corner in 0..4 {
                let other = self.near[tet as usize][corner];
                if other != NONE && !self.is_wall(tet, corner) && self.marks[(other / 4) as usize] == is_inside {
                    self.marks[(other / 4) as usize] = fresh;
                    self.hole.push(other / 4);
                }
            }
        }
        // The caller goes on with the epoch that it knows.
        for &tet in &old {
            self.marks[tet as usize] = is_inside + 1;
        }
        for &tet in &self.hole {
            self.marks[tet as usize] = is_inside;
        }
        false
    }

    /// Replaces the hole that `dig` found by tetrahedra between its border and the node.
    pub fn fill(&mut self, node: u32) {
        let tag = self.tags[self.hole[0] as usize];
        // The new ones take the old slots, so all that is asked of the old ones comes first.
        self.slots.clear();
        self.slots.extend_from_slice(&self.hole);
        while self.slots.len() < self.border.len() {
            let slot = self.push([node; 4], tag);
            self.slots.push(slot);
        }
        for (place, border) in self.border.iter().enumerate() {
            self.near[(border.inside / 4) as usize][(border.inside % 4) as usize] = NEW | place as u32;
        }
        self.made.clear();
        for place in 0..self.border.len() {
            let border = self.border[place];
            let mut links = [border.outside; 4];
            for side in 0..3 {
                // The new neighbour across from this node of the face has the two others. Turn around their edge, inside the
                // hole, until its border comes up.
                let mut tet = border.inside / 4;
                let mut from = border.nodes[side];
                let [u, v] = [border.nodes[(side + 1) % 3], border.nodes[(side + 2) % 3]];
                let other = loop {
                    let corner = self.place_of(tet, from).expect("the face is one of this tetrahedron");
                    let next = self.near[tet as usize][corner];
                    if next & NEW != 0 {
                        break next & !NEW;
                    }
                    // The next face to cross is the one without the corner that both faces of this one lack.
                    let here = self.corners[tet as usize];
                    from = here.into_iter().find(|&node| node != u && node != v && node != from).expect("four corners");
                    tet = next / 4;
                };
                let faced = self.border[other as usize].nodes;
                let across = faced.iter().position(|&node| node != u && node != v).expect("three corners");
                links[side] = 4 * self.slots[other as usize] + across as u32;
            }
            self.made.push(links);
        }
        for place in 0..self.border.len() {
            let border = self.border[place];
            let (slot, [a, b, c]) = (self.slots[place], border.nodes);
            self.corners[slot as usize] = [a, b, c, node];
            self.near[slot as usize] = self.made[place];
            self.tags[slot as usize] = tag;
            self.walls[slot as usize] = (border.is_wall as u8) << 3;
            if border.outside != NONE {
                self.near[(border.outside / 4) as usize][(border.outside % 4) as usize] = 4 * slot + 3;
            }
            for corner in [a, b, c] {
                self.home[corner as usize] = slot;
            }
        }
        self.last = self.slots[0];
        self.home[node as usize] = self.last;
        for place in self.border.len()..self.slots.len() {
            self.drop_slot(self.slots[place]);
        }
    }

    /// The slots that the last `insert` or `replace` filled
    pub fn filled(&self) -> &[u32] {
        &self.slots
    }

    /// Exchanges some tetrahedra for others that fill the same space. The caller has made sure of their volumes. Returns
    /// false and changes nothing if the faces don't match or a wall would be lost. A node inside may be left without any.
    pub fn replace(&mut self, old: &[u32], new: &[[u32; 4]]) -> bool {
        let key = |mut nodes: [u32; 3]| {
            nodes.sort_unstable();
            nodes
        };
        // The outer faces of the old ones: nodes, outside, wall and whether it is matched
        let mut outer: Vec<([u32; 3], u32, bool)> = Vec::with_capacity(4 * old.len());
        for &tet in old {
            for corner in 0..4 {
                let other = self.near[tet as usize][corner];
                let is_wall = self.is_wall(tet, corner);
                if other != NONE && old.contains(&(other / 4)) {
                    if is_wall {
                        return false;
                    }
                } else {
                    outer.push((key(self.face(tet, corner)), other, is_wall));
                }
            }
        }
        // For each new face: a face of another new one, below 4 * new.len(), or an outer one after that
        let mut matches: Vec<u32> = vec![NONE; 4 * new.len()];
        let mut open: Vec<([u32; 3], u32)> = Vec::with_capacity(4 * new.len());
        for (place, corners) in new.iter().enumerate() {
            for corner in 0..4 {
                let nodes = key(ACROSS[corner].map(|k| corners[k]));
                let number = (4 * place + corner) as u32;
                if let Some(other) = open.iter().position(|entry| entry.0 == nodes) {
                    let (_, other) = open.swap_remove(other);
                    matches[number as usize] = other;
                    matches[other as usize] = number;
                } else {
                    open.push((nodes, number));
                }
            }
        }
        if open.len() != outer.len() {
            return false;
        }
        for &(nodes, number) in &open {
            let Some(other) = outer.iter().position(|entry| entry.0 == nodes) else { return false };
            matches[number as usize] = (4 * new.len() + other) as u32;
        }

        let tag = self.tags[old[0] as usize];
        for &tet in old {
            for node in self.corners[tet as usize] {
                self.home[node as usize] = NONE;
            }
            self.drop_slot(tet);
        }
        let mut slots = std::mem::take(&mut self.slots);
        slots.clear();
        for &corners in new {
            slots.push(self.push(corners, tag));
        }
        for (number, &other) in matches.iter().enumerate() {
            let (slot, corner) = (slots[number / 4], number % 4);
            if (other as usize) < 4 * new.len() {
                self.near[slot as usize][corner] = 4 * slots[other as usize / 4] + other % 4;
            } else {
                let (_, outside, is_wall) = outer[other as usize - 4 * new.len()];
                self.link(4 * slot + corner as u32, outside);
                self.walls[slot as usize] |= (is_wall as u8) << corner;
            }
        }
        self.last = slots[0];
        self.slots = slots;
        true
    }

    /// All tetrahedra of a node, without passing walls or not.
    pub fn around_node(&mut self, node: u32, list: &mut Vec<u32>) {
        list.clear();
        let first = self.home[node as usize];
        if first == NONE {
            return;
        }
        let mark = self.next_epoch();
        self.marks[first as usize] = mark;
        list.push(first);
        let mut next = 0;
        while next < list.len() {
            let tet = list[next];
            next += 1;
            for corner in 0..4 {
                let other = self.near[tet as usize][corner];
                if other != NONE && self.corners[tet as usize][corner] != node && self.marks[(other / 4) as usize] != mark {
                    self.marks[(other / 4) as usize] = mark;
                    list.push(other / 4);
                }
            }
        }
    }

    /// The tetrahedra around the edge of the two nodes, of which `tet` is one. None if they don't go all around, or a wall
    /// is between them.
    pub fn ring(&self, tet: u32, a: u32, b: u32, ring: &mut Ring) -> bool {
        ring.tets.clear();
        ring.nodes.clear();
        let corners = self.corners[tet as usize];
        let mut others = corners.iter().copied().filter(|&node| node != a && node != b);
        let (Some(mut from), Some(mut to), None) = (others.next(), others.next(), others.next()) else { return false };
        // Two of the four are a and b, so the parity of the places tells how the ring turns.
        if self.sign(a, b, from, to) < 0 {
            (from, to) = (to, from);
        }
        let mut tet = tet;
        let first = tet;
        loop {
            ring.tets.push(tet);
            ring.nodes.push(from);
            let corner = self.place_of(tet, from).expect("a corner");
            if self.is_shut(tet, corner) {
                return false;
            }
            let next = self.near[tet as usize][corner];
            tet = next / 4;
            if tet == first {
                return true;
            }
            from = to;
            to = self.corners[tet as usize][(next % 4) as usize];
        }
    }

    /// Whether everything that this structure promises is so. For tests.
    pub fn check(&self) -> Result<(), String> {
        for tet in self.all() {
            let [a, b, c, d] = self.corners(tet);
            if self.sign(a, b, c, d) <= 0 {
                return Err(format!("tetrahedron {} isn't positive", tet));
            }
            for corner in 0..4 {
                let other = self.near(tet, corner);
                if other == NONE {
                    continue;
                }
                let (mut one, mut two) = (self.face(tet, corner), self.face(other / 4, (other % 4) as usize));
                one.sort_unstable();
                two.sort_unstable();
                let is_mutual = self.near(other / 4, (other % 4) as usize) == 4 * tet + corner as u32;
                let same_wall = self.is_wall(tet, corner) == self.is_wall(other / 4, (other % 4) as usize);
                if one != two || !is_mutual || !same_wall {
                    return Err(format!("tetrahedra {} and {} don't agree on their face", tet, other / 4));
                }
            }
        }
        for (node, &tet) in self.home.iter().enumerate() {
            if tet != NONE && (self.is_empty_slot(tet) || self.place_of(tet, node as u32).is_none()) {
                return Err(format!("node {} isn't at its home {}", node, tet));
            }
        }
        Ok(())
    }

    /// Keeps the tetrahedra whose tag isn't `gone`, in their order. The nodes in `first` come first after this, in that order,
    /// then the others that a tetrahedron has.
    pub(crate) fn keep(&mut self, gone: u32, first: &[u32]) {
        let mut numbers = vec![NONE; self.nodes.len()];
        let mut nodes = Vec::with_capacity(first.len());
        for &node in first {
            numbers[node as usize] = nodes.len() as u32;
            nodes.push(self.nodes[node as usize]);
        }
        for tet in 0..self.corners.len() {
            if self.corners[tet][0] != NONE && self.tags[tet] != gone {
                for node in self.corners[tet] {
                    if numbers[node as usize] == NONE {
                        numbers[node as usize] = nodes.len() as u32;
                        nodes.push(self.nodes[node as usize]);
                    }
                }
            }
        }
        self.nodes = nodes;
        let mut places = vec![NONE; self.corners.len()];
        let mut count = 0u32;
        for tet in 0..self.corners.len() {
            if self.corners[tet][0] != NONE && self.tags[tet] != gone {
                places[tet] = count;
                count += 1;
            }
        }
        for tet in 0..self.corners.len() {
            let place = places[tet];
            if place == NONE {
                continue;
            }
            self.corners[place as usize] = self.corners[tet].map(|node| numbers[node as usize]);
            self.near[place as usize] = self.near[tet].map(|other| {
                if other == NONE || places[(other / 4) as usize] == NONE { NONE } else { 4 * places[(other / 4) as usize] + other % 4 }
            });
            self.walls[place as usize] = self.walls[tet];
            self.tags[place as usize] = self.tags[tet];
        }
        let count = count as usize;
        self.corners.truncate(count);
        self.near.truncate(count);
        self.walls.truncate(count);
        self.tags.truncate(count);
        self.marks.truncate(count);
        self.free.clear();
        self.last = 0;
        self.home.clear();
        self.home.resize(self.nodes.len(), NONE);
        for tet in 0..self.corners.len() {
            for corner in self.corners[tet] {
                self.home[corner as usize] = tet as u32;
            }
        }
    }

    /// Moves the node. The caller makes sure that all of its tetrahedra stay positive.
    pub fn move_node(&mut self, node: u32, point: Point) {
        self.nodes[node as usize] = point;
    }
}
