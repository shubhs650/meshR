//! What a plan says beyond its numbers: whether other elements would do better

use geom_api::Geometry;
use geom_api::vector::distance;
use idealise::Limits;
use pipeline::{Cells, Makeup, Order, Plan, plan};
use section::Section;

use crate::{Job, Prepared, request, solids};

/// A wall thinner than this part of the model's diagonal makes one think of shells or beams.
const THIN: f64 = 0.05;

/// Advice on a plan, a sentence each. It names only what was tried: steps that work for all solids, with the elements that they would leave.
pub fn hints(job: &Job, prepared: &Prepared, planned: &Plan) -> Vec<String> {
    match planned.makeup {
        Makeup::Solids => {
            let [low, high] = prepared.model().bounds();
            let is_thin = planned.thinnest.as_ref().is_some_and(|wall| wall.thickness < THIN * distance(low, high));
            let steps = [("shells", "by the middles of their walls"), ("beams", "along the middles of members")];
            let tried = steps.into_iter().filter_map(|(step, how)| {
                let estimate = idealised(job, prepared, step == "shells")?;
                Some(format!("with `idealise {}`, all solids would have about {:.0} second-order elements {}", step, estimate, how))
            });
            if is_thin { tried.collect() } else { Vec::new() }
        }
        Makeup::Thin => {
            let is_stiff = job.order == Order::First && job.cells == Cells::Triangles;
            let has_shells = request(job, prepared).is_ok_and(|request| request.faces.iter().any(|face| matches!(face.1, Section::Shell { .. })));
            let detail = "shells of three nodes are far too stiff in bending in CalculiX: `quad8` gives better results with fewer elements";
            if is_stiff && has_shells { vec![String::from(detail)] } else { Vec::new() }
        }
    }
}

/// About how many elements there would be if all solids became sheets or wires, or none if they can't
fn idealised(job: &Job, prepared: &Prepared, is_shells: bool) -> Option<f64> {
    let mut work = prepared.work.clone();
    let bodies = solids(&work, None).ok()?;
    let step = if is_shells { idealise::shells } else { idealise::beams };
    step(&mut work, &bodies, &Limits::default()).ok()?;
    let then = Prepared {
        work, unit: prepared.unit.clone(), metres: prepared.metres, uncertainty: prepared.uncertainty, notes: Vec::new(), done: Vec::new(),
    };
    // What names entities of the solids says nothing about their sheets.
    let job = Job {
        steps: Vec::new(), sizes: Vec::new(), sections: Vec::new(), materials: Vec::new(), order: Order::Second, cells: Cells::MostlyQuads, ..job.clone()
    };
    Some(plan(then.model(), &request(&job, &then).ok()?).ok()?.estimate)
}
