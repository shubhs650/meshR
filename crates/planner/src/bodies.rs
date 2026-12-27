//! Which solids become beams and shells, and how all are joined

use std::collections::{BTreeMap, BTreeSet};

use assembly::{Sections, TOUCHING_BODIES, contacts, ends, tolerance_of, touching};
use fault::{Fault, NOT_SUPPORTED, Subject};
use geom_api::Geometry;
use idealise::Limits;
use mesh_core::Entity;
use pipeline::Parts;
use prep::Work;

use crate::shape::{Choice, Method, choose, shapes};

/// A step, for bodies by the numbers that they have when it is their turn
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Share(Vec<usize>),
    Unite(Vec<usize>),
    /// Neighbours on one surface become one face, up to a tolerance.
    MergeFaces(f64),
    Shells(Vec<usize>),
    Beams(Vec<usize>),
}

/// What to do with a model
#[derive(Clone, Debug)]
pub struct Planned {
    pub choices: Vec<Choice>,
    pub actions: Vec<Action>,
    /// Whether ends of shells or beams rest on something afterwards, so that they need links
    pub has_ends: bool,
    /// What a user should know beside that
    pub notes: Vec<String>,
    /// How many plans were tried until one worked out
    pub tries: usize,
}

/// A plan that didn't work out: why, and the bodies that this is about
#[derive(Clone, Debug, PartialEq)]
pub struct Failed {
    pub fault: Fault,
    pub bodies: Vec<usize>,
}

fn act(work: &mut Work, action: &Action, tolerance: f64) -> Result<(), Fault> {
    match action {
        Action::Share(bodies) => assembly::share(work, bodies, tolerance),
        Action::Unite(bodies) => assembly::unite(work, bodies, tolerance),
        Action::MergeFaces(tolerance) => {
            work.merge_same_faces(*tolerance);
            Ok(())
        }
        Action::Shells(bodies) => {
            assembly::note_touching(work, bodies);
            idealise::shells(work, bodies, &Limits::default()).map(|_| ())
        }
        Action::Beams(bodies) => {
            assembly::note_touching(work, bodies);
            idealise::beams(work, bodies, &Limits::default()).map(|_| ())
        }
    }
}

/// The bodies that stand for some of the first ones now
fn now(work: &Work, first: &[usize]) -> Vec<usize> {
    let all = work.followed().iter().enumerate();
    all.filter(|(_, from)| from.iter().any(|body| first.contains(body))).map(|(body, _)| body).collect()
}

/// The first bodies to which something belongs
pub fn owners(work: &Work, subject: &Subject) -> Vec<usize> {
    let draft = work.model().draft();
    let faces = |body: usize| draft.bodies[body].shells.iter().flatten().map(|side| side.0);
    let edges = |body: usize| faces(body).flat_map(|face| draft.faces[face].loops.iter().flatten()).map(|step| step.0).chain(draft.bodies[body].edges.iter().copied());
    let is_owner = |body: usize| match *subject {
        Subject::Body(number) => body == number as usize,
        Subject::Face(number) | Subject::Back(number) => faces(body).any(|face| face == number as usize),
        Subject::Edge(number) => edges(body).any(|edge| edge == number as usize),
        Subject::Vertex(number) => edges(body).any(|edge| draft.edges[edge].ends.contains(&(number as usize))),
        _ => false,
    };
    let mut first: Vec<usize> = (0..draft.bodies.len()).filter(|&body| is_owner(body)).flat_map(|body| work.followed()[body].iter().copied()).collect();
    first.sort_unstable();
    first.dedup();
    first
}

/// Groups of bodies that hang together by pairs, each in order
fn groups(bodies: &[usize], pairs: &[[usize; 2]]) -> Vec<Vec<usize>> {
    let mut set: BTreeMap<usize, usize> = bodies.iter().map(|&body| (body, body)).collect();
    for pair in pairs.iter().filter(|pair| pair.iter().all(|body| set.contains_key(body))).copied().collect::<Vec<[usize; 2]>>() {
        let [one, other] = pair.map(|body| set[&body]);
        set.values_mut().filter(|own| **own == one.max(other)).for_each(|own| *own = one.min(other));
    }
    let firsts: BTreeSet<usize> = set.values().copied().collect();
    firsts.into_iter().map(|first| bodies.iter().copied().filter(|body| set[body] == first).collect()).collect()
}

