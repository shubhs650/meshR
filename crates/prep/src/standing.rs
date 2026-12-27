//! Steps after which other kinds of entities stand for those before, as a sheet does for a thin solid

use std::collections::{BTreeMap, BTreeSet};

use fault::{Fault, NOT_SUPPORTED, Subject};
use geom_api::{BodyKind, Geometry};
use geom_model::{Draft, Model, Origins};
use section::Section;
use virtual_topo::Deviation;

use crate::work::{Change, Group, Named, State, Tied, Touched, Work, name_of, place_of, sums};
use crate::{GROUP_LOST, GROUP_MIXED};

/// What a step makes of the model
pub struct Standing {
    /// Its entities have their own numbers in `from`.
    pub draft: Draft,
    /// Entities of the model before, each with one of the draft that stands for it
    pub pairs: Vec<(Subject, Subject)>,
    /// By the numbers of faces and edges in the draft
    pub faces: BTreeMap<usize, Section>,
    pub edges: BTreeMap<usize, Section>,
    pub deviation: Deviation,
}

/// The number that an entity of a draft has in the finished model, or None if nothing needed it
fn finished_as(subject: &Subject, origins: &Origins) -> Option<Subject> {
    let find = |from: &[Vec<usize>], number: u32| from.iter().position(|from| from.contains(&(number as usize))).map(|at| at as u32);
    match *subject {
        Subject::Body(number) => find(&origins.bodies, number).map(Subject::Body),
        Subject::Face(number) => find(&origins.faces, number).map(Subject::Face),
        Subject::Back(number) => find(&origins.faces, number).map(Subject::Back),
        Subject::Edge(number) => find(&origins.edges, number).map(Subject::Edge),
        Subject::Vertex(number) => find(&origins.vertices, number).map(Subject::Vertex),
        _ => None,
    }
}

/// The groups with what stands for their members
fn led_on(groups: &[Group], pairs: &[(Subject, Subject)], name: &dyn Fn(&Subject) -> String) -> Result<Vec<Group>, Fault> {
    let mut all = Vec::new();
    for group in groups {
        let mut members: Vec<Subject> = Vec::new();
        for member in &group.members {
            let before = members.len();
            let mut is_kept = false;
            for (_, new) in pairs.iter().filter(|pair| pair.0 == *member) {
                is_kept = true;
                // A load on a face mustn't grow. An edge at the end of a wall stands for the whole end, and so does each part of it.
                let is_wide = matches!(new, Subject::Body(_) | Subject::Face(_) | Subject::Back(_));
                let other = pairs.iter().find(|(old, other)| other == new && !group.members.contains(old));
                if let Some((old, _)) = other.filter(|_| is_wide) {
                    let detail = format!("{} and {} would become one, and only the first is in the group {}", name(member), name(old), group.name);
                    return Err(Fault::new(GROUP_MIXED, member.clone(), detail));
                }
                if !members.contains(new) {
                    members.push(new.clone());
                }
            }
            if !is_kept {
                let detail = format!("nothing would stand for {}, and the group {} needs it", name(member), group.name);
                return Err(Fault::new(GROUP_LOST, member.clone(), detail));
            }
            members[before..].sort_by_key(place_of);
        }
        all.push(Group { name: group.name.clone(), members });
    }
    Ok(all)
}

/// The ties, whose faces still have to be those of solids
fn ties_led_on(ties: &[Tied], pairs: &[(Subject, Subject)], new: &Model, name: &dyn Fn(&Subject) -> String) -> Result<Vec<Tied>, Fault> {
    let all = new.topology();
    let of_solids: BTreeSet<u32> = all.bodies.ids().filter(|&body| all.bodies[body].kind == BodyKind::Solid)
        .flat_map(|body| &all.bodies[body].shells).flat_map(|&shell| &all.shells[shell].faces).map(|side| side.face.number()).collect();
    let mut made = Vec::new();
    for tie in ties {
        let mut sides = [Vec::new(), Vec::new()];
        for (side, own) in sides.iter_mut().zip(&tie.sides) {
            for &face in own {
                let old = Subject::Face(face as u32);
                let now = pairs.iter().filter(|pair| pair.0 == old).map(|pair| if let Subject::Face(face) = pair.1 { of_solids.get(&face) } else { None });
                let now: Vec<Option<&u32>> = now.collect();
                if now.is_empty() || now.contains(&None) {
                    let detail = format!("{} is held by a tie, and its body would no longer be a solid. Tie or link it after this step", name(&old));
                    return Err(Fault::new(GROUP_LOST, old, detail));
                }
                side.extend(now.into_iter().flatten().map(|&face| face as usize));
            }
        }
        made.push(Tied { sides, tolerance: tie.tolerance });
    }
    Ok(made)
}

