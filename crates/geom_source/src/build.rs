//! From a file's faces, loops and edges to ours

use std::collections::HashMap;
use std::f64::consts::TAU;

use fault::{Fault, Reason, Subject};
use geom_api::vector::{Vector, add, distance, dot, scale, sub, unit};
use geom_api::{BodyKind, Range};
use geom_model::{Draft, DraftBody, DraftEdge, DraftFace, DraftVertex, around, diagonal, is_near, is_tip, length_of, turn_around};
use geom_shape::{Basic, Curve, Fan, Free, Kind, Path, Piece, Place, Surface, Swept, Turned};
use step_file::Entity;

use crate::bodies::Found;
use crate::entities::{Part, content, expect, get, not_supported, part};
use crate::shapes::{Drawn, Raw, Shapes, half_of, part_of_torus, turned_line};

/// A vertex is far from the curve of its edge.
pub const EDGE_OFF_CURVE: Reason = Reason("edge-off-curve");
/// A note: an edge's flags contradict its vertices, which counted.
pub const SENSE_IGNORED: Reason = Reason("sense-ignored");

/// A vertex moves to a tip that is no further away than this part of the shortest edge.
const SETTLED: f64 = 1e-4;

/// From the file's numbers to the draft's, for one body
#[derive(Default)]
struct Numbers {
    vertices: HashMap<u64, usize>,
    /// Also whether our edge runs as the file's
    edges: HashMap<u64, (usize, bool)>,
    faces: HashMap<u64, usize>,
}

pub(crate) struct Builder<'a> {
    pub shapes: Shapes<'a>,
    pub notes: Vec<Fault>,
    numbers: Numbers,
}

fn name_of(part: &Part, id: u64) -> String {
    match part.text(0) {
        "" | "NONE" => format!("#{}", id),
        name => String::from(name),
    }
}

