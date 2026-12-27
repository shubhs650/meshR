//! From a draft to a model: what is still needed, what it measures, and whether it fits together

use std::collections::BTreeMap;
use std::sync::Arc;

use arena::Id;
use fault::{Fault, Reason, Subject};
use geom_api::vector::{Vector, add, distance, dot, scale};
use geom_api::{Body, BodyKind, Edge, EdgeUse, Extent, Face, FaceUse, Loop, NORMALS_DISAGREE, OPEN_SHELL, Range, Shell, Vertex};
use geom_shape::Surface;

use crate::draft::{Draft, DraftEdge, DraftVertex};
use crate::integrals::{Density, Trouble, enclosed, length_of};
use crate::model::{EdgeShape, FaceShape, Model, around, bounds_of, diagonal};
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
    /// The number in the model of each face of the draft, if something needs it
    pub faces: Vec<Option<usize>>,
    /// The number in the draft of each edge of the model
    pub edges: Vec<usize>,
    /// Solids that aren't closed. Nobody may mesh the model if there are any.
    pub open: Vec<Fault>,
}

/// What of a draft the bodies need
struct Needed {
    faces: Vec<bool>,
    edges: Vec<bool>,
    vertices: Vec<bool>,
    /// Closed edges whose vertex nothing else needs, so that they have none
    rings: Vec<bool>,
}

impl Draft {
    fn needed(&self) -> Needed {
        let mut faces = vec![false; self.faces.len()];
        for &(face, _) in self.bodies.iter().flat_map(|body| body.shells.iter().flatten()) {
            faces[face] = true;
        }
        let mut edges = vec![false; self.edges.len()];
        self.bodies.iter().flat_map(|body| &body.edges).for_each(|&edge| edges[edge] = true);
        let mut uses = vec![0; self.vertices.len()];
        for (face, _) in self.faces.iter().zip(&faces).filter(|(_, is_needed)| **is_needed) {
            for &(edge, _) in face.loops.iter().flatten() {
                edges[edge] = true;
            }
            for &vertex in &face.inner {
                uses[vertex] += 4;
            }
        }
        for (edge, _) in self.edges.iter().zip(&edges).filter(|(_, is_needed)| **is_needed) {
            uses[edge.ends[0]] += 1;
            uses[edge.ends[1]] += 1;
        }
        let is_ring = |(edge, is_needed): (&DraftEdge, &bool)| *is_needed && edge.ends[0] == edge.ends[1] && uses[edge.ends[0]] == 2;
        let rings: Vec<bool> = self.edges.iter().zip(&edges).map(is_ring).collect();
        for (edge, _) in self.edges.iter().zip(&rings).filter(|(_, is_ring)| **is_ring) {
            uses[edge.ends[0]] = 0;
        }
        Needed { faces, edges, vertices: uses.iter().map(|uses| *uses > 0).collect(), rings }
    }

    /// Measures the faces and edges that changed, and checks how they fit each other. `finish` does it as well.
    pub fn settle(&mut self) -> Result<(), Fault> {
        let needed = self.needed();
        self.measure_all(&needed)
    }

    fn measure_all(&mut self, needed: &Needed) -> Result<(), Fault> {
        let centre = self.centre.unwrap_or_else(|| {
            let edges = self.edges.iter().zip(&needed.edges).filter(|(_, is_needed)| **is_needed);
            let [low, high] = around(edges.flat_map(|(edge, _)| edge.path.points().into_iter()));
            if low[0] <= high[0] { scale(add(low, high), 0.5) } else { [0.0; 3] }
        });
        self.centre = Some(centre);
        for (edge, _) in self.edges.iter_mut().zip(&needed.edges).filter(|(edge, is_needed)| **is_needed && edge.length.is_none()) {
            edge.length = Some(length_of(&edge.path));
        }
        let open: Vec<usize> = (0..self.faces.len()).filter(|&number| needed.faces[number] && self.faces[number].known.is_none()).collect();
        // Vertices that move to a tip here change nothing for other faces, since those are measured along the edges' curves.
        let measured = crew::try_map(open.len(), &|k| self.measure(open[k], centre, &needed.rings))?;
        for (number, (shape, tips)) in open.into_iter().zip(measured) {
            for tip in tips {
                // Not all files have a vertex there, and those that have one put it only near the tip.
                let is_there = |vertex: &usize| is_near(self.uncertainty, distance(self.vertices[*vertex].point, tip), shape.size);
                match self.faces[number].inner.iter().copied().find(is_there) {
                    Some(vertex) => self.vertices[vertex].point = tip,
                    None => {
                        self.faces[number].inner.push(self.vertices.len());
                        let name = format!("tip of {}", self.faces[number].name);
                        self.vertices.push(DraftVertex { name, point: tip, from: Vec::new() });
                    }
                }
            }
            self.faces[number].known = Some(Arc::new(shape));
            if let Some(rough) = &mut self.rough {
                rough.push(number);
            }
        }
        Ok(())
    }

