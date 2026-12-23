//! Changes to a few tetrahedra that leave the space they fill as it is.

use crate::tets::{NONE, Ring, Tets};

/// The largest ring that is filled anew. A ring of n has 2(n - 2) new tetrahedra, and most larger ones aren't worth it.
pub const LARGEST_RING: usize = 10;

/// The best way to cut a polygon of `count` corners into triangles. `rate` gives the cost of a triangle of the corners
/// i < j < k, whose side from i to k is a diagonal of the polygon unless it is (0, count - 1), or none if it isn't
/// allowed. `join` adds costs up, and `is_less` compares them.
pub fn best_fill<S: Copy>(
    count: usize,
    nothing: S,
    mut rate: impl FnMut(usize, usize, usize) -> Option<S>,
    join: impl Fn(S, S) -> S,
    is_less: impl Fn(S, S) -> bool,
    triangles: &mut Vec<[usize; 3]>,
) -> Option<S> {
    assert!((3..=LARGEST_RING).contains(&count));
    // For the part from corner i to corner k: its cost and the corner that the triangle on its chord has
    let mut best: [[Option<(S, usize)>; LARGEST_RING]; LARGEST_RING] = [[None; LARGEST_RING]; LARGEST_RING];
    for i in 0..count - 1 {
        best[i][i + 1] = Some((nothing, 0));
    }
    for width in 2..count {
        for i in 0..count - width {
            let k = i + width;
            for j in i + 1..k {
                let (Some((one, _)), Some((two, _))) = (best[i][j], best[j][k]) else { continue };
                let Some(cost) = rate(i, j, k) else { continue };
                let cost = join(cost, join(one, two));
                if best[i][k].is_none_or(|(least, _)| is_less(cost, least)) {
                    best[i][k] = Some((cost, j));
                }
            }
        }
    }
    let (cost, _) = best[0][count - 1]?;
    triangles.clear();
    let mut open = vec![(0, count - 1)];
    while let Some((i, k)) = open.pop() {
        if k > i + 1 {
            let (_, j) = best[i][k].expect("the best has parts");
            triangles.push([i, j, k]);
            open.push((i, j));
            open.push((j, k));
        }
    }
    Some(cost)
}

impl Tets {
    /// The two tetrahedra that fill the space over and under a triangle of the ring's nodes, towards the edge's ends.
    #[inline]
    pub fn over_and_under(a: u32, b: u32, [x, y, z]: [u32; 3]) -> [[u32; 4]; 2] {
        [[x, y, z, b], [y, x, z, a]]
    }

    #[inline]
    pub fn is_positive(&self, [a, b, c, d]: [u32; 4]) -> bool {
        self.sign(a, b, c, d) > 0
    }

    /// Replaces the ring around the edge by the triangles, given as places in the ring.
    pub fn refill(&mut self, a: u32, b: u32, ring: &Ring, triangles: &[[usize; 3]]) -> bool {
        let new: Vec<[u32; 4]> =
            triangles.iter().flat_map(|places| Tets::over_and_under(a, b, places.map(|k| ring.nodes[k]))).collect();
        self.replace(&ring.tets, &new)
    }

    /// The three tetrahedra around a new edge through the face across from the corner. None if the face is shut, or if the
    /// edge would pass beside it.
    pub fn three_for_two(&self, tet: u32, corner: usize) -> Option<([u32; 2], [[u32; 4]; 3])> {
        if self.is_shut(tet, corner) {
            return None;
        }
        let near = self.near(tet, corner);
        let top = self.corners(tet)[corner];
        let bottom = self.corners(near / 4)[(near % 4) as usize];
        debug_assert!(near != NONE);
        let [a, b, c] = self.face(tet, corner);
        let new = [[a, b, bottom, top], [b, c, bottom, top], [c, a, bottom, top]];
        if new.iter().all(|&tet| self.is_positive(tet)) { Some(([tet, near / 4], new)) } else { None }
    }
}
