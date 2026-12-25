//! Asks the proved rules of `tet_rules` and `brick_rules` about a file in which our own steps found nothing wrong. Those steps can say
//! what is wrong and where. The proved ones can't, but a yes of theirs is a theorem, so both have to agree.

use brick_rules::{Cells, Quad, is_whole_hex, is_whole_pyramid, is_whole_wedge};
use tet_rules::{Hints, Triangle, all_positive};

use crate::faces::FACES;
use crate::file::{Brick, File};
use crate::refusal::{Refusals, one};

/// Room for `tet_rules::Hints` and `brick_rules::Hints`, which say what they are
pub struct Found {
    pub order: Vec<u32>,
    pub rank: Vec<u32>,
    pub mate: Vec<u32>,
}

impl Found {
    pub fn hints(&self) -> Hints<'_> {
        Hints { order: &self.order, rank: &self.rank, mate: &self.mate }
    }

    pub fn hints_of_quads(&self) -> brick_rules::Hints<'_> {
        brick_rules::Hints { order: &self.order, rank: &self.rank, mate: &self.mate }
    }
}

/// None if the faces of the elements and the facets `outer` don't fit together, or are more than a `u32` counts.
pub fn find_hints(node_count: usize, tets: &[[u32; 4]], outer: &[Triangle]) -> Option<Found> {
    let triangle = |number: usize| match tets.get(number / 4) {
        Some(tet) => { let [a, b, c] = FACES[number % 4].map(|k| tet[k]); led((a, b, c)) }
        None => { let (a, b, c) = outer[number - 4 * tets.len()]; led((a, c, b)) }
    };
    hints_of(node_count, 4 * tets.len() + outer.len(), &triangle, &across)
}

/// The same for triangles that are listed already
pub fn hints_of_triangles(node_count: usize, inner: &[Triangle], outer: &[Triangle]) -> Option<Found> {
    let triangle = |number: usize| match inner.get(number) {
        Some(&face) => led(face),
        None => { let (a, b, c) = outer[number - inner.len()]; led((a, c, b)) }
    };
    hints_of(node_count, inner.len() + outer.len(), &triangle, &across)
}

/// The same for faces with four corners
pub fn hints_of_quads(node_count: usize, inner: &[Quad], outer: &[Quad]) -> Option<Found> {
    let led = |face: Quad| {
        let (a, b, c, d) = brick_rules::turned(face)?;
        Some((a, (b as u128) << 64 | (c as u128) << 32 | d as u128))
    };
    let quad = |number: usize| match inner.get(number) {
        Some(&face) => led(face),
        None => { let (a, b, c, d) = outer[number - inner.len()]; led((a, d, c, b)) }
    };
    let across = |key: u128| key >> 64 | (key >> 32 & u32::MAX as u128) << 32 | (key & u32::MAX as u128) << 64;
    hints_of(node_count, inner.len() + outer.len(), &quad, &across)
}

/// A triangle's least node, and a number for the other two that is in their order
fn led(face: Triangle) -> Option<(u32, u64)> {
    let (a, b, c) = tet_rules::turned(face)?;
    Some((a, (b as u64) << 32 | c as u64))
}

/// The number of the triangle on the other side
fn across(key: u64) -> u64 {
    key.rotate_left(32)
}

fn hints_of<K: Copy + Ord>(node_count: usize, count: usize, face: &dyn Fn(usize) -> Option<(u32, K)>, across: &dyn Fn(K) -> K) -> Option<Found> {
    u32::try_from(count).ok()?;

    // Groups by the least node, and in each the numbers of its faces
    let mut starts = vec![0u32; node_count + 2];
    for number in 0..count {
        starts[face(number)?.0 as usize + 2] += 1;
    }
    for node in 2..starts.len() {
        starts[node] += starts[node - 1];
    }
    let mut order = vec![0u32; count];
    for number in 0..count {
        let next = &mut starts[face(number)?.0 as usize + 1];
        order[*next as usize] = number as u32;
        *next += 1;
    }

    let (mut rank, mut mate) = (vec![0u32; count], vec![0u32; count]);
    let mut group: Vec<(K, u32)> = Vec::new();
    for node in 0..node_count {
        let (start, end) = (starts[node] as usize, starts[node + 1] as usize);
        group.clear();
        for &number in &order[start..end] {
            group.push((face(number as usize)?.1, number));
        }
        group.sort_unstable();
        for (place, &(key, number)) in group.iter().enumerate() {
            order[start + place] = number;
            rank[number as usize] = (start + place) as u32;
            let other = group.binary_search_by_key(&across(key), |entry| entry.0).ok()?;
            mate[number as usize] = group[other].1;
        }
    }
    Some(Found { order, rank, mate })
}

