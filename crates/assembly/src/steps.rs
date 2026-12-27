//! Joining solids as steps of the work on a model

use std::collections::{BTreeMap, BTreeSet};

use fault::{Fault, Subject};
use geom_api::Geometry;
use geom_api::vector::distance;
use geom_model::{Draft, Model};
use prep::{Tied, Touched, Work};
use virtual_topo::{Deviation, Region};

use crate::contact::{on_each_other, touching};
use crate::overlay::{middle, overlay, same_place};
use crate::{BODIES_OVERLAP, Contact, NOTHING_TOUCHES, STILL_JOINED, TOUCH_UNCLEAR, TOUCHING_BODIES, contacts};

/// Solids, or faces of solids
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Side {
    pub bodies: Vec<usize>,
    pub faces: Vec<usize>,
}

impl Side {
    fn has(&self, body: usize, face: usize) -> bool {
        self.bodies.contains(&body) || self.faces.contains(&face)
    }
}

/// What is this part of the model's size apart, or as far as the file is uncertain, touches if nobody says otherwise.
const NEAR: f64 = 1e-6;

/// How far apart things may be that touch, if nobody says otherwise
pub fn tolerance_of(model: &Model) -> f64 {
    let [low, high] = model.bounds();
    (NEAR * distance(low, high)).max(2.0 * model.uncertainty)
}

pub(crate) fn nothing(names: &str, tolerance: f64) -> Fault {
    let detail = format!("{} touch in no face, with a tolerance of {:.3e}. A larger one closes gaps", names, tolerance);
    Fault::new(NOTHING_TOUCHES, Subject::Request, detail)
}

/// Takes one vertex for two at the tips of cones that lie on each other.
pub(crate) fn join_tips(draft: &mut Draft, kept: usize, gone: usize) {
    for vertex in draft.faces[gone].inner.clone() {
        let point = draft.vertices[vertex].point;
        let near = draft.faces[kept].inner.iter().copied().min_by(|&a, &b| {
            distance(draft.vertices[a].point, point).total_cmp(&distance(draft.vertices[b].point, point))
        });
        match near {
            Some(near) if near != vertex => draft.replace_vertex(vertex, near),
            Some(_) => {}
            None => draft.faces[kept].inner.push(vertex),
        }
    }
}

/// The parts of the faces of all contacts that lie on each other, with the bodies
pub(crate) fn common_parts(draft: &mut Draft, contacts: &[Contact], tolerance: f64) -> Result<(Vec<([usize; 2], [usize; 2])>, Deviation), Fault> {
    let pairs: Vec<[usize; 2]> = contacts.iter().map(|contact| contact.faces).collect();
    let (parts, deviation) = overlay(draft, &pairs, tolerance)?;
    let mut all = Vec::new();
    for contact in contacts {
        let before = all.len();
        for &p in &parts[&contact.faces[0]] {
            for &q in &parts[&contact.faces[1]] {
                if same_place(draft, [p, q], tolerance).is_some() {
                    all.push((contact.bodies, [p, q]));
                }
            }
        }
        if all.len() == before {
            let names = contact.faces.map(|face| draft.faces[face].name.clone());
            let detail = format!("{} and {} have a part in common, and not once others are divided too", names[0], names[1]);
            return Err(Fault::new(TOUCH_UNCLEAR, Subject::Face(contact.faces[0] as u32), detail).at(contact.at));
        }
    }
    // A third body in the same place
    let mut owners: BTreeMap<usize, usize> = BTreeMap::new();
    for (bodies, faces) in &all {
        for face in faces {
            *owners.entry(*face).or_default() += 1;
            if owners[face] > 1 {
                let detail = format!("a part of {} lies on faces of two other bodies", draft.faces[*face].name);
                return Err(Fault::new(BODIES_OVERLAP, Subject::Body(bodies[0] as u32), detail));
            }
        }
    }
    Ok((all, deviation))
}

/// Makes one face of every part that faces of two solids have in common, also where both solids are on the same side of it.
pub fn merge_common(draft: &mut Draft, bodies: [usize; 2], tolerance: f64) -> Result<Deviation, Fault> {
    let found = on_each_other(draft, bodies, tolerance)?;
    if found.is_empty() {
        return Ok(Default::default());
    }
    draft.tolerance = draft.tolerance.max(tolerance);
    let (common, deviation) = common_parts(draft, &found, tolerance)?;
    for (_, [kept, gone]) in common {
        let (is_opposite, _) = same_place(draft, [kept, gone], tolerance).expect("they are in the same place");
        join_tips(draft, kept, gone);
        // Other solids may have it as well.
        for side in draft.bodies.iter_mut().flat_map(|body| &mut body.shells).flatten().filter(|side| side.0 == gone) {
            *side = (kept, side.1 != is_opposite);
        }
        let from = std::mem::take(&mut draft.faces[gone].from);
        draft.faces[kept].from.extend(from);
    }
    Ok(deviation)
}

