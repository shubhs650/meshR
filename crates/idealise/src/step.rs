//! Puts sheets and wires in the place of solids, as one step of the preparation

use std::collections::BTreeMap;

use fault::{BAD_REQUEST, Fault, Subject};
use geom_api::{BodyKind, Geometry};
use geom_model::{Draft, Model};
use prep::{Change, Standing, Work};
use section::Section;
use virtual_topo::Deviation;

use crate::{Limits, Thinned, thin};

/// Collects what is left of a model and what stands for the rest.
struct Gathered {
    draft: Draft,
    pairs: Vec<(Subject, Subject)>,
    faces: BTreeMap<usize, Section>,
    edges: BTreeMap<usize, Section>,
    deviation: Deviation,
}

fn number(value: usize) -> u32 {
    value as u32
}

/// The bodies that a user means, which have to be solids
fn solids(model: &Model, bodies: &[usize]) -> Result<(), Fault> {
    let all = model.topology();
    for &body in bodies {
        let entity = &all.bodies[arena::Id::new(body)];
        if entity.kind != BodyKind::Solid {
            return Err(Fault::new(BAD_REQUEST, Subject::Body(number(body)), format!("{} isn't a solid", entity.name)));
        }
    }
    Ok(())
}

impl Gathered {
    /// All bodies but some, which stand for themselves
    fn without(work: &Work, bodies: &[usize]) -> Gathered {
        let mut draft = work.model().draft();
        let kept: Vec<usize> = (0..draft.bodies.len()).filter(|body| !bodies.contains(body)).collect();
        draft.bodies = std::mem::take(&mut draft.bodies).into_iter().enumerate().filter(|(body, _)| kept.contains(body)).map(|(_, body)| body).collect();
        let mut pairs: Vec<(Subject, Subject)> = kept.iter().enumerate().map(|(new, &old)| (Subject::Body(number(old)), Subject::Body(number(new)))).collect();
        let mut faces: Vec<usize> = draft.bodies.iter().flat_map(|body| body.shells.iter().flatten()).map(|side| side.0).collect();
        let mut edges: Vec<usize> = faces.iter().flat_map(|&face| draft.faces[face].loops.iter().flatten()).map(|step| step.0).collect();
        edges.extend(draft.bodies.iter().flat_map(|body| &body.edges));
        let mut vertices: Vec<usize> = edges.iter().flat_map(|&edge| draft.edges[edge].ends).collect();
        vertices.extend(faces.iter().flat_map(|&face| &draft.faces[face].inner));
        for list in [&mut faces, &mut edges, &mut vertices] {
            list.sort_unstable();
            list.dedup();
        }
        // Points that only say where a ring starts are no vertices of the model.
        vertices.retain(|&vertex| !draft.vertices[vertex].from.is_empty());
        for kind in [Subject::Face, Subject::Back] {
            pairs.extend(faces.iter().map(|&face| (kind(number(face)), kind(number(face)))));
        }
        pairs.extend(edges.iter().map(|&edge| (Subject::Edge(number(edge)), Subject::Edge(number(edge)))));
        pairs.extend(vertices.iter().map(|&vertex| (Subject::Vertex(number(vertex)), Subject::Vertex(number(vertex)))));
        let faces = faces.into_iter().filter_map(|face| Some((face, work.section_of_face(face)?.clone()))).collect();
        let edges = edges.into_iter().filter_map(|edge| Some((edge, work.section_of_edge(edge)?.clone()))).collect();
        Gathered { draft, pairs, faces, edges, deviation: Deviation::default() }
    }

