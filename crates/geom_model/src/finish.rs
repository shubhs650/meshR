//! From a draft to a model: what is still needed, what it measures, and whether it fits together

use std::collections::BTreeMap;

use arena::Id;
use fault::{Fault, Reason, Subject};
use geom_api::vector::{Vector, add, distance, dot, scale};
use geom_api::{Body, BodyKind, Edge, EdgeUse, Extent, Face, FaceUse, Loop, OPEN_SHELL, Range, Shell, Vertex};
use geom_shape::Surface;

use crate::draft::{Draft, DraftFace};
use crate::integrals::{Density, Trouble, enclosed, length_of};
use crate::model::{EdgeShape, FaceShape, Model, around, diagonal};
use crate::trace::trace;

/// An edge is far from the surface of its face.
pub const EDGE_OFF_SURFACE: Reason = Reason("edge-off-surface");
/// The loops of a face bound nothing.
pub const OPEN_FACE: Reason = Reason("open-face");
/// The loops say that the face is everything but its inside.
pub const LOOPS_REVERSED: Reason = Reason("loops-reversed");

/// Whether things that are this far apart, and as large as `size`, may be one. `uncertainty` is how exact the file says it is.
pub fn is_near(uncertainty: f64, off: f64, size: f64) -> bool {
    off <= (100.0 * uncertainty).max(1e-3 * size)
}

/// For each entity of a model, those that it stands for in the model before
#[derive(Clone, Debug, Default)]
pub struct Origins {
    pub vertices: Vec<Vec<usize>>,
    pub edges: Vec<Vec<usize>>,
    pub faces: Vec<Vec<usize>>,
    pub bodies: Vec<Vec<usize>>,
}

pub struct Finished {
    pub model: Model,
    pub origins: Origins,
    /// Solids that aren't closed. Nobody may mesh the model if there are any.
    pub open: Vec<Fault>,
}

