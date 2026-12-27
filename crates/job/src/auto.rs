//! Carries out what the planner chooses in place of the word `auto`, as lines that a user could have written

use arena::Id;
use checked::{Checked, Trouble};
use fault::Fault;
use geom_api::{Body, BodyKind, Geometry};
use mesh_core::Entity;
use mesh_mixed::LINK_TOO_COARSE;
use pipeline::{Filling, Order};
use planner::{Action, Failed, Filled, Method, owners, plan_bodies};
use survey::Wishes;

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

/// Lets the planner choose for some solids, does what it says, and tells all of it.
pub fn choose(prepared: &mut Prepared, line: u32, within: Option<f64>, selection: Option<&Selection>, failed: &[Failed]) -> Result<Vec<Done>, Fault> {
    let bodies = solids(&prepared.work, selection)?;
    let first = prepared.work.followed().to_vec();
    let known: Vec<Failed> = failed.iter().map(|own| {
        let is_own = |body: &usize| first[*body].iter().any(|one| own.bodies.contains(one));
        Failed { bodies: (0..first.len()).filter(is_own).collect(), fault: own.fault.clone() }
    }).collect();
    let planned = plan_bodies(&prepared.work, &bodies, within, &known)?;
    prepared.idealised.extend(planned.choices.iter().filter(|choice| choice.method != Method::Solid).flat_map(|choice| first[choice.body].iter().copied()));
    let told = |what: String| Done { line, what, left: Vec::new() };
    let mut done: Vec<Done> = planned.choices.iter().map(|choice| told(choice.to_string())).collect();
    done.extend(planned.notes.into_iter().map(told));
    for action in &planned.actions {
        let (step, text) = step_of(action, within);
        let (what, left) = act(&mut prepared.work, &step, None)?;
        done.push(Done { line, what: format!("`{}`: {}", text, what), left });
    }
    if planned.has_ends {
        prepared.joints.push((line, Joint { within: None, sides: None }));
        done.push(told(String::from("`link`: ends of shells and beams rest on other bodies")));
    }
    Ok(done)
}

/// How much work the planner's search for cuts may do, as a part of what a search may do that the user asks for
const PART: usize = 10;
/// Cuts may lead to this many times the elements, about. Where they meet a face at a small angle they leave slivers that need far more.
const MORE: f64 = 2.0;

/// The solids that have to stay whole since a line of the job names them, or none if some line would mean something else after any cut
fn named(job: &Job, prepared: &Prepared) -> Result<Option<Vec<u32>>, Fault> {
    let of_joints = job.joints.iter().chain(&prepared.joints).flat_map(|(line, joint)| joint.sides.iter().flatten().map(move |selection| (*line, selection)));
    let of_points = job.roles.iter().filter_map(|(line, _, role)| if let Role::Couple(_, selection) = role { Some((*line, selection)) } else { None });
    let lines = job.sizes.iter().map(|own| (own.0, &own.2)).chain(job.sections.iter().map(|own| (own.0, &own.2))).chain(job.materials.iter().map(|own| (own.0, &own.2)));
    // Those with shapes of their own aren't the planner's.
    let mut whole: Vec<u32> = Vec::new();
    for (line, _, selection) in &job.fillings {
        whole.extend(found(prepared, *line, selection)?);
    }
    for (line, selection) in lines.chain(of_joints).chain(of_points) {
        match selection.rule {
            // What lies on a shape or belongs to a group still does when it is divided.
            Rule::All | Rule::Group(_) | Rule::Plane { .. } | Rule::Cylinder { .. } | Rule::Sphere { .. } => {}
            // The first piece takes the place of its solid and the others come last, so the numbers of the other bodies stay.
            _ if selection.kind == Kind::Body && !matches!(selection.rule, Rule::Box(_)) => whole.extend(found(prepared, line, selection)?),
            _ => return Ok(None),
        }
    }
    Ok(Some(whole))
}

/// About how many elements there would be
fn expected(job: &Job, prepared: &Prepared) -> Result<f64, Fault> {
    Ok(pipeline::plan(prepared.model(), &ready(job, prepared)?.request)?.estimate)
}

