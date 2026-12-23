//! Asks the proved rules of `tet_rules` about a file in which our own steps found nothing wrong. Those steps can say
//! what is wrong and where. The proved ones can't, but a yes of theirs is a theorem, so both have to agree.

use tet_rules::{Hints, Triangle, all_positive, fit_together, turned};

use crate::faces::FACES;
use crate::file::File;
use crate::refusal::{Refusals, one};

/// Room for `tet_rules::Hints`, which says what they are
pub struct Found {
    pub order: Vec<u32>,
    pub rank: Vec<u32>,
    pub mate: Vec<u32>,
}

impl Found {
    pub fn hints(&self) -> Hints<'_> {
        Hints { order: &self.order, rank: &self.rank, mate: &self.mate }
    }
}

/// None if the faces of the elements and the facets `outer` don't fit together, or are more than a `u32` counts.
pub fn find_hints(node_count: usize, tets: &[[u32; 4]], outer: &[Triangle]) -> Option<Found> {
    let count = 4 * tets.len() + outer.len();
    u32::try_from(count).ok()?;
    let triangle = |number: u32| {
        let number = number as usize;
        match tets.get(number / 4) {
            Some(tet) => { let [a, b, c] = FACES[number % 4].map(|k| tet[k]); turned((a, b, c)) }
            None => { let (a, b, c) = outer[number - 4 * tets.len()]; turned((a, c, b)) }
        }
    };

    // Groups by the least node, and in each the numbers of its triangles
    let mut starts = vec![0u32; node_count + 2];
    for number in 0..count as u32 {
        starts[triangle(number)?.0 as usize + 2] += 1;
    }
    for node in 2..starts.len() {
        starts[node] += starts[node - 1];
    }
    let mut order = vec![0u32; count];
    for number in 0..count as u32 {
        let next = &mut starts[triangle(number)?.0 as usize + 1];
        order[*next as usize] = number;
        *next += 1;
    }

    let (mut rank, mut mate) = (vec![0u32; count], vec![0u32; count]);
    let mut group: Vec<(u64, u32)> = Vec::new();
    for node in 0..node_count {
        let (start, end) = (starts[node] as usize, starts[node + 1] as usize);
        group.clear();
        for &number in &order[start..end] {
            let (_, b, c) = triangle(number)?;
            group.push(((b as u64) << 32 | c as u64, number));
        }
        group.sort_unstable();
        for (place, &(key, number)) in group.iter().enumerate() {
            order[start + place] = number;
            rank[number as usize] = (start + place) as u32;
            let other = group.binary_search_by_key(&key.rotate_left(32), |entry| entry.0).ok()?;
            mate[number as usize] = group[other].1;
        }
    }
    Some(Found { order, rank, mate })
}

/// The proved rules say the same as our own steps.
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
        .is_some_and(|found| fit_together(&file.tets, &outer, found.hints()));
    let rule = if !all_positive(&file.nodes, &file.tets) {
        "each element is positive"
    } else if !fits {
        "the faces of the elements and the outer facets fit together"
    } else {
        return Ok(());
    };
    let detail = format!("no step found anything wrong, but the proof that {} doesn't go through: a bug in meshcheck", rule);
    Err(one("internal-disagreement", detail))
}