    /// How exact the area of a face has to be, as a part of its size squared
    fn precision(&self) -> f64 {
        if self.rough.is_some() { 1e-9 } else { 1e-13 }
    }

    /// Drops what nothing needs any more, measures what changed, and checks it.
    pub fn finish(mut self) -> Result<Finished, Fault> {
        self.settle()?;
        let needed = self.needed();
        let mut model = Model { uncertainty: self.uncertainty, tolerance: self.tolerance, ..Model::default() };
        model.centre = self.centre.unwrap_or([0.0; 3]);
        let mut origins = Origins::default();
        let mut vertices: Vec<Option<Id<Vertex>>> = vec![None; self.vertices.len()];
        for (number, vertex) in self.vertices.iter_mut().enumerate() {
            if needed.vertices[number] {
                let name = std::mem::take(&mut vertex.name);
                vertices[number] = Some(model.topology.vertices.push(Vertex { name, point: vertex.point }));
                origins.vertices.push(std::mem::take(&mut vertex.from));
            }
        }
        let mut edges: Vec<Option<usize>> = vec![None; self.edges.len()];
        for (number, edge) in std::mem::take(&mut self.edges).into_iter().enumerate() {
            if !needed.edges[number] {
                continue;
            }
            let ends = if needed.rings[number] { None } else { Some(edge.ends.map(|end| vertices[end].expect("it is needed"))) };
            let length = edge.length.expect("it is measured");
            model.edges.push(EdgeShape { path: edge.path, length, off: if needed.rings[number] { 0.0 } else { edge.off } });
            edges[number] = Some(model.topology.edges.push(Edge { name: edge.name, ends }).index());
            origins.edges.push(edge.from);
        }

        let mut faces: Vec<Option<Id<Face>>> = vec![None; self.faces.len()];
        let mut labels = Vec::new();
        for (number, mut face) in std::mem::take(&mut self.faces).into_iter().enumerate() {
            if !needed.faces[number] {
                continue;
            }
            let mut shape = face.known.take().expect("it is measured");
            // Models share what was measured, for as long as the edges keep their numbers.
            if shape.trace.loops.iter().flatten().filter_map(|stretch| stretch.edge).any(|edge| edges[edge] != Some(edge)) {
                for place in Arc::make_mut(&mut shape).trace.loops.iter_mut().flatten().filter_map(|stretch| stretch.edge.as_mut()) {
                    *place = edges[*place].expect("it is needed");
                }
            }
            let of_ring = |ring: &Vec<(usize, bool)>| ring.iter().map(|&(edge, is_forward)| (edges[edge].expect("it is needed"), is_forward)).collect();
            let loops: Vec<Vec<(usize, bool)>> = face.loops.iter().map(of_ring).collect();
            let points: Vec<Id<Vertex>> = face.inner.iter().filter_map(|&vertex| vertices[vertex]).collect();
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
                let faces = shell.into_iter().map(|(face, is_outward)| FaceUse { face: faces[face].expect("it is needed"), is_outward }).collect();
                shells.push(model.topology.shells.push(Shell { faces }));
            }
            // An edge that one face uses twice is fine, and an edge with one face in a solid isn't.
            if body.kind != BodyKind::Wire {
                open.extend(check_sides(&model, &shells, body.kind == BodyKind::Solid, &labels));
            }
            origins.bodies.push(body.from);
            let own = body.edges.iter().map(|&edge| Id::new(edges[edge].expect("it is needed"))).collect();
            let body = model.topology.bodies.push(Body { name: body.name, kind: body.kind, shells, edges: own });
            model.volumes.push(crate::model::volume(&model.topology, &model.faces, body));
        }
        model.find_bounds();
        // Loops whose edges don't follow each other are faults of faces.
        let mut faults = model.topology.faults().into_iter();
        if let Some(fault) = faults.find(|fault| open.is_empty() || matches!(fault.subject, Subject::Face(_))) {
            return Err(fault);
        }
        let faces = faces.into_iter().map(|face| face.map(|face| face.index())).collect();
        let edges = (0..needed.edges.len()).filter(|&number| needed.edges[number]).collect();
        Ok(Finished { model, origins, faces, edges, open })
    }
}

