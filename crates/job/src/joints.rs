//! What holds shells, beams and points to other things

use std::collections::BTreeSet;

use assembly::{End, NOTHING_TOUCHES, Sections, TOUCHING_BODIES, tolerance_of};
use fault::{BAD_REQUEST, Fault, NOT_SUPPORTED, Subject};
use geom_api::{BodyKind, Geometry};
use mesh_core::Entity;
use prep::Touched;
use pipeline::{Linked, Point, Request, Sprung};
use section::Section;

use crate::parse::{Job, Joint, Role};
use crate::select::Kind;
use crate::{Prepared, found, request};

/// The ends that rest on something. `is_end` and `is_floor` are as for `assembly::ends`.
fn ends(
    prepared: &Prepared, request: &Request, within: Option<f64>, is_end: &dyn Fn(usize, &Subject) -> bool, is_floor: &dyn Fn(usize, usize) -> bool,
) -> Result<Vec<End>, Fault> {
    let model = prepared.model();
    let mut faces: Vec<Option<Section>> = vec![None; model.topology().faces.len()];
    let mut edges: Vec<Option<Section>> = vec![None; model.topology().edges.len()];
    request.faces.iter().for_each(|(face, section, _)| faces[face.index()] = Some(section.clone()));
    request.edges.iter().for_each(|(edge, section, _)| edges[edge.index()] = Some(section.clone()));
    let sections = Sections { of_face: &|face| faces[face].clone(), of_edge: &|edge| edges[edge].clone() };
    assembly::ends(&model.draft(), &sections, tolerance_of(model), within, is_end, is_floor)
}

/// What one line links
fn ends_of(prepared: &Prepared, request: &Request, line: u32, joint: &Joint) -> Result<Vec<End>, Fault> {
    let named = |fault: Fault| Fault { detail: format!("line {} of the job: {}", line, fault.detail), ..fault };
    let Some([first, second]) = &joint.sides else { return ends(prepared, request, joint.within, &|_, _| true, &|_, _| true).map_err(named) };
    let [own, others]: [BTreeSet<u32>; 2] = [found(prepared, line, first)?.into_iter().collect(), found(prepared, line, second)?.into_iter().collect()];
    let is_end = |body: usize, end: &Subject| match (first.kind, end) {
        (Kind::Body, _) => own.contains(&(body as u32)),
        (Kind::Edge, Subject::Edge(number)) | (Kind::Vertex, Subject::Vertex(number)) => own.contains(number),
        _ => false,
    };
    let is_floor = |body: usize, face: usize| others.contains(&(if second.kind == Kind::Body { body } else { face } as u32));
    ends(prepared, request, joint.within, &is_end, &is_floor).map_err(named)
}

/// Links and points, as lines of the job say
pub fn give_joints(job: &Job, prepared: &Prepared, request: &mut Request) -> Result<(), Fault> {
    for (line, joint) in job.joints.iter().chain(&prepared.joints) {
        let all = ends_of(prepared, request, *line, joint)?;
        if all.is_empty() {
            let detail = format!("line {} of the job: no free edge of a shell and no free end of a beam rests on a face there. A distance after `within` closes gaps", line);
            return Err(Fault::new(NOTHING_TOUCHES, Subject::Line(*line), detail));
        }
        if let Some(end) = all.iter().find(|end| end.is_flat) {
            let detail = format!(
                "line {} of the job: this wall goes on along another body and doesn't stand on it, and a link can't hold it there. `unite` before `idealise` makes one shell of two walls that go on into each other",
                line
            );
            return Err(Fault::new(NOT_SUPPORTED, end.end.clone(), detail).at(end.at));
        }
        for end in all {
            let entity = match end.end {
                Subject::Vertex(vertex) => Entity::Vertex(vertex),
                Subject::Edge(edge) => Entity::Edge(edge),
                _ => continue,
            };
            let faces = end.faces.iter().map(|&face| face as u32);
            match request.links.iter_mut().find(|link| link.end == entity) {
                Some(known) => {
                    known.faces.extend(faces);
                    known.faces.sort_unstable();
                    known.faces.dedup();
                    known.away = known.away.max(end.away);
                    known.is_flush = known.is_flush && end.is_flush;
                }
                None => request.links.push(Linked { end: entity, faces: faces.collect(), away: end.away, is_flush: end.is_flush }),
            }
        }
    }

    request.points = job.points.iter().map(|(_, name, at)| Point { name: name.clone(), at: *at, holds: None, mass: 0.0 }).collect();
    let mut is_held = vec![false; job.points.len()];
    for (line, name, role) in &job.roles {
        let wrong = |detail: String| Fault::new(BAD_REQUEST, Subject::Line(*line), detail);
        let find = |name: &String| job.points.iter().position(|point| point.1 == *name).ok_or_else(|| wrong(format!("there is no `point` with the name `{}`", name)));
        let point = find(name)?;
        is_held[point] = is_held[point] || !matches!(role, Role::Mass(_));
        match role {
            Role::Couple(hold, selection) => {
                if request.points[point].holds.is_some() {
                    return Err(wrong(format!("the point `{}` holds something already", name)));
                }
                request.points[point].holds = Some((*hold, found(prepared, *line, selection)?));
            }
            Role::Mass(mass) => request.points[point].mass += mass,
            Role::Spring(stiffness, other) => {
                let other = other.as_ref().map(find).transpose()?;
                if other == Some(point) {
                    return Err(wrong(format!("a spring from `{}` to itself does nothing", name)));
                }
                other.into_iter().for_each(|other| is_held[other] = true);
                request.springs.push(Sprung { point, other, stiffness: *stiffness });
            }
        }
    }
    match (0..is_held.len()).find(|&point| !is_held[point]) {
        Some(point) => Err(Fault::new(BAD_REQUEST, Subject::Line(job.points[point].0), format!("nothing holds the point `{}`: it needs a `couple` or a `spring`", job.points[point].1))),
        None => Ok(()),
    }
}

