//! Room for the elements that were chosen: pyramids where tetrahedra are beside them, and those elements give way beside which none fits.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use exact::Point;
use mesh_tet::{Cell, GONE, NONE, Tets, Volume};
use optimise::Goals;
use skin::Quad;

use crate::choose::{halves, other_diagonal};
use crate::find::Found;
use crate::quads::{Quads, key, sorted};
use crate::{steps, tops};

/// Before pyramids come, tetrahedra with angles closer than this to 0 or 180 degrees are worked on.
const EASE: f64 = 20.0;
/// A tetrahedron with a smaller sine of an angle between two faces isn't left where nothing can move: 3 degrees.
const FLAT: f64 = 0.05;

/// A quadrilateral of an element
struct Side {
    owner: usize,
    quad: u32,
    nodes: [u32; 4],
    diagonal: [u32; 2],
    /// The element's own tetrahedra behind both halves, and the corners across from these
    own: [(u32, usize); 2],
    /// Whether each half is a triangle of the geometry's faces
    is_skin: [bool; 2],
    /// The side of another element that is the same quadrilateral
    across: Option<usize>,
    /// The pyramid that stands on it, and the two tetrahedra in whose place it is
    pyramid: Option<(Cell, [u32; 2])>,
}

/// The volume without the elements that were chosen. Their tetrahedra are only marked, so each of them can come back.
pub(crate) struct Room {
    volume: Volume,
    /// Triangles of the geometry's faces
    skin: BTreeSet<[u32; 3]>,
    /// Diagonals of quadrilaterals that have something behind them already. They may get their pyramids later.
    kept: BTreeSet<u64>,
    chosen: Vec<Found>,
    /// Which of those haven't given way
    stays: Vec<bool>,
    /// The body of each
    bodies: Vec<u32>,
    /// All sides of the first one, then those of the second one, and so on
    sides: Vec<Side>,
    /// Where those of each begin
    starts: Vec<usize>,
    /// The elements at each node
    at: Vec<Vec<u32>>,
    /// Whether each quadrilateral had a flat tetrahedron on it at first
    has_flat: Vec<bool>,
    /// Flat tetrahedra that are out, with their bodies
    flat: BTreeMap<u32, u32>,
}

/// The corner across from a face of a tetrahedron
fn corner_across(tets: &Tets, tet: u32, half: &[u32; 3]) -> usize {
    tets.corners(tet).iter().position(|node| !half.contains(node)).expect("it has another node")
}

/// The same quadrilateral with the diagonal between its first and its third node
fn turned([a, b, c, d]: [u32; 4], diagonal: [u32; 2]) -> [u32; 4] {
    if diagonal.contains(&a) { [a, b, c, d] } else { [b, c, d, a] }
}

impl Room {
    fn new(volume: Volume, quads: &Quads, chosen: Vec<Found>, flat: &BTreeSet<u32>) -> Room {
        let skin: BTreeSet<[u32; 3]> = volume.skin.triangles.iter().map(|triangle| sorted(triangle.nodes)).collect();
        let tets = &volume.tets;
        let mut sides: Vec<Side> = Vec::new();
        let mut starts = vec![0];
        let mut at = vec![Vec::new(); tets.nodes().len()];
        // The first side on each quadrilateral
        let mut first: Vec<Option<usize>> = vec![None; quads.all.len()];
        for (owner, one) in chosen.iter().enumerate() {
            for &(quad, diagonal) in &one.quads {
                let nodes = quads.all[quad as usize].nodes;
                let halves = halves(nodes, diagonal);
                let own = halves.map(|half| {
                    let own = one.tets.iter().copied().find(|&tet| half.iter().all(|&node| tets.place_of(tet, node).is_some())).expect("one of its own has it");
                    (own, corner_across(tets, own, &half))
                });
                let across = first[quad as usize];
                match across {
                    Some(other) => sides[other].across = Some(sides.len()),
                    None => first[quad as usize] = Some(sides.len()),
                }
                sides.push(Side { owner, quad, nodes, diagonal, own, is_skin: halves.map(|half| skin.contains(&half)), across, pyramid: None });
            }
            starts.push(sides.len());
            one.nodes.iter().for_each(|&node| at[node as usize].push(owner as u32));
        }
        let bodies = chosen.iter().map(|one| tets.tag(one.tets[0])).collect();
        let kept = volume.skin.pairs.iter().map(|&[p, _, r, _]| key(p, r)).collect();
        let mut has_flat = vec![false; quads.all.len()];
        flat.iter().for_each(|&quad| has_flat[quad as usize] = true);
        Room { volume, skin, kept, stays: vec![true; chosen.len()], bodies, chosen, sides, starts, at, has_flat, flat: BTreeMap::new() }
    }