/// Lets solids of a list share a face wherever two of them touch.
pub fn share(work: &mut Work, bodies: &[usize], tolerance: f64) -> Result<(), Fault> {
    let found = contacts(&work.model().draft(), tolerance, &|both, faces| both.iter().all(|body| bodies.contains(body)) && !work.is_tied(faces) && !work.may_overlap(both))?;
    if found.is_empty() {
        return Err(nothing("these bodies", tolerance));
    }
    let ties = work.ties().to_vec();
    work.apply_to_alike("share faces", &mut |draft| {
        draft.tolerance = draft.tolerance.max(tolerance);
        let (common, deviation) = common_parts(draft, &found, tolerance)?;
        for ([_, body], [kept, gone]) in common {
            join_tips(draft, kept, gone);
            let is_out = draft.sides(kept)[0].1;
            for side in draft.bodies[body].shells.iter_mut().flatten().filter(|side| side.0 == gone) {
                *side = (kept, !is_out);
            }
            let from = std::mem::take(&mut draft.faces[gone].from);
            draft.faces[kept].from.extend(from);
        }
        let set = sets(draft, &BTreeSet::new());
        for tie in &ties {
            let bodies = tie.sides.each_ref().map(|side| side.iter().flat_map(|&face| draft.sides(face)).map(|side| side.0).collect::<Vec<usize>>());
            if let Some((&one, &other)) = bodies[0].iter().flat_map(|one| bodies[1].iter().map(move |other| (one, other))).find(|(one, other)| set[**one] == set[**other]) {
                return Err(still_joined(draft, [one, other], on_outline(draft, tie.sides[0][0])));
            }
        }
        Ok((deviation, Vec::new()))
    })?;
    Ok(())
}

fn still_joined(draft: &Draft, bodies: [usize; 2], at: [f64; 3]) -> Fault {
    let names = bodies.map(|body| draft.bodies[body].name.clone());
    let detail = format!("{} and {} hang together by faces that they share with each other or with others, so both sides of a tie would have nodes in common", names[0], names[1]);
    Fault::new(STILL_JOINED, Subject::Body(bodies[1] as u32), detail).at(at)
}

/// Sets of bodies that hang together by faces that they share, but for some faces: the first body of each one's set
pub(crate) fn sets(draft: &Draft, but: &BTreeSet<usize>) -> Vec<usize> {
    let mut first: Vec<usize> = (0..draft.bodies.len()).collect();
    let mut owner: BTreeMap<usize, usize> = BTreeMap::new();
    for body in 0..draft.bodies.len() {
        for &(face, _) in draft.bodies[body].shells.iter().flatten().filter(|side| !but.contains(&side.0)) {
            let other = *owner.entry(face).or_insert(body);
            let (a, b) = (first[body], first[other]);
            first.iter_mut().filter(|set| **set == a.max(b)).for_each(|set| *set = a.min(b));
        }
    }
    first
}

/// Edges or vertices, and which sets of bodies had each of them before
struct Owned {
    known: Vec<BTreeSet<usize>>,
    /// The set that keeps the entity itself
    taken: BTreeMap<usize, usize>,
    /// Those of which other sets have copies
    copied: BTreeSet<usize>,
}

impl Owned {
    fn new(count: usize) -> Owned {
        Owned { known: vec![BTreeSet::new(); count], taken: BTreeMap::new(), copied: BTreeSet::new() }
    }

    /// Whether a set gets the entity itself, as the first one that asks
    fn takes(&mut self, entity: usize, set: usize) -> bool {
        let is_first = *self.taken.entry(entity).or_insert(set) == set;
        if !is_first {
            self.copied.insert(entity);
        }
        is_first
    }

    /// Those of some entities of the model before that a set had
    fn of(&self, from: &[usize], set: usize) -> Vec<usize> {
        from.iter().copied().filter(|&old| self.known[old].contains(&set)).collect()
    }
}

/// Edges and vertices
struct Entities {
    edges: Owned,
    vertices: Owned,
}