/// Refuses a model in which a shell or beam ends on another body and no line links it.
pub fn check_ends(prepared: &Prepared, request: &Request) -> Result<(), Fault> {
    let bodies = prepared.model().topology().bodies.items();
    if bodies.len() < 2 || bodies.iter().all(|body| body.kind == BodyKind::Solid) {
        return Ok(());
    }
    let is_linked = |end: &Subject| request.links.iter().any(|link| match (link.end, end) {
        (Entity::Edge(edge), Subject::Edge(number)) => edge == *number,
        (Entity::Vertex(vertex), Subject::Vertex(number)) => vertex == *number,
        _ => false,
    });
    let found = ends(prepared, request, None, &|_, end| !is_linked(end), &|_, _| true)?;
    let Some(first) = found.first() else { return Ok(()) };
    let what = if let Subject::Edge(_) = first.end { "an edge of a shell" } else { "a beam" };
    let more = if found.len() > 1 { format!(", and there are {} more such places", found.len() - 1) } else { String::new() };
    let detail = format!("{} ends on another body here{}. Nothing says that it is joined to it: `link` does that", what, more);
    Err(Fault::new(TOUCHING_BODIES, first.end.clone(), detail).at(first.at))
}

/// Refuses a model in which solids touched that have become shells or beams, and that nothing joins now.
pub fn check_touched(prepared: &Prepared, request: &Request) -> Result<(), Fault> {
    let mut parts = request.parts(prepared.model());
    let entities = |bodies: [usize; 2]| bodies.map(|body| Entity::Body(body as u32));
    let apart: Vec<&Touched> = prepared.work.touched().iter().filter(|one| {
        let [a, b] = entities(one.bodies);
        !parts.are_one(a, b)
    }).collect();
    let Some(first) = apart.first() else { return Ok(()) };
    let names = first.bodies.map(|body| prepared.model().topology().bodies.items()[body].name.clone());
    let more = if apart.len() > 1 { format!(", and there are {} more such pairs", apart.len() - 1) } else { String::new() };
    let detail = format!(
        "{} and {} touched here before they became shells or beams, and nothing joins them now{}. `unite` before that makes one solid of both, and `link` joins the end of a shell or beam to what it rests on",
        names[0], names[1], more
    );
    Err(Fault::new(TOUCHING_BODIES, Subject::Body(first.bodies[1] as u32), detail).at(first.at))
}

/// Pairs of bodies that touched before some became shells or beams, and that hang together only by way of others now: how many, and the first one's names and place
fn joined_by_others(prepared: &Prepared, request: &Request) -> Option<String> {
    let model = prepared.model();
    let draft = model.draft();
    let entities = |body: usize| -> BTreeSet<Entity> {
        let own = &draft.bodies[body];
        let faces: Vec<usize> = own.shells.iter().flatten().map(|side| side.0).collect();
        let edges: Vec<usize> = faces.iter().flat_map(|&face| draft.faces[face].loops.iter().flatten()).map(|step| step.0).chain(own.edges.iter().copied()).collect();
        let vertices = edges.iter().flat_map(|&edge| draft.edges[edge].ends).map(|vertex| Entity::Vertex(vertex as u32));
        faces.iter().map(|&face| Entity::Face(face as u32)).chain(edges.iter().map(|&edge| Entity::Edge(edge as u32))).chain(vertices).collect()
    };
    let is_direct = |[a, b]: [usize; 2]| {
        let own = [entities(a), entities(b)];
        let is_across = |one: &Entity, other: &Entity| (0..2).any(|k| own[k].contains(one) && own[1 - k].contains(other));
        !own[0].is_disjoint(&own[1])
            || request.links.iter().any(|link| link.faces.iter().any(|&face| is_across(&link.end, &Entity::Face(face))))
            || request.ties.iter().any(|tie| tie.sides[0].iter().any(|&a| tie.sides[1].iter().any(|&b| is_across(&Entity::Face(a), &Entity::Face(b)))))
    };
    let all: Vec<&Touched> = prepared.work.touched().iter().filter(|one| !is_direct(one.bodies)).collect();
    let first = all.first()?;
    let names = first.bodies.map(|body| &draft.bodies[body].name);
    Some(format!("{} pairs of bodies touched and hang together only by way of others now, first {} and {} at {:?}", all.len(), names[0], names[1], first.at))
}

/// A line for each link of the job, and one if bodies that touched are joined only by others
pub fn joints(job: &Job, prepared: &Prepared) -> Result<Vec<String>, Fault> {
    if job.size.is_none() || job.joints.is_empty() && prepared.joints.is_empty() && prepared.work.touched().is_empty() {
        return Ok(Vec::new());
    }
    let request = request(job, prepared)?;
    let lines: Result<Vec<String>, Fault> = job.joints.iter().chain(&prepared.joints).map(|(line, joint)| {
        let all = ends_of(prepared, &request, *line, joint)?;
        let faces: BTreeSet<usize> = all.iter().flat_map(|end| end.faces.iter().copied()).collect();
        let edges = all.iter().filter(|end| matches!(end.end, Subject::Edge(_))).count();
        let away = all.iter().map(|end| end.away).fold(0.0, f64::max);
        Ok(format!("line {}: links {} edges of shells and {} ends of beams to {} faces, up to {:.3e} {} away", line, edges, all.len() - edges, faces.len(), away, prepared.unit))
    }).collect();
    let mut lines = lines?;
    lines.extend(joined_by_others(prepared, &request));
    Ok(lines)
}