/// The proved rules say the same as our own steps about a mesh of tetrahedra alone.
pub(crate) fn check_agreement(file: &File) -> Result<(), Refusals> {
    let outer: Vec<Triangle> = file
        .facets
        .iter()
        .filter(|facet| facet.is_outside())
        .map(|facet| {
            let [a, b, c] = facet.nodes;
            if facet.front.is_none() { (a, b, c) } else { (a, c, b) }
        })
        .collect();
    let fits = find_hints(file.nodes.len(), &file.tets, &outer)
        .is_some_and(|found| tet_rules::fit_together(&file.tets, &outer, found.hints()));
    conclude(file, fits)
}

/// The same about a mesh of any solid elements.
pub(crate) fn check_agreement_of_all(file: &File) -> Result<(), Refusals> {
    let (pyramids, wedges, hexes) = (of_shape::<5>(&file.bricks), of_shape::<6>(&file.bricks), of_shape::<8>(&file.bricks));
    let cells = Cells { tets: &file.tets, pyramids: &pyramids, wedges: &wedges, hexes: &hexes };
    let (mut three, mut four): (Vec<Triangle>, Vec<Quad>) = (Vec::new(), Vec::new());
    for outline in &file.outlines {
        let facet = &file.facets[outline.facet as usize];
        if !facet.is_outside() {
            continue;
        }
        let is_front = facet.front.is_none();
        match *outline.corners() {
            [a, b, c] => three.push(if is_front { (a, b, c) } else { (a, c, b) }),
            [a, b, c, d] => four.push(if is_front { (a, b, c, d) } else { (a, d, c, b) }),
            _ => unreachable!("a facet has three or four corners"),
        }
    }
    let count = file.nodes.len();
    let of_triangles = hints_of_triangles(count, &brick_rules::triangles(cells.tets, cells.pyramids, cells.wedges), &three);
    let of_quads = hints_of_quads(count, &brick_rules::quads(cells.pyramids, cells.wedges, cells.hexes), &four);
    let fits = match (&of_triangles, &of_quads) {
        (Some(of_triangles), Some(of_quads)) => brick_rules::fit_together(cells, &three, &four, of_triangles.hints(), of_quads.hints_of_quads()),
        _ => false,
    };
    conclude(file, fits)
}

/// The proved rule for one element of first order: its determinant is positive wherever one is in it. A no can also mean that this would take a cut.
pub(crate) fn is_whole(file: &File, corners: &[u32]) -> bool {
    let at = |k: usize| file.nodes[corners[k] as usize];
    match corners.len() {
        5 => is_whole_pyramid(at(0), at(1), at(2), at(3), at(4)),
        6 => is_whole_wedge(at(0), at(1), at(2), at(3), at(4), at(5)),
        8 => is_whole_hex(at(0), at(1), at(2), at(3), at(4), at(5), at(6), at(7)),
        _ => false,
    }
}

/// The corners of the elements that have `N`
fn of_shape<const N: usize>(bricks: &[Brick]) -> Vec<[u32; N]> {
    bricks.iter().filter_map(|brick| brick.corners().try_into().ok()).collect()
}

fn conclude(file: &File, fits: bool) -> Result<(), Refusals> {
    let rule = if !all_positive(&file.nodes, &file.tets) {
        "each tetrahedron is positive"
    } else if !fits {
        "the faces of the elements and the outer facets fit together"
    } else {
        return Ok(());
    };
    let detail = format!("no step found anything wrong, but the proof that {} doesn't go through: a bug in meshcheck", rule);
    Err(one("internal-disagreement", detail))
}