impl Entities {
    /// `set` has the first body of each one's set.
    fn new(draft: &Draft, set: &[usize]) -> Entities {
        let mut all = Entities { edges: Owned::new(draft.edges.len()), vertices: Owned::new(draft.vertices.len()) };
        for (body, own) in draft.bodies.iter().enumerate() {
            for &(face, _) in own.shells.iter().flatten() {
                for &vertex in &draft.faces[face].inner {
                    all.vertices.known[vertex].insert(set[body]);
                }
                for &(edge, _) in draft.faces[face].loops.iter().flatten() {
                    all.edges.known[edge].insert(set[body]);
                    for end in draft.edges[edge].ends {
                        all.vertices.known[end].insert(set[body]);
                    }
                }
            }
        }
        all
    }

    /// The vertex that a set has in place of one that it may have in common with others
    fn vertex(&mut self, draft: &mut Draft, vertex: usize, set: usize, copies: &mut BTreeMap<usize, usize>) -> usize {
        if let Some(&copy) = copies.get(&vertex) {
            return copy;
        }
        let mut own = vertex;
        if !self.vertices.takes(vertex, set) {
            let mut copy = draft.vertices[vertex].clone();
            copy.from = self.vertices.of(&copy.from, set);
            own = draft.vertices.len();
            draft.vertices.push(copy);
        }
        copies.insert(vertex, own);
        own
    }

    /// Gives each set of bodies its own copies of the edges and vertices that it has in common with other sets.
    fn part(mut self, draft: &mut Draft, set: &[usize]) {
        for own in set.iter().copied().collect::<BTreeSet<usize>>() {
            let mine = (0..set.len()).filter(|&body| set[body] == own).flat_map(|body| draft.bodies[body].shells.iter().flatten().map(|side| side.0));
            let mine: BTreeSet<usize> = mine.collect();
            let mut vertices: BTreeMap<usize, usize> = BTreeMap::new();
            let mut edges: BTreeMap<usize, usize> = BTreeMap::new();
            let all: BTreeSet<usize> = mine.iter().flat_map(|&face| draft.faces[face].loops.iter().flatten()).map(|step| step.0).collect();
            for edge in all {
                let mut at = edge;
                if !self.edges.takes(edge, own) {
                    let mut copy = draft.edges[edge].clone();
                    copy.from = self.edges.of(&copy.from, own);
                    at = draft.edges.len();
                    draft.edges.push(copy);
                }
                let [start, end] = draft.edges[at].ends;
                let ends = [self.vertex(draft, start, own, &mut vertices), self.vertex(draft, end, own, &mut vertices)];
                draft.edges[at].ends = ends;
                edges.insert(edge, at);
            }
            for face in mine {
                for place in 0..draft.faces[face].inner.len() {
                    let vertex = self.vertex(draft, draft.faces[face].inner[place], own, &mut vertices);
                    draft.faces[face].inner[place] = vertex;
                }
                for step in draft.faces[face].loops.iter_mut().flatten() {
                    step.0 = edges[&step.0];
                }
                draft.faces[face].known = None;
            }
        }
        // What stands for something of another set stands for it no longer.
        for &edge in &self.edges.copied {
            draft.edges[edge].from = self.edges.of(&draft.edges[edge].from, self.edges.taken[&edge]);
        }
        for &vertex in &self.vertices.copied {
            draft.vertices[vertex].from = self.vertices.of(&draft.vertices[vertex].from, self.vertices.taken[&vertex]);
        }
    }
}

