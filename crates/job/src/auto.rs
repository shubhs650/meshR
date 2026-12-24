//! Carries out what the planner chooses in place of the word `auto`, as lines that a user could have written

use fault::Fault;
use planner::{Action, plan_bodies};

use crate::parse::{Joint, Step};
use crate::select::{Kind, Rule, Selection};
use crate::{Done, Prepared, act, solids};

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
pub fn choose(prepared: &mut Prepared, line: u32, within: Option<f64>, selection: Option<&Selection>) -> Result<Vec<Done>, Fault> {
    let bodies = solids(&prepared.work, selection)?;
    let planned = plan_bodies(&prepared.work, &bodies, within)?;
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