impl Draft {
    /// Drops what nothing needs any more, measures what changed, and checks it.
    pub fn finish(mut self) -> Result<Finished, Fault> {
        let mut model = Model { uncertainty: self.uncertainty, tolerance: self.tolerance, ..Model::default() };
        let mut origins = Origins::default();
        // Which faces, edges and vertices the bodies need
        let mut is_wanted = vec![false; self.faces.len()];
        for &(face, _) in self.bodies.iter().flat_map(|body| body.shells.iter().flatten()) {
            is_wanted[face] = true;
        }
        let mut is_used = vec![false; self.edges.len()];
        let mut uses = vec![0; self.vertices.len()];
        for (face, _) in self.faces.iter().zip(&is_wanted).filter(|(_, is_wanted)| **is_wanted) {
            for &(edge, _) in face.loops.iter().flatten() {
                is_used[edge] = true;
            }
            for &vertex in &face.inner {
                uses[vertex] += 4;
            }
        }
        for (edge, _) in self.edges.iter().zip(&is_used).filter(|(_, is_used)| **is_used) {
            uses[edge.ends[0]] += 1;
            uses[edge.ends[1]] += 1;
        }
        // A ring whose vertex nothing else needs has none.
        let is_free: Vec<bool> = self.edges.iter().map(|edge| edge.ends[0] == edge.ends[1] && uses[edge.ends[0]] == 2).collect();
        for (edge, _) in self.edges.iter().zip(&is_free).filter(|(_, is_free)| **is_free) {
            uses[edge.ends[0]] = 0;
        }

        let mut vertices: Vec<Option<Id<Vertex>>> = vec![None; self.vertices.len()];
        for (number, vertex) in self.vertices.iter_mut().enumerate() {
            if uses[number] > 0 {
                let name = std::mem::take(&mut vertex.name);
                vertices[number] = Some(model.topology.vertices.push(Vertex { name, point: vertex.point }));
                origins.vertices.push(std::mem::take(&mut vertex.from));
            }
        }
        let mut edges: Vec<Option<usize>> = vec![None; self.edges.len()];
        for (number, edge) in std::mem::take(&mut self.edges).into_iter().enumerate() {
            if !is_used[number] {
                continue;
            }
            let ends = if is_free[number] { None } else { Some(edge.ends.map(|end| vertices[end].expect("it is used"))) };
            let length = edge.length.unwrap_or_else(|| length_of(&edge.path));
            model.edges.push(EdgeShape { path: edge.path, length, off: if is_free[number] { 0.0 } else { edge.off } });
            edges[number] = Some(model.topology.edges.push(Edge { name: edge.name, ends }).index());
            origins.edges.push(edge.from);
        }

        let centre = self.centre.unwrap_or_else(|| {
            let points = model.edges.iter().flat_map(|edge| edge.path.parameters().into_iter().map(|t| edge.path.at(t).point));
            let [low, high] = around(points);
            if low[0] <= high[0] { scale(add(low, high), 0.5) } else { [0.0; 3] }
        });
        model.centre = centre;
        let mut faces: Vec<Option<Id<Face>>> = vec![None; self.faces.len()];
        let mut labels = Vec::new();
        for (number, mut face) in std::mem::take(&mut self.faces).into_iter().enumerate() {
            if !is_wanted[number] {
                continue;
            }
            let of_ring = |ring: &Vec<(usize, bool)>| ring.iter().map(|&(edge, is_forward)| (edges[edge].expect("it is used"), is_forward)).collect();
            let loops: Vec<Vec<(usize, bool)>> = face.loops.iter().map(of_ring).collect();
            let mut points: Vec<Id<Vertex>> = face.inner.iter().filter_map(|&vertex| vertices[vertex]).collect();
            let shape = match face.known.take() {
                Some(mut shape) => {
                    for place in shape.trace.loops.iter_mut().flatten().filter_map(|stretch| stretch.edge.as_mut()) {
                        *place = edges[*place].expect("it is used");
                    }
                    shape
                }
                None => {
                    let (shape, tips) = measure(&face, &loops, centre, &model)?;
                    for tip in tips {
                        // Not all files have a vertex there, and those that have one put it only near the tip.
                        let is_there = |vertex: &Id<Vertex>| {
                            is_near(model.uncertainty, distance(model.topology.vertices[*vertex].point, tip), shape.size)
                        };
                        match points.iter().copied().find(is_there) {
                            Some(vertex) => model.topology.vertices[vertex].point = tip,
                            None => {
                                points.push(model.topology.vertices.push(Vertex { name: format!("tip of {}", face.name), point: tip }));
                                origins.vertices.push(Vec::new());
                            }
                        }
                    }
                    shape
                }
            };
            let step = |&(edge, is_forward): &(usize, bool)| EdgeUse { edge: Id::new(edge), is_forward };
            model.faces.push(shape);
            labels.push((face.source, face.label));
            faces[number] = Some(model.topology.faces.push(Face {
                name: face.name,
                loops: loops.iter().map(|ring| Loop { edges: ring.iter().map(step).collect() }).collect(),
                points,
            }));
            origins.faces.push(face.from);
        }
        let mut open = Vec::new();
        for body in std::mem::take(&mut self.bodies) {
            let mut shells = Vec::new();
            for shell in body.shells.into_iter().filter(|shell| !shell.is_empty()) {
                let faces = shell.into_iter().map(|(face, is_outward)| FaceUse { face: faces[face].expect("it is wanted"), is_outward }).collect();
                shells.push(model.topology.shells.push(Shell { faces }));
            }
            // An edge that one face uses twice is fine, and an edge with one face in a solid isn't.
            if body.kind == BodyKind::Solid {
                open.extend(check_closed(&model, &shells, &labels));
            }
            origins.bodies.push(body.from);
            let body = model.topology.bodies.push(Body { name: body.name, kind: body.kind, shells, edges: Vec::new() });
            model.volumes.push(crate::model::volume(&model.topology, &model.faces, body));
        }
        model.find_bounds();
        // Loops whose edges don't follow each other are faults of faces.
        let mut faults = model.topology.faults().into_iter();
        if let Some(fault) = faults.find(|fault| open.is_empty() || matches!(fault.subject, Subject::Face(_))) {
            return Err(fault);
        }
        Ok(Finished { model, origins, open })
    }
}

/// The first edge of each shell that isn't between two faces that see it in opposite directions
fn check_closed(model: &Model, shells: &[Id<Shell>], labels: &[(Subject, String)]) -> Vec<Fault> {
    let mut faults = Vec::new();
    for &shell in shells {
        let mut sides: BTreeMap<usize, (i32, i32, usize)> = BTreeMap::new();
        for face_use in &model.topology.shells[shell].faces {
            for step in model.topology.faces[face_use.face].loops.iter().flat_map(|ring| &ring.edges) {
                let side = sides.entry(step.edge.index()).or_insert((0, 0, face_use.face.index()));
                side.0 += if step.is_forward == face_use.is_outward { 1 } else { -1 };
                side.1 += 1;
            }
        }
        if let Some((&edge, &(_, count, face))) = sides.iter().find(|(_, side)| side.0 != 0 || side.1 % 2 != 0) {
            let path = &model.edges[edge].path;
            let at = path.at((path.range().low + path.range().high) / 2.0).point;
            let (source, label) = &labels[face];
            let detail = if count == 1 {
                format!("edge {} has only face {} beside it", model.topology.edges[Id::new(edge)].name, label)
            } else {
                format!("the {} faces at edge {} don't agree on which side is inside", count, model.topology.edges[Id::new(edge)].name)
            };
            faults.push(Fault::new(OPEN_SHELL, source.clone(), detail).at(at));
        }
    }
    faults
}

