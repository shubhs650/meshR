//! Fills small spaces anew

use mesh_tet::NONE;

use crate::Work;

/// A search gives up after so many tetrahedra tried.
const STEPS: u32 = 200;
/// Larger borders have too many ways to be filled.
const LARGEST_BORDER: usize = 40;

/// The same triangle always in the same order, with its smallest node first. Its direction stays.
fn turned([a, b, c]: [u32; 3]) -> [u32; 3] {
    if a < b && a < c {
        [a, b, c]
    } else if b < c {
        [b, c, a]
    } else {
        [c, a, b]
    }
}

/// Looks for tetrahedra on the border's nodes alone that fill the space inside of it.
struct Search<'a, 'b> {
    work: &'a Work<'b>,
    /// All nodes of the border
    nodes: &'a [u32],
    /// The triangles that still need a tetrahedron, counterclockwise seen from the side where it goes
    front: Vec<[u32; 3]>,
    new: Vec<[u32; 4]>,
    /// All tetrahedra have to be better than this.
    least: f64,
    steps: u32,
    budget: u64,
}

impl Search<'_, '_> {
    /// The faces of a tetrahedron on `[a, b, c]` apart from that one, seen from its inside
    fn sides([a, b, c, d]: [u32; 4]) -> [[u32; 3]; 3] {
        [turned([a, d, b]), turned([b, d, c]), turned([c, d, a])]
    }

    /// Whether the tetrahedron goes there as far as one can tell from its own shape and faces
    fn fits(&self, corners: [u32; 4]) -> bool {
        // If the front has a face from the other side, the tetrahedron would be where another one or the outside is.
        self.work.quality_of(corners) > self.least
            && self.work.tets.is_positive(corners)
            && Self::sides(corners).iter().all(|&[p, q, r]| !self.front.contains(&turned([p, r, q])))
    }

    /// The nodes that can go over the triangle
    fn options(&self, [a, b, c]: [u32; 3], limit: usize) -> Vec<u32> {
        let is_other = |node: &u32| ![a, b, c].contains(node);
        self.nodes.iter().copied().filter(is_other).filter(|&node| self.fits([a, b, c, node])).take(limit).collect()
    }

    /// Fills what the front leaves open. When no triangle is left, each face has a tetrahedron on either side or is on the
    /// border, with the right side to it. So the tetrahedra, all of them positive, cover all inside exactly once.
    fn go_on(&mut self) -> bool {
        // The triangle with the fewest ways to go on
        let mut best: Option<(usize, Vec<u32>)> = None;
        for place in 0..self.front.len() {
            let most = best.as_ref().map_or(usize::MAX, |(_, nodes)| nodes.len());
            let nodes = self.options(self.front[place], most);
            if nodes.len() < most {
                let is_stuck = nodes.is_empty();
                best = Some((place, nodes));
                if is_stuck {
                    return false;
                }
            }
        }
        let Some((place, nodes)) = best else { return true };
        self.budget = self.budget.saturating_sub((self.front.len() * self.nodes.len()) as u64);
        let [a, b, c] = self.front[place];
        for node in nodes {
            if self.steps == 0 || self.budget == 0 {
                return false;
            }
            self.steps -= 1;
            let before = self.front.clone();
            self.front.swap_remove(place);
            for side in Self::sides([a, b, c, node]) {
                match self.front.iter().position(|&face| face == side) {
                    Some(same) => {
                        self.front.swap_remove(same);
                    }
                    None => self.front.push(turned([side[0], side[2], side[1]])),
                }
            }
            self.new.push([a, b, c, node]);
            if self.go_on() {
                return true;
            }
            self.new.pop();
            self.front = before;
        }
        false
    }
}

impl Work<'_> {
    /// Fills the space around one of the element's inner nodes anew and without the node, if this makes the worst there better.
    pub(crate) fn refill_without_node(&mut self, tet: u32) -> bool {
        let first_inside = self.first_inside;
        for node in self.tets.corners(tet).into_iter().filter(|&node| node >= first_inside) {
            self.look_around(node);
            let mut space = self.star.clone();
            if self.refill_space(&space, node) {
                return true;
            }
            self.enlarge(&mut space);
            if self.refill_space(&space, node) {
                return true;
            }
        }
        false
    }

    /// The same for the space around the element
    pub(crate) fn refill(&mut self, tet: u32) -> bool {
        let mut space = vec![tet];
        for _ in 0..2 {
            self.enlarge(&mut space);
            if self.refill_space(&space, NONE) {
                return true;
            }
        }
        false
    }

    /// Adds the neighbours of the space that no wall keeps away.
    fn enlarge(&self, space: &mut Vec<u32>) {
        for place in 0..space.len() {
            for corner in 0..4 {
                let tet = space[place];
                let next = self.tets.near(tet, corner) / 4;
                if !self.tets.is_shut(tet, corner) && !space.contains(&next) && !self.has_wall_to(next, space) {
                    space.push(next);
                }
            }
        }
    }

    /// Whether there is a wall between the tetrahedron and the space. Walls stay, so they can only be on a border.
    fn has_wall_to(&self, tet: u32, space: &[u32]) -> bool {
        (0..4).any(|corner| self.tets.is_wall(tet, corner) && space.contains(&(self.tets.near(tet, corner) / 4)))
    }

    /// Fills the space with tetrahedra on the nodes of its border, the best that a short search finds, if all are better than
    /// the worst one there now.
    fn refill_space(&mut self, space: &[u32], without: u32) -> bool {
        let mut front = Vec::new();
        for &tet in space {
            for corner in 0..4 {
                if self.tets.is_shut(tet, corner) || !space.contains(&(self.tets.near(tet, corner) / 4)) {
                    front.push(turned(self.tets.face(tet, corner)));
                }
            }
        }
        let mut nodes: Vec<u32> = front.iter().flatten().copied().collect();
        nodes.sort_unstable();
        nodes.dedup();
        // Other nodes inside would be lost.
        let is_kept = |node: &u32| *node == without || nodes.binary_search(node).is_ok();
        let has_all = space.iter().all(|&tet| self.tets.corners(tet).iter().all(is_kept));
        if self.budget == 0 || front.len() > LARGEST_BORDER || !has_all || nodes.binary_search(&without).is_ok() {
            return false;
        }
        let worst = space.iter().fold(f64::INFINITY, |worst, &tet| worst.min(self.quality_of(self.tets.corners(tet))));
        let mut least = worst + self.gain;
        let mut best = Vec::new();
        let mut budget = self.budget;
        // The first way is seldom the best one.
        loop {
            let mut search = Search { work: self, nodes: &nodes, front: front.clone(), new: Vec::new(), least, steps: STEPS, budget };
            let is_filled = search.go_on();
            budget = search.budget;
            let new = std::mem::take(&mut search.new);
            if !is_filled {
                break;
            }
            best = new;
            least = self.gain + best.iter().fold(f64::INFINITY, |least, &tet| least.min(self.quality_of(tet)));
        }
        self.budget = budget;
        if best.is_empty() {
            return false;
        }
        if !self.tets.replace(space, &best) {
            return false;
        }
        for tet in best {
            self.note_change(tet);
        }
        true
    }
}
