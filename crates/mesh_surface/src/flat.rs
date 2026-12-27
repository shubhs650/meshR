//! A triangulation of a part of the plane, which may close on itself in either direction, in exact integers.

use exact::{Axis, LIMIT, Point, in_sphere, turn};

pub(crate) type Place = [i64; 2];

/// No neighbour
pub(crate) const NONE: u32 = u32::MAX;

/// A triangle, counterclockwise. Side k is opposite corner k.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Cell {
    pub nodes: [u32; 3],
    /// In this triangle's own copy of the plane, where it isn't cut by the end of a period
    pub places: [Place; 3],
    /// For each side, `4 * neighbour + its side`
    pub across: [u32; 3],
    /// Whether the side is a part of the boundary
    pub fixed: [bool; 3],
}

pub(crate) struct Flat {
    pub cells: Vec<Cell>,
    period: [Option<i64>; 2],
    /// For each node, a triangle that has it
    some: Vec<u32>,
    last: u32,
}

/// Why a node or a segment can't go in
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Clash {
    /// This node is in the way.
    Node(u32),
    /// The segment between these is in the way.
    Segment(u32, u32),
    /// The search got nowhere, which would be a bug.
    Lost,
}

pub(crate) fn after(k: usize) -> usize {
    (k + 1) % 3
}

pub(crate) fn before(k: usize) -> usize {
    (k + 2) % 3
}

fn lifted([x, y]: Place, z: i64) -> Point {
    Point::new(x, y, z).expect("places stay on the grid")
}

/// 1 if c is to the left of the way from a to b, and -1 if it is to the right
pub(crate) fn side_of(a: Place, b: Place, c: Place) -> i32 {
    turn(lifted(a, 0), lifted(b, 0), lifted(c, 0), Axis::Z)
}

/// Whether d is inside of the circle through a, b and c, which turn counterclockwise. A sphere through these and a point
/// above cuts the plane in that circle.
fn is_in_circle([a, b, c]: [Place; 3], d: Place) -> bool {
    in_sphere(lifted(a, 0), lifted(b, 0), lifted(c, 0), lifted(a, LIMIT / 16), lifted(d, 0)) > 0
}

fn plus(a: Place, b: Place) -> Place {
    [a[0] + b[0], a[1] + b[1]]
}

fn minus(a: Place, b: Place) -> Place {
    [a[0] - b[0], a[1] - b[1]]
}

impl Flat {
    /// A grid over the box from `low` to `high`, whose nodes are numbered from 0, by rows. A periodic direction starts at 0
    /// and is a period long.
    pub fn grid(low: Place, high: Place, period: [Option<i64>; 2], columns: [usize; 2]) -> Flat {
        let count = [0, 1].map(|k| if period[k].is_some() { columns[k] } else { columns[k] + 1 });
        let mut flat = Flat { cells: Vec::new(), period, some: vec![NONE; count[0] * count[1]], last: 0 };
        let node = |i: usize, j: usize| ((j % count[1]) * count[0] + i % count[0]) as u32;
        let place = |i: usize, j: usize| {
            let at = |k: usize, step: usize| low[k] + (high[k] - low[k]) * step as i64 / columns[k] as i64;
            [at(0, i), at(1, j)]
        };
        for j in 0..columns[1] {
            for i in 0..columns[0] {
                let corners = [(i, j), (i + 1, j), (i + 1, j + 1), (i, j + 1)];
                for pick in [[0, 1, 2], [0, 2, 3]] {
                    let nodes = pick.map(|k: usize| node(corners[k].0, corners[k].1));
                    let places = pick.map(|k: usize| place(corners[k].0, corners[k].1));
                    let cell = flat.cells.len() as u32;
                    flat.cells.push(Cell { nodes, places, across: [NONE; 3], fixed: [false; 3] });
                    flat.put(cell, nodes, places);
                }
                // Both halves of a square, then its neighbours before it
                let here = 2 * (j * columns[0] + i) as u32;
                flat.link(here, 1, 4 * (here + 1) + 2);
            }
        }
        // The lower triangle has the square's bottom and right, and the upper one its top and left.
        for j in 0..columns[1] {
            for i in 0..columns[0] {
                let here = 2 * (j * columns[0] + i) as u32;
                if i + 1 < columns[0] || period[0].is_some() {
                    let right = 2 * (j * columns[0] + (i + 1) % columns[0]) as u32;
                    flat.link(here, 0, 4 * (right + 1) + 1);
                }
                if j + 1 < columns[1] || period[1].is_some() {
                    let above = 2 * (((j + 1) % columns[1]) * columns[0] + i) as u32;
                    flat.link(here + 1, 0, 4 * above + 2);
                }
            }
        }
        flat
    }