/// Cuts the solids that the planner is to fill and that can't be swept, if that lets it use hexahedra: in second order those whose pieces can all be swept, and in first order also others,
/// since hexahedra and tetrahedra can be in one solid there. A solid stays whole if its pieces don't fit together or need far more elements.
pub fn cut(job: &Job, prepared: &mut Prepared) -> Result<(), Fault> {
    let Some(size) = job.size.map(|size| in_model(size, prepared.model())) else { return Ok(()) };
    let is_partly = job.order == Order::First;
    let put = |prepared: &mut Prepared, what: String, left: Vec<Fault>| prepared.done.push(Done { line: job.filled_at, what, left });
    let whole = named(job, prepared)?;
    let model = prepared.model();
    let all = &model.topology().bodies;
    let is_named = |body: Id<Body>| job.whole.contains(&all[body].name) || whole.as_ref().is_some_and(|whole| whole.contains(&body.number()));
    let mut own: Vec<usize> = all.ids().filter(|&body| all[body].kind == BodyKind::Solid && !is_named(body) && pipeline::strain(model, body, size).is_err()).map(|body| body.index()).collect();
    if own.is_empty() {
        return Ok(());
    }
    if whole.is_none() {
        put(prepared, String::from("nothing is cut, since other lines name what a cut could divide"), Vec::new());
        return Ok(());
    }
    // What can't be planned whole fails later with its own reason.
    let Ok(mut before) = expected(job, prepared) else { return Ok(()) };
    let most = partition::WORK / PART / own.len();
    own.reverse();
    for body in own {
        let name = prepared.model().topology().bodies[Id::new(body)].name.clone();
        let mut trial = Prepared { joints: prepared.joints.clone(), ..prepared.with(prepared.work.clone()) };
        let count = trial.work.changes().len();
        let done = cut_corners(&mut trial.work, &[body], size, most, is_partly).and_then(|left| {
            assembly::check_joined(&trial.work)?;
            Ok((left, expected(job, &trial)?))
        });
        let text = format!("`cut corners{} body {}`", if is_partly { " partly" } else { "" }, body);
        match done {
            Ok(_) if trial.model().topology().bodies.len() == prepared.model().topology().bodies.len() => put(prepared, format!("{} stays whole, since no cut would help enough", name), Vec::new()),
            Ok((_, after)) if after > MORE * before => {
                put(prepared, format!("{} stays whole, since {} would lead to about {:.0} elements in place of {:.0}", name, text, after, before), Vec::new());
            }
            Ok((left, after)) => {
                let what: Vec<String> = trial.work.changes()[count..].iter().map(|change| change.to_string()).collect();
                prepared.work = trial.work;
                prepared.cut.push(name);
                before = after;
                put(prepared, format!("{}: {}", text, what.join("; ")), left.into_iter().collect());
            }
            Err(fault) => put(prepared, format!("{} stays whole, since {} wouldn't do: {}", name, text, fault), Vec::new()),
        }
    }
    Ok(())
}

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

/// Whether a body is a piece of the solid with that name
fn is_piece(piece: &str, name: &str) -> bool {
    piece.strip_prefix(name).is_some_and(|rest| rest.starts_with('/'))
}

/// The job for another try, and what to say about it, if a choice of the planner is what went wrong: solids whose pieces end with tetrahedra alone, with a very narrow element or without
/// much of their volume stay whole, and so do all if the pieces weren't meshed at all. A shell or beam whose end nothing can hold goes down a step.
pub fn another(job: &Job, prepared: &Prepared, meshed: &Result<(Checked, Vec<Filled>, Vec<Filled>), Trouble>) -> Option<(Job, String)> {
    if let Err(Trouble::Fault(fault)) = meshed {
        let bodies: Vec<usize> = owners(&prepared.work, &fault.subject).into_iter().filter(|body| prepared.idealised.contains(body)).collect();
        if fault.reason == LINK_TOO_COARSE && !bodies.is_empty() {
            let failed = job.failed.iter().cloned().chain([Failed { fault: fault.clone(), bodies }]).collect();
            return Some((Job { failed, ..job.clone() }, format!("another try without the shell or beam that this is about: {}", fault)));
        }
    }
    let (whole, why) = match meshed {
        Ok((checked, filled, changed)) => {
            let lost: Vec<&Filled> = changed.iter().filter(|own| own.filling == Filling::Tets).collect();
            if let Some(first) = lost.first() {
                (prepared.cut.iter().filter(|own| lost.iter().any(|piece| is_piece(&piece.name, own))).cloned().collect(), first.to_string())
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
