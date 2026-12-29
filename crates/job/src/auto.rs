//! Carries out what the planner chooses in place of the word `auto`, as lines that a user could have written

use std::collections::BTreeSet;

use arena::Id;
use checked::{Checked, Trouble};
use fault::{Fault, Reason, Subject};
use geom_api::vector::Vector;
use geom_api::{BodyKind, Face, Geometry};
use geom_model::Model;
use mesh_core::Entity;
use meshcheck::Refusals;
use mesh_mixed::LINK_TOO_COARSE;
use pipeline::{Filling, Order, Steps};
use planner::{Action, Failed, Filled, Method, owners, plan_bodies};
use survey::Wishes;
use virtual_topo::Region;

use crate::parse::{Job, Joint, Role, Step};
use crate::select::{Kind, Rule, Selection};
use crate::{Done, Prepared, act, cut_corners, found, in_model, ready, solids};

/// Bodies by their numbers
fn these(bodies: &[usize]) -> Selection {
    Selection { kind: Kind::Body, rule: Rule::Numbers(bodies.iter().map(|&body| [body as u32; 2]).collect()) }
}

/// The step that a user would write for an action, and its line in the job
fn step_of(action: &Action, within: Option<f64>) -> (Step, String) {
    let list = |bodies: &[usize]| {
        let mut ranges: Vec<[usize; 2]> = Vec::new();
        for &body in bodies {
            match ranges.last_mut() {
                Some(last) if last[1] + 1 == body => last[1] = body,
                _ => ranges.push([body; 2]),
            }
        }
        ranges.iter().map(|[from, to]| if from == to { from.to_string() } else { format!("{}-{}", from, to) }).collect::<Vec<String>>().join(" ")
    };
    let apart = within.map_or(String::new(), |within| format!(" within {:?}", within));
    match action {
        Action::Share(bodies) => (Step::Share { within, selection: Some(these(bodies)) }, format!("share{} bodies {}", apart, list(bodies))),
        Action::Unite(bodies) => (Step::Unite { within, selection: Some(these(bodies)) }, format!("unite{} bodies {}", apart, list(bodies))),
        Action::MergeFaces(tolerance) => (Step::MergeFaces(*tolerance), format!("merge-faces {:?}", tolerance)),
        Action::Shells(bodies) => (Step::Shells { taper: None, selection: Some(these(bodies)) }, format!("idealise shells bodies {}", list(bodies))),
        Action::Beams(bodies) => (Step::Beams { selection: Some(these(bodies)) }, format!("idealise beams bodies {}", list(bodies))),
    }
}

/// Lets the planner choose for some solids, does what it says, and tells all of it. If the planner is to fill solids as well, it cuts them before others become shells and beams, since
/// nothing can be cut afterwards.
pub fn choose(job: &Job, prepared: &mut Prepared, line: u32, within: Option<f64>, selection: Option<&Selection>) -> Result<(), Fault> {
    let bodies = solids(&prepared.work, selection)?;
    let first = prepared.work.followed().to_vec();
    let known: Vec<Failed> = job.failed.iter().map(|own| {
        let is_own = |body: &usize| first[*body].iter().any(|one| own.bodies.contains(one));
        Failed { bodies: (0..first.len()).filter(is_own).collect(), fault: own.fault.clone() }
    }).collect();
    let planned = plan_bodies(&prepared.work, &bodies, within, &known)?;
    prepared.idealised.extend(planned.choices.iter().filter(|choice| choice.method != Method::Solid).flat_map(|choice| first[choice.body].iter().copied()));
    let told = |what: String| Done { line, what, left: Vec::new() };
    prepared.done.extend(planned.choices.iter().map(|choice| told(choice.to_string())));
    prepared.done.extend(planned.notes.into_iter().map(told));
    if planned.has_ends {
        prepared.joints.push((line, Joint { within: None, sides: None }));
    }
    let steps: Vec<(Step, String)> = planned.actions.iter().map(|action| step_of(action, within)).collect();
    let is_last = |step: &Step| matches!(step, Step::Shells { .. } | Step::Beams { .. });
    for (number, (step, text)) in steps.iter().enumerate() {
        if job.is_auto && is_last(step) && !steps[..number].iter().any(|own| is_last(&own.0)) {
            cut(job, prepared, &steps[number..])?;
        }
        let (what, left) = act(&mut prepared.work, step, None)?;
        prepared.done.push(Done { line, what: format!("`{}`: {}", text, what), left });
    }
    if planned.has_ends {
        prepared.done.push(told(String::from("`link`: ends of shells and beams rest on other bodies")));
    }
    Ok(())
}

