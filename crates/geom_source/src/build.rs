//! From a file's faces, loops and edges to ours

use std::collections::{BTreeMap, HashMap};
use std::f64::consts::TAU;

use arena::Id;
use fault::{Fault, Reason, Subject};
use geom_api::vector::{Vector, add, distance, dot, scale, sub, unit};
use geom_api::{Body, BodyKind, Edge, EdgeUse, Face, FaceUse, Loop, OPEN_SHELL, Range, Shell, Vertex};
use geom_shape::{Basic, Curve, Fan, Free, Kind, Path, Piece, Place, Surface, Swept, Turned};
use step_file::Entity;

use crate::bodies::Found;
use crate::entities::{Part, content, expect, get, not_supported, part};
use crate::integrals::{Density, Trouble, enclosed, length_of};
use crate::model::{EdgeShape, FaceShape, Model, around, diagonal};
use crate::shapes::{Raw, Shapes, half_of, turned_line};
use crate::trace::trace;

/// A vertex is far from the curve of its edge.
pub const EDGE_OFF_CURVE: Reason = Reason("edge-off-curve");
/// An edge is far from the surface of its face.
pub const EDGE_OFF_SURFACE: Reason = Reason("edge-off-surface");
/// The loops of a face bound nothing.
pub const OPEN_FACE: Reason = Reason("open-face");
/// The loops say that the face is everything but its inside.
pub const LOOPS_REVERSED: Reason = Reason("loops-reversed");

/// A note: an edge's flags contradict its vertices, which counted.
pub const SENSE_IGNORED: Reason = Reason("sense-ignored");

/// A vertex moves to a tip that is no further away than this part of the shortest edge.
const SETTLED: f64 = 1e-4;

/// Edges, vertices and faces of one body, while they can still go away
struct Draft {
    vertices: Vec<(u64, Vector)>,
    edges: Vec<DraftEdge>,
    faces: Vec<DraftFace>,
    /// For each shell its faces, and whether each one's normal points out
    shells: Vec<Vec<(usize, bool)>>,
    /// From the file's numbers
    vertex_of: HashMap<u64, usize>,
    /// Also whether our edge runs as the file's
    edge_of: HashMap<u64, (usize, bool)>,
    face_of: HashMap<u64, usize>,
}

struct DraftEdge {
    id: u64,
    name: String,
    ends: [usize; 2],
    path: Path,
    off: f64,
}

struct DraftFace {
    id: u64,
    line: u32,
    name: String,
    surface: Surface,
    /// With the face on the left, seen with the surface's normal towards the eye
    loops: Vec<Vec<(usize, bool)>>,
    inner: Vec<usize>,
}

pub(crate) struct Builder<'a> {
    pub shapes: Shapes<'a>,
    /// How exact the file says it is, in the model's unit
    pub uncertainty: f64,
    pub notes: Vec<Fault>,
}

fn name_of(part: &Part, id: u64) -> String {
    match part.text(0) {
        "" | "NONE" => format!("#{}", id),
        name => String::from(name),
    }
}

impl<'a> Builder<'a> {
    pub fn add_body(&mut self, found: &Found<'a>, name: String, model: &mut Model) -> Result<(), Fault> {
        let mut draft = Draft {
            vertices: Vec::new(), edges: Vec::new(), faces: Vec::new(), shells: Vec::new(), vertex_of: HashMap::new(),
            edge_of: HashMap::new(), face_of: HashMap::new(),
        };
        let item = found.item;
        let mut shells = Vec::new();
        if let Some(solid) = part(item, &["MANIFOLD_SOLID_BREP", "BREP_WITH_VOIDS"]) {
            shells.push(solid.reference(1)?);
            if let Some(voids) = part(item, &["BREP_WITH_VOIDS"]).filter(|voids| voids.len() > 2) {
                shells.extend(voids.references(2)?);
            }
        } else if let Some(sheet) = part(item, &["SHELL_BASED_SURFACE_MODEL", "FACE_BASED_SURFACE_MODEL"]) {
            shells = sheet.references(1)?;
        } else {
            return Err(not_supported(item, "a solid of flat facets without surfaces"));
        }
        for shell in shells {
            let faces = self.shell(shell, true, &mut draft, 0)?;
            draft.shells.push(faces);
        }
        self.finish(draft, if found.is_solid { BodyKind::Solid } else { BodyKind::Sheet }, name, model)
    }

