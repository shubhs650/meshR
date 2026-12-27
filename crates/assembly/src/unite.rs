//! Makes one solid of several that touch. `docs/algorithms/touching.md` has the method.

use std::collections::{BTreeMap, BTreeSet};

use fault::Fault;
use geom_api::BodyKind;
use geom_api::vector::distance;
use geom_model::{Draft, DraftBody};
use prep::Work;

use crate::contact::{contacts, sampled};
use crate::steps::{common_parts, join_tips, nothing, sets};

type Side = (usize, bool);

/// So many names of solids go into that of the new one.
const NAMES: usize = 3;

/// Sides of faces by which of them hang together by edges, those that go the furthest first
pub fn shells(draft: &Draft, sides: Vec<Side>) -> Vec<Vec<Side>> {
    let mut first: Vec<usize> = (0..sides.len()).collect();
    let mut at_edge: BTreeMap<usize, usize> = BTreeMap::new();
    for (own, side) in sides.iter().enumerate() {
        for &(edge, _) in draft.faces[side.0].loops.iter().flatten() {
            let (a, b) = (first[own], first[*at_edge.entry(edge).or_insert(own)]);
            first.iter_mut().filter(|set| **set == a.max(b)).for_each(|set| *set = a.min(b));
        }
    }
    let mut found: BTreeMap<usize, Vec<Side>> = BTreeMap::new();
    sides.iter().zip(&first).for_each(|(&side, &set)| found.entry(set).or_default().push(side));
    // What is around all others goes furthest.
    let extent = |shell: &Vec<Side>| {
        let bounds = shell.iter().map(|&side| sampled(draft, 0, side).bounds);
        let [low, high] = bounds.fold([[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]], |[low, high], own| {
            [[0, 1, 2].map(|k| low[k].min(own[0][k])), [0, 1, 2].map(|k| high[k].max(own[1][k]))]
        });
        distance(low, high)
    };
    let mut all: Vec<(f64, Vec<Side>)> = found.into_values().map(|shell| (extent(&shell), shell)).collect();
    all.sort_by(|a, b| b.0.total_cmp(&a.0));
    all.into_iter().map(|own| own.1).collect()
}

/// The names of all, in an order that doesn't depend on that of the bodies
fn name_of_all<'a>(names: impl Iterator<Item = &'a String>) -> String {
    let all: BTreeSet<&String> = names.collect();
    let mut name = all.iter().take(NAMES).map(|name| name.as_str()).collect::<Vec<&str>>().join("+");
    if all.len() > NAMES {
        name += &format!("+{} more", all.len() - NAMES);
    }
    name
}

/// Makes one solid of those of a list that touch in faces or share some. The common faces are gone afterwards.
pub fn unite(work: &mut Work, bodies: &[usize], tolerance: f64) -> Result<(), Fault> {
    let before = work.model().draft();
    let is_own = |body: usize| bodies.contains(&body) && before.bodies[body].kind == BodyKind::Solid;
    let found = contacts(&before, tolerance, &|both, faces| both.iter().all(|&body| is_own(body)) && !work.is_tied(faces))?;
    let is_common = |draft: &Draft, face: usize| {
        let sides = draft.sides(face);
        sides.len() == 2 && sides[0].0 != sides[1].0 && sides.iter().all(|side| is_own(side.0))
    };
    let has_common = (0..before.faces.len()).any(|face| is_common(&before, face));
    if found.is_empty() && !has_common {
        return Err(nothing("these bodies", tolerance));
    }
    work.apply_to_alike("unite bodies", &mut |draft| {
        draft.tolerance = draft.tolerance.max(tolerance);
        let (common, deviation) = if found.is_empty() { Default::default() } else { common_parts(draft, &found, tolerance)? };
        for ([_, body], [kept, gone]) in common {
            join_tips(draft, kept, gone);
            let is_out = draft.sides(kept)[0].1;
            draft.bodies[body].shells.iter_mut().flatten().filter(|side| side.0 == gone).for_each(|side| *side = (kept, !is_out));
        }
        let inner: BTreeSet<usize> = (0..draft.faces.len()).filter(|&face| is_common(draft, face)).collect();
        // Those that hang together by common faces, and by no others
        let others: BTreeSet<usize> = (0..draft.faces.len()).filter(|face| !inner.contains(face)).collect();
        let set = sets(draft, &others);
        let old = std::mem::take(&mut draft.bodies);
        for own in set.iter().copied().collect::<BTreeSet<usize>>() {
            let parts: Vec<&DraftBody> = old.iter().zip(&set).filter(|(_, set)| **set == own).map(|(body, _)| body).collect();
            if parts.len() == 1 {
                draft.bodies.push(parts[0].clone());
                continue;
            }
            let sides = parts.iter().flat_map(|body| body.shells.iter().flatten()).copied().filter(|side| !inner.contains(&side.0)).collect();
            let shells = shells(draft, sides);
            let from = parts.iter().flat_map(|body| &body.from).copied().collect();
            draft.bodies.push(DraftBody { name: name_of_all(parts.iter().map(|body| &body.name)), shells, from, ..parts[0].clone() });
        }
        Ok((deviation, Vec::new()))
    })?;
    Ok(())
}