/// The first edge of each shell that isn't between two faces that see it in opposite directions. In a sheet, that is only wrong with two faces.
fn check_sides(model: &Model, shells: &[Id<Shell>], is_solid: bool, labels: &[(Subject, String)]) -> Vec<Fault> {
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
        let is_wrong = |side: &(i32, i32, usize)| side.0 != 0 && (is_solid || side.1 == 2) || is_solid && side.1 % 2 != 0;
        if let Some((&edge, &(_, count, face))) = sides.iter().find(|(_, side)| is_wrong(side)) {
            let path = &model.edges[edge].path;
            let at = path.at((path.range().low + path.range().high) / 2.0).point;
            let (source, label) = &labels[face];
            let name = &model.topology.edges[Id::new(edge)].name;
            if !is_solid {
                let detail = format!("the 2 faces at edge {} don't agree on which side is the front. `sew` turns those that have to be", name);
                faults.push(Fault::new(NORMALS_DISAGREE, source.clone(), detail).at(at));
                continue;
            }
            let detail = if count == 1 {
                format!("edge {} has only face {} beside it", name, label)
            } else {
                format!("the {} faces at edge {} don't agree on which side is inside", count, name)
            };
            faults.push(Fault::new(OPEN_SHELL, source.clone(), detail).at(at));
        }
    }
    faults
}

impl Draft {
    /// The range, area and share of the volume of a face, with a look at how well its edges fit, and the tips within it
    fn measure(&self, number: usize, centre: Vector, rings: &[bool]) -> Result<(FaceShape, Vec<Vector>), Fault> {
        let face = &self.faces[number];
        let loops = &face.loops;
        let fault = |reason: Reason, detail: String| Fault::new(reason, face.source.clone(), format!("{}: {}", face.label, detail));
        let surface = &face.surface;
        let mut trace = trace(surface, &|edge| &self.edges[edge].path, loops);
        let points = loops.iter().flatten().flat_map(|&(edge, _)| {
            let path = &self.edges[edge].path;
            path.points().into_iter()
        });
        let box_of_loops = around(points);
        let size_of_loops = diagonal(box_of_loops);
        let check = |off: f64, at: Vector| {
            let detail = format!("an edge is {:.3e} away from the face's surface, and the face's size is {:.3e}. `sew` with a tolerance above that lets it pass", off, size_of_loops);
            if off <= self.tolerance || is_near(self.uncertainty, off, size_of_loops) { Ok(()) } else { Err(fault(EDGE_OFF_SURFACE, detail).at(at)) }
        };
        check(trace.off, trace.off_at)?;
        let own = surface.range();
        let extent = trace.extent(own);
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
        let measured = enclosed(surface, range, &trace, &|edge| &self.edges[edge].path, Density::Volume(centre), size, self.precision(), None).map_err(|trouble| {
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
            let strip: f64 = loops.iter().flatten().map(|&(edge, _)| {
                let off = if rings[edge] { 0.0 } else { self.edges[edge].off };
                (trace.off + off) * self.edges[edge].length.map_or(0.0, |length| length.value)
            }).sum();
            area.error += strip;
            share.error += strip * (size + distance(box_of_loops[0], centre)) / 3.0;
        }
        let bounds = bounds_of(surface, &trace, range, box_of_loops);
        let shape = FaceShape { surface: surface.clone(), range, trace, bounds, area, share, times: measured.times, size };
        Ok((shape, tips.into_iter().flatten().collect()))
    }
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