    /// The tetrahedron behind an element's side that has all four corners of it, if there is one
    fn flat_on(&self, side: &Side) -> Option<u32> {
        let tets = &self.volume.tets;
        let near = if self.has_flat[side.quad as usize] { tets.near(side.own[0].0, side.own[0].1) } else { NONE };
        (near != NONE && side.nodes.iter().all(|&node| tets.place_of(near / 4, node).is_some())).then_some(near / 4)
    }

    /// Marks all tetrahedra of the elements, and the flat ones on their sides.
    fn take_out(&mut self) {
        for one in &self.chosen {
            one.tets.iter().for_each(|&tet| self.volume.tets.set_tag(tet, GONE));
        }
        for side in &self.sides {
            if let Some(flat) = self.flat_on(side) {
                let tag = self.volume.tets.tag(flat);
                if tag != GONE {
                    self.flat.insert(flat, tag);
                    self.volume.tets.set_tag(flat, GONE);
                }
            }
        }
        let gone: Vec<u32> = self.chosen.iter().flat_map(|one| &one.tets).chain(self.flat.keys()).copied().collect();
        gone.into_iter().for_each(|tet| self.wall_in(tet));
    }

    /// Between what is out and the rest there are walls, and otherwise only where the skin is.
    fn wall_in(&mut self, tet: u32) {
        let tets = &mut self.volume.tets;
        for corner in 0..4 {
            let near = tets.near(tet, corner);
            if near == NONE {
                continue;
            }
            let is_border = (tets.tag(tet) == GONE) != (tets.tag(near / 4) == GONE);
            if is_border != tets.is_wall(tet, corner) {
                let is_wall = is_border || self.skin.contains(&sorted(tets.face(tet, corner)));
                tets.set_wall(tet, corner, is_wall);
            }
        }
    }

    /// The diagonal that the volume has behind a side, and behind which faces of which tetrahedra it is. A flat one that is out is passed over.
    fn behind(&self, side: &Side) -> ([u32; 2], [(u32, usize); 2]) {
        match self.flat_on(side).filter(|flat| self.flat.contains_key(flat)) {
            Some(flat) => {
                let diagonal = other_diagonal(side.nodes, side.diagonal);
                (diagonal, halves(side.nodes, diagonal).map(|half| (flat, corner_across(&self.volume.tets, flat, &half))))
            }
            None => (side.diagonal, side.own),
        }
    }

    fn is_held(&self, node: u32) -> bool {
        self.volume.is_on_skin(node) || self.at.get(node as usize).is_some_and(|own| own.iter().any(|&one| self.stays[one as usize]))
    }

    /// The side of an element that stays on the same quadrilateral
    fn neighbour(&self, side: &Side) -> Option<usize> {
        side.across.filter(|&other| self.stays[self.sides[other].owner])
    }