/// How much work the planner's search for cuts may do, as a part of what a search may do that the user asks for
const PART: usize = 10;
/// Cuts may lead to this many times the elements, about. Where they meet a face at a small angle they leave slivers that need far more.
const MORE: f64 = 2.0;

/// The same after the steps that still have to come
fn after(prepared: &Prepared, later: &[(Step, String)]) -> Result<Prepared, Fault> {
    let mut last = Prepared { joints: prepared.joints.clone(), ..prepared.with(prepared.work.clone()) };
    for (step, _) in later {
        act(&mut last.work, step, None)?;
    }
    Ok(last)
}

/// The names of the solids that have to stay whole since a line of the job names them, or none if some line would mean something else after any cut. `prepared` is the model that the lines mean.
fn named(job: &Job, prepared: &Prepared) -> Result<Option<Vec<String>>, Fault> {
    let of_joints = job.joints.iter().chain(&prepared.joints).flat_map(|(line, joint)| joint.sides.iter().flatten().map(move |selection| (*line, selection)));
    let of_points = job.roles.iter().filter_map(|(line, _, role)| if let Role::Couple(_, selection) = role { Some((*line, selection)) } else { None });
    let lines = job.sizes.iter().map(|own| (own.0, &own.2)).chain(job.sections.iter().map(|own| (own.0, &own.2))).chain(job.materials.iter().map(|own| (own.0, &own.2)));
    let bodies = &prepared.model().topology().bodies;
    // Those with shapes of their own aren't the planner's.
    let mut whole: Vec<u32> = Vec::new();
    for (line, _, selection) in &job.fillings {
        whole.extend(found(prepared, *line, selection)?);
    }
    for (line, selection) in lines.chain(of_joints).chain(of_points) {
        match selection.rule {
            // What lies on a shape or belongs to a group still does when it is divided.
            Rule::All | Rule::Group(_) | Rule::Plane { .. } | Rule::Cylinder { .. } | Rule::Sphere { .. } => {}
            // The first piece takes the place of its solid and the others come last, so the numbers of the other solids stay. Shells and beams come after all solids, and get others.
            _ if selection.kind == Kind::Body && !matches!(selection.rule, Rule::Box(_)) => {
                let own = found(prepared, line, selection)?;
                if matches!(selection.rule, Rule::Numbers(_)) && own.iter().any(|&body| bodies[Id::new(body as usize)].kind != BodyKind::Solid) {
                    return Ok(None);
                }
                whole.extend(own);
            }
            _ => return Ok(None),
        }
    }
    Ok(Some(whole.into_iter().map(|body| bodies[Id::new(body as usize)].name.clone()).collect()))
}

/// About how many elements there would be after the steps that still have to come
fn expected(job: &Job, prepared: &Prepared, later: &[(Step, String)]) -> Result<f64, Fault> {
    let last = after(prepared, later)?;
    Ok(ready(job, &last)?.plan(last.model())?.estimate)
}

/// Whether a solid can't be swept as it is without elements that lean too much. Cuts, or lines across from others, may be better then.
fn is_stuck(model: &Model, body: usize, size: f64) -> bool {
    [Steps::Even, Steps::Any].into_iter().all(|steps| !pipeline::strain(model, Id::new(body), size, steps).is_ok_and(|strain| strain <= 1.0))
}

