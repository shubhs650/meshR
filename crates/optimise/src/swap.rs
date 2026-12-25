//! Flips

use mesh_tet::{EDGES, LARGEST_RING, Tets, best_fill};

use crate::Work;

impl Work<'_> {
    /// Replaces the element along with some neighbours by better ones, if a flip at one of its edges or faces does that.
    pub(crate) fn swap(&mut self, tet: u32) -> bool {
        let corners = self.tets.corners(tet);
        let mut best_gain: f64 = 0.0;
        let mut old: Vec<u32> = Vec::new();
        let mut new: Vec<[u32; 4]> = Vec::new();
        let mut triangles = Vec::new();
        for [i, j, _, _] in EDGES {
            let (a, b) = (corners[i], corners[j]);
            if !self.tets.ring(tet, a, b, &mut self.ring) || self.ring.nodes.len() > LARGEST_RING {
                continue;
            }
            let worst = self.worst_of(&self.ring.tets);
            let enough = worst + best_gain.max(self.step(worst, 1e-3));
            let nodes = &self.ring.nodes;
            let rate = |i: usize, j: usize, k: usize| {
                let [over, under] = Tets::over_and_under(a, b, [i, j, k].map(|place| nodes[place]));
                let one = self.quality_of(over);
                if one <= enough {
                    return None;
                }
                let quality = one.min(self.quality_of(under));
                if quality > enough { Some(quality) } else { None }
            };
            let least = best_fill(nodes.len(), f64::INFINITY, rate, f64::min, |one, other| one > other, &mut triangles);
            if let Some(least) = least {
                best_gain = least - worst;
                old.clone_from(&self.ring.tets);
                new = triangles.iter().flat_map(|places| Tets::over_and_under(a, b, places.map(|k| nodes[k]))).collect();
            }
        }
        for corner in 0..4 {
            if self.tets.is_shut(tet, corner) {
                continue;
            }
            let Some((pair, three)) = self.tets.three_for_two(tet, corner) else { continue };
            let worst = self.worst_of(&pair);
            let gain = three.iter().fold(f64::INFINITY, |least, &tet| least.min(self.quality_of(tet))) - worst;
            if gain > best_gain.max(self.step(worst, 1e-3)) {
                best_gain = gain;
                old = pair.to_vec();
                new = three.to_vec();
            }
        }
        // What is chosen by rounded numbers has to hold for exact ones.
        if new.is_empty() || !new.iter().all(|&tet| self.tets.is_positive(tet)) || !self.tets.replace(&old, &new) {
            return false;
        }
        for tet in new {
            self.note_change(tet);
        }
        true
    }

    fn worst_of(&self, tets: &[u32]) -> f64 {
        tets.iter().fold(f64::INFINITY, |least, &tet| least.min(self.quality_of(self.tets.corners(tet))))
    }
}
