//! A model on which steps are done and undone

use std::collections::BTreeMap;

use arena::Id;
use fault::{BAD_REQUEST, Fault, Subject};
use geom_api::{BodyKind, Geometry};
use geom_api::vector::Vector;
use geom_model::{Draft, Model, Origins};
use section::Section;
use virtual_topo::Deviation;

use crate::{GROUP_LOST, GROUP_MIXED, INSIDE_OUT};

/// Entities under a name, to which loads and supports attach. Every step carries them on or is refused.
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub name: String,
    /// Bodies, faces, edges and vertices, by their numbers in the model. For a face of a sheet, `Face` and `Back` are its two sides.
    pub members: Vec<Subject>,
}

/// Faces of solids that lie on each other, and are held together without being one
#[derive(Clone, Debug, PartialEq)]
pub struct Tied {
    pub sides: [Vec<usize>; 2],
    /// How far apart they may be
    pub tolerance: f64,
}

/// An entity as people know it
#[derive(Clone, Debug, PartialEq)]
pub struct Named {
    pub subject: Subject,
    pub name: String,
}

/// What a step did
#[derive(Clone, Debug)]
pub struct Change {
    pub what: String,
    /// Of all solids together, before and after, with what shells and beams stand for
    pub volume: [f64; 2],
    /// Of all faces together
    pub area: [f64; 2],
    /// How far a face or an edge now is from where it was, where one took the place of another
    pub deviation: Deviation,
    /// Each entity that stands for several of the model before, with those
    pub joined: Vec<(Named, Vec<Named>)>,
    /// What is no more, with its numbers from before
    pub removed: Vec<Named>,
    /// What stands for nothing that was there
    pub added: Vec<Named>,
}

/// Two solids that touched, of which sheets or wires have taken the place of at least one
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Touched {
    /// By their numbers now
    pub bodies: [usize; 2],
    pub at: Vector,
}

/// Solids that may be where others are, by their numbers now
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Loose {
    pub bodies: Vec<usize>,
    /// Those of which one knows that they are, each pair with the lesser number first
    pub pairs: Vec<[usize; 2]>,
    /// Those of the bodies that aren't joined to each other where they only touch either, or where nobody can say which of both it is
    pub apart: Vec<usize>,
}

impl Loose {
    /// With the bodies that came from these. `from` says for each new one where it came from.
    pub(crate) fn led_on(&self, from: &[Vec<usize>]) -> Loose {
        let came = |after: usize, before: usize| from[after].contains(&before);
        let after = |all: &[usize]| -> Vec<usize> { (0..from.len()).filter(|&after| all.iter().any(|&before| came(after, before))).collect() };
        let is_pair = |a: usize, b: usize| self.pairs.iter().any(|&[p, q]| came(a, p) && came(b, q) || came(a, q) && came(b, p));
        let pairs = (0..from.len()).flat_map(|a| (a + 1..from.len()).map(move |b| [a, b])).filter(|&[a, b]| !self.pairs.is_empty() && is_pair(a, b)).collect();
        Loose { bodies: after(&self.bodies), pairs, apart: after(&self.apart) }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct State {
    pub model: Model,
    pub groups: Vec<Group>,
    /// Solids that aren't closed
    pub open: Vec<Fault>,
    /// How thick the walls are for which faces of sheets stand, by the face's number
    pub faces: BTreeMap<usize, Section>,
    /// The same for edges of wires, which stand for members of a frame
    pub edges: BTreeMap<usize, Section>,
    pub ties: Vec<Tied>,
    pub touched: Vec<Touched>,
    pub loose: Loose,
    /// For each body, those from which it came since `follow_bodies`
    pub followed: Vec<Vec<usize>>,
}

/// A model, its groups and all steps so far
#[derive(Clone, Debug)]
pub struct Work {
    now: State,
    before: Vec<State>,
    changes: Vec<Change>,
}

/// Names and origins of one kind of entity
struct Kind<'a> {
    subject: fn(u32) -> Subject,
    before: Vec<&'a str>,
    after: Vec<&'a str>,
    origins: &'a [Vec<usize>],
}

fn kinds<'a>(before: &'a Model, after: &'a Model, origins: &'a Origins) -> [Kind<'a>; 4] {
    let (a, b) = (before.topology(), after.topology());
    [
        Kind {
            subject: Subject::Body,
            before: a.bodies.ids().map(|id| a.bodies[id].name.as_str()).collect(),
            after: b.bodies.ids().map(|id| b.bodies[id].name.as_str()).collect(),
            origins: &origins.bodies,
        },
        Kind {
            subject: Subject::Face,
            before: a.faces.ids().map(|id| a.faces[id].name.as_str()).collect(),
            after: b.faces.ids().map(|id| b.faces[id].name.as_str()).collect(),
            origins: &origins.faces,
        },
        Kind {
            subject: Subject::Edge,
            before: a.edges.ids().map(|id| a.edges[id].name.as_str()).collect(),
            after: b.edges.ids().map(|id| b.edges[id].name.as_str()).collect(),
            origins: &origins.edges,
        },
        Kind {
            subject: Subject::Vertex,
            before: a.vertices.ids().map(|id| a.vertices[id].name.as_str()).collect(),
            after: b.vertices.ids().map(|id| b.vertices[id].name.as_str()).collect(),
            origins: &origins.vertices,
        },
    ]
}