/// Whether a solid can be swept at all as it is
fn is_swept(model: &Model, body: usize, size: f64) -> bool {
    pipeline::strain(model, Id::new(body), size, Steps::Any).is_ok()
}

/// Other bodies that have a face in common with some bodies
fn beside(model: &Model, bodies: &[usize]) -> Vec<usize> {
    let topology = model.topology();
    let faces = |body: usize| topology.bodies[Id::new(body)].shells.iter().flat_map(|&shell| &topology.shells[shell].faces).map(|side| side.face);
    let own: BTreeSet<Id<Face>> = bodies.iter().flat_map(|&body| faces(body)).collect();
    (0..topology.bodies.len()).filter(|body| !bodies.contains(body) && faces(*body).any(|face| own.contains(&face))).collect()
}

/// Cuts the solids that the planner is to fill and that can't be swept, if that lets it use hexahedra: in second order those whose pieces can all be swept, and in first order also others,
/// since hexahedra and tetrahedra can be in one solid there. A solid stays whole if its pieces don't fit together or need far more elements. `later` are the steps
/// that make shells and beams of other solids afterwards.
pub fn cut(job: &Job, prepared: &mut Prepared, later: &[(Step, String)]) -> Result<(), Fault> {
    let last = after(prepared, later)?;
    let Some(size) = job.size.map(|size| in_model(size, last.model())) else { return Ok(()) };
    let is_partly = job.order == Order::First;
    let put = |prepared: &mut Prepared, what: String, left: Vec<Fault>| prepared.done.push(Done { line: job.filled_at, what, left });
    let whole = named(job, &last)?;
    // Neither shells and beams to come nor solids that a line of the job names
    let may_change = |prepared: &Prepared, body: usize| {
        let own = &prepared.model().topology().bodies[Id::new(body)];
        let is_named = job.whole.contains(&own.name) || whole.as_ref().is_some_and(|whole| whole.contains(&own.name));
        own.kind == BodyKind::Solid && !is_named && !prepared.work.followed()[body].iter().any(|one| prepared.idealised.contains(one))
    };
    let count = prepared.model().topology().bodies.len();
    let mut own: Vec<usize> = (0..count).filter(|&body| may_change(prepared, body) && is_stuck(prepared.model(), body, size)).collect();
    if own.is_empty() {
        return Ok(());
    }
    if let Err(fault) = prepared.work.can_change() {
        // What the planner made itself came after its cuts.
        if prepared.idealised.is_empty() {
            put(prepared, format!("nothing is cut: {}", fault.detail), Vec::new());
        }
        return Ok(());
    }
    if whole.is_none() {
        put(prepared, String::from("nothing is cut, since other lines name what a cut could divide"), Vec::new());
        return Ok(());
    }
    let mut before: Option<f64> = None;
    let most = partition::WORK / PART / own.len();
    own.reverse();
    for body in own {
        let name = prepared.model().topology().bodies[Id::new(body)].name.clone();
        let mut bodies = vec![body];
        let (trial, found) = loop {
            let mut trial = Prepared { joints: prepared.joints.clone(), ..prepared.with(prepared.work.clone()) };
            let left = match cut_corners(&mut trial.work, &bodies, size, most, is_partly) {
                Ok(left) => left,
                Err(fault) => break (trial, Err(fault)),
            };
            // What is drawn on a face that two solids share is on both of them, and the other one may need it further on too.
            let is_spoiled = |other: &usize| is_stuck(trial.model(), *other, size) && !is_stuck(prepared.model(), *other, size);
            let spoiled: Vec<usize> = beside(prepared.model(), &bodies).into_iter().filter(is_spoiled).collect();
            if spoiled.is_empty() {
                // Vertices and lines across from others may be enough, without any cut.
                let has_changed = trial.work.changes().len() > prepared.work.changes().len();
                let has_helped = has_changed && (left.is_none() || trial.model().topology().bodies.len() > prepared.model().topology().bodies.len());
                // In second order tetrahedra in one piece mean tetrahedra in all, since pieces share faces. Then the solid is better off whole.
                let (now, whole) = (&trial.model().topology().bodies, &prepared.model().topology().bodies);
                let is_ours = |piece: &usize| bodies.iter().any(|&own| is_piece(&now[Id::new(*piece)].name, &whole[Id::new(own)].name));
                let is_in_vain = !is_partly && (0..now.len()).filter(is_ours).any(|piece| !is_swept(trial.model(), piece, size));
                break (trial, Ok(if has_helped && !is_in_vain { Some(left) } else { None }));
            }
            if !spoiled.iter().all(|&other| may_change(prepared, other)) {
                break (trial, Ok(None));
            }
            bodies.extend(spoiled);
        };
        let count = prepared.work.changes().len();
        let done = found.and_then(|found| found.map(|left| expected(job, &trial, later).map(|after| (left, after))).transpose());
        bodies.sort();
        let list: Vec<String> = bodies.iter().map(|body| body.to_string()).collect();
        let text = format!("`cut corners{} {} {}`", if is_partly { " partly" } else { "" }, if bodies.len() == 1 { "body" } else { "bodies" }, list.join(" "));
        match done {
            Ok(None) => put(prepared, format!("{} stays whole, since no cut would help enough", name), Vec::new()),
            Ok(Some((left, after))) => {
                // Only asked for once there is a cut, since on a large model it takes a minute. What can't be planned whole fails later with its own reason.
                let Some(whole) = before.or_else(|| expected(job, prepared, later).ok()) else { return Ok(()) };
                if after > MORE * whole {
                    put(prepared, format!("{} stays whole, since {} would lead to about {:.0} elements in place of {:.0}", name, text, after, whole), Vec::new());
                    before = Some(whole);
                    let names: Vec<String> = bodies.iter().map(|&body| prepared.model().topology().bodies[Id::new(body)].name.clone()).collect();
                    prepared.spared.extend(names);
                    continue;
                }
                let what: Vec<String> = trial.work.changes()[count..].iter().map(|change| change.to_string()).collect();
                let names: Vec<String> = bodies.iter().map(|&body| prepared.model().topology().bodies[Id::new(body)].name.clone()).collect();
                let names = names.into_iter().filter(|name| !prepared.cut.iter().any(|own| is_piece(name, own))).collect::<Vec<_>>();
                prepared.work = trial.work;
                prepared.cut.extend(names);
                before = Some(after);
                put(prepared, format!("{}: {}", text, what.join("; ")), left.into_iter().collect());
            }
            Err(fault) => put(prepared, format!("{} stays whole, since {} wouldn't do: {}", name, text, fault), Vec::new()),
        }
    }
    Ok(())
}

