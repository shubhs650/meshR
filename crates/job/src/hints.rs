//! What a plan says beyond its numbers: whether other elements would do better, and what would work where hexahedra don't

use geom_api::Geometry;
use geom_api::vector::distance;
use idealise::Limits;
use pipeline::{Cells, Filling, Makeup, Order, Plan, plan};
use section::Section;

use crate::{Job, Prepared, Step, prepare, ready, request, solids};

/// A wall thinner than this part of the model's diagonal makes one think of shells or beams.
const THIN: f64 = 0.05;

/// Advice on a plan, a sentence each. It names only what was tried: steps that work for all solids, with the elements that they would leave.
pub fn hints(job: &Job, prepared: &Prepared, planned: &Plan) -> Vec<String> {
    let mut hints = Vec::new();
    // The planner has said already why a solid isn't thin.
    let is_chosen = job.steps.iter().any(|step| matches!(step.1, Step::Auto { .. }));
    if planned.makeup != Makeup::Thin && !is_chosen {
        let [low, high] = prepared.model().bounds();
        let is_thin = planned.thinnest.as_ref().is_some_and(|wall| wall.thickness < THIN * distance(low, high));
        let steps = [("shells", "by the middles of their walls"), ("beams", "along the middles of members")];
        let tried = steps.into_iter().filter_map(|(step, how)| {
            let estimate = idealised(job, prepared, step == "shells")?;
            Some(format!("with `idealise {}`, all solids would have about {:.0} second-order elements {}", step, estimate, how))
        });
        if is_thin {
            hints.extend(tried);
        }
    }
    if planned.makeup != Makeup::Solids {
        let is_stiff = job.order == Order::First && job.cells == Cells::Triangles;
        let has_shells = request(job, prepared).is_ok_and(|request| request.faces.iter().any(|face| matches!(face.1, Section::Shell { .. })));
        if is_stiff && has_shells {
            hints.push(String::from("shells of three nodes are far too stiff in bending in CalculiX: `quad8` gives better results with fewer elements"));
        }
    }
    hints
}

/// About how many elements there would be if all solids became sheets or wires, or none if they can't
fn idealised(job: &Job, prepared: &Prepared, is_shells: bool) -> Option<f64> {
    let mut work = prepared.work.clone();
    let bodies = solids(&work, None).ok()?;
    let step = if is_shells { idealise::shells } else { idealise::beams };
    step(&mut work, &bodies, &Limits::default()).ok()?;
    let then = prepared.with(work);
    // What names entities of the solids says nothing about their sheets.
    let job = Job {
        steps: Vec::new(), sizes: Vec::new(), sections: Vec::new(), materials: Vec::new(), order: Order::Second, cells: Cells::MostlyQuads,
        fillings: Vec::new(), is_auto: false, shaped: [true; 3], ..job.clone()
    };
    Some(plan(then.model(), &request(&job, &then).ok()?).ok()?.estimate)
}

/// What would work instead, if hexahedra were refused: cuts that let the pieces be swept, hexahedra in rows, and tetrahedra. Each was planned before it is named.
pub fn offers(job: &Job, geometry: &[u8]) -> Vec<String> {
    if job.filling == Filling::Tets && job.fillings.iter().all(|own| own.1 == Filling::Tets) {
        return Vec::new();
    }
    let planned = |job: &Job| {
        let prepared = prepare(job, geometry).ok()?;
        let plan = plan(prepared.model(), &ready(job, &prepared).ok()?.request).ok()?;
        Some((prepared.model().topology().bodies.len(), plan.estimate))
    };
    let mut offers = Vec::new();
    let is_cut = |step: &(u32, Step)| matches!(step.1, Step::CutCorners { .. });
    let is_mostly = job.filling == Filling::Mostly || job.fillings.iter().any(|own| own.1 == Filling::Mostly);
    if !is_mostly && !job.steps.iter().any(is_cut) {
        let last = job.steps.last().map_or(1, |step| step.0) + 1;
        let steps = job.steps.iter().cloned().chain([(last, Step::CutCorners { is_partly: false, selection: None })]).collect();
        if let Some((pieces, estimate)) = planned(&Job { steps, ..job.clone() }) {
            offers.push(format!("with `cut corners` as the last step there would be {} pieces that can be swept, with about {:.0} elements", pieces, estimate));
        }
    }
    // Uncut, since these don't need it
    let steps: Vec<(u32, Step)> = job.steps.iter().filter(|step| !is_cut(step)).cloned().collect();
    let filled = |filling: Filling| planned(&Job { steps: steps.clone(), filling, is_auto: false, fillings: Vec::new(), ..job.clone() });
    if let Some((_, estimate)) = filled(Filling::Mostly).filter(|_| !is_mostly && job.order == Order::First) {
        offers.push(format!("`elements hex8 tet4` would put hexahedra in rows and other elements where they don't fit, about {:.0} in all", estimate));
    }
    if let Some((_, estimate)) = filled(Filling::Tets) {
        let shape = if job.order == Order::First { "tet4" } else { "tet10" };
        offers.push(format!("`elements {}` would fill it with about {:.0} tetrahedra", shape, estimate));
    }
    offers
}