    /// The faces of a shell, each with whether its normal points out
    fn shell(&mut self, id: u64, is_kept: bool, draft: &mut Draft, depth: u32) -> Result<Vec<(usize, bool)>, Fault> {
        let entity = get(self.shapes.file, id)?;
        if let Some(oriented) = part(entity, &["ORIENTED_OPEN_SHELL", "ORIENTED_CLOSED_SHELL"]).filter(|_| depth < 8) {
            let is_kept = is_kept == oriented.flag(3)?;
            return self.shell(oriented.reference(2)?, is_kept, draft, depth + 1);
        }
        let Some(shell) = part(entity, &["CONNECTED_FACE_SET", "OPEN_SHELL", "CLOSED_SHELL"]) else {
            return Err(content(entity, format!("a {} is no shell", entity.parts[0].name)));
        };
        let mut faces = Vec::new();
        for id in shell.references(shell.len().max(1) - 1)? {
            let entity = get(self.shapes.file, id)?;
            let (id, is_kept) = match part(entity, &["ORIENTED_FACE"]) {
                Some(oriented) => (oriented.reference(2)?, is_kept == oriented.flag(3)?),
                None => (id, is_kept),
            };
            let (face, is_outward) = self.face(id, draft)?;
            faces.push((face, is_outward == is_kept));
        }
        Ok(faces)
    }

    /// A face, and whether the file's normal is that of our surface
    fn face(&mut self, id: u64, draft: &mut Draft) -> Result<(usize, bool), Fault> {
        let entity = get(self.shapes.file, id)?;
        let Some(face) = part(entity, &["FACE_SURFACE", "ADVANCED_FACE"]) else {
            return Err(not_supported(entity, &format!("a face of the kind {}", entity.parts[0].name)));
        };
        let same_sense = face.flag(3)?;
        if draft.face_of.contains_key(&id) {
            return Err(not_supported(entity, "a face that a body uses twice"));
        }
        let (mut loops, mut inner) = (Vec::new(), Vec::new());
        for id in face.references(1)? {
            let entity = get(self.shapes.file, id)?;
            let Some(bound) = part(entity, &["FACE_BOUND", "FACE_OUTER_BOUND"]) else {
                return Err(content(entity, format!("a {} is no bound of a face", entity.parts[0].name)));
            };
            let is_kept = bound.flag(2)?;
            let path = get(self.shapes.file, bound.reference(1)?)?;
            if let Some(point) = part(path, &["VERTEX_LOOP"]) {
                inner.push(self.vertex(point.reference(1)?, draft)?);
                continue;
            }
            let Some(edges) = part(path, &["EDGE_LOOP"]) else {
                return Err(not_supported(path, &format!("a loop of the kind {}", path.parts[0].name)));
            };
            let mut ring = Vec::new();
            for id in edges.references(1)? {
                let oriented = expect(self.shapes.file, id, "ORIENTED_EDGE")?;
                let (edge, is_same) = self.edge(oriented.reference(3)?, draft)?;
                ring.push((edge, oriented.flag(4)? == is_same));
            }
            if ring.is_empty() {
                return Err(content(path, String::from("the loop has no edge")));
            }
            if !is_kept {
                turn_around(&mut ring);
            }
            loops.push(ring);
        }
        let (raw, is_flipped) = self.shapes.surface(face.reference(2)?)?;
        let (surface, is_turned) = self.fit(entity, raw, &loops, draft)?;
        let is_same = same_sense != (is_flipped != is_turned);
        if !is_same {
            loops.iter_mut().for_each(|ring| turn_around(ring));
        }
        let number = draft.faces.len();
        draft.face_of.insert(id, number);
        draft.faces.push(DraftFace { id, line: entity.line, name: name_of(&face, id), surface, loops, inner });
        Ok((number, is_same))
    }

    fn vertex(&mut self, id: u64, draft: &mut Draft) -> Result<usize, Fault> {
        if let Some(&vertex) = draft.vertex_of.get(&id) {
            return Ok(vertex);
        }
        let point = self.shapes.vertex(id)?;
        draft.vertices.push((id, point));
        draft.vertex_of.insert(id, draft.vertices.len() - 1);
        Ok(draft.vertices.len() - 1)
    }