/// The kind of a member and its number
pub(crate) fn place_of(member: &Subject) -> Option<(usize, usize)> {
    match member {
        Subject::Body(id) => Some((0, *id as usize)),
        Subject::Face(id) => Some((1, *id as usize)),
        Subject::Edge(id) => Some((2, *id as usize)),
        Subject::Vertex(id) => Some((3, *id as usize)),
        Subject::Back(id) => Some((4, *id as usize)),
        _ => None,
    }
}

pub(crate) fn name_of(model: &Model, subject: &Subject) -> String {
    let all = model.topology();
    match place_of(subject) {
        Some((0, number)) => all.bodies[Id::new(number)].name.clone(),
        Some((1, number)) => all.faces[Id::new(number)].name.clone(),
        Some((2, number)) => all.edges[Id::new(number)].name.clone(),
        Some((3, number)) => all.vertices[Id::new(number)].name.clone(),
        Some((_, number)) => format!("the back of {}", all.faces[Id::new(number)].name),
        None => subject.to_string(),
    }
}

/// The groups with the entities that now stand for their members. If several faces, edges or vertices become one only where they lie on each other, a group
/// that has one of them has the new one. Bodies don't lie on each other.
fn carried(groups: &[Group], kinds: &[Kind; 4], are_alike: bool) -> Result<Vec<Group>, Fault> {
    let mut all = Vec::new();
    for group in groups {
        let mut members = Vec::new();
        for (number, kind) in kinds.iter().enumerate() {
            let own: Vec<usize> = group.members.iter().filter_map(place_of).filter(|place| place.0 == number).map(|place| place.1).collect();
            let mut is_kept = vec![false; own.len()];
            for (after, from) in kind.origins.iter().enumerate() {
                let within = from.iter().filter(|old| own.contains(old)).count();
                if within == 0 {
                    continue;
                }
                // A load on a face mustn't grow onto the one beside it. A vertex has no extent, so it can take in others.
                if within < from.len() && number != 3 && (number == 0 || !are_alike) {
                    let detail = format!("{} would be joined with something outside of the group {}", kind.after[after], group.name);
                    return Err(Fault::new(GROUP_MIXED, (kind.subject)(from[0] as u32), detail));
                }
                members.push((kind.subject)(after as u32));
                for (old, is_kept) in own.iter().zip(is_kept.iter_mut()) {
                    *is_kept |= from.contains(old);
                }
            }
            if let Some(lost) = is_kept.iter().position(|is_kept| !is_kept) {
                let detail = format!("{} would be gone, and the group {} needs it", kind.before[own[lost]], group.name);
                return Err(Fault::new(GROUP_LOST, (kind.subject)(own[lost] as u32), detail));
            }
        }
        all.push(Group { name: group.name.clone(), members });
    }
    Ok(all)
}

