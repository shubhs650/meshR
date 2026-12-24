//! Puts sheets and wires in the place of solids, as one step of the preparation

use std::collections::BTreeMap;

use fault::{BAD_REQUEST, Fault, Subject};
use geom_api::vector::{distance, dot, length, sub};
use geom_api::{BodyKind, Geometry};
use geom_model::{Draft, DraftBody, DraftEdge, DraftVertex, Model};
use geom_shape::{Curve, Path};
use prep::{Change, Standing, Work};
use section::Section;
use virtual_topo::Deviation;

use crate::joints::join;
use crate::members::{Member, member};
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

/// Makes wires of straight members that are one solid each, with a profile, its direction and an offset for each edge. They share a vertex
/// where members meet. All members of a frame have to come in one step, since only those of one step are joined.
pub fn beams<'a>(work: &'a mut Work, bodies: &[usize], limits: &Limits) -> Result<&'a Change, Fault> {
    let model = work.model();
    solids(model, bodies)?;
    let draft = model.draft();
    let members = bodies.iter().map(|&body| member(model, &draft, body, limits)).collect::<Result<Vec<Member>, Fault>>()?;
    let frame = join(&members, limits)?;
    let mut all = Gathered::without(work, bodies);
    let first = all.draft.vertices.len();
    for (number, &point) in frame.points.iter().enumerate() {
        all.draft.vertices.push(DraftVertex { name: format!("joint {}", number), point, from: Vec::new() });
    }
    for (one, line) in members.iter().zip(&frame.lines) {
        let offset = one.axes().map(|axis| -dot(line.shift, axis));
        // Rounding is no offset.
        let size = one.around[1][0] - one.around[0][0] + one.around[1][1] - one.around[0][1];
        let offset = offset.map(|offset| if offset.abs() <= 1e-9 * size { 0.0 } else { offset });
        let section = Section::Beam { profile: one.profile.clone(), direction: one.axis, offset };
        let mut edges = Vec::new();
        for pair in line.points.windows(2) {
            let [start, end] = [pair[0], pair[1]].map(|point| frame.points[point]);
            let path = Path::new(Curve::Line { start, direction: sub(end, start) }, [0.0, 1.0], false);
            let name = format!("{} {}", one.name, edges.len());
            edges.push(all.draft.edges.len());
            all.edges.insert(all.draft.edges.len(), section.clone());
            all.draft.edges.push(DraftEdge { name, ends: [first + pair[0], first + pair[1]], path, off: 0.0, from: Vec::new(), length: None });
        }
        all.draft.bodies.push(DraftBody { name: one.name.clone(), kind: BodyKind::Wire, shells: Vec::new(), edges: edges.clone(), from: Vec::new() });
        all.pairs.push((Subject::Body(number(one.body)), Subject::Body(number(all.draft.bodies.len() - 1))));

        // How far the ends and the line itself have moved
        let ends = [line.points[0], line.points[line.points.len() - 1]];
        for (end, t) in ends.into_iter().zip(one.range) {
            all.deviation = all.deviation.or(Deviation { distance: distance(frame.points[end], one.at(t)), at: one.at(t) });
        }
        all.deviation = all.deviation.or(Deviation { distance: length(line.shift), at: one.at((one.range[0] + one.range[1]) / 2.0) });

        // Everything around the member goes to its edges, and everything at an end to the vertex there.
        let middle = (one.extent[0] + one.extent[1]) / 2.0;
        let mut to_edges: Vec<Subject> = one.sides.iter().map(|&face| Subject::Face(number(face))).collect();
        to_edges.extend(one.edges.iter().map(|&edge| Subject::Edge(number(edge))));
        for old in to_edges {
            all.pairs.extend(edges.iter().map(|&edge| (old.clone(), Subject::Edge(number(edge)))));
        }
        let mut at_ends: Vec<(Subject, f64)> = Vec::new();
        for &(face, _) in draft.bodies[one.body].shells.iter().flatten() {
            let mut heights = Vec::new();
            for &(edge, _) in draft.faces[face].loops.iter().flatten() {
                let path = &draft.edges[edge].path;
                let t = dot(sub(path.at((path.range().low + path.range().high) / 2.0).point, one.start), one.along);
                heights.push(t);
                if !one.edges.contains(&edge) {
                    at_ends.push((Subject::Edge(number(edge)), t));
                }
                for vertex in draft.edges[edge].ends.into_iter().filter(|&vertex| !draft.vertices[vertex].from.is_empty()) {
                    at_ends.push((Subject::Vertex(number(vertex)), dot(sub(draft.vertices[vertex].point, one.start), one.along)));
                }
            }
            if !one.sides.contains(&face) {
                at_ends.push((Subject::Face(number(face)), heights.iter().sum::<f64>() / heights.len().max(1) as f64));
            }
        }
        for (old, t) in at_ends {
            let pair = (old, Subject::Vertex(number(first + ends[(t > middle) as usize])));
            if !all.pairs.contains(&pair) {
                all.pairs.push(pair);
            }
        }
    }
    work.stand_in("idealise beams", all.finish())
}