/// Refuses beams and shells that hang together with nothing that they touch, all of them at once. Whether anything needs links comes back. How solids are joined to those
/// that aren't the planner's is up to the steps that follow.
fn check(work: &Work, chosen: &[usize], touching: &[[usize; 2]]) -> Result<bool, Vec<Failed>> {
    let model = work.model();
    let sections = Sections { of_face: &|face| work.section_of_face(face).cloned(), of_edge: &|edge| work.section_of_edge(edge).cloned() };
    let found = ends(&model.draft(), &sections, tolerance_of(model), None, &|_, _| true, &|_, _| true)
        .map_err(|fault| vec![Failed { bodies: owners(work, &fault.subject), fault }])?;
    let mut failed: Vec<Failed> = found.iter().filter(|end| end.is_flat).map(|end| {
        let fault = Fault::new(NOT_SUPPORTED, end.end.clone(), String::from("a wall goes on along another body here, and a link can't hold it")).at(end.at);
        // Either of both may be the planner's to change.
        let bodies = end.faces.iter().flat_map(|&face| owners(work, &Subject::Face(face as u32))).chain(owners(work, &fault.subject)).collect();
        Failed { bodies, fault }
    }).collect();
    let mut joined: Vec<[Entity; 2]> = Vec::new();
    for end in &found {
        let own = match end.end {
            Subject::Vertex(vertex) => Entity::Vertex(vertex),
            Subject::Edge(edge) => Entity::Edge(edge),
            _ => continue,
        };
        joined.extend(end.faces.iter().map(|&face| [own, Entity::Face(face as u32)]));
    }
    joined.extend(work.ties().iter().map(|tie| tie.sides.each_ref().map(|side| Entity::Face(side[0] as u32))));
    let mut parts = Parts::new(model, 0, &joined);
    let body = |number: usize| Entity::Body(number as u32);
    let is_chosen = |body: usize| work.followed()[body].iter().any(|first| chosen.contains(first));
    for one in work.touched().iter().filter(|one| one.bodies.iter().any(|&body| is_chosen(body))) {
        if parts.are_one(body(one.bodies[0]), body(one.bodies[1])) {
            continue;
        }
        let names = one.bodies.map(|body| model.topology().bodies.items()[body].name.clone());
        let detail = format!("nothing would join {} and {}, which touch side by side", names[0], names[1]);
        // Of what has become one, only those that touched the other one to begin with
        let first = one.bodies.map(|body| &work.followed()[body]);
        let is_beside = |pair: &&[usize; 2]| (first[0].contains(&pair[0]) && first[1].contains(&pair[1])) || (first[0].contains(&pair[1]) && first[1].contains(&pair[0]));
        let mut bodies: Vec<usize> = touching.iter().filter(is_beside).flatten().copied().collect();
        if bodies.is_empty() {
            bodies = first.into_iter().flatten().copied().collect();
        }
        failed.push(Failed { fault: Fault::new(TOUCHING_BODIES, Subject::Body(one.bodies[1] as u32), detail).at(one.at), bodies });
    }
    if failed.is_empty() { Ok(!found.is_empty()) } else { Err(failed) }
}

/// The steps that make one solid of some that touch, if one shell can stand for it
fn as_one(work: &Work, group: &[usize], tolerance: f64) -> Result<Vec<Action>, Fault> {
    let mut why = None;
    for more in [Vec::new(), vec![Action::MergeFaces(tolerance)]] {
        let mut tried = work.clone();
        let mut steps = vec![Action::Unite(now(work, group))];
        steps.extend(more);
        let result = steps.iter().try_for_each(|step| act(&mut tried, step, tolerance)).and_then(|_| {
            let one = now(&tried, group);
            act(&mut tried, &Action::Shells(one), tolerance)
        });
        match result {
            Ok(()) => return Ok(steps),
            Err(fault) => why = why.or(Some(fault)),
        }
    }
    Err(why.expect("it was tried twice"))
}