/// If pieces with more than this part of a solid's volume end with tetrahedra alone, rows in the whole of it would lead to more hexahedra. They fill about half of what isn't thin.
const LOST: f64 = 1.0 / 3.0;

/// Where a cut leaves a smaller angle than this between two sides of an element, in degrees, the solid is better off whole.
const NARROW: f64 = 3.0;

/// The solid with the narrowest element, and that element's angle, if it is that narrow
fn narrow<'a>(checked: &Checked, filled: &'a [Filled]) -> Option<(&'a Filled, f64)> {
    let least = checked.accepted.solid.as_ref()?.quality.smallest_angle;
    let mesh = &checked.made.mesh;
    let mut element = least.element as usize;
    let block = mesh.blocks().iter().find(|block| {
        let is_here = element < block.len();
        element -= if is_here { 0 } else { block.len() };
        is_here
    })?;
    let Entity::Body(body) = mesh.regions[block.region(element) as usize].entity else { return None };
    let own = filled.iter().find(|own| own.body.number() == body)?;
    (least.value < NARROW).then_some((own, least.value))
}

/// The first solid whose pieces lack more volume than sides explain that turn by as much as the job allows, how much that is, and what is allowed, as parts. Sides across a thin end of a
/// piece can be few, and then those across its thick end are far too long. A ball whose sides turn by t both ways lacks t^2 / 2 in first order and t^4 / 40 in second.
fn blunt(job: &Job, prepared: &Prepared, checked: &Checked, filled: &[Filled]) -> Option<(String, f64, f64)> {
    // Where `smallest` stops the sizes, a side may turn by up to 60 degrees.
    let turn = if job.smallest.is_some() { 60.0 } else { job.turn.unwrap_or(Wishes::new(1.0).turn) }.to_radians();
    let allowed = if job.order == Order::First { turn.powi(2) / 2.0 } else { turn.powi(4) / 40.0 };
    prepared.cut.iter().find_map(|name| {
        let pieces: Vec<u32> = filled.iter().filter(|own| is_piece(&own.name, name)).map(|own| own.body.number()).collect();
        let own = checked.accepted.measures.iter().filter(|own| own.kind == meshcheck::Kind::Body && pieces.contains(&own.entity));
        let [of_mesh, of_geometry] = own.fold([0.0; 2], |sum, own| [sum[0] + own.of_mesh, sum[1] + own.of_geometry]);
        let lost = 1.0 - of_mesh / of_geometry;
        (lost > allowed).then(|| (name.clone(), lost, allowed))
    })
}