/// Ties the solids on one side to those on the other wherever they touch, or share a face already. Each keeps its own faces there.
pub fn tie(work: &mut Work, sides: [&Side; 2], tolerance: f64) -> Result<(), Fault> {
    let draft = work.model().draft();
    let is_ordered = |bodies: [usize; 2], faces: [usize; 2]| (0..2).all(|k| sides[k].has(bodies[k], faces[k]));
    let is_turned = |[a, b]: [usize; 2], [p, q]: [usize; 2]| is_ordered([b, a], [q, p]);
    let is_across = |bodies: [usize; 2], faces: [usize; 2]| is_ordered(bodies, faces) || is_turned(bodies, faces);
    let mut found = contacts(&draft, tolerance, &|bodies, faces| is_across(bodies, faces) && !work.is_tied(faces))?;
    for contact in &mut found {
        // The side that the caller names first comes first.
        if !is_ordered(contact.bodies, contact.faces) {
            contact.bodies.reverse();
            contact.faces.reverse();
        }
    }
    // Faces with a solid on each side
    let mut shared: Vec<([usize; 2], usize)> = Vec::new();
    for face in 0..draft.faces.len() {
        if let [(one, _), (other, _)] = draft.sides(face)[..] {
            if one != other && is_across([one, other], [face; 2]) {
                shared.push((if is_ordered([one, other], [face; 2]) { [one, other] } else { [other, one] }, face));
            }
        }
    }
    if found.is_empty() && shared.is_empty() {
        return Err(nothing("the two sides", tolerance));
    }
    let set = sets(&draft, &shared.iter().map(|one| one.1).collect());
    let places = found.iter().map(|contact| (contact.bodies, contact.at));
    let places = places.chain(shared.iter().map(|&(bodies, face)| (bodies, on_outline(&draft, face))));
    for (bodies, at) in places {
        if set[bodies[0]] == set[bodies[1]] {
            return Err(still_joined(&draft, bodies, at));
        }
    }
    work.apply_to_alike("tie faces", &mut |draft| {
        draft.tolerance = draft.tolerance.max(tolerance);
        let entities = Entities::new(draft, &set);
        let (mut common, mut deviation) = (Vec::new(), Deviation::default());
        if !found.is_empty() {
            (common, deviation) = common_parts(draft, &found, tolerance)?;
        }
        for &([one, other], face) in &shared {
            let mut copy = draft.faces[face].clone();
            copy.name = format!("{} of {}", copy.name, draft.bodies[other].name);
            let new = draft.faces.len();
            draft.faces.push(copy);
            draft.bodies[other].shells.iter_mut().flatten().filter(|side| side.0 == face).for_each(|side| side.0 = new);
            common.push(([one, other], [face, new]));
        }
        entities.part(draft, &set);
        // One tie for all faces between two sets
        let mut ties: BTreeMap<[usize; 2], [Vec<usize>; 2]> = BTreeMap::new();
        for (bodies, faces) in common {
            let own = bodies.map(|body| set[body]);
            let is_turned = ties.contains_key(&[own[1], own[0]]);
            let order = if is_turned { [1, 0] } else { [0, 1] };
            let tie = ties.entry(order.map(|k| own[k])).or_default();
            for k in 0..2 {
                tie[k].push(faces[order[k]]);
            }
        }
        Ok((deviation, ties.into_values().map(|sides| Tied { sides, tolerance }).collect()))
    })?;
    Ok(())
}

/// A place on a face's outline, or on the face if it has none
fn on_outline(draft: &Draft, face: usize) -> [f64; 3] {
    let own = &draft.faces[face];
    match own.loops.iter().flatten().next() {
        Some(step) => middle(draft, step.0),
        None => Region::new(draft, &own.surface, &own.loops).places(3).first().copied().unwrap_or([0.0; 3]),
    }
}

/// Lets the work remember which solids touch, before others take the place of some of them. Those that already share a face or are tied do as well.
pub fn note_touching(work: &mut Work, bodies: &[usize]) {
    let model = work.model();
    if model.topology().bodies.len() < 2 {
        return;
    }
    let draft = model.draft();
    let mut all: Vec<Touched> = touching(&draft, tolerance_of(model), &|both| both.iter().any(|body| bodies.contains(body)) && !work.may_overlap(both))
        .into_iter().map(|(bodies, at)| Touched { bodies, at }).collect();
    for face in 0..draft.faces.len() {
        let sides = draft.sides(face);
        if sides.len() == 2 && sides[0].0 != sides[1].0 && sides.iter().any(|side| bodies.contains(&side.0)) {
            all.push(Touched { bodies: [sides[0].0, sides[1].0], at: on_outline(&draft, face) });
        }
    }
    work.note_touching(all);
}

/// Refuses a model in which solids touch in a face and nothing says whether they are joined.
pub fn check_joined(work: &Work) -> Result<(), Fault> {
    let model = work.model();
    let draft = model.draft();
    if draft.bodies.len() < 2 {
        return Ok(());
    }
    let found = contacts(&draft, tolerance_of(model), &|both, faces| !work.is_tied(faces) && !work.may_overlap(both))?;
    let Some(first) = found.first() else { return Ok(()) };
    let names = first.bodies.map(|body| draft.bodies[body].name.clone());
    let more = if found.len() > 1 { format!(", and there are {} more such places", found.len() - 1) } else { String::new() };
    let detail = format!(
        "{} and {} touch here{}. Nothing says whether they are joined: `share` gives them the same nodes there, and `tie` ties two sides with nodes of their own", names[0], names[1], more
    );
    Err(Fault::new(TOUCHING_BODIES, Subject::Body(first.bodies[1] as u32), detail).at(first.at))
}
