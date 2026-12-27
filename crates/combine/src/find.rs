//! Elements that tetrahedra fill together

use geom_api::vector::Vector;
use mesh_tet::Volume;

use crate::quads::{Quads, sorted};
use crate::{measure, steps};

/// The least scaled determinant at a corner
const LEAST: f64 = 0.4;
/// The least that `openness` gives
const OPEN: f64 = 0.02;

/// A hexahedron with 8 nodes or a wedge with 6
pub(crate) struct Found {
    pub nodes: Vec<u32>,
    pub quality: f64,
    pub tets: Vec<u32>,
    /// Its quadrilaterals, each with the diagonal that its own tetrahedra have
    pub quads: Vec<(u32, [u32; 2])>,
}

/// The tetrahedra at each node
struct Stars {
    starts: Vec<u32>,
    tets: Vec<u32>,
}

impl Stars {
    fn new(volume: &Volume) -> Stars {
        let tets = &volume.tets;
        let mut starts = vec![0_u32; tets.nodes().len() + 1];
        for tet in tets.all() {
            tets.corners(tet).iter().for_each(|&node| starts[node as usize + 1] += 1);
        }
        for node in 1..starts.len() {
            starts[node] += starts[node - 1];
        }
        let mut own = vec![0; starts[starts.len() - 1] as usize];
        let mut next = starts.clone();
        for tet in tets.all() {
            for node in tets.corners(tet) {
                own[next[node as usize] as usize] = tet;
                next[node as usize] += 1;
            }
        }
        Stars { starts, tets: own }
    }

    fn of(&self, node: u32) -> &[u32] {
        &self.tets[self.starts[node as usize] as usize..self.starts[node as usize + 1] as usize]
    }
}

/// The tetrahedra between some nodes, with the diagonals on the quadrilaterals, if they fill the element and nothing else
fn inside(volume: &Volume, stars: &Stars, nodes: &[u32], from: &[u32], quads: &[[u32; 4]], ends: &[[u32; 3]]) -> Option<(Vec<u32>, Vec<[u32; 2]>)> {
    let mut own: Vec<u32> = Vec::new();
    for &node in from {
        for &tet in stars.of(node) {
            let corners = volume.tets.corners(tet);
            let is_inside = corners.iter().all(|corner| nodes.contains(corner));
            // One with all corners on one side is flat and beside the element.
            if is_inside && !quads.iter().any(|quad| corners.iter().all(|corner| quad.contains(corner))) {
                own.push(tet);
            }
        }
    }
    own.sort_unstable();
    own.dedup();
    let tag = volume.tets.tag(*own.first()?);
    if own.iter().any(|&tet| volume.tets.tag(tet) != tag) {
        return None;
    }
    let mut faces: Vec<[u32; 3]> = own.iter().flat_map(|&tet| (0..4).map(move |corner| (tet, corner))).map(|(tet, corner)| sorted(volume.tets.face(tet, corner))).collect();
    faces.sort_unstable();
    let outer: Vec<[u32; 3]> = faces.chunk_by(|one, other| one == other).filter(|same| same.len() == 1).map(|same| same[0]).collect();
    if outer.len() != 2 * quads.len() + ends.len() || !ends.iter().all(|&end| outer.contains(&sorted(end))) {
        return None;
    }
    let mut diagonals = Vec::with_capacity(quads.len());
    for &[a, b, c, d] in quads {
        let has = |nodes: [u32; 3]| outer.contains(&sorted(nodes));
        if has([a, b, c]) && has([a, c, d]) {
            diagonals.push([a, c]);
        } else if has([b, c, d]) && has([b, d, a]) {
            diagonals.push([b, d]);
        } else {
            return None;
        }
    }
    Some((own, diagonals))
}

/// So many quadrilaterals or triangles are one task for a thread.
const TASK: usize = 4096;

/// All hexahedra and wedges that are good enough, whether or not they go together
pub(crate) fn cells(volume: &Volume, quads: &Quads) -> Vec<Found> {
    let stars = Stars::new(volume);
    let tasks = |count: usize| count.div_ceil(TASK);
    let some = |count: usize, task: usize| task * TASK..count.min((task + 1) * TASK);
    let [sides, ends] = [quads.all.len(), quads.triangles.all.len()];
    let hexahedra = crew::map(tasks(sides), &|task| some(sides, task).flat_map(|first| on_quad(volume, quads, &stars, first as u32)).collect::<Vec<Found>>());
    let wedges = crew::map(tasks(ends), &|task| some(ends, task).flat_map(|first| on_triangle(volume, quads, &stars, quads.triangles.all[first].0)).collect::<Vec<Found>>());
    hexahedra.into_iter().chain(wedges).flatten().collect()
}