    /// Lets an element give way: its tetrahedra come back, with those under its pyramids and the flat ones on its sides that no other element holds. Gives them.
    /// The sides across from its own need pyramids now.
    fn give_way(&mut self, number: usize, waiting: &mut VecDeque<usize>) -> Vec<u32> {
        self.stays[number] = false;
        let mut back: Vec<(u32, u32)> = self.chosen[number].tets.iter().map(|&tet| (tet, self.bodies[number])).collect();
        for place in self.starts[number]..self.starts[number + 1] {
            match self.neighbour(&self.sides[place]) {
                Some(other) => waiting.push_back(other),
                None => back.extend(self.flat_on(&self.sides[place]).and_then(|flat| self.flat.remove(&flat).map(|tag| (flat, tag)))),
            }
            if let Some((cell, own)) = self.sides[place].pyramid.take() {
                back.extend(own.map(|tet| (tet, cell.tag)));
            }
        }
        back.iter().for_each(|&(tet, tag)| self.volume.tets.set_tag(tet, tag));
        back.iter().for_each(|&(tet, _)| self.wall_in(tet));
        back.into_iter().map(|own| own.0).collect()
    }

    /// The element that holds a flat tetrahedron in its place, if elements do. Nothing makes that better as long as they are there.
    fn holds_flat(&self, tet: u32) -> Option<usize> {
        let tets = &self.volume.tets;
        if tets.is_empty_slot(tet) || tets.tag(tet) == GONE {
            return None;
        }
        let corners = tets.corners(tet);
        if !corners.iter().all(|&node| self.is_held(node)) || optimise::quality(corners.map(|node| steps(tets.node(node)))) >= FLAT {
            return None;
        }
        let mut own: Vec<u32> = corners.iter().filter_map(|&node| self.at.get(node as usize)).flatten().copied().filter(|&one| self.stays[one as usize]).collect();
        own.sort_unstable();
        // One that has two of the corners has an edge.
        let shared = own.chunk_by(|one, other| one == other).map(|same| (same.len(), same[0])).filter(|&(count, _)| count >= 2);
        shared.max_by_key(|&(count, number)| (count, std::cmp::Reverse(number))).map(|own| own.1 as usize)
    }

    /// Of two that are beside each other often one is enough, so the other one gets another chance. `failed` has how often each stands in the way.
    fn first_to_go(&self, failed: BTreeMap<usize, usize>) -> Vec<usize> {
        let mut order: Vec<(usize, usize)> = failed.into_iter().collect();
        // Wedges before hexahedra, and then those that do it most often, and the worst
        order.sort_by(|&(one, sides), &(other, others)| {
            let [first, second] = [&self.chosen[one], &self.chosen[other]];
            first.nodes.len().cmp(&second.nodes.len()).then(others.cmp(&sides)).then(first.quality.total_cmp(&second.quality)).then(one.cmp(&other))
        });
        let mut touched: BTreeSet<u32> = BTreeSet::new();
        let mut gone = Vec::new();
        for (number, _) in order {
            let nodes = &self.chosen[number].nodes;
            if nodes.iter().filter(|&node| touched.contains(node)).count() < 2 {
                touched.extend(nodes.iter().copied());
                gone.push(number);
            }
        }
        gone
    }

    /// Puts a pyramid on a side if it needs one. Says whether there was room.
    fn open(&mut self, place: usize) -> bool {
        let side = &self.sides[place];
        if side.pyramid.is_some() || !self.stays[side.owner] || self.neighbour(side).is_some() {
            return true;
        }
        let (diagonal, behind) = self.behind(side);
        if self.volume.tets.near(behind[0].0, behind[0].1) == NONE {
            return true;
        }
        let quad = turned(side.nodes, diagonal);
        self.sides[place].pyramid = tops::open(&mut self.volume.tets, quad, behind, &self.kept);
        self.sides[place].pyramid.is_some()
    }

    /// Puts pyramids on all sides that need one, or gives the elements beside which there is no room, with the number of such sides.
    fn pyramids(&mut self) -> Result<(), BTreeMap<usize, usize>> {
        let before = self.volume.tets.clone();
        let mut failed: BTreeMap<usize, usize> = BTreeMap::new();
        for place in 0..self.sides.len() {
            if !self.open(place) {
                *failed.entry(self.sides[place].owner).or_default() += 1;
            }
        }
        if failed.is_empty() {
            return Ok(());
        }
        self.volume.tets = before;
        self.sides.iter_mut().for_each(|side| side.pyramid = None);
        Err(failed)
    }

