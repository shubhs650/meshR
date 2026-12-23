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
        let mut best = old + old.clamp(1e-3, 0.05);
        let mut found = None;
        for [i, j, _, _] in EDGES {
            let (a, b) = (corners[i], corners[j]);
            if !self.tets.ring(tet, a, b, &mut self.ring) {
                continue;
            }
            let (from, to) = (self.place(a), self.place(b));
            let sum = self.ring.nodes.iter().fold([0.0; 3], |sum, &node| add(sum, self.place(node)));
            let middle = scale(sum, 1.0 / self.ring.nodes.len() as f64);
            // The new node sees all of the border from the edge that goes, and from places close to it.
            for part in [0.2, 0.4, 0.6, 0.8, 1.0] {
                let Some((_, place)) = self.on_grid(between(between(from, to, 0.5), middle, part)) else { continue };
                let least = self.each_side().fold(f64::INFINITY, |least, [u, v]| {
                    let [u, v] = [self.place(u), self.place(v)];
                    least.min(crate::quality([from, u, v, place])).min(crate::quality([to, v, u, place]))
                });
                if least > best {
                    best = least;
                    found = Some((a, b, place));
                }
            }
        }
        let Some((a, b, place)) = found else { return false };
        let Some((point, _)) = self.on_grid(place) else { return false };
        self.tets.ring(tet, a, b, &mut self.ring);
        let node = self.tets.add_node(point);
        let new: Vec<[u32; 4]> = self.each_side().flat_map(|[u, v]| [[a, u, v, node], [b, v, u, node]]).collect();
        // What is chosen by rounded numbers has to hold for exact ones.
        if !new.iter().all(|&tet| self.tets.is_positive(tet)) || !self.tets.replace(&self.ring.tets, &new) {
            self.tets.drop_last_node();
            return false;
        }
        self.changed.push(self.round);
        for tet in new {
            self.note_change(tet);
        }
        self.smooth(node);
        true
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

    /// The pairs of nodes that follow each other in the ring
    fn each_side(&self) -> impl Iterator<Item = [u32; 2]> + '_ {
        let nodes = &self.ring.nodes;
        (0..nodes.len()).map(|k| [nodes[k], nodes[(k + 1) % nodes.len()]])
    }
}
