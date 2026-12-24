//! Parts of a face between new edges

use std::collections::BTreeSet;

use fault::{Fault, Reason, Subject};
use geom_model::{Draft, DraftFace};

use crate::{Region, Ring, cells};

/// Divides a face along new edges in it, and gives all its parts. The first one has the face's own number. A fault has the given reason.
pub fn divide_face(draft: &mut Draft, face: usize, new: &[usize], reason: Reason) -> Result<Vec<usize>, Fault> {
    let own = draft.faces[face].clone();
    let mut lines: Vec<usize> = own.loops.iter().flatten().map(|step| step.0).collect();
    lines.sort();
    lines.dedup();
    lines.extend_from_slice(new);
    let steps: BTreeSet<(usize, bool)> = own.loops.iter().flatten().copied().collect();
    let what = format!("the lines on {}", own.name);
    let (surface, parts) = cells(draft, &own.surface, &lines, reason, &what)?;
    // Whatever has an old edge on the wrong side is outside of the face.
    let is_in = |rings: &Vec<Ring>| rings.iter().flatten().all(|step| new.contains(&step.0) || steps.contains(step));
    let mut parts: Vec<Vec<Ring>> = parts.into_iter().filter(is_in).collect();
    let count = parts.iter().flatten().flatten().filter(|step| !new.contains(&step.0)).count();
    if parts.is_empty() || count != own.loops.iter().map(|ring| ring.len()).sum::<usize>() {
        let at = draft.edges[new[0]].path.point(draft.edges[new[0]].path.range().low);
        return Err(Fault::new(reason, Subject::Face(face as u32), format!("{} don't divide it into parts", what)).at(at));
    }
    // The first part stays where the face was.
    let mut inner = own.inner.clone();
    let mut faces = Vec::new();
    for (k, loops) in parts.drain(..).enumerate() {
        let region = Region::new(draft, &surface, &loops);
        let is_mine = |vertex: &usize| region.has(surface.project(draft.vertices[*vertex].point).uv);
        let (mine, others): (Vec<usize>, Vec<usize>) = inner.into_iter().partition(is_mine);
        inner = others;
        let name = if k == 0 { own.name.clone() } else { format!("{}+{}", own.name, k) };
        // A ball may have its poles elsewhere now, away from its edges.
        let part = DraftFace { name, surface: surface.clone(), loops, inner: mine, known: None, ..own.clone() };
        if k == 0 {
            draft.faces[face] = part;
            faces.push(face);
        } else {
            faces.push(draft.faces.len());
            draft.faces.push(part);
        }
    }
    // Vertices within the face at which new edges end are on its loops now.
    let ends: Vec<usize> = new.iter().flat_map(|&edge| draft.edges[edge].ends).collect();
    faces.iter().for_each(|&part| draft.faces[part].inner.retain(|vertex| !ends.contains(vertex)));
    for shell in draft.bodies.iter_mut().flat_map(|body| &mut body.shells) {
        *shell = shell.iter().flat_map(|&(at, is_out)| if at == face { faces.iter().map(|&part| (part, is_out)).collect() } else { vec![(at, is_out)] }).collect();
    }
    Ok(faces)
}
