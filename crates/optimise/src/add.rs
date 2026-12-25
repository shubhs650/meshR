//! Nodes that come and go inside, where nothing else helps

use geom_api::vector::{Vector, add, between, scale};
use mesh_tet::EDGES;

use crate::Work;

/// How many elements `dig_node` takes away at the most
const DEPTH: usize = 60;
/// What it makes has to be this part as good as the goal. In thin places nothing is, and more nodes there gain little.
const WORTH: f64 = 0.25;
/// The checker refuses an element that is a little worse than this, so in place of one anything ten times as good will do.
const FLAT: f64 = 1e-5;
/// It surely refuses one below half of this, so that would be no use.
const LEAST: f64 = 2e-6;

/// How good the elements at a new node have to be. They are more than before, so it has to be worth it: twice as good, or 3 degrees better.
fn worth(old: f64, takes_little: bool) -> f64 {
    if old >= FLAT { old + old.clamp(1e-3, 0.05) } else if takes_little { (10.0 * old).max(LEAST) } else { 10.0 * FLAT }
}

impl Work<'_> {
    /// Takes away one of the element's edges and fills the space around it with elements at a new node.
    pub(crate) fn add_node(&mut self, tet: u32) -> bool {
        let corners = self.tets.corners(tet);
        let mut best = (worth(self.quality_of(corners), self.takes_little), None);
        for [i, j, _, _] in EDGES {
            let (a, b) = (corners[i], corners[j]);
            if !self.tets.ring(tet, a, b, &mut self.ring) {
                continue;
            }
            let (from, to) = (self.place(a), self.place(b));
            self.places.clear();
            for k in 0..self.ring.nodes.len() {
                let [u, v] = self.side(k).map(|node| self.place(node));
                self.places.extend([[from, u, v], [to, v, u]]);
            }
            let sum = self.places.iter().flatten().fold([0.0; 3], |sum, &place| add(sum, place));
            let middle = scale(sum, 1.0 / (3 * self.places.len()) as f64);
            // The new node sees all of the border from the edge that goes, and from places close to it.
            let mut start = (0.0, None);
            for part in [0.1, 0.2, 0.4, 0.6, 0.8, 1.0] {
                let Some((point, place)) = self.on_grid(between(between(from, to, 0.5), middle, part)) else { continue };
                if let Some(quality) = self.quality_at(point, place, start.0) {
                    start = (quality, Some((point, place)));
                }
            }
            let (quality, Some((point, place))) = start else { continue };
            let (point, quality) = self.climb(place, quality).unwrap_or((point, quality));
            if quality > best.0 {
                best = (quality, Some((a, b, point)));
            }
        }
        let Some((a, b, point)) = best.1 else { return false };
        self.tets.ring(tet, a, b, &mut self.ring);
        let node = self.tets.add_node(point);
        self.changed.push(self.clock);
        let new: Vec<[u32; 4]> =
            (0..self.ring.nodes.len()).map(|k| self.side(k)).flat_map(|[u, v]| [[a, u, v, node], [b, v, u, node]]).collect();
        let fits = self.tets.replace(&self.ring.tets, &new);
        assert!(fits, "the ring's border is that of the new ones");
        for tet in new {
            self.note_change(tet);
        }
        true
    }

    /// Puts a node into the element, or into the middle of what is around it, and takes away what doesn't look well from there: again and again the
    /// neighbour behind the worst face, for as long as there is one. The best of all these spaces is filled from the node.
    pub(crate) fn dig_node(&mut self, tet: u32) -> bool {
        let old = self.quality_of(self.tets.corners(tet));
        let mut best = (if old < FLAT { worth(old, self.takes_little) } else { worth(old, false).max(WORTH * self.goal) }, None);
        let mut around = vec![tet];
        for _ in 0..2 {
            let nodes: Vec<Vector> = around.iter().flat_map(|&tet| self.tets.corners(tet)).map(|node| self.place(node)).collect();
            let sum = nodes.iter().fold([0.0; 3], |sum, &place| add(sum, place));
            self.enlarge(&mut around);
            let Some((mut point, mut place)) = self.on_grid(scale(sum, 1.0 / nodes.len() as f64)) else { continue };
            let mut space = vec![tet];
            for _ in 0..DEPTH {
                let border = self.border(&space);
                if self.digs < border.len() as u64 {
                    return false;
                }
                self.digs -= border.len() as u64;
                let quality_of = |&(tet, corner): &(u32, usize)| {
                    let [a, b, c] = self.seen(tet, corner);
                    crate::quality([a, b, c, place])
                };
                let worst = border.iter().map(|face| (quality_of(face), *face)).min_by(|a, b| a.0.total_cmp(&b.0));
                let Some((quality, (tet, corner))) = worst else { break };
                if quality > 0.0 {
                    self.places = border.iter().map(|&(tet, corner)| self.seen(tet, corner)).collect();
                    // From where it is best, the next face to go is another one.
                    let now = self.quality_at(point, place, 0.0).map(|quality| self.climb(place, quality).unwrap_or((point, quality)));
                    if let Some((there, quality)) = now {
                        (point, place) = (there, [there.x() as f64, there.y() as f64, there.z() as f64]);
                        if quality > best.0 {
                            best = (quality, Some((space.clone(), point)));
                        }
                        if quality >= self.goal {
                            break;
                        }
                    }
                }
                let next = self.tets.near(tet, corner) / 4;
                if self.tets.is_shut(tet, corner) || self.has_wall_to(next, &space) {
                    break;
                }
                space.push(next);
            }
        }
        let Some((space, point)) = best.1 else { return false };
        let faces: Vec<[u32; 3]> = self.border(&space).into_iter().map(|(tet, corner)| self.tets.face(tet, corner)).collect();
        let node = self.tets.add_node(point);
        self.changed.push(self.clock);
        let new: Vec<[u32; 4]> = faces.into_iter().map(|[a, b, c]| [a, b, c, node]).collect();
        if !new.iter().all(|&tet| self.tets.is_positive(tet)) || !self.tets.replace(&space, &new) {
            self.tets.drop_last_node();
            self.changed.pop();
            return false;
        }
        for tet in new {
            self.note_change(tet);
        }
        true
    }

    /// The faces of a space, each with an element inside and the corner across from it
    fn border(&self, space: &[u32]) -> Vec<(u32, usize)> {
        let is_open = |&(tet, corner): &(u32, usize)| self.tets.is_shut(tet, corner) || !space.contains(&(self.tets.near(tet, corner) / 4));
        space.iter().flat_map(|&tet| (0..4).map(move |corner| (tet, corner))).filter(is_open).collect()
    }

    fn seen(&self, tet: u32, corner: usize) -> [Vector; 3] {
        self.tets.face(tet, corner).map(|node| self.place(node))
    }

    /// Two nodes that follow each other in the ring
    fn side(&self, k: usize) -> [u32; 2] {
        let nodes = &self.ring.nodes;
        [nodes[k], nodes[(k + 1) % nodes.len()]]
    }

    /// Takes a node of the element away by moving it onto one of the others, if this makes the worst element around it better.
    pub(crate) fn drop_node(&mut self, tet: u32) -> bool {
        let corners = self.tets.corners(tet);
        let mut best_gain: f64 = 0.0;
        let mut found = None;
        let first_inside = self.first_inside;
        for node in corners.into_iter().filter(|&node| node >= first_inside) {
            let worst = self.look_around(node);
            let least_gain = self.step(worst, 0.01);
            for onto in corners.into_iter().filter(|&onto| onto != node) {
                let place = self.place(onto);
                let mut least = f64::INFINITY;
                for (&tet, &[a, b, c]) in self.star.iter().zip(&self.places) {
                    if self.tets.place_of(tet, onto).is_none() {
                        least = least.min(crate::quality([a, b, c, place]));
                        if least <= worst + best_gain.max(least_gain) {
                            break;
                        }
                    }
                }
                if least > worst + best_gain.max(least_gain) && least.is_finite() {
                    best_gain = least - worst;
                    found = Some((node, onto));
                }
            }
        }
        let Some((node, onto)) = found else { return false };
        self.look_around(node);
        let new: Vec<[u32; 4]> = self
            .star
            .iter()
            .filter(|&&tet| self.tets.place_of(tet, onto).is_none())
            .map(|&tet| self.tets.corners(tet).map(|corner| if corner == node { onto } else { corner }))
            .collect();
        // What is chosen by rounded numbers has to hold for exact ones.
        if !new.iter().all(|&tet| self.tets.is_positive(tet)) || !self.tets.replace(&self.star, &new) {
            return false;
        }
        for tet in new {
            self.note_change(tet);
        }
        true
    }
}
