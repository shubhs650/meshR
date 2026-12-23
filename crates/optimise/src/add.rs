//! Nodes that come and go inside, where nothing else helps

use geom_api::vector::{add, between, scale};
use mesh_tet::EDGES;

use crate::Work;

impl Work<'_> {
    /// Takes away one of the element's edges and fills the space around it with elements at a new node.
    pub(crate) fn add_node(&mut self, tet: u32) -> bool {
        let corners = self.tets.corners(tet);
        // This makes more elements, so it has to be worth it: twice as good, or 3 degrees better.
        let old = self.quality_of(corners);
        let mut best = (old + old.clamp(1e-3, 0.05), None);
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
        self.changed.push(self.round);
        let new: Vec<[u32; 4]> =
            (0..self.ring.nodes.len()).map(|k| self.side(k)).flat_map(|[u, v]| [[a, u, v, node], [b, v, u, node]]).collect();
        let fits = self.tets.replace(&self.ring.tets, &new);
        assert!(fits, "the ring's border is that of the new ones");
        for tet in new {
            self.note_change(tet);
        }
        true
    }

    /// Two nodes that follow each other in the ring
    fn side(&self, k: usize) -> [u32; 2] {
        let nodes = &self.ring.nodes;
        [nodes[k], nodes[(k + 1) % nodes.len()]]
    }

    /// Takes a node of the element away by moving it onto one of the others, if this makes the worst element around it better.
    pub(crate) fn drop_node(&mut self, tet: u32) -> bool {
        let corners = self.tets.corners(tet);
        let mut best_gain = 0.01;
        let mut found = None;
        let first_inside = self.first_inside;
        for node in corners.into_iter().filter(|&node| node >= first_inside) {
            let worst = self.look_around(node);
            for onto in corners.into_iter().filter(|&onto| onto != node) {
                let place = self.place(onto);
                let mut least = f64::INFINITY;
                for (&tet, &[a, b, c]) in self.star.iter().zip(&self.places) {
                    if self.tets.place_of(tet, onto).is_none() {
                        least = least.min(crate::quality([a, b, c, place]));
                        if least <= worst + best_gain {
                            break;
                        }
                    }
                }
                if least > worst + best_gain && least.is_finite() {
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