/// The ties with the faces that now stand for theirs
fn carried_ties(ties: &[Tied], kinds: &[Kind; 4], are_alike: bool) -> Result<Vec<Tied>, Fault> {
    let one = |tie: &Tied, side: usize| {
        let members = tie.sides[side].iter().map(|&face| Subject::Face(face as u32)).collect();
        let carried = carried(&[Group { name: String::from("of a tie"), members }], kinds, are_alike)?;
        Ok(carried[0].members.iter().filter_map(place_of).map(|place| place.1).collect::<Vec<usize>>())
    };
    ties.iter().map(|tie| Ok(Tied { sides: [one(tie, 0)?, one(tie, 1)?], tolerance: tie.tolerance })).collect()
}

/// The volume and the area of all together
pub(crate) fn sums(model: &Model, faces: &BTreeMap<usize, Section>, edges: &BTreeMap<usize, Section>) -> [f64; 2] {
    let all = model.topology();
    let of = |section: &Section| section.extent().unwrap_or(0.0);
    let solids: f64 = all.bodies.ids().map(|body| model.volume(body).value).sum();
    let shells: f64 = faces.iter().map(|(&face, section)| of(section) * model.area(Id::new(face)).value).sum();
    let beams: f64 = edges.iter().map(|(&edge, section)| of(section) * model.length(Id::new(edge)).value).sum();
    let area: f64 = all.faces.ids().map(|face| model.area(face).value).sum();
    // A sum of nothing is -0.
    [solids + shells + beams + 0.0, area + 0.0]
}

/// A draft after some edits
struct Edited<T> {
    draft: Draft,
    deviation: Deviation,
    works: Vec<T>,
    failed: Vec<(T, Fault)>,
}

/// Does as many edits as possible one after the other. One that fails is tried again after the others, since they may have been in its way.
/// If `is_careful`, what an edit changed is measured at once, and it fails if that doesn't fit.
fn edited<T: Clone>(draft: Draft, items: &[T], is_careful: bool, edit: &mut dyn FnMut(&mut Draft, &T) -> Result<Deviation, Fault>) -> Edited<T> {
    let mut all = Edited { draft, deviation: Deviation::default(), works: Vec::new(), failed: Vec::new() };
    let mut open = items.to_vec();
    loop {
        for item in &open {
            // An edit that fails may leave traces, so the draft before it counts.
            let kept = all.draft.clone();
            let done = edit(&mut all.draft, item).and_then(|more| if is_careful { all.draft.settle().map(|_| more) } else { Ok(more) });
            match done {
                Ok(more) => {
                    all.deviation = all.deviation.or(more);
                    all.works.push(item.clone());
                }
                Err(fault) => {
                    all.draft = kept;
                    all.failed.push((item.clone(), fault));
                }
            }
        }
        if all.failed.is_empty() || all.failed.len() == open.len() {
            return all;
        }
        open = std::mem::take(&mut all.failed).into_iter().map(|(item, _)| item).collect();
    }
}

impl Work {
    /// `open` are the faults of solids that aren't closed, as an importer finds them.
    pub fn new(model: Model, open: Vec<Fault>) -> Work {
        let followed = (0..model.topology().bodies.len()).map(|body| vec![body]).collect();
        let now = State { model, groups: Vec::new(), open, faces: BTreeMap::new(), edges: BTreeMap::new(), ties: Vec::new(), touched: Vec::new(), loose: Loose::default(), followed };
        Work { now, before: Vec::new(), changes: Vec::new() }
    }

    pub fn model(&self) -> &Model {
        &self.now.model
    }

    /// Solids that aren't closed. As long as there are any, the model can't be meshed.
    pub fn open(&self) -> &[Fault] {
        &self.now.open
    }

    pub fn groups(&self) -> &[Group] {
        &self.now.groups
    }