/// Whether a body is a piece of the solid with that name, or all of it
pub fn is_piece(piece: &str, name: &str) -> bool {
    piece.strip_prefix(name).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// What the checker finds if a shell or a beam goes through a solid, or is inside of one
const THROUGH: [&str; 2] = ["solid-pierced", "inside-solid"];

/// The shells and beams of the planner that go through solids, by what the checker found first. Its places are on them, or nearly where they bend.
fn through(prepared: &Prepared, found: &Refusals) -> Vec<Failed> {
    let mut failed: Vec<Failed> = Vec::new();
    for own in found.first.iter().filter(|own| THROUGH.contains(&own.reason)) {
        let Some((body, at)) = own.place.and_then(|at| Some((nearest(prepared, at)?, at))) else { continue };
        let bodies = prepared.work.followed()[body].clone();
        if !failed.iter().any(|known| known.bodies == bodies) {
            failed.push(Failed { fault: Fault::new(Reason(own.reason), Subject::Body(body as u32), own.detail.clone()).at(at), bodies });
        }
    }
    failed
}

/// The shell or beam of the planner that is the nearest one to a place
fn nearest(prepared: &Prepared, at: Vector) -> Option<usize> {
    let draft = prepared.model().draft();
    let far = |body: usize| {
        let faces = draft.bodies[body].shells.iter().flatten().map(|side| {
            let face = &draft.faces[side.0];
            let region = Region::new(&draft, &face.surface, &face.loops);
            let on = face.surface.project(at);
            if region.has(on.uv) { on.distance } else { region.nearest(at).map_or(f64::INFINITY, |near| near.1.distance) }
        });
        let edges = draft.bodies[body].edges.iter().map(|&edge| draft.edges[edge].path.project(at).distance);
        faces.chain(edges).fold(f64::INFINITY, f64::min)
    };
    let is_own = |body: usize| draft.bodies[body].kind != BodyKind::Solid && prepared.work.followed()[body].iter().any(|one| prepared.idealised.contains(one));
    (0..draft.bodies.len()).filter(|&body| is_own(body)).map(|body| (body, far(body))).min_by(|one, other| one.1.total_cmp(&other.1)).map(|own| own.0)
}

/// Whether a solid lost its hexahedra for their shape, and has no cuts only because it needs far fewer hexahedra without them
fn is_worth_cuts(job: &Job, prepared: &Prepared, own: &Filled) -> bool {
    own.is_poor() && prepared.spared.contains(&own.name) && !job.poor.contains(&own.name)
}

/// The job for another try, and what to say about it, if a choice of the planner is what went wrong: solids of which much ends with tetrahedra alone, with a very narrow element or without
/// much of their volume stay whole, and so do all if the pieces weren't meshed at all. A shell or beam goes down a step if nothing can hold its end, or if it goes through a solid.
pub fn another(job: &Job, prepared: &Prepared, meshed: &Result<(Checked, Vec<Filled>, Vec<Filled>), Trouble>) -> Option<(Job, String)> {
    let failed = match meshed {
        Err(Trouble::Fault(fault)) if fault.reason == LINK_TOO_COARSE => {
            let bodies: Vec<usize> = owners(&prepared.work, &fault.subject).into_iter().filter(|body| prepared.idealised.contains(body)).collect();
            if bodies.is_empty() { Vec::new() } else { vec![Failed { fault: fault.clone(), bodies }] }
        }
        Err(Trouble::Refused(found)) => through(prepared, found),
        _ => Vec::new(),
    };
    if let Some(first) = failed.first() {
        let what = format!("another try without the shell or beam that this is about: {}", first.fault);
        return Some((Job { failed: job.failed.iter().cloned().chain(failed).collect(), ..job.clone() }, what));
    }
    let (whole, why) = match meshed {
        Ok((_, _, changed)) if changed.iter().any(|own| is_worth_cuts(job, prepared, own)) => {
            let poor: Vec<&Filled> = changed.iter().filter(|own| is_worth_cuts(job, prepared, own)).collect();
            let names: Vec<String> = poor.iter().map(|own| own.name.clone()).collect();
            let what = format!("another try with cuts through {} if they take fewer elements than what it has now: {}", names.join(", "), poor[0]);
            return Some((Job { poor: job.poor.iter().cloned().chain(names).collect(), ..job.clone() }, what));
        }
        Ok((checked, filled, changed)) => {
            let lost: Vec<&Filled> = changed.iter().filter(|own| own.filling == Filling::Tets).collect();
            let volume = |own: &[&Filled], name: &str| -> f64 {
                let pieces: Vec<u32> = own.iter().filter(|own| is_piece(&own.name, name)).map(|own| own.body.number()).collect();
                checked.accepted.measures.iter().filter(|own| own.kind == meshcheck::Kind::Body && pieces.contains(&own.entity)).map(|own| own.of_geometry).sum()
            };
            let all: Vec<&Filled> = filled.iter().collect();
            // Cuts are there for sweeps, so they were of no use if no piece keeps one.
            let is_swept = |own: &Filled| own.filling == Filling::HexesAndWedges && !changed.iter().any(|other| other.body == own.body);
            let has_sweep = |name: &str| filled.iter().any(|own| is_piece(&own.name, name) && is_swept(own));
            let worse: Vec<String> = prepared.cut.iter().filter(|name| volume(&lost, name) > LOST * volume(&all, name) || !has_sweep(name)).cloned().collect();
            // One that has tetrahedra for its own sake says more than those that follow it.
            let changed = changed.iter().filter(|own| worse.iter().any(|name| is_piece(&own.name, name)));
            if let Some(first) = changed.min_by_key(|own| (own.is_follower(), own.filling != Filling::Tets)) {
                (worse, first.to_string())
            } else if let Some((name, lost, allowed)) = blunt(job, prepared, checked, filled) {
                let why = format!("the pieces of {} lack {:.2}% of its volume, and {:.2}% is what sides of the wanted size explain", name, 100.0 * lost, 100.0 * allowed);
                (vec![name], why)
            } else {
                let (own, angle) = narrow(checked, filled)?;
                (prepared.cut.iter().filter(|name| is_piece(&own.name, name)).cloned().collect(), format!("an element of {} has an angle of {:.2} degrees", own.name, angle))
            }
        }
        Err(trouble) => (prepared.cut.clone(), trouble.to_string()),
    };
    if whole.is_empty() {
        return None;
    }
    let what = format!("another try without the cuts through {}, since they lead to this: {}", whole.join(", "), why);
    Some((Job { whole: job.whole.iter().cloned().chain(whole).collect(), ..job.clone() }, what))
}