    fn link(&mut self, cell: u32, side: usize, code: u32) {
        self.cells[cell as usize].across[side] = code;
        if code != NONE {
            self.cells[code as usize / 4].across[code as usize % 4] = 4 * cell + side as u32;
        }
    }

    /// Writes the corners, moved to the copy of the plane whose first corner is within the first period.
    fn put(&mut self, cell: u32, nodes: [u32; 3], places: [Place; 3]) {
        let shift = [0, 1].map(|k| self.period[k].map_or(0, |period| places[0][k].div_euclid(period) * period));
        self.cells[cell as usize].nodes = nodes;
        self.cells[cell as usize].places = places.map(|place| minus(place, shift));
        for node in nodes {
            self.some[node as usize] = cell;
        }
    }

    /// What to add to the neighbour's places to have them in the copy of `cell`
    fn shift(&self, cell: u32, side: usize) -> Place {
        let code = self.cells[cell as usize].across[side] as usize;
        let (here, there) = (&self.cells[cell as usize], &self.cells[code / 4]);
        minus(here.places[after(side)], there.places[before(code % 4)])
    }

    /// The node across a side, and its place in the copy of `cell`
    fn opposite(&self, cell: u32, side: usize) -> Option<(u32, Place)> {
        let code = self.cells[cell as usize].across[side];
        if code == NONE {
            return None;
        }
        let there = &self.cells[code as usize / 4];
        let corner = code as usize % 4;
        Some((there.nodes[corner], plus(there.places[corner], self.shift(cell, side))))
    }

    /// The nearest of a place's copies to another place
    pub fn nearest(&self, place: Place, to: Place) -> Place {
        [0, 1].map(|k| match self.period[k] {
            Some(period) => to[k] + (place[k] - to[k] + period / 2).rem_euclid(period) - period / 2,
            None => place[k],
        })
    }

    /// How the place lies in the triangle: None if it is outside, or else the sides that it is on
    fn holds(&self, cell: u32, place: Place) -> Option<Vec<usize>> {
        let places = &self.cells[cell as usize].places;
        let mut on = Vec::new();
        for k in 0..3 {
            match side_of(places[after(k)], places[before(k)], place) {
                -1 => return None,
                0 => on.push(k),
                _ => {}
            }
        }
        Some(on)
    }

    /// The triangle that holds a place, and the place in that triangle's copy
    fn locate(&self, place: Place) -> Option<(u32, Place)> {
        let mut cell = self.last;
        let mut at = self.nearest(place, self.cells[cell as usize].places[0]);
        let mut came = NONE;
        for step in 0..3 * self.cells.len() + 10 {
            let here = &self.cells[cell as usize];
            let out = (0..3).map(|k| (k + step) % 3).find(|&k| {
                here.across[k] != NONE && 4 * cell + k as u32 != came
                    && side_of(here.places[after(k)], here.places[before(k)], at) < 0
            });
            let Some(side) = out else {
                if self.holds(cell, at).is_some() {
                    return Some((cell, at));
                }
                break;
            };
            at = minus(at, self.shift(cell, side));
            came = here.across[side];
            cell = came / 4;
        }
        // A walk can go in circles if the triangles aren't Delaunay, so look at all of them.
        (0..self.cells.len() as u32).find_map(|cell| {
            let near = self.nearest(place, self.cells[cell as usize].places[0]);
            let steps = |k: usize| self.period[k].map_or(vec![0], |period| vec![0, -period, period]);
            steps(0).into_iter().flat_map(|x| steps(1).into_iter().map(move |y| [x, y])).find_map(|shift| {
                let at = plus(near, shift);
                self.holds(cell, at).map(|_| (cell, at))
            })
        })
    }