/// Tries what follows from the choices, on a copy.
fn attempt(work: &Work, choices: &[Choice], touching: &[[usize; 2]], tolerance: f64) -> Result<(Vec<Action>, bool, Vec<String>), Vec<Failed>> {
    let mut work = work.clone();
    work.follow_bodies();
    let (mut actions, mut notes) = (Vec::new(), Vec::new());
    let of = |method: Method| -> Vec<usize> { choices.iter().filter(|choice| choice.method == method).map(|choice| choice.body).collect() };
    let [solids, shells, beams] = [Method::Solid, Method::Shell, Method::Beam].map(of);
    let mut done = |work: &mut Work, action: Action| -> Result<(), Fault> {
        act(work, &action, tolerance)?;
        actions.push(action);
        Ok(())
    };
    let without = |fault: Fault| vec![Failed { fault, bodies: Vec::new() }];

    let found = contacts(&work.model().draft(), tolerance, &|both, faces| both.iter().all(|body| solids.contains(body)) && !work.is_tied(faces) && !work.may_overlap(both)).map_err(without)?;
    if !found.is_empty() {
        done(&mut work, Action::Share(solids.clone())).map_err(without)?;
    }

    for group in groups(&shells, touching).into_iter().filter(|group| group.len() > 1) {
        let fault = match as_one(&work, &group, tolerance) {
            Ok(steps) => {
                for step in steps {
                    done(&mut work, step).map_err(without)?;
                }
                continue;
            }
            Err(fault) => fault,
        };
        // As many as go together. A skirt on a vessel's side stays apart, and all courses of the vessel are one shell still.
        let mut parts: Vec<Vec<usize>> = group.iter().map(|&body| vec![body]).collect();
        for pair in touching {
            let place = |body: usize| parts.iter().position(|part| part.contains(&body));
            let (Some(one), Some(other)) = (place(pair[0]), place(pair[1])) else { continue };
            if one == other {
                continue;
            }
            let mut both = [&parts[one][..], &parts[other][..]].concat();
            both.sort_unstable();
            if as_one(&work, &both, tolerance).is_ok() {
                parts[one] = both;
                parts.remove(other);
            }
        }
        for part in &parts {
            // The numbers of bodies change with each step.
            if part.len() > 1 {
                for step in as_one(&work, part, tolerance).map_err(without)? {
                    done(&mut work, step).map_err(without)?;
                }
            }
        }
        let names = |part: &[usize]| {
            let names: Vec<&str> = choices.iter().filter(|choice| part.contains(&choice.body)).map(|choice| choice.name.as_str()).collect();
            names.join(" with ")
        };
        let all: Vec<String> = parts.iter().map(|part| names(part)).collect();
        notes.push(format!("{} touch and stay shells of their own, since one shell can't stand for them: {}", all.join(", "), fault));
    }
    for (bodies, is_beams) in [(shells, false), (beams, true)] {
        if bodies.is_empty() {
            continue;
        }
        let present = now(&work, &bodies);
        let action = if is_beams { Action::Beams(present) } else { Action::Shells(present) };
        let before = work.clone();
        done(&mut work, action).map_err(|fault| {
            let own: Vec<usize> = owners(&before, &fault.subject).into_iter().filter(|body| bodies.contains(body)).collect();
            vec![Failed { bodies: if own.is_empty() { bodies.clone() } else { own }, fault }]
        })?;
    }
    let chosen: Vec<usize> = choices.iter().map(|choice| choice.body).collect();
    let has_ends = check(&work, &chosen, touching)?;
    Ok((actions, has_ends, notes))
}

/// Chooses what stands for some solids, and what joins those that touch. `tolerance` is how far apart they may be then, and `known` is what went wrong with earlier plans, one after another.
pub fn plan_bodies(work: &Work, bodies: &[usize], tolerance: Option<f64>, known: &[Failed]) -> Result<Planned, Fault> {
    let model = work.model();
    let tolerance = tolerance.unwrap_or_else(|| tolerance_of(model));
    let is_one = |body: usize| bodies.contains(&body);
    let mut pairs: Vec<[usize; 2]> = touching(&model.draft(), tolerance, &|both| both.iter().all(|&body| is_one(body)) && !work.may_overlap(both)).into_iter().map(|found| found.0).collect();
    let draft = model.draft();
    pairs.extend((0..draft.faces.len()).filter_map(|face| match draft.sides(face)[..] {
        [one, other] if one.0 != other.0 && is_one(one.0) && is_one(other.0) => Some([one.0.min(other.0), one.0.max(other.0)]),
        _ => None,
    }));
    pairs.sort_unstable();
    pairs.dedup();
    let shapes = shapes(model, bodies);
    let places: Vec<[usize; 2]> = pairs.iter().filter_map(|pair| {
        let find = |body: usize| bodies.iter().position(|&own| own == body);
        Some([find(pair[0])?, find(pair[1])?])
    }).collect();
    let mut choices = choose(model, bodies, &shapes, &places, tolerance);
    let go_down = |choices: &mut [Choice], failed: &[Failed]| -> bool {
        // What failed for bodies that change now may work next time.
        let mut changed: BTreeSet<usize> = BTreeSet::new();
        for Failed { bodies, fault } in failed {
            if bodies.iter().any(|body| changed.contains(body)) {
                continue;
            }
            // Beams go before shells.
            let concerned = (0..choices.len()).filter(|&one| bodies.contains(&choices[one].body) && choices[one].method != Method::Solid);
            let Some(one) = concerned.max_by_key(|&one| (choices[one].method, std::cmp::Reverse(one))) else { continue };
            let before = choices[one].method;
            let method = if before == Method::Beam { shapes[one].less_than_beam().0 } else { Method::Solid };
            (choices[one].method, choices[one].why) = (method, format!("{} wouldn't do: {}", before, fault));
            changed.insert(choices[one].body);
        }
        !changed.is_empty()
    };
    for failed in known {
        go_down(&mut choices, std::slice::from_ref(failed));
    }
    let mut tries = 0;
    loop {
        tries += 1;
        let mut failed = match attempt(work, &choices, &pairs, tolerance) {
            Ok((actions, has_ends, notes)) => return Ok(Planned { choices, actions, has_ends, notes, tries }),
            Err(failed) => failed,
        };
        if !go_down(&mut choices, &failed) {
            return Err(failed.swap_remove(0).fault);
        }
    }
}