/// The hexahedra of which one quadrilateral has the lowest number
fn on_quad(volume: &Volume, quads: &Quads, stars: &Stars, first: u32) -> Vec<Found> {
    let place = |node: u32| -> Vector { steps(volume.tets.node(node)) };
    let mut found = Vec::new();
    let [a, b, c, d] = quads.all[first as usize].nodes;
    for ab in quads.beside(a, b).filter(|&quad| quad > first) {
        let [e, f] = quads.across(ab, a, b);
        if [c, d].contains(&e) || [c, d].contains(&f) {
            continue;
        }
        for bc in quads.beside(b, c).filter(|&quad| quad > first && quads.across(quad, b, c)[0] == f) {
            let g = quads.across(bc, b, c)[1];
            if [a, d, e].contains(&g) {
                continue;
            }
            for cd in quads.beside(c, d).filter(|&quad| quad > first && quads.across(quad, c, d)[0] == g) {
                let h = quads.across(cd, c, d)[1];
                if [a, b, e, f].contains(&h) {
                    continue;
                }
                let Some(da) = quads.beside(d, a).find(|&quad| quad > first && quads.across(quad, d, a) == [h, e]) else { continue };
                let Some(top) = quads.known.get(&sorted([e, f, g, h])) else { continue };
                if top < first || !is_turn(quads.all[top as usize].nodes, [e, f, g, h]) {
                    continue;
                }
                let mut nodes = [a, b, c, d, e, f, g, h];
                let mut at = nodes.map(place);
                let mut quality = measure::hexahedron(&at);
                if quality < 0.0 {
                    nodes = [a, d, c, b, e, h, g, f];
                    at = nodes.map(place);
                    quality = measure::hexahedron(&at);
                }
                if quality < LEAST || measure::openness(&at) < OPEN {
                    continue;
                }
                let own = [first, ab, bc, cd, da, top];
                let sides = own.map(|quad| quads.all[quad as usize].nodes);
                let Some((tets, diagonals)) = inside(volume, stars, &nodes, &[a, c, f, h, b], &sides, &[]) else { continue };
                found.push(Found { nodes: nodes.to_vec(), quality, tets, quads: own.into_iter().zip(diagonals).collect() });
            }
        }
    }
    found
}

/// The wedges of which one triangle is the first end
fn on_triangle(volume: &Volume, quads: &Quads, stars: &Stars, [a, b, c]: [u32; 3]) -> Vec<Found> {
    let place = |node: u32| -> Vector { steps(volume.tets.node(node)) };
    let mut found = Vec::new();
    for ab in quads.beside(a, b) {
        let [d, e] = quads.across(ab, a, b);
        if d == c || e == c {
            continue;
        }
        for bc in quads.beside(b, c).filter(|&quad| quads.across(quad, b, c)[0] == e) {
            let f = quads.across(bc, b, c)[1];
            // Each wedge has two ends.
            if f == a || f == d || sorted([d, e, f]) < [a, b, c] || quads.triangles.get(&sorted([d, e, f])).is_none() {
                continue;
            }
            let Some(ca) = quads.beside(c, a).find(|&quad| quads.across(quad, c, a) == [f, d]) else { continue };
            let mut nodes = [a, b, c, d, e, f];
            let mut at = nodes.map(place);
            let mut quality = measure::wedge(&at);
            if quality < 0.0 {
                nodes = [a, c, b, d, f, e];
                at = nodes.map(place);
                quality = measure::wedge(&at);
            }
            if quality < LEAST || measure::openness_of_wedge(&at) < OPEN {
                continue;
            }
            let own = [ab, bc, ca];
            let sides = own.map(|quad| quads.all[quad as usize].nodes);
            let Some((tets, diagonals)) = inside(volume, stars, &nodes, &[a, b, c], &sides, &[[a, b, c], [d, e, f]]) else { continue };
            found.push(Found { nodes: nodes.to_vec(), quality, tets, quads: own.into_iter().zip(diagonals).collect() });
        }
    }
    found
}

/// Whether four nodes are in the same order around, in one sense or the other
fn is_turn(one: [u32; 4], other: [u32; 4]) -> bool {
    let k = one.iter().position(|&node| node == other[0]).expect("they are the same nodes");
    one[(k + 2) % 4] == other[2]
}
