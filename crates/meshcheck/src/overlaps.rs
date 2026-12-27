//! Bodies that may be in the same place. `docs/algorithms/overlap-check.md` says what is established and why.

use std::collections::BTreeSet;

use crate::bricks;
use crate::curved;
use crate::faces;
use crate::file::{File, Kind};
use crate::joined;
use crate::measures::Compared;
use crate::quality;
use crate::refusal::Refusals;
use crate::{Solid, of_solids};

/// Whether the file says that two bodies may overlap
fn may(file: &File, a: u32, b: u32) -> bool {
    file.overlaps.contains(&[a.min(b), a.max(b)])
}

/// Each pair is there once and has two bodies of solid elements, the lesser one first, that have no node in common.
fn check_pairs(file: &File) -> Result<(), Refusals> {
    let mut found = Refusals::new();
    let solids: BTreeSet<u32> = (0..file.region.len()).map(|element| file.body(element)).collect();
    let mut seen: BTreeSet<[u32; 2]> = BTreeSet::new();
    for (number, &[a, b]) in file.overlaps.iter().enumerate() {
        if a >= b || !solids.contains(&a) || !solids.contains(&b) || !seen.insert([a, b]) {
            found.add("bad-overlap", None, || format!("overlap {} has the bodies {} and {}: both have to be of solid elements, the lesser one first, and each pair once", number, a, b));
        }
    }
    for of_node in owners(file).chunk_by(|one, other| one.0 == other.0) {
        for (place, &(node, a)) in of_node.iter().enumerate() {
            if let Some(&(_, b)) = of_node[place + 1..].iter().find(|other| may(file, a, other.1)) {
                found.add("bad-overlap", Some(file.place(node)), || format!("node {} is in the bodies {} and {}, which are said to overlap", node, a, b));
            }
        }
    }
    found.finish()
}

/// Sets of bodies of which no two may overlap. Each body is in one, and so are any two that mustn't overlap.
fn sets(file: &File) -> Vec<BTreeSet<u32>> {
    let bodies: Vec<u32> = (0..file.region.len()).map(|element| file.body(element)).collect::<BTreeSet<u32>>().into_iter().collect();
    let foes: BTreeSet<[u32; 2]> = file.overlaps.iter().copied().collect();
    let is_foe = |a: u32, b: u32| foes.contains(&[a.min(b), a.max(b)]);
    let count = bodies.len();
    // Which pairs are done, by the places of both
    let mut is_done = vec![false; count * count];
    let mut sets = Vec::new();
    for a in 0..count {
        for b in a..count {
            if is_done[a * count + b] || is_foe(bodies[a], bodies[b]) {
                continue;
            }
            let mut set = if a == b { vec![a] } else { vec![a, b] };
            // First what has a pair with one of them that isn't done, so that few sets are enough
            for is_wanted in [true, false] {
                for next in 0..count {
                    let is_new = |&own: &usize| !is_done[own.min(next) * count + own.max(next)];
                    if !set.contains(&next) && set.iter().all(|&own| !is_foe(bodies[own], bodies[next])) && (!is_wanted || set.iter().any(is_new)) {
                        set.push(next);
                    }
                }
            }
            for &one in &set {
                set.iter().filter(|&&other| other >= one).for_each(|&other| is_done[one * count + other] = true);
            }
            sets.push(set.into_iter().map(|place| bodies[place]).collect());
        }
    }
    sets
}

/// A mesh is valid if that of each set is, as if the other bodies weren't there.
pub(crate) fn judge(file: &File) -> Result<(Solid, Vec<Compared>), Refusals> {
    check_pairs(file)?;
    // What each element is by itself, so that what is wrong has its number
    let (quality, shapes) = if file.has_tets_alone() {
        faces::check_elements(file)?;
        let evenness = if file.is_second_order() { Some(curved::check_elements(file)?.evenness) } else { None };
        (quality::Quality { evenness, ..quality::measure(file)? }, None)
    } else {
        let (quality, shapes) = bricks::of_elements(file)?;
        (quality, Some(shapes))
    };
    if !file.is_part() {
        joined::check_nodes(file, &joined::Held::of(file))?;
    }
    let mut measures: Vec<Compared> = Vec::new();
    let mut widest: Option<f64> = None;
    for set in sets(file) {
        let (solid, own) = of_solids(&file.with_bodies(&set)).map_err(|refusals| refusals.told(|| {
            format!(" (among the bodies {:?} alone, whose elements count from 0)", set)
        }))?;
        widest = match (widest, solid.widest) {
            (Some(one), Some(other)) => Some(one.max(other)),
            (one, other) => one.or(other),
        };
        measures.extend(own);
    }
    measures.sort_by_key(|own| (own.kind, own.entity));
    measures.dedup_by_key(|own| (own.kind, own.entity));
    let mut found = Refusals::new();
    for measure in &file.measures {
        if measures.binary_search_by_key(&(measure.kind, measure.entity), |own| (own.kind, own.entity)).is_err() {
            found.add("missing-entity", None, || format!("{} {} has a measure and no elements", measure.kind.name(), measure.entity));
        }
    }
    found.finish()?;
    let volume = measures.iter().filter(|own| own.kind == Kind::Body).map(|own| own.of_mesh).sum();
    let shapes = shapes.unwrap_or([(file.tets.len(), volume), (0, 0.0), (0, 0.0), (0, 0.0)]);
    let pieces = faces::boundary_pieces(file)?.0.len();
    Ok((Solid { facets: file.panels().len(), pieces, quality, shapes, widest }, measures))
}

/// Each node of a solid element with its bodies, in order, or nothing if no bodies may overlap
pub(crate) fn owners(file: &File) -> Vec<(u32, u32)> {
    if file.overlaps.is_empty() {
        return Vec::new();
    }
    let mut owners = Vec::new();
    for element in 0..file.region.len() {
        let body = file.body(element);
        owners.extend(file.corners(element).iter().map(|&node| (node, body)));
        if let Some(brick) = file.brick(element) {
            owners.extend(brick.middles().iter().map(|&node| (node, body)));
        } else if let Some(middles) = file.middles.get(element) {
            owners.extend(middles.iter().map(|&node| (node, body)));
        }
    }
    owners.sort_unstable();
    owners.dedup();
    owners
}

pub(crate) fn bodies_at(owners: &[(u32, u32)], node: u32) -> BTreeSet<u32> {
    owners[owners.partition_point(|own| own.0 < node)..].iter().take_while(|own| own.0 == node).map(|own| own.1).collect()
}

/// Whether two nodes with these bodies may be in one place, since all of one may overlap with all of the other
pub(crate) fn may_coincide(file: &File, [one, other]: [&BTreeSet<u32>; 2]) -> bool {
    !one.is_empty() && !other.is_empty() && one.iter().all(|&a| other.iter().all(|&b| may(file, a, b)))
}