    /// Adds a node, whose number is the next one. It can't be on another one or on a fixed side.
    pub fn insert(&mut self, place: Place) -> Result<u32, Clash> {
        let (cell, at) = self.locate(place).ok_or(Clash::Lost)?;
        self.last = cell;
        match self.holds(cell, at).ok_or(Clash::Lost)?[..] {
            [] => Ok(self.split_cell(cell, at)),
            [side] if self.cells[cell as usize].fixed[side] => {
                let nodes = self.cells[cell as usize].nodes;
                Err(Clash::Segment(nodes[after(side)], nodes[before(side)]))
            }
            [side] => Ok(self.split_side(cell, side, at)),
            [one, other, ..] => Err(Clash::Node(self.cells[cell as usize].nodes[3 - one - other])),
        }
    }

    /// How high a cell is over its longest side against how long that side is, and the place half as far behind the side as it is long
    pub fn behind(&self, cell: u32) -> Option<(f64, Place)> {
        let here = &self.cells[cell as usize];
        let way = |from: usize, to: usize| [0, 1].map(|k| (here.places[to][k] - here.places[from][k]) as f64);
        let square = |side: usize| way(after(side), before(side)).map(|way| way * way).iter().sum::<f64>();
        let side = (0..3).max_by(|&j, &k| square(j).total_cmp(&square(k))).filter(|&side| !here.fixed[side])?;
        let (long, off) = (way(after(side), before(side)), way(after(side), side));
        // Cells turn counterclockwise, so what is to the right of a side is behind it.
        let place = [long[0] + long[1], long[1] - long[0]].map(|way| (way / 2.0).round() as i64);
        Some(((long[0] * off[1] - long[1] * off[0]) / square(side), [0, 1].map(|k| here.places[after(side)][k] + place[k])))
    }

    fn add_cell(&mut self) -> u32 {
        self.cells.push(Cell { nodes: [0; 3], places: [[0; 2]; 3], across: [NONE; 3], fixed: [false; 3] });
        self.cells.len() as u32 - 1
    }

    fn split_cell(&mut self, cell: u32, at: Place) -> u32 {
        let node = self.some.len() as u32;
        self.some.push(cell);
        let old = self.cells[cell as usize];
        let parts = [cell, self.add_cell(), self.add_cell()];
        for k in 0..3 {
            // Part k keeps side k, which is opposite to the new node.
            let (a, b) = (after(k), before(k));
            self.put(parts[k], [node, old.nodes[a], old.nodes[b]], [at, old.places[a], old.places[b]]);
            self.cells[parts[k] as usize].fixed = [old.fixed[k], false, false];
        }
        for k in 0..3 {
            self.link(parts[k], 0, old.across[k]);
            self.link(parts[k], 1, 4 * parts[after(k)] + 2);
        }
        self.settle(parts.iter().map(|&part| (part, 0)).collect());
        node
    }

    /// Puts a node on a side. The halves of a fixed side are fixed.
    pub fn split_side(&mut self, cell: u32, side: usize, at: Place) -> u32 {
        let node = self.some.len() as u32;
        self.some.push(cell);
        let mut open = Vec::new();
        let mut halves = [[NONE; 2]; 2];
        let code = self.cells[cell as usize].across[side];
        let shift = if code == NONE { [0; 2] } else { self.shift(cell, side) };
        for (turn, start, side, at) in [(0, cell, side, at), (1, code / 4, code as usize % 4, minus(at, shift))] {
            if turn == 1 && code == NONE {
                continue;
            }
            let old = self.cells[start as usize];
            let (a, b) = (after(side), before(side));
            let second = self.add_cell();
            // (node, top, a) and (node, b, top)
            self.put(start, [node, old.nodes[side], old.nodes[a]], [at, old.places[side], old.places[a]]);
            self.put(second, [node, old.nodes[b], old.nodes[side]], [at, old.places[b], old.places[side]]);
            self.cells[start as usize].fixed = [old.fixed[b], old.fixed[side], false];
            self.cells[second as usize].fixed = [old.fixed[a], false, old.fixed[side]];
            self.cells[start as usize].across = [NONE; 3];
            self.link(start, 0, old.across[b]);
            self.link(second, 0, old.across[a]);
            self.link(start, 2, 4 * second + 1);
            halves[turn] = [4 * start + 1, 4 * second + 2];
            open.push((start, 0));
            open.push((second, 0));
        }
        // What is after the node on one side is before it on the other.
        if code != NONE {
            self.link(halves[0][0] / 4, 1, halves[1][1]);
            self.link(halves[0][1] / 4, 2, halves[1][0]);
        }
        self.settle(open);
        node
    }