/// The range, area and share of the volume of a face, with a look at how well its edges fit, and the tips within it
fn measure(
    face: &DraftFace, loops: &[Vec<(usize, bool)>], centre: Vector, model: &Model,
) -> Result<(FaceShape, Vec<Vector>), Fault> {
    let fault = |reason: Reason, detail: String| Fault::new(reason, face.source.clone(), format!("{}: {}", face.label, detail));
    let surface = &face.surface;
    let mut trace = trace(surface, &|edge| &model.edges[edge].path, loops);
    let points = loops.iter().flatten().flat_map(|&(edge, _)| {
        let path = &model.edges[edge].path;
        path.parameters().into_iter().map(|t| path.at(t).point)
    });
    let box_of_loops = around(points);
    let size_of_loops = diagonal(box_of_loops);
    let check = |off: f64, at: Vector| {
        let detail = format!("an edge is {:.3e} away from the face's surface, and the face's size is {:.3e}", off, size_of_loops);
        if off <= model.tolerance || is_near(model.uncertainty, off, size_of_loops) { Ok(()) } else { Err(fault(EDGE_OFF_SURFACE, detail).at(at)) }
    };
    check(trace.off, trace.off_at)?;
    let own = surface.range();
    let extent = trace.extent();
    // Tips at the ends of v that the face holds
    let tips = [own[1].low, own[1].high].map(|v| {
        if !v.is_finite() || !is_tip(surface, surface.at([0.0, v]).point) {
            return None;
        }
        let inwards = if extent[1][0].is_finite() { (extent[1][0] + extent[1][1]) / 2.0 } else { (own[1].low + own[1].high) / 2.0 };
        trace.contains(surface, [own[0].low + 0.1, v + 1e-6 * (inwards - v)]).then(|| surface.at([0.0, v]).point)
    });
    let range = [0, 1].map(|k| {
        let Range { low, high, period } = own[k];
        if low.is_finite() && high.is_finite() {
            return own[k];
        }
        // Samples may miss the outermost point of a curve.
        let [from, to] = extent[k];
        let room = 0.02 * (to - from);
        // An end that isn't a tip of the face keeps away from it.
        let beside = |end: f64, inner: f64| if end.is_finite() { end + 0.5 * (inner - end) } else { end };
        Range {
            low: if k == 1 && tips[0].is_some() { low } else { (from - room).max(beside(low, from)) },
            high: if k == 1 && tips[1].is_some() { high } else { (to + room).min(beside(high, to)) },
            period,
        }
    });
    if !range.iter().all(|range| range.low.is_finite() && range.high > range.low) {
        return Err(fault(OPEN_FACE, String::from("nothing bounds the face")));
    }
    let mut size = size_of_loops;
    if loops.is_empty() {
        size = diagonal(around((0..64).map(|k| {
            let at = |k: usize, of: Range| of.low + (of.high - of.low) * k as f64 / 8.0;
            surface.at([at(k % 8, range[0]), at(k / 8, range[1])]).point
        })));
    }
    let measured = enclosed(surface, range, &trace, &model.edges, Density::Volume(centre), size, None).map_err(|trouble| {
        let at = box_of_loops[0];
        match trouble {
            Trouble::Open => fault(OPEN_FACE, String::from("its loops bound nothing")).at(at),
            Trouble::Reversed => fault(LOOPS_REVERSED, String::from("its loops have it on their right")).at(at),
        }
    })?;
    // The integrals look at more places than the trace did.
    (trace.off, trace.off_at) = measured.off;
    check(trace.off, trace.off_at)?;
    let [mut area, mut share] = measured.sums;
    // Strips between the edges and the surface
    if !loops.is_empty() {
        // Vertices beside the ends of an edge's curve move its ends, too.
        let strip: f64 = loops.iter().flatten().map(|&(edge, _)| &model.edges[edge]).map(|edge| (trace.off + edge.off) * edge.length.value).sum();
        area.error += strip;
        share.error += strip * (size + distance(box_of_loops[0], centre)) / 3.0;
    }
    let shape = FaceShape { surface: surface.clone(), range, trace, area, share, times: measured.times, size };
    Ok((shape, tips.into_iter().flatten().collect()))
}

/// Whether the surface has no normal at a point of it
pub fn is_tip(surface: &Surface, point: Vector) -> bool {
    let ranges = surface.range();
    let Some(period) = ranges[0].period else { return false };
    let [_, v] = surface.project(point).uv;
    let normals = [0.0, 0.25, 0.5].map(|part| surface.at([ranges[0].low + part * period, v]).normal);
    let width = dot(surface.at([ranges[0].low, v]).du, surface.at([ranges[0].low, v]).du).sqrt() * period;
    let deep = surface.at([ranges[0].low, v]).dv;
    width < 1e-6 * (dot(deep, deep).sqrt() + width) && (dot(normals[0], normals[1]) < 0.9998 || dot(normals[0], normals[2]) < 0.9998)
}
