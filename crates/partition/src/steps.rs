//! Cuts as steps of the work on a model

use fault::{Fault, Subject};
use geom_api::Geometry;
use geom_model::Draft;
use geom_shape::Surface;
use prep::Work;
use virtual_topo::Deviation;

use crate::decompose::{INNER, angle_at};
use crate::{Cut, NOTHING_TO_CUT, cut};

pub(crate) fn sides(draft: &Draft, body: usize) -> Vec<(usize, bool)> {
    draft.bodies[body].shells.iter().flatten().copied().collect()
}

/// Cuts all of some solids through which a surface goes, and is refused if it goes through none.
pub fn cut_through(work: &mut Work, bodies: &[usize], surface: &Surface, what: &str) -> Result<(), Fault> {
    work.apply(what, &mut |draft| {
        let mut missed = None;
        let mut is_cut = false;
        for &body in bodies {
            let mut trial = draft.clone();
            match cut(&mut trial, body, &Cut::through(surface.clone())) {
                Ok(_) => {
                    *draft = trial;
                    is_cut = true;
                }
                Err(fault) if fault.reason == NOTHING_TO_CUT => missed = Some(fault),
                Err(fault) => return Err(fault),
            }
        }
        match missed {
            Some(fault) if !is_cut => Err(fault),
            _ => Ok(Deviation::default()),
        }
    })?;
    Ok(())
}

/// Lets the surfaces of faces go on into the material from all their edges with an inner corner.
pub fn cut_along(work: &mut Work, faces: &[usize]) -> Result<(), Fault> {
    let names: Vec<String> = {
        let all = &work.model().topology().faces;
        faces.iter().map(|&face| all[arena::Id::new(face)].name.clone()).collect()
    };
    work.apply(&format!("cut along {}", names.join(", ")), &mut |draft| {
        let mut is_cut = false;
        for &face in faces {
            for body in 0..draft.bodies.len() {
                let sides = sides(draft, body);
                if !sides.iter().any(|side| side.0 == face) {
                    continue;
                }
                let mut edges: Vec<usize> = draft.faces[face].loops.iter().flatten().map(|step| step.0).collect();
                edges.retain(|&edge| angle_at(draft, &sides, edge).is_some_and(|found| found.0 >= INNER));
                if edges.is_empty() {
                    continue;
                }
                let plan = Cut { edges, ..Cut::through(draft.faces[face].surface.clone()) };
                cut(draft, body, &plan)?;
                is_cut = true;
            }
        }
        if is_cut {
            return Ok(Deviation::default());
        }
        let detail = format!("{}: no edge of it has an inner corner from which its surface could go on into the material", names.join(", "));
        Err(Fault::new(NOTHING_TO_CUT, Subject::Face(faces.first().copied().unwrap_or(0) as u32), detail))
    })?;
    Ok(())
}