    /// An edge, and whether ours runs as the file's
    fn edge(&mut self, id: u64, draft: &mut Draft) -> Result<(usize, bool), Fault> {
        if let Some(&edge) = draft.edge_of.get(&id) {
            return Ok(edge);
        }
        let edge = expect(self.shapes.file, id, "EDGE_CURVE")?;
        let ends = [self.vertex(edge.reference(1)?, draft)?, self.vertex(edge.reference(2)?, draft)?];
        let traced = self.shapes.curve(edge.reference(3)?)?;
        let is_forward = edge.flag(4)? != traced.is_reversed;
        let points = ends.map(|end| draft.vertices[end].1);
        let is_ring = ends[0] == ends[1];
        let wanted = if is_forward { points } else { [points[1], points[0]] };
        let (path, runs_as_wanted) = self.stretch(edge.entity, traced.curve, wanted, is_ring)?;
        let is_same = is_forward == runs_as_wanted;
        if !runs_as_wanted {
            let detail = format!("#{}: its curve runs from its end to its start, against what the edge says", id);
            self.notes.push(Fault::new(SENSE_IGNORED, Subject::Line(edge.entity.line), detail));
        }
        let ends = if is_same { ends } else { [ends[1], ends[0]] };
        let range = path.range();
        let reach = [range.low, range.high].map(|t| path.at(t).point);
        let off = [0, 1].map(|k| distance(reach[k], draft.vertices[ends[k]].1)).into_iter().fold(0.0, f64::max);
        let size = diagonal(around(path.parameters().into_iter().map(|t| path.at(t).point)));
        self.is_near(off, size).then_some(()).ok_or_else(|| {
            let detail = format!("#{}: a vertex is {:.3e} away from the edge's curve, whose size is {:.3e}", id, off, size);
            Fault::new(EDGE_OFF_CURVE, Subject::Line(edge.entity.line), detail).at(points[0])
        })?;
        draft.edges.push(DraftEdge { id, name: name_of(&edge, id), ends, path, off });
        draft.edge_of.insert(id, (draft.edges.len() - 1, is_same));
        Ok((draft.edges.len() - 1, is_same))
    }

    fn is_near(&self, off: f64, size: f64) -> bool {
        off <= (100.0 * self.uncertainty).max(1e-3 * size)
    }

    /// The part of a curve from one point to the other, in the direction in which its parameter grows. If it has to run the other way
    /// to join them, false comes with it.
    fn stretch(&mut self, entity: &Entity, curve: Curve, [a, b]: [Vector; 2], is_ring: bool) -> Result<(Path, bool), Fault> {
        let short = || content(entity, String::from("its ends are the same place on its curve"));
        // Parameters by a formula, for curves that have no end
        let t_of = |point: Vector| match &curve {
            Curve::Line { start, direction } => Some(dot(sub(point, *start), *direction) / dot(*direction, *direction)),
            Curve::Parabola { place, focal } => Some(place.local(point)[1] / (2.0 * focal)),
            Curve::Hyperbola { place, radii } => Some((place.local(point)[1] / radii[1]).asinh()),
            _ => None,
        };
        if let (Some(from), Some(to)) = (t_of(a), t_of(b)) {
            if is_ring || from == to {
                return Err(short());
            }
            return Ok((Path::new(curve, [from.min(to), from.max(to)], false), from < to));
        }
        let [low, high] = curve.range();
        let is_ellipse = matches!(curve, Curve::Ellipse { .. });
        let ends = [low, high].map(|t| curve.at(t).point);
        let size = diagonal(around((0..=16).map(|k| curve.at(low + (high - low) * k as f64 / 16.0).point)));
        let closes = is_ellipse || distance(ends[0], ends[1]) <= self.uncertainty.max(1e-9 * size);
        let whole = Path::new(curve.clone(), [low, high], closes);
        let [mut from, mut to] = [a, b].map(|point| whole.project(point).t);
        let period = high - low;
        if !closes {
            if is_ring || from == to {
                return Err(short());
            }
            return Ok((Path::new(curve, [from.min(to), from.max(to)], false), from < to));
        }
        // Rounding may put a point just before the start.
        let tiny = 1e-9 * period;
        if from > high - tiny && !is_ellipse {
            from = low;
        }
        if is_ring {
            to = from + period;
        } else if to <= from + tiny {
            to += period;
        }
        let is_plain = is_ellipse || to <= high + tiny;
        if is_plain {
            let to = if is_ellipse { to } else { to.min(high) };
            return Ok((Path::new(curve, [from, to], is_ring), true));
        }
        // Over the place where the curve closes
        let pieces = vec![Piece { curve: curve.clone(), ends: [from, high] }, Piece { curve, ends: [low, to - period] }];
        Ok((Path::new(Curve::Chain(pieces), [0.0, 2.0], is_ring), true))
    }