    pub fn changes(&self) -> &[Change] {
        &self.changes
    }

    /// Names some entities. More members come to a group that is already there.
    pub fn add_to_group(&mut self, name: &str, members: &[Subject]) -> Result<(), Fault> {
        let all = self.now.model.topology();
        // Only the faces of sheets have two sides that a user can reach.
        let counts = [all.bodies.len(), all.faces.len(), all.edges.len(), all.vertices.len(), all.faces.len()];
        for member in members {
            if !place_of(member).is_some_and(|(kind, number)| number < counts[kind]) {
                return Err(Fault::new(BAD_REQUEST, member.clone(), format!("the model has no such thing for the group {}", name)));
            }
        }
        if !self.now.groups.iter().any(|group| group.name == name) {
            self.now.groups.push(Group { name: String::from(name), members: Vec::new() });
        }
        let group = self.now.groups.iter_mut().find(|group| group.name == name).expect("it was just made");
        for member in members {
            if !group.members.contains(member) {
                group.members.push(member.clone());
            }
        }
        Ok(())
    }

    /// Forgets a group, so that its members may go. False if there is none of this name.
    pub fn drop_group(&mut self, name: &str) -> bool {
        let count = self.now.groups.len();
        self.now.groups.retain(|group| group.name != name);
        self.now.groups.len() < count
    }

    /// Takes the last step back, with what happened to groups since then. False if there is none.
    pub fn undo(&mut self) -> bool {
        let Some(before) = self.before.pop() else { return false };
        self.now = before;
        self.changes.pop();
        true
    }

    /// Does one step: `edit` changes a draft and says how far something moved. If it can't be done, nothing has changed.
    pub fn apply(&mut self, what: &str, edit: &mut dyn FnMut(&mut Draft) -> Result<Deviation, Fault>) -> Result<&Change, Fault> {
        self.can_change()?;
        let mut draft = self.now.model.draft();
        let deviation = edit(&mut draft)?;
        let (state, change) = self.finished(what, draft, deviation, false)?;
        Ok(self.record(state, change))
    }

    /// Does one step that makes one of several entities only where they lie on each other, so that a load on one of them is a load on the new one. The ties
    /// that it makes have faces of the draft.
    pub fn apply_to_alike(&mut self, what: &str, edit: &mut dyn FnMut(&mut Draft) -> Result<(Deviation, Vec<Tied>), Fault>) -> Result<&Change, Fault> {
        self.can_change()?;
        let mut draft = self.now.model.draft();
        let (deviation, ties) = edit(&mut draft)?;
        let (state, change) = self.finished_with(what, draft, deviation, true, &ties)?;
        Ok(self.record(state, change))
    }

    /// Faces that are held together without being one
    pub fn ties(&self) -> &[Tied] {
        &self.now.ties
    }

    /// Whether a tie holds two faces together
    pub fn is_tied(&self, faces: [usize; 2]) -> bool {
        self.now.ties.iter().any(|tie| [[0, 1], [1, 0]].iter().any(|way| (0..2).all(|k| tie.sides[way[k]].contains(&faces[k]))))
    }

    /// Remembers solids that touch. Those that are still solids after the next step of `stand_in` are forgotten there, since one can see that they touch.
    pub fn note_touching(&mut self, touching: Vec<Touched>) {
        self.now.touched.extend(touching);
    }

    /// Some solids may be where others are from now on, each pair of which one knows it with the lesser number first.
    pub fn let_overlap(&mut self, more: Loose) {
        let own = &mut self.now.loose;
        own.bodies.extend(more.bodies);
        own.pairs.extend(more.pairs);
        own.bodies.sort_unstable();
        own.bodies.dedup();
        own.pairs.sort_unstable();
        own.pairs.dedup();
        own.apart.extend(more.apart);
        own.apart.sort_unstable();
        own.apart.dedup();
    }

    pub fn loose(&self) -> &Loose {
        &self.now.loose
    }