    /// Elements that hold flat ones of these tetrahedra give way, some of them, and those tetrahedra stay in the list with what came back. The sides across from theirs need
    /// pyramids now.
    fn free(&mut self, tets: &mut Vec<u32>, waiting: &mut VecDeque<usize>) {
        let mut failed: BTreeMap<usize, usize> = BTreeMap::new();
        tets.retain(|&tet| {
            let number = self.holds_flat(tet);
            number.into_iter().for_each(|number| *failed.entry(number).or_default() += 1);
            number.is_some()
        });
        for number in self.first_to_go(failed) {
            tets.extend(self.give_way(number, waiting));
        }
    }

    /// Improves the tetrahedra between the elements.
    fn ease(&mut self) {
        self.volume.held = (0..self.volume.tets.nodes().len() as u32).map(|node| self.is_held(node)).collect();
        optimise::optimise(&mut self.volume, Goals { angle: EASE, rounds: [3, 0] });
    }

    /// Puts a pyramid on each side that has tetrahedra behind it. Elements without room for theirs give way.
    fn settle(&mut self, rounds: usize) {
        let mut waiting: VecDeque<usize> = VecDeque::new();
        let mut patience = rounds;
        // From the start each time, without the elements that stood in the way the most
        for _ in 0..rounds {
            // On a flat tetrahedron no pyramid goes.
            let mut flat: Vec<u32>;
            loop {
                self.ease();
                flat = self.volume.tets.all().collect();
                self.free(&mut flat, &mut waiting);
                if flat.is_empty() || patience == 0 {
                    break;
                }
                patience -= 1;
            }
            while !flat.is_empty() {
                self.free(&mut flat, &mut waiting);
            }
            let Err(failed) = self.pyramids() else { return };
            for number in self.first_to_go(failed) {
                self.give_way(number, &mut waiting);
            }
        }
        // One after another, which ends sooner. What is beside an element that gives way has its turn later.
        self.one_by_one((0..self.sides.len()).collect(), self.volume.tets.all().collect());
    }

    /// Puts pyramids on these sides, and lets elements that hold flat ones of these tetrahedra give way, until there is room for all.
    fn one_by_one(&mut self, mut waiting: VecDeque<usize>, mut fresh: Vec<u32>) {
        while !waiting.is_empty() || !fresh.is_empty() {
            while let Some(place) = waiting.pop_front() {
                if !self.open(place) {
                    fresh.extend(self.give_way(self.sides[place].owner, &mut waiting));
                }
            }
            self.free(&mut fresh, &mut waiting);
        }
    }
}

/// The elements among the tetrahedra of a volume, with pyramids where they need them. Those without room have given way.
pub(crate) fn make(volume: Volume, quads: &Quads, chosen: Vec<Found>, flat: &BTreeSet<u32>, rounds: usize) -> Room {
    let mut room = Room::new(volume, quads, chosen, flat);
    room.take_out();
    room.settle(rounds);
    room
}