    /// Our surface for a face, and whether its normal points against that of the raw one
    fn fit(&mut self, entity: &Entity, raw: Raw, loops: &[Vec<(usize, bool)>], draft: &Draft) -> Result<(Surface, bool), Fault> {
        let on_loops = || {
            loops.iter().flatten().flat_map(|&(edge, _)| {
                let path = &draft.edges[edge].path;
                path.parameters().into_iter().map(|t| path.at(t).point)
            })
        };
        match raw {
            Raw::Basic(basic) => Ok((fitted(basic, &on_loops().collect::<Vec<Vector>>()), false)),
            Raw::Spline(spline) => {
                let range = spline.range();
                let size = diagonal(around((0..64).map(|k| {
                    let part = |k: usize, of: [f64; 2]| of[0] + (of[1] - of[0]) * k as f64 / 7.0;
                    spline.at([part(k % 8, range[0]), part(k / 8, range[1])])[0]
                })));
                let closes = [0, 1].map(|k| {
                    (0..=8).all(|j| {
                        let other = range[1 - k][0] + (range[1 - k][1] - range[1 - k][0]) * j as f64 / 8.0;
                        let ends = range[k].map(|t| spline.at(if k == 0 { [t, other] } else { [other, t] })[0]);
                        distance(ends[0], ends[1]) <= self.uncertainty.max(1e-9 * size)
                    })
                });
                // A side that shrinks to a point is closed too, and doesn't count.
                let closes = [0, 1].map(|k| closes[k] && {
                    let middle = |k: usize| (range[k][0] + range[k][1]) / 2.0;
                    let ends = [range[k][0], middle(k)].map(|t| spline.at(if k == 0 { [t, middle(1)] } else { [middle(0), t] })[0]);
                    distance(ends[0], ends[1]) > 1e-6 * size
                });
                if closes == [false, true] {
                    return Ok((Surface::Free(Box::new(Free::new(spline.turned_over(), [true, false]))), true));
                }
                Ok((Surface::Free(Box::new(Free::new(spline, closes))), false))
            }
            Raw::Turned { place, curve, range } => {
                if let Curve::Line { start, direction } = &curve {
                    let count = on_loops().count().max(1) as f64;
                    let near = scale(on_loops().fold([0.0; 3], add), 1.0 / count);
                    let Some((basic, is_flipped)) = turned_line(&place, *start, *direction, near) else {
                        return Err(not_supported(entity, "a line that turns around an axis with which it has no common plane"));
                    };
                    return Ok((fitted(basic, &on_loops().collect::<Vec<Vector>>()), is_flipped));
                }
                if !(range[0].is_finite() && range[1].is_finite()) {
                    return Err(not_supported(entity, "a parabola or hyperbola without ends that turns"));
                }
                let around = |t: f64| {
                    let at = place.local(curve.at(t).point);
                    [at[0], at[1]]
                };
                let is_whole = matches!(curve, Curve::Ellipse { .. }) && range[1] - range[0] > TAU - 1e-9;
                let mut range = range;
                if is_whole && crosses(&around, range) {
                    let points: Vec<Vector> = on_loops().collect();
                    range = half_of(&place, &curve, &points)
                        .ok_or_else(|| not_supported(entity, "an ellipse that turns around an axis that it crosses"))?;
                } else if crosses(&around, range) {
                    return Err(not_supported(entity, "a curve that turns around an axis that it crosses"));
                }
                let closes = distance(curve.at(range[0]).point, curve.at(range[1]).point) <= self.uncertainty && !is_whole || is_whole && range[1] - range[0] > TAU - 1e-9;
                Ok((Surface::Turned(Box::new(Turned::new(place, curve, range, closes))), false))
            }
            Raw::Swept { curve, direction, range } => {
                let range = if range[0].is_finite() && range[1].is_finite() { Some(range) } else { reach(&curve, direction, on_loops()) };
                let Some(range) = range else { return Err(not_supported(entity, "a curve without ends that is swept in its own plane")) };
                let closes = distance(curve.at(range[0]).point, curve.at(range[1]).point) <= self.uncertainty;
                let swept = Swept::new(curve, direction, range, closes);
                let swept = swept.ok_or_else(|| content(entity, String::from("it is swept in no direction")))?;
                Ok((Surface::Swept(Box::new(swept)), false))
            }
        }
    }