    /// Whether nothing joins two solids where they meet, because they are in the same place somewhere and may be, or because they are to stay apart
    pub fn may_overlap(&self, [a, b]: [usize; 2]) -> bool {
        let own = &self.now.loose;
        own.pairs.contains(&[a.min(b), a.max(b)]) || own.apart.contains(&a) && own.apart.contains(&b)
    }

    /// From now on, `followed` says from which of the present bodies each one came.
    pub fn follow_bodies(&mut self) {
        self.now.followed = (0..self.now.model.topology().bodies.len()).map(|body| vec![body]).collect();
    }

    /// For each body the numbers of those from which it came, as they were when `follow_bodies` was called, or in the file
    pub fn followed(&self) -> &[Vec<usize>] {
        &self.now.followed
    }

    /// Bodies that touched when both were solids
    pub fn touched(&self) -> &[Touched] {
        &self.now.touched
    }

    pub(crate) fn record(&mut self, state: State, change: Change) -> &Change {
        self.before.push(std::mem::replace(&mut self.now, state));
        self.changes.push(change);
        &self.changes[self.changes.len() - 1]
    }

    /// Those that `followed` has for some present bodies together
    pub(crate) fn first_of(&self, bodies: &[usize]) -> Vec<usize> {
        let mut first: Vec<usize> = bodies.iter().flat_map(|&body| self.now.followed[body].iter().copied()).collect();
        first.sort_unstable();
        first.dedup();
        first
    }

    pub(crate) fn state(&self) -> &State {
        &self.now
    }

    /// Of all solids together, with what shells and beams stand for
    pub fn volume(&self) -> f64 {
        self.sums()[0]
    }

    /// The volume and the area of all together
    pub(crate) fn sums(&self) -> [f64; 2] {
        sums(&self.now.model, &self.now.faces, &self.now.edges)
    }

    /// Does the same to many things in one step, and leaves out those with which it can't be done. They come back with the reason. The step
    /// isn't recorded if nothing is left of it.
    pub fn apply_each<T: Clone>(
        &mut self, what: &str, items: &[T], edit: &mut dyn FnMut(&mut Draft, &T) -> Result<Deviation, Fault>,
    ) -> Vec<(T, Fault)> {
        if let Err(fault) = self.can_change() {
            return items.iter().map(|item| (item.clone(), fault.clone())).collect();
        }
        let draft = self.now.model.draft();
        let (mut done, mut failed) = (None, Vec::new());
        for is_careful in [false, true] {
            // Mostly all go together. If not, a look after each one tells which one can't.
            let all = edited(draft.clone(), items, is_careful, edit);
            let is_nothing = all.works.is_empty();
            let finished = if is_nothing { None } else { self.finished(what, all.draft, all.deviation, false).ok() };
            if is_nothing || finished.is_some() {
                (done, failed) = (finished, all.failed);
                break;
            }
            if is_careful {
                (done, failed) = self.parted(what, &draft, all.works, edit);
                failed.extend(all.failed);
            }
        }
        if let Some((state, change)) = done {
            self.record(state, change);
        }
        failed
    }

    /// The state after as many of some items as can go together, each of which works but not all at once. Halves of the list tell which ones
    /// are in the way.
    fn parted<T: Clone>(
        &self, what: &str, draft: &Draft, items: Vec<T>, edit: &mut dyn FnMut(&mut Draft, &T) -> Result<Deviation, Fault>,
    ) -> (Option<(State, Change)>, Vec<(T, Fault)>) {
        let (mut good, mut done, mut failed): (Vec<T>, _, _) = (Vec::new(), None, Vec::new());
        let mut open: Vec<Vec<T>> = vec![items];
        while let Some(mut list) = open.pop() {
            let mut tried = good.clone();
            tried.extend_from_slice(&list);
            let all = edited(draft.clone(), &tried, true, edit);
            match self.finished(what, all.draft, all.deviation, false) {
                Ok(state) => {
                    failed.extend(all.failed);
                    if all.works.len() > good.len() {
                        (good, done) = (all.works, Some(state));
                    }
                }
                Err(fault) if list.len() == 1 => failed.push((list.remove(0), fault)),
                Err(_) => {
                    let second = list.split_off(list.len() / 2);
                    open.push(second);
                    open.push(list);
                }
            }
        }
        (done, failed)
    }