    /// Turns the side between two triangles, which have to form a convex quadrilateral. The new side is side 1 of `cell` and
    /// side 2 of its neighbour, and corner 0 of both is the node that was opposite in `cell`.
    fn flip(&mut self, cell: u32, side: usize) -> u32 {
        let code = self.cells[cell as usize].across[side];
        let (other, corner) = (code / 4, code as usize % 4);
        let shift = self.shift(cell, side);
        let (here, there) = (self.cells[cell as usize], self.cells[other as usize]);
        let (a, b, c) = (side, after(side), before(side));
        let d = plus(there.places[corner], shift);
        // `there` is (d, c, b).
        let (at_c, at_b) = (after(corner), before(corner));
        // Around a narrow cylinder, two triangles can share two sides. So what is outside may be a side of these two.
        let outside = [there.across[at_c], here.across[c], there.across[at_b], here.across[b]].map(|code| {
            let is = |cell: u32, side: usize| code == 4 * cell + side as u32;
            if is(other, at_c) {
                4 * cell
            } else if is(cell, c) {
                4 * cell + 2
            } else if is(other, at_b) {
                4 * other
            } else if is(cell, b) {
                4 * other + 1
            } else {
                code
            }
        });
        self.put(cell, [here.nodes[a], here.nodes[b], there.nodes[corner]], [here.places[a], here.places[b], d]);
        self.put(other, [here.nodes[a], there.nodes[corner], here.nodes[c]], [here.places[a], d, here.places[c]]);
        self.cells[cell as usize].fixed = [there.fixed[at_c], false, here.fixed[c]];
        self.cells[other as usize].fixed = [there.fixed[at_b], here.fixed[b], false];
        self.link(cell, 0, outside[0]);
        self.link(cell, 2, outside[1]);
        self.link(other, 0, outside[2]);
        self.link(other, 1, outside[3]);
        self.link(cell, 1, 4 * other + 2);
        other
    }

    /// Flips sides until none of the open ones, nor those that flips touch, has a node in the circle of its triangle.
    fn settle(&mut self, mut open: Vec<(u32, usize)>) {
        while let Some((cell, side)) = open.pop() {
            if self.cells[cell as usize].fixed[side] {
                continue;
            }
            let Some((_, place)) = self.opposite(cell, side) else { continue };
            if is_in_circle(self.cells[cell as usize].places, place) {
                let other = self.flip(cell, side);
                open.extend([(cell, 0), (cell, 2), (other, 0), (other, 1)]);
            }
        }
    }

    pub fn settle_all(&mut self) {
        self.settle((0..self.cells.len() as u32).flat_map(|cell| [(cell, 0), (cell, 1), (cell, 2)]).collect());
    }

    fn corner(&self, cell: u32, node: u32) -> usize {
        self.cells[cell as usize].nodes.iter().position(|&n| n == node).expect("the triangle has the node")
    }

    /// The next triangle around its corner, counterclockwise
    fn turned(&self, cell: u32, corner: usize) -> Option<(u32, usize)> {
        let code = self.cells[cell as usize].across[after(corner)];
        if code == NONE { None } else { Some((code / 4, after(code as usize % 4))) }
    }