    fn finish(&mut self, mut draft: Draft, kind: BodyKind, name: String, model: &mut Model) -> Result<(), Fault> {
        for number in 0..draft.faces.len() {
            self.remove_seams(number, &mut draft);
            // A pole where the surface is smooth is a place like others.
            let DraftFace { surface, inner, .. } = &mut draft.faces[number];
            inner.retain(|&vertex| is_tip(surface, draft.vertices[vertex].1));
            self.settle_tip(number, &mut draft);
        }

        // Which edges are left, and which vertices they and the faces need
        let mut is_used = vec![false; draft.edges.len()];
        for &(edge, _) in draft.faces.iter().flat_map(|face| face.loops.iter().flatten()) {
            is_used[edge] = true;
        }
        let mut uses = vec![0; draft.vertices.len()];
        for (edge, _) in draft.edges.iter().zip(&is_used).filter(|(_, is_used)| **is_used) {
            uses[edge.ends[0]] += 1;
            uses[edge.ends[1]] += 1;
        }
        for &vertex in draft.faces.iter().flat_map(|face| &face.inner) {
            uses[vertex] += 4;
        }
        // A ring whose vertex nothing else needs has none.
        let is_free: Vec<bool> = draft.edges.iter().map(|edge| edge.ends[0] == edge.ends[1] && uses[edge.ends[0]] == 2).collect();
        for (edge, _) in draft.edges.iter().zip(&is_free).filter(|(_, is_free)| **is_free) {
            uses[edge.ends[0]] = 0;
        }

        let mut vertices: Vec<Option<Id<Vertex>>> = vec![None; draft.vertices.len()];
        for (number, &(id, point)) in draft.vertices.iter().enumerate() {
            if uses[number] > 0 {
                vertices[number] = Some(model.topology.vertices.push(Vertex { name: format!("#{}", id), point }));
            }
        }
        let mut edges: Vec<Option<Id<Edge>>> = vec![None; draft.edges.len()];
        for (number, edge) in draft.edges.into_iter().enumerate() {
            if !is_used[number] {
                continue;
            }
            let ends = if is_free[number] { None } else { Some(edge.ends.map(|end| vertices[end].expect("it is used"))) };
            let length = length_of(&edge.path);
            model.edges.push(EdgeShape { path: edge.path, length, off: if is_free[number] { 0.0 } else { edge.off } });
            edges[number] = Some(model.topology.edges.push(Edge { name: edge.name, ends }));
        }

        let first = model.faces.len();
        let points = model.edges.iter().flat_map(|edge| edge.path.parameters().into_iter().map(|t| edge.path.at(t).point));
        let centre = {
            let [low, high] = around(points);
            if low[0] <= high[0] { scale(add(low, high), 0.5) } else { [0.0; 3] }
        };
        let mut faces = Vec::new();
        let mut lines = Vec::new();
        for face in draft.faces {
            let loops: Vec<Vec<(usize, bool)>> = face
                .loops
                .iter()
                .map(|ring| ring.iter().map(|&(edge, is_forward)| (edges[edge].expect("it is used").index(), is_forward)).collect())
                .collect();
            let (shape, tips) = self.measure(&face, &loops, centre, model)?;
            let mut points: Vec<Id<Vertex>> = face.inner.iter().filter_map(|&vertex| vertices[vertex]).collect();
            for tip in tips {
                // Not all files have a vertex there, and those that have one put it only near the tip.
                let is_there = |vertex: &Id<Vertex>| self.is_near(distance(model.topology.vertices[*vertex].point, tip), shape.size);
                match points.iter().copied().find(is_there) {
                    Some(vertex) => model.topology.vertices[vertex].point = tip,
                    None => points.push(model.topology.vertices.push(Vertex { name: format!("tip of {}", face.name), point: tip })),
                }
            }
            let step = |&(edge, is_forward): &(usize, bool)| EdgeUse { edge: Id::new(edge), is_forward };
            model.faces.push(shape);
            lines.push((face.id, face.line));
            faces.push(model.topology.faces.push(Face {
                name: face.name,
                loops: loops.iter().map(|ring| Loop { edges: ring.iter().map(step).collect() }).collect(),
                points,
            }));
        }
        let mut shells = Vec::new();
        for shell in draft.shells {
            let faces = shell.into_iter().map(|(face, is_outward)| FaceUse { face: faces[face], is_outward }).collect();
            shells.push(model.topology.shells.push(Shell { faces }));
        }
        // Loops of the kind "slit" are fine, and an edge with one face in a solid isn't.
        if kind == BodyKind::Solid {
            self.check_closed(model, &shells, first, &lines)?;
        }
        let body = model.topology.bodies.push(Body { name, kind, shells, edges: Vec::new() });
        model.volumes.push(crate::model::volume(&model.topology, &model.faces, body));
        Ok(())
    }