    fn finished(&self, what: &str, draft: Draft, deviation: Deviation, are_alike: bool) -> Result<(State, Change), Fault> {
        self.finished_with(what, draft, deviation, are_alike, &[])
    }

    fn finished_with(&self, what: &str, draft: Draft, deviation: Deviation, are_alike: bool, new_ties: &[Tied]) -> Result<(State, Change), Fault> {
        let old = &self.now.model;
        let finished = draft.finish()?;
        let model = finished.model;
        if self.now.open.is_empty() {
            if let Some(fault) = finished.open.first() {
                return Err(fault.clone());
            }
        }
        if finished.open.is_empty() {
            let all = model.topology();
            for body in all.bodies.ids().filter(|&body| all.bodies[body].kind == BodyKind::Solid) {
                let volume = model.volume(body).value;
                if !(volume > 0.0) {
                    let detail = format!("the volume of {} would be {:.6e}", all.bodies[body].name, volume);
                    return Err(Fault::new(INSIDE_OUT, Subject::Body(body.number()), detail));
                }
            }
        }
        let kinds = kinds(old, &model, &finished.origins);
        let groups = carried(&self.now.groups, &kinds, are_alike)?;
        let mut ties = carried_ties(&self.now.ties, &kinds, are_alike)?;
        ties.extend(new_ties.iter().map(|tie| {
            let sides = tie.sides.each_ref().map(|side| side.iter().filter_map(|&face| finished.faces[face]).collect());
            Tied { sides, tolerance: tie.tolerance }
        }));
        let (mut joined, mut removed, mut added) = (Vec::new(), Vec::new(), Vec::new());
        for kind in &kinds {
            let old = |number: usize| Named { subject: (kind.subject)(number as u32), name: String::from(kind.before[number]) };
            let mut is_kept = vec![false; kind.before.len()];
            for (after, from) in kind.origins.iter().enumerate() {
                let new = Named { subject: (kind.subject)(after as u32), name: String::from(kind.after[after]) };
                from.iter().for_each(|&old| is_kept[old] = true);
                match from.len() {
                    0 => added.push(new),
                    1 => {}
                    _ => joined.push((new, from.iter().map(|&from| old(from)).collect())),
                }
            }
            removed.extend(is_kept.iter().enumerate().filter(|(_, is_kept)| !**is_kept).map(|(number, _)| old(number)));
        }
        let ([volume, area], [new_volume, new_area]) = (self.sums(), sums(&model, &BTreeMap::new(), &BTreeMap::new()));
        let change =
            Change { what: String::from(what), volume: [volume, new_volume], area: [area, new_area], deviation, joined, removed, added };
        let followed = finished.origins.bodies.iter().map(|from| self.first_of(from)).collect();
        let loose = self.now.loose.led_on(&finished.origins.bodies);
        Ok((State { model, groups, open: finished.open, faces: BTreeMap::new(), edges: BTreeMap::new(), ties, touched: Vec::new(), loose, followed }, change))
    }
}

impl std::fmt::Display for Change {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let [from, to] = self.volume;
        write!(f, "{}: volume {:.9e} to {:.9e} ({:+.3e}), area {:.9e} to {:.9e}", self.what, from, to, to - from, self.area[0], self.area[1])?;
        if self.deviation.distance > 0.0 {
            let [x, y, z] = self.deviation.at;
            write!(f, ", up to {:.3e} away from what was there, at ({}, {}, {})", self.deviation.distance, x, y, z)?;
        }
        let count = |list: usize, what: &str| if list > 0 { format!("; {} {}", list, what) } else { String::new() };
        f.write_str(&count(self.joined.len(), "entities stand for several"))?;
        f.write_str(&count(self.removed.len(), "are gone"))?;
        f.write_str(&count(self.added.len(), "are new"))
    }
}