    /// Makes the way of `steps` from one node to another a fixed side.
    pub fn fix(&mut self, from: u32, to: u32, steps: Place) -> Result<(), Clash> {
        let limit = 100 + 20 * self.cells.len();
        for round in 0..limit {
            // Look around `from` for the segment, or for the triangle that it leaves through.
            let near = self.some[from as usize];
            // Around a closed surface, a triangle may have the node at two corners.
            let first = (near, self.corner(near, from));
            let (mut cell, mut corner) = first;
            let start = loop {
                let here = self.cells[cell as usize];
                let (a, end) = (here.places[corner], plus(here.places[corner], steps));
                if here.nodes[after(corner)] == to && here.places[after(corner)] == end {
                    let side = before(corner);
                    let code = here.across[side];
                    self.cells[cell as usize].fixed[side] = true;
                    if code != NONE {
                        self.cells[code as usize / 4].fixed[code as usize % 4] = true;
                    }
                    return Ok(());
                }
                let (right, left) = (side_of(a, end, here.places[after(corner)]), side_of(a, end, here.places[before(corner)]));
                if right == 0 {
                    // On the line, but maybe behind
                    let ahead = minus(here.places[after(corner)], a);
                    if ahead[0] as i128 * steps[0] as i128 + ahead[1] as i128 * steps[1] as i128 > 0 {
                        return Err(Clash::Node(here.nodes[after(corner)]));
                    }
                }
                if right < 0 && left > 0 {
                    break (cell, corner);
                }
                let Some(next) = self.turned(cell, corner) else { return Err(Clash::Lost) };
                if next == first {
                    return Err(Clash::Lost);
                }
                (cell, corner) = next;
            };

            // Follow it, with each side that it crosses. All places are in the copy of the first triangle.
            let (mut cell, mut side) = start;
            let a = self.cells[cell as usize].places[side];
            let end = plus(a, steps);
            let (mut moved, mut above) = ([0, 0], 0);
            // The first choice is a flip that takes one crossing away.
            let (mut best, mut others) = (None, Vec::new());
            loop {
                let here = self.cells[cell as usize];
                let (b, c) = (plus(here.places[after(side)], moved), plus(here.places[before(side)], moved));
                if here.fixed[side] {
                    return Err(Clash::Segment(here.nodes[after(side)], here.nodes[before(side)]));
                }
                let Some((node, place)) = self.opposite(cell, side) else { return Err(Clash::Lost) };
                let place = plus(place, moved);
                let tip = plus(here.places[side], moved);
                let is_end = node == to && place == end;
                let next_above = if is_end { 0 } else { side_of(a, end, place) };
                if !is_end && next_above == 0 {
                    return Err(Clash::Node(node));
                }
                if side_of(tip, b, place) > 0 && side_of(tip, place, c) > 0 {
                    if above * next_above >= 0 && best.is_none() {
                        best = Some((cell, side));
                    }
                    others.push((cell, side));
                }
                if is_end {
                    break;
                }
                let code = here.across[side] as usize;
                moved = plus(moved, self.shift(cell, side));
                cell = (code / 4) as u32;
                // On the left, the new node takes the place of c, which comes after the corner there.
                side = if next_above > 0 { after(code % 4) } else { before(code % 4) };
                // The corner opposite to that side is on the same side of the segment as the new node.
                above = next_above;
            }
            let choice = best.or_else(|| others.get(round % others.len().max(1)).copied());
            let Some((cell, side)) = choice else { return Err(Clash::Lost) };
            self.flip(cell, side);
        }
        Err(Clash::Lost)
    }

    /// Keeps the triangles that connect with the first ones without passing a fixed side, and gives them new numbers. False if
    /// they connect with one of the second ones.
    pub fn keep(&mut self, inside: &[u32], outside: &[u32]) -> bool {
        let mut is_kept = vec![false; self.cells.len()];
        let mut open: Vec<u32> = inside.to_vec();
        while let Some(cell) = open.pop() {
            if std::mem::replace(&mut is_kept[cell as usize], true) {
                continue;
            }
            let here = &self.cells[cell as usize];
            for k in 0..3 {
                if !here.fixed[k] && here.across[k] != NONE {
                    open.push(here.across[k] / 4);
                }
            }
        }
        if outside.iter().any(|&cell| cell != NONE && is_kept[cell as usize]) {
            return false;
        }
        let mut numbers = vec![NONE; self.cells.len()];
        let mut count = 0;
        for (cell, &is_kept) in is_kept.iter().enumerate() {
            if is_kept {
                numbers[cell] = count;
                count += 1;
            }
        }
        let old = std::mem::take(&mut self.cells);
        self.some.fill(NONE);
        for (number, mut cell) in old.into_iter().enumerate() {
            if numbers[number] == NONE {
                continue;
            }
            for code in cell.across.iter_mut() {
                *code = match *code {
                    NONE => NONE,
                    code if numbers[code as usize / 4] == NONE => NONE,
                    code => 4 * numbers[code as usize / 4] + code % 4,
                };
            }
            for node in cell.nodes {
                self.some[node as usize] = numbers[number];
            }
            self.cells.push(cell);
        }
        self.last = 0;
        true
    }
}