    /// Puts a vertex close to the tip of an unrolled cone on it. A cone bends without end towards its tip, so a node beside it would
    /// need tiny triangles. The edges' gaps grow by as much, and with them the uncertainty of areas and volumes.
    fn settle_tip(&self, number: usize, draft: &mut Draft) {
        let Surface::Fan(fan) = &draft.faces[number].surface else { return };
        let tip = fan.tip();
        let edges: Vec<usize> = draft.faces[number].loops.iter().flatten().map(|step| step.0).collect();
        let shortest = edges.iter().map(|&edge| length_of(&draft.edges[edge].path).value).fold(f64::INFINITY, f64::min);
        for edge in edges {
            for end in draft.edges[edge].ends {
                let away = distance(draft.vertices[end].1, tip);
                if away > 0.0 && away <= SETTLED * shortest {
                    draft.vertices[end].1 = tip;
                    for edge in draft.edges.iter_mut().filter(|edge| edge.ends.contains(&end)) {
                        edge.off += away;
                    }
                }
            }
        }
    }

    /// An edge of a solid is between two faces that see it in opposite directions.
    fn check_closed(&self, model: &Model, shells: &[Id<Shell>], first: usize, lines: &[(u64, u32)]) -> Result<(), Fault> {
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
                let detail = if count == 1 {
                    format!("edge {} has only face #{} beside it", model.topology.edges[Id::new(edge)].name, lines[face - first].0)
                } else {
                    format!("the {} faces at edge {} don't agree on which side is inside", count, model.topology.edges[Id::new(edge)].name)
                };
                return Err(Fault::new(OPEN_SHELL, Subject::Line(lines[face - first].1), detail).at(at));
            }
        }
        Ok(())
    }

    /// Takes out edges that a face uses twice only because its surface closes there.
    fn remove_seams(&mut self, number: usize, draft: &mut Draft) {
        loop {
            let face = &draft.faces[number];
            let steps: Vec<(usize, bool)> = face.loops.iter().flatten().copied().collect();
            let seam = steps.iter().find(|&&(edge, is_forward)| {
                is_forward && steps.contains(&(edge, false)) && is_smooth_across(&face.surface, &draft.edges[edge].path)
            });
            let Some(&(edge, _)) = seam else { return };
            // All loops as one list of steps with the place of the next one
            let mut next: Vec<usize> = Vec::new();
            for ring in &face.loops {
                let start = next.len();
                next.extend((0..ring.len()).map(|k| start + (k + 1) % ring.len()));
            }
            let place = |is_forward: bool| steps.iter().position(|&step| step == (edge, is_forward)).expect("it is there");
            let (one, other) = (place(true), place(false));
            let ends = draft.edges[edge].ends;
            // The vertex at the end of the seam is alone if the loop turns back there, and so is that at its start.
            let mut alone = Vec::new();
            if next[one] == other {
                alone.push(ends[1]);
            }
            if next[other] == one {
                alone.push(ends[0]);
            }
            let before = |step: usize| next.iter().position(|&after| after == step).expect("each step follows one");
            let (before_one, before_other) = (before(one), before(other));
            // What leads to one use of the seam goes on after the other one.
            let (after_one, after_other) = (next[one], next[other]);
            next[before_one] = after_other;
            next[before_other] = after_one;
            let mut is_done = vec![false; steps.len()];
            (is_done[one], is_done[other]) = (true, true);
            let mut loops = Vec::new();
            for start in 0..steps.len() {
                let mut ring = Vec::new();
                let mut step = start;
                while !is_done[step] {
                    is_done[step] = true;
                    ring.push(steps[step]);
                    step = next[step];
                }
                if !ring.is_empty() {
                    loops.push(ring);
                }
            }
            let face = &mut draft.faces[number];
            face.loops = loops;
            for vertex in alone {
                if is_tip(&face.surface, draft.vertices[vertex].1) && !face.inner.contains(&vertex) {
                    face.inner.push(vertex);
                }
            }
        }
    }

    /// The range, area and share of the volume of a face, with a look at how well its edges fit, and the tips within it
    fn measure(
        &mut self, face: &DraftFace, loops: &[Vec<(usize, bool)>], centre: Vector, model: &Model,
    ) -> Result<(FaceShape, Vec<Vector>), Fault> {
        let fault = |reason: Reason, detail: String| {
            Fault::new(reason, Subject::Line(face.line), format!("#{}: {}", face.id, detail))
        };
        let surface = &face.surface;
        let mut trace = trace(surface, &model.edges, loops);
        let points = loops.iter().flatten().flat_map(|&(edge, _)| {
            let path = &model.edges[edge].path;
            path.parameters().into_iter().map(|t| path.at(t).point)
        });
        let box_of_loops = around(points);
        let size_of_loops = diagonal(box_of_loops);
        let check = |off: f64, at: Vector| {
            let detail = format!("an edge is {:.3e} away from the face's surface, and the face's size is {:.3e}", off, size_of_loops);
            if self.is_near(off, size_of_loops) { Ok(()) } else { Err(fault(EDGE_OFF_SURFACE, detail).at(at)) }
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
}

/// Whether a curve goes through an axis or around it, by its samples as seen along the axis
fn crosses(at: &dyn Fn(f64) -> [f64; 2], [low, high]: [f64; 2]) -> bool {
    let places: Vec<[f64; 2]> = (0..=64).map(|k| at(low + (high - low) * k as f64 / 64.0)).collect();
    let size = places.iter().map(|[x, y]| x.hypot(*y)).fold(0.0, f64::max);
    let far: Vec<&[f64; 2]> = places.iter().filter(|[x, y]| x.hypot(*y) > 1e-6 * size).collect();
    far.windows(2).any(|pair| pair[0][0] * pair[1][0] + pair[0][1] * pair[1][1] < 0.0)
}

/// The part of a parabola or a hyperbola that makes a swept face, with some room beyond it
fn reach(curve: &Curve, direction: Vector, points: impl Iterator<Item = Vector>) -> Option<[f64; 2]> {
    let (Curve::Parabola { place, .. } | Curve::Hyperbola { place, .. }) = curve else { return None };
    let way = [dot(direction, place.x), dot(direction, place.y), dot(direction, place.z)];
    if way[2].abs() < 1e-9 * dot(direction, direction).sqrt() {
        return None;
    }
    let mut ends = [f64::INFINITY, f64::NEG_INFINITY];
    for point in points {
        let [_, y, z] = place.local(point);
        let y = y - z / way[2] * way[1];
        let t = match curve {
            Curve::Parabola { focal, .. } => y / (2.0 * focal),
            Curve::Hyperbola { radii, .. } => (y / radii[1]).asinh(),
            _ => return None,
        };
        ends = [ends[0].min(t), ends[1].max(t)];
    }
    let room = 0.05 * (ends[1] - ends[0]);
    (room > 0.0).then(|| [ends[0] - room, ends[1] + room])
}

fn turn_around(ring: &mut [(usize, bool)]) {
    ring.reverse();
    ring.iter_mut().for_each(|step| step.1 = !step.1);
}

/// A sphere with its poles away from the loops, and a cone that is unrolled if a loop passes through its tip
fn fitted(basic: Basic, loops: &[Vector]) -> Surface {
    match basic.kind {
        Kind::Sphere { .. } => {
            let ways: Vec<Vector> = loops.iter().filter_map(|&point| unit(sub(point, basic.place.origin))).collect();
            let mut best = (basic.place, 2.0);
            for i in -2..=2i32 {
                for j in -2..=2i32 {
                    for k in 0..=2i32 {
                        // The file's own axis comes first among equals.
                        let own = basic.place.direction([i as f64, j as f64, k as f64]);
                        let Some(place) = Place::along(basic.place.origin, own, basic.place.x)
                            .or_else(|| Place::along(basic.place.origin, own, basic.place.y)) else { continue };
                        let worst = ways.iter().map(|&way| dot(way, place.z).abs()).fold(0.0, f64::max);
                        if worst < best.1 - 1e-3 {
                            best = (place, worst);
                        }
                    }
                }
            }
            Surface::Basic(Basic { place: best.0, ..basic })
        }
        Kind::Cone { radius, slope } => {
            let tip = basic.place.point([0.0, 0.0, -radius / slope]);
            let size = diagonal(around(loops.iter().copied()));
            if !loops.iter().any(|&point| distance(point, tip) < 1e-6 * size) {
                return Surface::Basic(basic);
            }
            // The widest gap between angles is where the face isn't.
            let mut angles: Vec<f64> =
                loops.iter().filter(|&&point| distance(point, tip) > 1e-3 * size).map(|&point| basic.project(point).uv[0]).collect();
            angles.sort_by(f64::total_cmp);
            let gaps = (0..angles.len()).map(|k| {
                let next = if k + 1 < angles.len() { angles[k + 1] } else { angles[0] + TAU };
                (next - angles[k], (next + angles[k]) / 2.0)
            });
            let (gap, cut) = gaps.max_by(|a, b| a.0.total_cmp(&b.0)).unwrap_or((0.0, 0.0));
            // A loop that goes around a tip and comes back to it is that of a whole cone with its seam.
            if gap < 0.6 {
                return Surface::Basic(basic);
            }
            Fan::new(&basic, cut + TAU / 2.0).map_or(Surface::Basic(basic), Surface::Fan)
        }
        _ => Surface::Basic(basic),
    }
}

/// Whether a surface goes on smoothly behind an edge that a face uses twice. A plane doesn't close, so an edge within it is there
/// for a purpose.
fn is_smooth_across(surface: &Surface, path: &Path) -> bool {
    let ranges = surface.range();
    if ranges.iter().all(|range| range.period.is_none()) {
        return false;
    }
    if let Surface::Basic(_) = surface {
        return true;
    }
    let range = path.range();
    (1..8).all(|k| {
        let uv = surface.project(path.at(range.low + (range.high - range.low) * k as f64 / 8.0).point).uv;
        let normals = |place: usize| {
            let Range { low, high, period } = ranges[place];
            period.is_none() || {
                let step = 1e-7 * (high - low);
                let near = [uv[place] - low, high - uv[place]].into_iter().fold(f64::INFINITY, f64::min);
                let [a, b] = [low + step, high - step].map(|t| {
                    let mut uv = uv;
                    uv[place] = t;
                    surface.at(uv).normal
                });
                near > 1e-6 * (high - low) || dot(a, b) > 0.9998
            }
        };
        normals(0) && normals(1)
    })
}

/// Whether the surface has no normal at a point of it
fn is_tip(surface: &Surface, point: Vector) -> bool {
    let ranges = surface.range();
    let Some(period) = ranges[0].period else { return false };
    let [_, v] = surface.project(point).uv;
    let normals = [0.0, 0.25, 0.5].map(|part| surface.at([ranges[0].low + part * period, v]).normal);
    let width = dot(surface.at([ranges[0].low, v]).du, surface.at([ranges[0].low, v]).du).sqrt() * period;
    let deep = surface.at([ranges[0].low, v]).dv;
    width < 1e-6 * (dot(deep, deep).sqrt() + width) && (dot(normals[0], normals[1]) < 0.9998 || dot(normals[0], normals[2]) < 0.9998)
}
