//! Which elements to take of those that were found

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use mesh_tet::Volume;

use crate::find::Found;
use crate::quads::{NONE, Quads, key, sorted};

/// What the elements taken so far have
#[derive(Default)]
struct Taken {
    /// Quadrilaterals with a flat tetrahedron on them, which has both diagonals. It goes if an element beside it is taken.
    flat: BTreeSet<u32>,
    tets: Vec<bool>,
    /// The quadrilateral that a triangle is half of, or none if it is a side by itself
    halves: HashMap<[u32; 3], Option<u32>>,
    sides: HashSet<u64>,
    /// The quadrilateral that has an edge as a diagonal
    diagonals: HashMap<u64, u32>,
}

/// The triangles that a diagonal makes of a quadrilateral
pub(crate) fn halves([a, b, c, d]: [u32; 4], diagonal: [u32; 2]) -> [[u32; 3]; 2] {
    if diagonal[0] == a || diagonal[1] == a { [sorted([a, b, c]), sorted([a, c, d])] } else { [sorted([b, c, d]), sorted([b, d, a])] }
}

/// The three edges at the first corner are sides, and so on around both ends.
fn sides_of(found: &Found) -> Vec<[u32; 2]> {
    let half = found.nodes.len() / 2;
    let at = |k: usize| found.nodes[k];
    (0..half).flat_map(|k| [[at(k), at((k + 1) % half)], [at(half + k), at(half + (k + 1) % half)], [at(k), at(half + k)]]).collect()
}

impl Taken {
    /// The sides of an element with the diagonals that go with it
    fn cut<'a>(&'a self, quads: &'a Quads, found: &'a Found) -> impl Iterator<Item = (u32, [u32; 4], [u32; 2])> + 'a {
        found.quads.iter().flat_map(move |&(quad, diagonal)| {
            let nodes = quads.all[quad as usize].nodes;
            let other = self.flat.contains(&quad).then(|| other_diagonal(nodes, diagonal));
            [Some(diagonal), other].into_iter().flatten().map(move |diagonal| (quad, nodes, diagonal))
        })
    }

    /// Whether an element goes together with those that were taken
    fn fits(&self, quads: &Quads, found: &Found) -> bool {
        if found.tets.iter().any(|&tet| self.tets[tet as usize]) || sides_of(found).iter().any(|&[a, b]| self.diagonals.contains_key(&key(a, b))) {
            return false;
        }
        let is_whole = self.cut(quads, found).all(|(quad, nodes, diagonal)| {
            let edge = key(diagonal[0], diagonal[1]);
            !self.sides.contains(&edge) && self.diagonals.get(&edge).is_none_or(|&other| other == quad)
                && halves(nodes, diagonal).iter().all(|half| self.halves.get(half).is_none_or(|&other| other == Some(quad)))
        });
        is_whole && (found.nodes.len() == 8 || ends(found).iter().all(|end| self.halves.get(end).is_none_or(|known| known.is_none())))
    }

    fn take(&mut self, quads: &Quads, found: &Found) {
        found.tets.iter().for_each(|&tet| self.tets[tet as usize] = true);
        self.sides.extend(sides_of(found).into_iter().map(|[a, b]| key(a, b)));
        let cut: Vec<(u32, [u32; 4], [u32; 2])> = self.cut(quads, found).collect();
        for (quad, nodes, diagonal) in cut {
            self.diagonals.insert(key(diagonal[0], diagonal[1]), quad);
            self.halves.extend(halves(nodes, diagonal).map(|half| (half, Some(quad))));
        }
        if found.nodes.len() == 6 {
            self.halves.extend(ends(found).map(|end| (end, None)));
        }
    }
}

fn ends(wedge: &Found) -> [[u32; 3]; 2] {
    let at = |k: usize| wedge.nodes[k];
    [sorted([at(0), at(1), at(2)]), sorted([at(3), at(4), at(5)])]
}

/// Takes the best ones first, hexahedra before wedges, as long as they go together.
pub(crate) fn select(volume: &Volume, quads: &Quads, found: Vec<Found>, kept: &[[u32; 3]]) -> (Vec<Found>, BTreeSet<u32>) {
    let mut order: Vec<([u32; 10], u32)> = found.iter().enumerate().map(|(number, one)| {
        let mut key = [0; 10];
        (key[0], key[1]) = (u32::from(one.nodes.len() == 6), 50 - (one.quality * 50.0) as u32);
        key[2..2 + one.nodes.len()].copy_from_slice(&one.nodes);
        (key, number as u32)
    }).collect();
    order.sort_unstable();
    let mut found: Vec<Option<Found>> = found.into_iter().map(Some).collect();
    let flat = volume.tets.all().filter_map(|tet| quads.known.get(&sorted(volume.tets.corners(tet)))).collect();
    let most = volume.tets.all().last().map_or(0, |tet| tet as usize + 1);
    let mut taken = Taken { flat, tets: vec![false; most], ..Taken::default() };
    taken.halves.extend(kept.iter().map(|&nodes| (sorted(nodes), None)));
    // Quadrilaterals that hexahedra beside the volume have already
    for &[p, q, r, s] in &volume.skin.pairs {
        // Without a number of its own nothing else fits there.
        let quad = quads.known.get(&sorted([p, q, r, s])).unwrap_or(NONE);
        taken.halves.extend([[p, q, r], [p, r, s]].map(|half| (sorted(half), Some(quad))));
        taken.diagonals.insert(key(p, r), quad);
        taken.sides.extend([[p, q], [q, r], [r, s], [s, p]].map(|[a, b]| key(a, b)));
    }
    let skin: BTreeMap<[u32; 3], u32> = volume.skin.triangles.iter().map(|triangle| (sorted(triangle.nodes), triangle.face.number())).collect();
    // A side is on one face as a whole or not at all, also behind a flat tetrahedron. In a sharp corner such a tetrahedron has triangles on two faces.
    let is_clean = |taken: &Taken, found: &Found| found.quads.iter().all(|&(quad, diagonal)| {
        let nodes = quads.all[quad as usize].nodes;
        let faces = |diagonal: [u32; 2]| halves(nodes, diagonal).map(|half| skin.get(&half));
        let [own, other] = faces(diagonal);
        let [first, second] = faces(other_diagonal(nodes, diagonal));
        own == other && (own.is_some() || !taken.flat.contains(&quad) || first == second)
    });
    let mut chosen: Vec<Found> = Vec::new();
    for (_, number) in order {
        let own = &mut found[number as usize];
        if own.as_ref().is_some_and(|one| taken.fits(quads, one) && is_clean(&taken, one)) {
            let one = own.take().expect("it is there");
            taken.take(quads, &one);
            chosen.push(one);
        }
    }
    (chosen, taken.flat)
}

pub(crate) fn other_diagonal([a, b, c, d]: [u32; 4], diagonal: [u32; 2]) -> [u32; 2] {
    if diagonal.contains(&a) { [b, d] } else { [a, c] }
}