impl Room {
    /// Lets elements give way beside places where tetrahedra are flat in the end, of which each has the corners. Says whether there were any.
    pub fn relieve(&mut self, flat: &[[Point; 4]]) -> bool {
        let key = |point: Point| [point.x(), point.y(), point.z()];
        let mut wanted: BTreeMap<[i64; 3], u32> = flat.iter().flatten().map(|&point| (key(point), NONE)).collect();
        for (node, &point) in self.volume.tets.nodes().iter().enumerate() {
            if let Some(number) = wanted.get_mut(&key(point)) {
                *number = node as u32;
            }
        }
        // The elements at each corner, also by the tops of their pyramids
        let mut by_top: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
        for side in self.sides.iter().filter(|side| self.stays[side.owner]) {
            if let Some((cell, _)) = &side.pyramid {
                by_top.entry(cell.nodes[4]).or_default().push(side.owner);
            }
        }
        let mut failed: BTreeMap<usize, usize> = BTreeMap::new();
        for corners in flat {
            let mut counts: BTreeMap<usize, usize> = BTreeMap::new();
            for node in corners.iter().map(|&point| wanted[&key(point)]).filter(|&node| node != NONE) {
                let at = self.at.get(node as usize).into_iter().flatten().map(|&one| one as usize).filter(|&one| self.stays[one]);
                let mut own: Vec<usize> = at.chain(by_top.get(&node).into_iter().flatten().copied()).collect();
                own.sort_unstable();
                own.dedup();
                own.into_iter().for_each(|one| *counts.entry(one).or_default() += 1);
            }
            // One that has two of the corners has an edge.
            if let Some((&one, _)) = counts.iter().filter(|own| *own.1 >= 2).max_by_key(|&(&one, &count)| (count, std::cmp::Reverse(one))) {
                *failed.entry(one).or_default() += 1;
            }
        }
        if failed.is_empty() {
            return false;
        }
        let mut waiting = VecDeque::new();
        let mut fresh = Vec::new();
        for one in self.first_to_go(failed) {
            fresh.extend(self.give_way(one, &mut waiting));
        }
        self.one_by_one(waiting, fresh);
        true
    }

    /// The volume with the elements in the place of their tetrahedra, and the numbers of hexahedra, wedges and pyramids
    pub fn result(&self) -> (Volume, [usize; 3]) {
        let mut volume = self.volume.clone();
        let mut halves_on_skin: BTreeMap<[u32; 3], [u32; 4]> = BTreeMap::new();
        for side in self.sides.iter().filter(|side| self.stays[side.owner]) {
            // Between two bodies the triangles are here, and not behind a flat tetrahedron.
            let own = halves(side.nodes, side.diagonal).into_iter().zip(side.is_skin).filter(|own| own.1).map(|own| own.0);
            let (diagonal, _) = self.behind(side);
            let other = halves(side.nodes, diagonal).into_iter().filter(|half| diagonal != side.diagonal && self.skin.contains(half));
            halves_on_skin.extend(own.chain(other).map(|half| (half, side.nodes)));
        }
        let all = self.chosen.iter().zip(&self.stays).zip(&self.bodies).filter(|((_, stays), _)| **stays);
        let mut cells: Vec<Cell> = all.map(|((one, _), &tag)| Cell { tag, nodes: one.nodes.clone() }).collect();
        let count = |nodes: usize| cells.iter().filter(|cell| cell.nodes.len() == nodes).count();
        let [hexahedra, wedges] = [count(8), count(6)];
        cells.extend(self.sides.iter().filter_map(|side| side.pyramid.as_ref()).map(|own| own.0.clone()));
        let counts = [hexahedra, wedges, cells.len() - hexahedra - wedges];

        let mut made: BTreeSet<[u32; 4]> = BTreeSet::new();
        let mut on_skin: Vec<Quad> = Vec::new();
        volume.skin.triangles.retain(|triangle| {
            let Some(&nodes) = halves_on_skin.get(&sorted(triangle.nodes)) else { return true };
            if made.insert(sorted(nodes)) {
                // It turns like the triangle that is half of it.
                let k = nodes.iter().position(|&node| node == triangle.nodes[0]).expect("a corner of its own");
                let next = triangle.nodes[1];
                let is_along = nodes[(k + 1) % 4] == next || (nodes[(k + 2) % 4] == next && nodes[(k + 3) % 4] == triangle.nodes[2]);
                let [a, b, c, d] = nodes;
                on_skin.push(Quad { nodes: if is_along { nodes } else { [d, c, b, a] }, face: triangle.face });
            }
            false
        });
        volume.skin.quads.extend(on_skin);
        volume.skin.pairs.retain(|&pair| !made.contains(&sorted(pair)));
        volume.take_out(cells);
        (volume, counts)
    }
}
