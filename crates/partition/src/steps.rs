//! Cuts as steps of the work on a model

use std::collections::BTreeSet;

use fault::{Fault, Subject};
use geom_api::Geometry;
use geom_model::Draft;
use geom_shape::Surface;
use prep::Work;
use virtual_topo::Deviation;

use crate::around;
use crate::decompose::{INNER, angle_at};
use crate::lines::middle;
use crate::strip::{cut_strips, strips};
use crate::{CUT_UNCLEAR, Cut, NOTHING_TO_CUT, cut};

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

/// Cuts solids along rings of faces that all run in one direction, such as the sides of a pipe that isn't round, as they go on into the material. In each solid the faces
/// have to be of one ring.
pub fn cut_around(work: &mut Work, faces: &[usize], tolerance: f64) -> Result<(), Fault> {
    let names: Vec<String> = {
        let all = &work.model().topology().faces;
        faces.iter().map(|&face| all[arena::Id::new(face)].name.clone()).collect()
    };
    let subject = Subject::Face(faces.first().copied().unwrap_or(0) as u32);
    work.apply(&format!("cut around {}", names.join(", ")), &mut |draft| {
        let mut is_cut = false;
        for body in 0..draft.bodies.len() {
            let own = sides(draft, body);
            let chosen: Vec<usize> = faces.iter().copied().filter(|&face| own.iter().any(|side| side.0 == face)).collect();
            if chosen.is_empty() {
                continue;
            }
            let mut rings = around::rings(draft, &own, tolerance);
            rings.retain(|ring| chosen.iter().all(|&face| ring.has(draft, face)));
            match &rings[..] {
                [] => continue,
                [ring] => around::cut_around(draft, body, ring, tolerance)?,
                _ => {
                    let detail = format!("{} close around {} in more than one direction, and one more face tells which is meant", names.join(", "), draft.bodies[body].name);
                    return Err(Fault::new(CUT_UNCLEAR, subject.clone(), detail));
                }
            };
            is_cut = true;
        }
        if is_cut {
            return Ok(Deviation::default());
        }
        let detail = format!("{}: no ring of faces that run in one direction has all of them, or it is round. `cut along` takes round ones", names.join(", "));
        Err(Fault::new(NOTHING_TO_CUT, subject.clone(), detail))
    })?;
    Ok(())
}

/// Cuts solids along straight lines that lead from edges to those across a wall. Edges that follow one another count as one, and each goes with the nearest of the others.
pub fn cut_from(work: &mut Work, from: &[usize], to: &[usize]) -> Result<(), Fault> {
    work.apply("cut from edges to others", &mut |draft| {
        let mut left: BTreeSet<usize> = from.iter().copied().collect();
        for body in 0..draft.bodies.len() {
            let own: BTreeSet<usize> = sides(draft, body).iter().flat_map(|side| draft.faces[side.0].loops.iter().flatten()).map(|step| step.0).collect();
            let mut here = from.to_vec();
            here.retain(|edge| own.contains(edge));
            let mut there = to.to_vec();
            there.retain(|edge| own.contains(edge) && !here.contains(edge));
            if here.is_empty() || there.is_empty() {
                continue;
            }
            let strips = strips(draft, body, &here, &there)?;
            cut_strips(draft, body, &strips)?;
            here.iter().for_each(|edge| { left.remove(edge); });
        }
        let Some(&edge) = left.first() else { return Ok(Deviation::default()) };
        let path = &draft.edges[edge].path;
        let detail = format!("no solid has both {} and one of the edges to cut to", draft.edges[edge].name);
        Err(Fault::new(NOTHING_TO_CUT, Subject::Edge(edge as u32), detail).at(path.point(middle(path))))
    })?;
    Ok(())
}