/// The bodies that touched and are no longer both solids
fn touched_led_on(touched: &[Touched], pairs: &[(Subject, Subject)], new: &Model) -> Vec<Touched> {
    let find = |body: usize| pairs.iter().find_map(|pair| if let (true, Subject::Body(now)) = (pair.0 == Subject::Body(body as u32), &pair.1) { Some(*now as usize) } else { None });
    let all = touched.iter().filter_map(|one| Some(Touched { bodies: [find(one.bodies[0])?, find(one.bodies[1])?], at: one.at }));
    let bodies = new.topology().bodies.items();
    all.filter(|one| one.bodies.iter().any(|&body| bodies[body].kind != BodyKind::Solid)).collect()
}

impl Work {
    /// Does a step after which other entities stand for those before. They may be of another kind: an edge for the end of a wall.
    pub fn stand_in(&mut self, what: &str, standing: Standing) -> Result<&Change, Fault> {
        if let Some(fault) = self.open().first() {
            return Err(fault.clone());
        }
        let finished = standing.draft.finish()?;
        if let Some(fault) = finished.open.first() {
            return Err(fault.clone());
        }
        let (old, new) = (self.model(), &finished.model);
        let pairs: Vec<(Subject, Subject)> =
            standing.pairs.into_iter().filter_map(|(old, new)| Some((old, finished_as(&new, &finished.origins)?))).collect();
        let section = |own: BTreeMap<usize, Section>, origins: &[Vec<usize>]| -> BTreeMap<usize, Section> {
            let find = |number: usize| origins.iter().position(|from| from.contains(&number));
            own.into_iter().filter_map(|(number, section)| Some((find(number)?, section))).collect()
        };
        let faces = section(standing.faces, &finished.origins.faces);
        let edges = section(standing.edges, &finished.origins.edges);
        let groups = led_on(self.groups(), &pairs, &|subject| name_of(old, subject))?;
        let touched = touched_led_on(self.touched(), &pairs, new);
        let ties = ties_led_on(self.ties(), &pairs, new, &|subject| name_of(old, subject))?;

        let named = |model, subject: &Subject| Named { subject: subject.clone(), name: name_of(model, subject) };
        let (mut joined, mut added) = (Vec::new(), Vec::new());
        for subject in new.topology().subjects() {
            let is_same = |other: &Subject| *other == subject || matches!((other, &subject), (Subject::Back(a), Subject::Face(b)) if a == b);
            let from: Vec<Named> = pairs.iter().filter(|(old, new)| is_same(new) && !matches!(old, Subject::Back(_))).map(|pair| named(old, &pair.0)).collect();
            match from.len() {
                0 => added.push(named(new, &subject)),
                1 => {}
                _ => joined.push((named(new, &subject), from)),
            }
        }
        let is_gone = |subject: &Subject| !pairs.iter().any(|pair| pair.0 == *subject);
        let removed = old.topology().subjects().into_iter().filter(is_gone).map(|subject| named(old, &subject)).collect();
        let ([volume, area], [new_volume, new_area]) = (self.sums(), sums(new, &faces, &edges));
        let change = Change {
            what: String::from(what), volume: [volume, new_volume], area: [area, new_area], deviation: standing.deviation, joined, removed, added,
        };
        let of_body = |body: usize| -> Vec<usize> {
            let is_it = |new: &Subject| *new == Subject::Body(body as u32);
            pairs.iter().filter(|pair| is_it(&pair.1)).filter_map(|pair| if let Subject::Body(old) = pair.0 { Some(old as usize) } else { None }).collect()
        };
        let from: Vec<Vec<usize>> = (0..new.topology().bodies.len()).map(of_body).collect();
        let followed = from.iter().map(|from| self.first_of(from)).collect();
        let loose = self.loose().led_on(&from);
        Ok(self.record(State { model: finished.model, groups, open: Vec::new(), faces, edges, ties, touched, loose, followed }, change))
    }

    /// The thickness of what a face of a sheet stands for, if a step found it
    pub fn section_of_face(&self, face: usize) -> Option<&Section> {
        self.state().faces.get(&face)
    }

    /// The section of the member that an edge stands for, if a step found it
    pub fn section_of_edge(&self, edge: usize) -> Option<&Section> {
        self.state().edges.get(&edge)
    }

    /// Steps that change faces and edges don't know yet what becomes of sections.
    pub fn can_change(&self) -> Result<(), Fault> {
        if self.state().faces.is_empty() && self.state().edges.is_empty() {
            return Ok(());
        }
        let detail = String::from("solids have become shells or beams already, and the model can't change any more. Such steps have to come first");
        Err(Fault::new(NOT_SUPPORTED, Subject::Request, detail))
    }
}