impl<'a> Builder<'a> {
    pub fn new(shapes: Shapes<'a>) -> Builder<'a> {
        Builder { shapes, notes: Vec::new(), numbers: Numbers::default() }
    }

    pub fn add_body(&mut self, found: &Found<'a>, name: String, draft: &mut Draft) -> Result<(), Fault> {
        self.numbers = Numbers::default();
        let first = draft.faces.len();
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
        let mut faces = Vec::new();
        for shell in shells {
            faces.push(self.shell(shell, true, draft, 0)?);
        }
        self.clean(first..draft.faces.len(), draft);
        let kind = if found.is_solid { BodyKind::Solid } else { BodyKind::Sheet };
        draft.bodies.push(DraftBody { name, kind, shells: faces, edges: Vec::new(), from: Vec::new() });
        Ok(())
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
        if self.numbers.faces.contains_key(&id) {
            return Err(not_supported(entity, "a face that a body uses twice"));
        }
        let (mut loops, mut inner) = (Vec::new(), Vec::new());
        // The edges with the file's numbers
        let mut uses: Vec<(usize, u64)> = Vec::new();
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
                uses.push((edge, oriented.reference(3)?));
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
        let (surface, is_turned) = self.fit(entity, raw, face.reference(2)?, &uses, draft)?;
        let is_same = same_sense != (is_flipped != is_turned);
        if !is_same {
            loops.iter_mut().for_each(|ring| turn_around(ring));
        }
        let number = draft.faces.len();
        self.numbers.faces.insert(id, number);
        draft.faces.push(DraftFace {
            name: name_of(&face, id), source: Subject::Line(entity.line), label: format!("#{}", id), surface, loops, inner, from: Vec::new(),
            known: None,
        });
        Ok((number, is_same))
    }

    fn vertex(&mut self, id: u64, draft: &mut Draft) -> Result<usize, Fault> {
        if let Some(&vertex) = self.numbers.vertices.get(&id) {
            return Ok(vertex);
        }
        let point = self.shapes.vertex(id)?;
        draft.vertices.push(DraftVertex { name: format!("#{}", id), point, from: Vec::new() });
        self.numbers.vertices.insert(id, draft.vertices.len() - 1);
        Ok(draft.vertices.len() - 1)
    }

    /// An edge, and whether ours runs as the file's
    fn edge(&mut self, id: u64, draft: &mut Draft) -> Result<(usize, bool), Fault> {
        if let Some(&edge) = self.numbers.edges.get(&id) {
            return Ok(edge);
        }
        let edge = expect(self.shapes.file, id, "EDGE_CURVE")?;
        let ends = [self.vertex(edge.reference(1)?, draft)?, self.vertex(edge.reference(2)?, draft)?];
        let traced = self.shapes.curve(edge.reference(3)?)?;
        let is_forward = edge.flag(4)? != traced.is_reversed;
        let points = ends.map(|end| draft.vertices[end].point);
        let is_ring = ends[0] == ends[1];
        let wanted = if is_forward { points } else { [points[1], points[0]] };
        let (path, runs_as_wanted) = self.stretch(edge.entity, traced.curve, wanted, is_ring, draft.tolerance)?;
        let is_same = is_forward == runs_as_wanted;
        if !runs_as_wanted {
            let detail = format!("#{}: its curve runs from its end to its start, against what the edge says", id);
            self.notes.push(Fault::new(SENSE_IGNORED, Subject::Line(edge.entity.line), detail));
        }
        let ends = if is_same { ends } else { [ends[1], ends[0]] };
        let range = path.range();
        let reach = [range.low, range.high].map(|t| path.point(t));
        let off = [0, 1].map(|k| distance(reach[k], draft.vertices[ends[k]].point)).into_iter().fold(0.0, f64::max);
        let size = diagonal(around(path.points().into_iter()));
        (off <= draft.tolerance || is_near(self.shapes.uncertainty, off, size)).then_some(()).ok_or_else(|| off_curve(edge.entity, off, size, points[0]))?;
        draft.edges.push(DraftEdge { name: name_of(&edge, id), ends, path, off, from: Vec::new(), length: None });
        self.numbers.edges.insert(id, (draft.edges.len() - 1, is_same));
        Ok((draft.edges.len() - 1, is_same))
    }

    /// The part of a curve from one point to the other, in the direction in which its parameter grows. If it has to run the other way
    /// to join them, false comes with it.
    fn stretch(&mut self, entity: &Entity, curve: Curve, [a, b]: [Vector; 2], is_ring: bool, tolerance: f64) -> Result<(Path, bool), Fault> {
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
        let closes = is_ellipse || self.meets(&curve, [low, high]);
        // An edge with one vertex, at which its curve starts and ends but for a gap
        let is_at_vertex = |end: Vector| distance(end, a) <= tolerance || is_near(self.shapes.uncertainty, distance(end, a), size);
        if !closes && is_ring && ends.into_iter().all(is_at_vertex) {
            return Ok((Path::new(curve, [low, high], true), true));
        }
        let whole = Path::new(curve.clone(), [low, high], closes);
        let [mut from, mut to] = [a, b].map(|point| whole.project(point).t);
        let period = high - low;
        if !closes {
            if is_ring || from == to {
                // Both may be nowhere near the curve.
                let off = if is_ring {
                    // From one end of the curve to the vertex, over the gap
                    ends.into_iter().map(|end| distance(end, a)).fold(0.0, f64::max)
                } else {
                    [a, b].map(|point| whole.project(point).distance).into_iter().fold(0.0, f64::max)
                };
                let is_there = off <= tolerance || is_near(self.shapes.uncertainty, off, size);
                return Err(if is_there { short() } else { off_curve(entity, off, size, a) });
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

    /// Our surface for a face, and whether its normal points against that of the raw one, which has the number `id` in the file. `uses` has the edges on it, ours and the file's.
    fn fit(&mut self, entity: &Entity, raw: Raw, id: u64, uses: &[(usize, u64)], draft: &Draft) -> Result<(Surface, bool), Fault> {
        let on_loops = || uses.iter().flat_map(|&(edge, _)| draft.edges[edge].path.points().into_iter());
        match raw {
            Raw::Basic(Basic { place, kind: Kind::Torus { major, minor } }) if major <= minor => {
                let part = part_of_torus(&place, [major, minor], &on_loops().collect::<Vec<Vector>>());
                Ok((part.ok_or_else(|| not_supported(entity, "a face on both parts of a torus that crosses itself, or without edges there"))?, false))
            }
            Raw::Raised { base, by } => {
                let (surface, is_turned) = self.fit(entity, *base, id, uses, draft)?;
                let raised = surface.raised(if is_turned { -by } else { by });
                let is_there = match &raised {
                    Surface::Basic(Basic { kind: Kind::Cylinder { radius } | Kind::Sphere { radius }, .. }) => *radius > 0.0,
                    Surface::Basic(Basic { kind: Kind::Torus { major, minor }, .. }) => *minor > 0.0 && minor < major,
                    _ => true,
                };
                is_there.then_some((raised, is_turned)).ok_or_else(|| not_supported(entity, "a surface that is offset by more than it bends"))
            }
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
                        distance(ends[0], ends[1]) <= self.shapes.uncertainty.max(1e-9 * size)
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
                    let drawn: Result<Vec<([Vector; 2], Vec<Drawn>)>, Fault> = uses.iter().map(|&(edge, own)| {
                        let path = &draft.edges[edge].path;
                        let curve = expect(self.shapes.file, own, "EDGE_CURVE")?.reference(3)?;
                        Ok(([path.range().low, path.range().high].map(|t| path.point(t)), self.shapes.drawn(curve, id)))
                    }).collect();
                    range = half_of(&place, &curve, &points, &drawn?)
                        .ok_or_else(|| not_supported(entity, "an ellipse that turns around an axis that it crosses"))?;
                } else if crosses(&around, range) {
                    return Err(not_supported(entity, "a curve that turns around an axis that it crosses"));
                }
                let closes = self.meets(&curve, range) && !is_whole || is_whole && range[1] - range[0] > TAU - 1e-9;
                Ok((Surface::Turned(Box::new(Turned::new(place, curve, range, closes))), false))
            }
            Raw::Swept { curve, direction, range } => {
                let range = if range[0].is_finite() && range[1].is_finite() { Some(range) } else { reach(&curve, direction, on_loops()) };
                let Some(range) = range else { return Err(not_supported(entity, "a curve without ends that is swept in its own plane")) };
                let closes = self.meets(&curve, range);
                let swept = Swept::new(curve, direction, range, closes);
                let swept = swept.ok_or_else(|| content(entity, String::from("it is swept in no direction")))?;
                Ok((Surface::Swept(Box::new(swept)), false))
            }
        }
    }

    /// Whether a curve ends where it starts, up to what the file calls exact or rounding
    fn meets(&self, curve: &Curve, [low, high]: [f64; 2]) -> bool {
        let size = diagonal(around((0..=16).map(|k| curve.at(low + (high - low) * k as f64 / 16.0).point)));
        distance(curve.at(low).point, curve.at(high).point) <= self.shapes.uncertainty.max(1e-9 * size)
    }

    /// What a body needs after all its entities are read
    fn clean(&self, faces: std::ops::Range<usize>, draft: &mut Draft) {
        for number in faces {
            self.remove_seams(number, draft);
            // A pole where the surface is smooth is a place like others.
            let DraftFace { surface, inner, .. } = &mut draft.faces[number];
            inner.retain(|&vertex| is_tip(surface, draft.vertices[vertex].point));
            self.settle_tip(number, draft);
        }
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
                let away = distance(draft.vertices[end].point, tip);
                if away > 0.0 && away <= SETTLED * shortest {
                    draft.vertices[end].point = tip;
                    for edge in draft.edges.iter_mut().filter(|edge| edge.ends.contains(&end)) {
                        edge.off += away;
                    }
                }
            }
        }
    }

    /// Takes out edges that a face uses twice only because its surface closes there.
    fn remove_seams(&self, number: usize, draft: &mut Draft) {
        loop {
            let face = &draft.faces[number];
            let steps: Vec<(usize, bool)> = face.loops.iter().flatten().copied().collect();
            let seam = steps.iter().find(|&&(edge, is_forward)| {
                is_forward && steps.contains(&(edge, false)) && is_smooth_across(&face.surface, &draft.edges[edge].path)
            });
            let Some(&(edge, _)) = seam else { return };
            draft.take_out(number, edge);
        }
    }
}

fn off_curve(entity: &Entity, off: f64, size: f64, at: Vector) -> Fault {
    let detail = format!("#{}: a vertex is {:.3e} away from the edge's curve, whose size is {:.3e}. `sew` with a tolerance above that lets it pass", entity.id, off, size);
    Fault::new(EDGE_OFF_CURVE, Subject::Line(entity.line), detail).at(at)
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
        let uv = surface.project(path.point(range.low + (range.high - range.low) * k as f64 / 8.0)).uv;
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