    /// Adds the one body of another draft, and returns the numbers from which its faces, edges and vertices go on.
    fn append(&mut self, part: Draft, body: usize) -> [usize; 3] {
        let own = &mut self.draft;
        let [faces, edges, vertices] = [own.faces.len(), own.edges.len(), own.vertices.len()];
        own.vertices.extend(part.vertices);
        for mut edge in part.edges {
            edge.ends = edge.ends.map(|end| end + vertices);
            own.edges.push(edge);
        }
        for mut face in part.faces {
            face.loops.iter_mut().flatten().for_each(|step| step.0 += edges);
            // Its numbers of edges are those of the other draft.
            face.known = None;
            own.faces.push(face);
        }
        for mut one in part.bodies {
            one.shells.iter_mut().flatten().for_each(|side| side.0 += faces);
            one.edges.iter_mut().for_each(|edge| *edge += edges);
            own.bodies.push(one);
        }
        own.uncertainty = own.uncertainty.max(part.uncertainty);
        own.tolerance = own.tolerance.max(part.tolerance);
        self.pairs.push((Subject::Body(number(body)), Subject::Body(number(self.draft.bodies.len() - 1))));
        [faces, edges, vertices]
    }

    fn finish(mut self) -> Standing {
        let draft = &mut self.draft;
        draft.bodies.iter_mut().enumerate().for_each(|(own, body)| body.from = vec![own]);
        draft.faces.iter_mut().enumerate().for_each(|(own, face)| face.from = vec![own]);
        draft.edges.iter_mut().enumerate().for_each(|(own, edge)| edge.from = vec![own]);
        draft.vertices.iter_mut().enumerate().for_each(|(own, vertex)| vertex.from = vec![own]);
        Standing { draft: self.draft, pairs: self.pairs, faces: self.faces, edges: self.edges, deviation: self.deviation }
    }
}

/// Makes sheets of thin solids, with thickness and offset for each face. The sides of a wall become the front and the back of a face, and its
/// ends become edges.
pub fn shells<'a>(work: &'a mut Work, bodies: &[usize], limits: &Limits) -> Result<&'a Change, Fault> {
    solids(work.model(), bodies)?;
    let mut all = Gathered::without(work, bodies);
    for &body in bodies {
        let Thinned { draft, plates, edges, vertices, ends, .. } = thin(work.model(), body, limits)?;
        // Where a plate's surface isn't in its middle, something has moved.
        for plate in &plates {
            all.deviation = all.deviation.or(Deviation { distance: plate.offset.abs() * plate.thickness, at: plate.at });
        }
        let [face, edge, vertex] = all.append(draft, body);
        for (own, plate) in plates.into_iter().enumerate() {
            let new = number(face + own);
            all.pairs.extend(plate.front.iter().map(|&old| (Subject::Face(number(old)), Subject::Face(new))));
            all.pairs.extend(plate.back.iter().map(|&old| (Subject::Face(number(old)), Subject::Back(new))));
            all.faces.insert(face + own, Section::Shell { thickness: plate.thickness, offset: plate.offset });
        }
        for (own, from) in edges.iter().enumerate() {
            all.pairs.extend(from.iter().map(|&old| (Subject::Edge(number(old)), Subject::Edge(number(edge + own)))));
        }
        for (own, from) in vertices.iter().enumerate() {
            all.pairs.extend(from.iter().map(|&old| (Subject::Vertex(number(old)), Subject::Vertex(number(vertex + own)))));
        }
        // An edge across the thickness becomes the point to which both its ends go.
        let topology = work.model().topology();
        for old in topology.edges.ids().filter(|old| !edges.iter().any(|from| from.contains(&old.index()))) {
            let Some(ends) = topology.edges[old].ends else { continue };
            if let Some(own) = vertices.iter().position(|from| ends.iter().all(|end| from.contains(&end.index()))) {
                all.pairs.push((Subject::Edge(old.number()), Subject::Vertex(number(vertex + own))));
            }
        }
        for (old, new) in ends {
            all.pairs.extend(new.into_iter().map(|own| (Subject::Face(number(old)), Subject::Edge(number(edge + own)))));
        }
    }
    work.stand_in("idealise shells", all.finish())
}
