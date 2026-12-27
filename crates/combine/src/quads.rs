//! Pairs of triangles that could be a side of an element

use std::collections::BTreeSet;

use geom_api::vector::Vector;
use mesh_tet::Volume;

use crate::{measure, steps};

/// The least sine of an angle of an element's side: 30 degrees
const LEAST: f64 = 0.5;
/// The least cosine between the normal at a corner and the one in the middle. Opposite corners turn by up to twice that.
const LEVEL: f64 = 0.87;

/// No quadrilateral, or no face
pub(crate) const NONE: u32 = u32::MAX;

pub(crate) struct Quad {
    /// In turn
    pub nodes: [u32; 4],
}

/// Things that are known by some nodes, in the order of these, with the place where those of each first node start
pub(crate) struct Table<const N: usize> {
    starts: Vec<u32>,
    pub all: Vec<([u32; N], u32)>,
}

impl<const N: usize> Table<N> {
    /// Of things that are in order already
    fn new(all: Vec<([u32; N], u32)>, nodes: usize) -> Table<N> {
        let mut starts = vec![0_u32; nodes + 1];
        all.iter().for_each(|(key, _)| starts[key[0] as usize + 1] += 1);
        for node in 0..nodes {
            starts[node + 1] += starts[node];
        }
        Table { starts, all }
    }

    /// Where the first one is that isn't before `key`
    fn place(&self, key: &[u32; N]) -> usize {
        let [from, to] = [0, 1].map(|k| self.starts[key[0] as usize + k] as usize);
        from + self.all[from..to].partition_point(|own| own.0 < *key)
    }

    pub fn get(&self, key: &[u32; N]) -> Option<u32> {
        self.all.get(self.place(key)).filter(|own| own.0 == *key).map(|own| own.1)
    }
}

pub(crate) struct Quads {
    pub all: Vec<Quad>,
    /// By their nodes, in order
    pub known: Table<4>,
    /// By their sides
    by_side: Table<2>,
    /// All triangles, with the number of the geometry's face or none
    pub triangles: Table<3>,
}

pub(crate) fn key(a: u32, b: u32) -> u64 {
    (u64::from(a.min(b)) << 32) | u64::from(a.max(b))
}

pub(crate) fn sorted<const N: usize>(mut nodes: [u32; N]) -> [u32; N] {
    nodes.sort_unstable();
    nodes
}

impl Quads {
    /// Those with an edge between two nodes as a side
    pub fn beside(&self, a: u32, b: u32) -> impl Iterator<Item = u32> + '_ {
        let key = [a.min(b), a.max(b)];
        self.by_side.all[self.by_side.place(&key)..].iter().take_while(move |side| side.0 == key).map(|side| side.1)
    }

    /// The neighbours of `a` and of `b` on the other side of a quadrilateral with that side
    pub fn across(&self, quad: u32, a: u32, b: u32) -> [u32; 2] {
        let nodes = self.all[quad as usize].nodes;
        let k = (0..4).find(|&k| nodes[k] == a).expect("it has the side");
        if nodes[(k + 1) % 4] == b { [nodes[(k + 3) % 4], nodes[(k + 2) % 4]] } else { [nodes[(k + 1) % 4], nodes[(k + 2) % 4]] }
    }
}

pub(crate) fn quads(volume: &Volume) -> Quads {
    let tets = &volume.tets;
    let places: Vec<Vector> = tets.nodes().iter().map(|&point| steps(point)).collect();
    let mut skin: Vec<([u32; 3], u32)> = volume.skin.triangles.iter().map(|triangle| (sorted(triangle.nodes), triangle.face.number())).collect();
    skin.sort_unstable();
    let skin = Table::new(skin, places.len());
    let segments: BTreeSet<u64> = volume.skin.segments.iter().map(|segment| key(segment.nodes[0], segment.nodes[1])).collect();
    let mut triangles: Vec<([u32; 3], u32)> = Vec::with_capacity(2 * tets.count() + skin.all.len());
    for tet in tets.all() {
        for corner in 0..4 {
            let is_shut = tets.is_shut(tet, corner);
            if is_shut || tet < tets.near(tet, corner) / 4 {
                let nodes = sorted(tets.face(tet, corner));
                triangles.push((nodes, if is_shut { skin.get(&nodes).unwrap_or(NONE) } else { NONE }));
            }
        }
    }
    triangles.sort_unstable();
    // Between two bodies both sides are shut.
    triangles.dedup_by(|one, other| one.0 == other.0);
    let mut by_edge: Vec<([u32; 2], u32, u32)> = Vec::with_capacity(3 * triangles.len());
    for &([a, b, c], face) in &triangles {
        by_edge.extend([([a, b], c, face), ([a, c], b, face), ([b, c], a, face)]);
    }
    by_edge.sort_unstable();
    let mut all: Vec<Quad> = Vec::new();
    let mut known: Vec<([u32; 4], u32)> = Vec::new();
    for group in by_edge.chunk_by(|one, other| one.0 == other.0) {
        let [p, r] = group[0].0;
        if segments.contains(&key(p, r)) {
            continue;
        }
        for (k, one) in group.iter().enumerate() {
            for other in &group[k + 1..] {
                let nodes = [p, one.1, r, other.1];
                if one.2 != other.2 {
                    continue;
                }
                let [sine, level] = measure::quad(nodes.map(|node| places[node as usize]));
                if sine >= LEAST && level >= LEVEL {
                    known.push((sorted(nodes), all.len() as u32));
                    all.push(Quad { nodes });
                }
            }
        }
    }
    known.sort_unstable();
    // The other diagonal of a flat tetrahedron gives the same one again, and the first one stays.
    known.dedup_by(|one, other| one.0 == other.0);
    let mut numbers = vec![NONE; all.len()];
    known.iter().for_each(|&(_, number)| numbers[number as usize] = 0);
    let mut count = 0;
    for number in numbers.iter_mut().filter(|number| **number != NONE) {
        (*number, count) = (count, count + 1);
    }
    let all: Vec<Quad> = all.into_iter().zip(&numbers).filter(|(_, number)| **number != NONE).map(|(quad, _)| quad).collect();
    known.iter_mut().for_each(|own| own.1 = numbers[own.1 as usize]);
    let mut by_side: Vec<([u32; 2], u32)> = Vec::with_capacity(4 * known.len());
    for &(_, number) in &known {
        let [a, b, c, d] = all[number as usize].nodes;
        by_side.extend([(a, b), (b, c), (c, d), (d, a)].map(|(one, other)| ([one.min(other), one.max(other)], number)));
    }
    by_side.sort_unstable();
    let count = places.len();
    Quads { all, known: Table::new(known, count), by_side: Table::new(by_side, count), triangles: Table::new(triangles, count) }
}
