//! What is wrong with a model, or makes it hard to mesh. Nothing changes here.

use arena::Id;
use fault::{Fault, Reason, Subject};
use geom_api::vector::{Vector, add, distance, dot, length, unit};
use geom_api::{BodyKind, Edge, Face, Geometry, Range, Vertex};
use geom_model::Model;
use geom_shape::Surface;

/// The size of the model would be odd for a part, so its unit may be wrong.
pub const ODD_SIZE: Reason = Reason("odd-size");
/// Things that should meet are apart by more than the file promises.
pub const GAP: Reason = Reason("gap");
pub const SHORT_EDGE: Reason = Reason("short-edge");
/// A face much longer than it is wide, and too narrow
pub const SLIVER_FACE: Reason = Reason("sliver-face");
pub const SMALL_FACE: Reason = Reason("small-face");
pub const DUPLICATE_VERTEX: Reason = Reason("duplicate-vertex");
pub const DUPLICATE_EDGE: Reason = Reason("duplicate-edge");
pub const DUPLICATE_FACE: Reason = Reason("duplicate-face");
/// The surface folds back over itself, or bends without end somewhere.
pub const CREASED_SURFACE: Reason = Reason("creased-surface");
/// Two faces of a body cross.
pub const FACES_CROSS: Reason = Reason("faces-cross");

/// Something that a user should know, with its size: a length, a width, a gap or a volume
#[derive(Clone, Debug)]
pub struct Finding {
    pub fault: Fault,
    pub measure: f64,
}

/// What counts as too small, in the model's unit
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub edge: f64,
    pub width: f64,
    /// Things that are closer than this may be one
    pub gap: f64,
}

impl Limits {
    /// What gets in the way of elements of this size
    pub fn for_size(size: f64, uncertainty: f64) -> Limits {
        Limits { edge: 0.05 * size, width: 0.05 * size, gap: (10.0 * uncertainty).max(1e-6 * size) }
    }
}

/// How wide a face is about, if it is long: twice its area over the length around it. None without edges
pub(crate) fn width(model: &Model, face: Id<Face>) -> Option<f64> {
    let around: f64 = model.topology().faces[face].loops.iter().flat_map(|ring| &ring.edges).map(|step| model.length(step.edge).value).sum();
    (around > 0.0).then(|| 2.0 * model.area(face).value / around)
}

fn middle(model: &Model, edge: Id<Edge>) -> Vector {
    let range = model.edge_range(edge);
    model.on_edge(edge, (range.low + range.high) / 2.0).point
}

/// A place on the face's boundary, or on its surface if it has none
fn somewhere(model: &Model, face: Id<Face>) -> Vector {
    let edge = model.topology().faces[face].loops.first().and_then(|ring| ring.edges.first()).map(|step| step.edge);
    edge.map_or_else(|| model.on_face(face, model.face_range(face).map(|range| (range.low + range.high) / 2.0)).point, |edge| middle(model, edge))
}

/// Everything that is worth knowing, the worst kinds first
pub fn diagnose(model: &Model, metres: f64, open: &[Fault], limits: Limits) -> Vec<Finding> {
    let all = model.topology();
    let mut found: Vec<Finding> = open.iter().map(|fault| Finding { fault: fault.clone(), measure: 0.0 }).collect();
    let mut add = |reason, subject, at: Vector, measure: f64, detail: String| {
        found.push(Finding { fault: Fault::new(reason, subject, detail).at(at), measure });
    };

    let [low, high] = model.bounds();
    let size = distance(low, high) * metres;
    if !(1e-3..=1e3).contains(&size) {
        add(ODD_SIZE, Subject::Request, low, size, format!("its diagonal measures {:.3e} m, so the unit may be wrong", size));
    }
    for body in all.bodies.ids().filter(|&body| all.bodies[body].kind == BodyKind::Solid) {
        let volume = model.volume(body).value;
        if open.is_empty() && !(volume > 0.0) {
            add(crate::INSIDE_OUT, Subject::Body(body.number()), low, volume, format!("the volume of {} is {:.3e}", all.bodies[body].name, volume));
        }
    }
    for face in all.faces.ids() {
        if let Some(at) = crease(model, face) {
            add(CREASED_SURFACE, Subject::Face(face.number()), at, 0.0, format!("the surface of {} folds back over itself here", all.faces[face].name));
        }
        let (gap, at) = model.gap_of_face(face);
        if gap > limits.gap {
            add(GAP, Subject::Face(face.number()), at, gap, format!("an edge of {} is {:.3e} away from its surface", all.faces[face].name, gap));
        }
    }
    for (one, other, at) in crossings(model, limits.gap) {
        let detail = format!("{} crosses {}", all.faces[one].name, all.faces[other].name);
        add(FACES_CROSS, Subject::Face(one.number()), at, 0.0, detail);
    }
    for edge in all.edges.ids() {
        let (gap, long) = (model.gap_of_edge(edge), model.length(edge).value);
        let name = &all.edges[edge].name;
        if gap > limits.gap {
            add(GAP, Subject::Edge(edge.number()), middle(model, edge), gap, format!("a vertex of {} is {:.3e} away from its curve", name, gap));
        }
        if long < limits.edge {
            add(SHORT_EDGE, Subject::Edge(edge.number()), middle(model, edge), long, format!("{} is {:.3e} long", name, long));
        }
    }
    for face in all.faces.ids() {
        let (area, name) = (model.area(face).value, &all.faces[face].name);
        let Some(wide) = width(model, face).filter(|wide| *wide < limits.width) else { continue };
        let (reason, what) = if area > 10.0 * wide * wide { (SLIVER_FACE, "a sliver") } else { (SMALL_FACE, "small") };
        add(reason, Subject::Face(face.number()), somewhere(model, face), wide, format!("{} is {}, about {:.3e} wide with an area of {:.3e}", name, what, wide, area));
    }
    for (one, other, gap) in close_vertices(model, limits.gap) {
        let detail = format!("{} and {} are {:.3e} apart", all.vertices[one].name, all.vertices[other].name, gap);
        add(DUPLICATE_VERTEX, Subject::Vertex(one.number()), all.vertices[one].point, gap, detail);
    }
    let twins = same_edges(model, limits.gap);
    for &(one, other) in &twins {
        let detail = format!("{} and {} lie on each other", all.edges[one].name, all.edges[other].name);
        add(DUPLICATE_EDGE, Subject::Edge(one.number()), middle(model, one), 0.0, detail);
    }
    for (one, other) in same_faces(model, &twins, limits.gap) {
        let detail = format!("{} and {} lie on each other", all.faces[one].name, all.faces[other].name);
        add(DUPLICATE_FACE, Subject::Face(one.number()), somewhere(model, one), 0.0, detail);
    }
    found
}

/// Pairs of vertices that are closer than the gap, each once
fn close_vertices(model: &Model, gap: f64) -> Vec<(Id<Vertex>, Id<Vertex>, f64)> {
    let all = &model.topology().vertices;
    let mut sorted: Vec<Id<Vertex>> = all.ids().collect();
    sorted.sort_by(|&a, &b| all[a].point[0].total_cmp(&all[b].point[0]));
    let mut pairs = Vec::new();
    for (place, &one) in sorted.iter().enumerate() {
        for &other in sorted[place + 1..].iter().take_while(|&&other| all[other].point[0] - all[one].point[0] <= gap) {
            let apart = distance(all[one].point, all[other].point);
            if apart <= gap {
                pairs.push((one.min(other), one.max(other), apart));
            }
        }
    }
    pairs.sort_by_key(|pair| (pair.0, pair.1));
    pairs
}

/// Pairs of edges that lie on each other from end to end
fn same_edges(model: &Model, gap: f64) -> Vec<(Id<Edge>, Id<Edge>)> {
    let edges: Vec<Id<Edge>> = model.topology().edges.ids().collect();
    let mut sorted: Vec<(f64, Id<Edge>)> = edges.iter().map(|&edge| (model.length(edge).value, edge)).collect();
    sorted.sort_by(|a, b| a.0.total_cmp(&b.0));
    let places = |edge: Id<Edge>| {
        let range = model.edge_range(edge);
        (0..=8).map(move |k| range.low + (range.high - range.low) * k as f64 / 8.0)
    };
    let lies_on = |one: Id<Edge>, other: Id<Edge>| places(one).all(|t| model.project_to_edge(other, model.on_edge(one, t).point).distance <= gap);
    let mut pairs = Vec::new();
    for (place, &(long, one)) in sorted.iter().enumerate() {
        // Edges that lie on each other are about as long.
        for &(_, other) in sorted[place + 1..].iter().take_while(|(other, _)| *other <= long * 1.01 + 4.0 * gap) {
            if lies_on(one, other) && lies_on(other, one) {
                pairs.push((one.min(other), one.max(other)));
            }
        }
    }
    pairs.sort();
    pairs
}

/// Pairs of faces that have the same edges, or edges that lie on each other, and the same surface
fn same_faces(model: &Model, twins: &[(Id<Edge>, Id<Edge>)], gap: f64) -> Vec<(Id<Face>, Id<Face>)> {
    let all = &model.topology().faces;
    // Each edge under the least number of those that lie on it
    let mut first: Vec<usize> = (0..model.topology().edges.len()).collect();
    for (one, other) in twins {
        first[other.index()] = first[one.index()].min(first[other.index()]);
    }
    let mut keys: Vec<(Vec<usize>, Id<Face>)> = all.ids().map(|face| {
        let mut edges: Vec<usize> = all[face].loops.iter().flat_map(|ring| &ring.edges).map(|step| first[step.edge.index()]).collect();
        edges.sort();
        (edges, face)
    }).collect();
    keys.sort();
    let lies_on = |one: Id<Face>, other: Id<Face>| {
        grid(model, one, 8).into_iter().all(|(_, point)| {
            let on = model.project_to_face(other, point);
            on.distance <= gap && model.is_within(other, on.uv)
        })
    };
    let mut pairs = Vec::new();
    for (place, (edges, one)) in keys.iter().enumerate() {
        for (_, other) in keys[place + 1..].iter().take_while(|key| key.0 == *edges) {
            if lies_on(*one, *other) {
                pairs.push((*one, *other));
            }
        }
    }
    pairs.sort();
    pairs
}

/// Places within a face, with their parameters
fn grid(model: &Model, face: Id<Face>, count: usize) -> Vec<([f64; 2], Vector)> {
    let shape = model.shape(face);
    virtual_topo::places(&shape.surface, &shape.trace, count).into_iter().map(|uv| (uv, model.on_face(face, uv).point)).collect()
}

/// A cell of a surface's parameters that is looked at more closely: two of its corners, and the normals at all four in turn
#[derive(Clone, Copy)]
struct Cell {
    corners: [[f64; 2]; 2],
    normals: [Vector; 4],
}

impl Cell {
    fn new(surface: &Surface, low: [f64; 2], high: [f64; 2]) -> Cell {
        let normals = [low, [high[0], low[1]], high, [low[0], high[1]]].map(|uv| surface.at(uv).normal);
        Cell { corners: [low, high], normals }
    }

    /// The cosine of the largest angle between two normals
    fn turn(&self) -> f64 {
        let mut least = 1.0f64;
        for k in 1..4 {
            for l in 0..k {
                least = least.min(dot(self.normals[k], self.normals[l]));
            }
        }
        least
    }

    /// Whether no direction shows all of the cell from its front, as at a fold. A sharp ridge still can be seen as a whole.
    fn is_folded(&self) -> bool {
        // Rosenblatt's perceptron finds a direction with all normals on its side, if there is one by some margin. Beside a cusp there is one
        // by next to nothing.
        let mut way = [0.0; 3];
        for _ in 0..1000 {
            let Some(hidden) = self.normals.iter().find(|&&normal| dot(way, normal) <= 0.02 * length(way)) else { return false };
            way = add(way, *hidden);
        }
        true
    }
}

/// How often a cell is cut in four. A turn that is left in so small a part of a surface doesn't come from a bend. In much smaller cells around
/// a point where `du` is 0, a surface takes its normal from beside them.
const DEEP: usize = 18;
/// Cells that are followed at once. Along a crease there would be more and more.
const FOLLOWED: usize = 64;

/// A place within a face where its surface folds back at once. It lies on a line, or it is a single point from which the surface goes through
/// itself, as in Whitney's umbrella. Around such a point the normal turns through all directions of a plane, however close one looks. Cells whose
/// normals differ by more than 90 degrees are cut in four again and again: on a surface that bends, the turn goes away.
pub fn crease(model: &Model, face: Id<Face>) -> Option<Vector> {
    let shape = model.shape(face);
    if let Surface::Basic(_) | Surface::Fan(_) = shape.surface {
        return None;
    }
    let (surface, ranges) = (&shape.surface, shape.range);
    let extent = shape.trace.extent(surface.range());
    // A bit off the ends, where a surface may shrink to a point. The two bits differ, since the normal is 0 at a cusp, and one that is just in
    // the middle would be at a cell's corner.
    let ends = [0, 1].map(|k| {
        let [from, to] = extent[k];
        let [from, to] = match ranges[k] {
            Range { low, high, .. } if !(from.is_finite() && to > from) => [low, high],
            Range { period: Some(_), .. } => [from, to],
            Range { low, high, .. } => [from.max(low), to.min(high)],
        };
        [from + 1e-4 * (to - from), to - 3e-4 * (to - from)]
    });
    let counts = surface.breaks().map(|breaks| breaks.len().clamp(24, 120));
    let at = |k: usize, i: usize| ends[k][0] + (ends[k][1] - ends[k][0]) * i as f64 / counts[k] as f64;
    let normals: Vec<Vector> = (0..=counts[0]).flat_map(|i| (0..=counts[1]).map(move |j| [i, j])).map(|[i, j]| surface.at([at(0, i), at(1, j)]).normal).collect();
    let normal = |i: usize, j: usize| normals[i * (counts[1] + 1) + j];
    let mut cells: Vec<Cell> = Vec::new();
    for i in 0..counts[0] {
        for j in 0..counts[1] {
            let normals = [normal(i, j), normal(i + 1, j), normal(i + 1, j + 1), normal(i, j + 1)];
            let cell = Cell { corners: [[at(0, i), at(1, j)], [at(0, i + 1), at(1, j + 1)]], normals };
            if cell.turn() < 0.0 {
                cells.push(cell);
            }
        }
    }
    for level in 0..DEEP {
        let mut next: Vec<Cell> = Vec::new();
        for cell in cells {
            let [low, high] = cell.corners;
            // Not in the middle either
            let middle = [0, 1].map(|k| low[k] + 0.487 * (high[k] - low[k]));
            for [u, v] in [[0, 0], [1, 0], [0, 1], [1, 1]] {
                let from = [if u == 0 { low[0] } else { middle[0] }, if v == 0 { low[1] } else { middle[1] }];
                let to = [if u == 0 { middle[0] } else { high[0] }, if v == 0 { middle[1] } else { high[1] }];
                let part = Cell::new(surface, from, to);
                // Small cells outside of the face don't matter.
                if part.turn() < 0.0 && (level < 5 || shape.trace.contains(surface, from) || shape.trace.contains(surface, to)) {
                    next.push(part);
                }
            }
        }
        next.sort_by(|a, b| a.turn().total_cmp(&b.turn()));
        next.truncate(FOLLOWED);
        cells = next;
    }
    cells.into_iter().find(|cell| cell.is_folded()).map(|cell| surface.at(cell.corners[0]).point)
}

/// How many places of a line are looked at for a ridge
const ALONG_RIDGE: usize = 17;

/// The sharpest ridge within a face, by a place on it and how many degrees the surface turns there at once. Only a spline can have one, along a line
/// where two of its pieces meet. ISO 10303-42 wants an edge there.
pub fn ridge(model: &Model, face: Id<Face>) -> Option<(Vector, f64)> {
    let shape = model.shape(face);
    let surface = &shape.surface;
    let mut best: Option<(Vector, f64)> = None;
    let extent = shape.trace.extent(surface.range());
    for (k, breaks) in surface.breaks().into_iter().enumerate() {
        let ([from, to], [low, high]) = (extent[k], extent[1 - k]);
        if !(low.is_finite() && high > low) {
            continue;
        }
        let near = 1e-7 * (to - from);
        for line in breaks.into_iter().filter(|&line| line > from + 10.0 * near && line < to - 10.0 * near) {
            for step in 0..ALONG_RIDGE {
                let across = low + (high - low) * (step as f64 + 0.5) / ALONG_RIDGE as f64;
                let at = |own: f64| if k == 0 { [own, across] } else { [across, own] };
                let [one, other] = [line - near, line + near].map(|own| unit(surface.at(at(own)).normal).unwrap_or([0.0; 3]));
                let turn = dot(one, other).clamp(-1.0, 1.0).acos().to_degrees();
                if best.is_none_or(|best| turn > best.1) && shape.trace.contains(surface, at(line)) {
                    best = Some((surface.at(at(line)).point, turn));
                }
            }
        }
    }
    best
}

/// A box around a face's edges and places within it
fn box_of(model: &Model, face: Id<Face>, places: &[([f64; 2], Vector)]) -> [Vector; 2] {
    let steps = model.topology().faces[face].loops.iter().flat_map(|ring| &ring.edges);
    let on_edges = steps.flat_map(|step| {
        let range = model.edge_range(step.edge);
        (0..=16).map(move |k| model.on_edge(step.edge, range.low + (range.high - range.low) * k as f64 / 16.0).point)
    });
    geom_model::around(on_edges.chain(places.iter().map(|place| place.1)))
}

/// Places along each parameter of a face at which it is compared with others
const COUNT: usize = 12;

/// Pairs of faces of one body that go through each other, by places on one that are on both sides of the other. What passes between the
/// places isn't found. Close to an edge that is off its surfaces they always do, and that is said of the edge already.
fn crossings(model: &Model, gap: f64) -> Vec<(Id<Face>, Id<Face>, Vector)> {
    let all = model.topology();
    let mut found = Vec::new();
    for body in all.bodies.ids() {
        let faces: Vec<Id<Face>> = all.bodies[body].shells.iter().flat_map(|&shell| &all.shells[shell].faces).map(|side| side.face).collect();
        let places: Vec<Vec<([f64; 2], Vector)>> = faces.iter().map(|&face| grid(model, face, COUNT)).collect();
        let boxes: Vec<[Vector; 2]> = faces.iter().zip(&places).map(|(&face, places)| box_of(model, face, places)).collect();
        for i in 0..faces.len() {
            for j in 0..faces.len() {
                let meet = i != j && (0..3).all(|k| boxes[i][0][k] < boxes[j][1][k] && boxes[j][0][k] < boxes[i][1][k]);
                if !meet || found.iter().any(|&(one, other, _)| (one, other) == (faces[j], faces[i])) {
                    continue;
                }
                if let Some(at) = passes_through(model, faces[i], &places[i], faces[j], &boxes[j], gap) {
                    found.push((faces[i], faces[j], at));
                }
            }
        }
    }
    found
}

/// A point at which the first face goes through the second one, away from the edges of both
fn passes_through(
    model: &Model, one: Id<Face>, places: &[([f64; 2], Vector)], other: Id<Face>, reach: &[Vector; 2], gap: f64,
) -> Option<Vector> {
    // The distance in front of the other face, and in all. Beside the end of a surface and beyond a tip, only the second one is large.
    let side = |point: Vector| {
        let on = model.project_to_face(other, point);
        let away = [0, 1, 2].map(|k| point[k] - on.point[k]);
        (dot(away, model.on_face(other, on.uv).normal), on.distance, on.uv)
    };
    // A place on the other side is about a step away.
    let [low, high] = geom_model::around(places.iter().map(|place| place.1));
    let step = 2.0 * distance(low, high) / COUNT as f64;
    let near: Vec<([f64; 2], f64, Vector)> = places.iter().filter(|(_, point)| {
        (0..3).all(|k| point[k] > reach[0][k] - step && point[k] < reach[1][k] + step)
    }).map(|&(uv, point)| (uv, side(point).0, point)).collect();
    let is_free = |at: Vector, by: f64| {
        let steps = [one, other].into_iter().flat_map(|face| &model.topology().faces[face].loops).flat_map(|ring| &ring.edges);
        steps.map(|step| model.project_to_edge(step.edge, at).distance).all(|away| away > by)
    };
    let off = [one, other].iter().fold(gap, |off, &face| off.max(model.gap_of_face(face).0));
    for (place, &(from, before, point)) in near.iter().enumerate() {
        // The nearest one on the other side
        let across = near[place + 1..].iter().filter(|(_, after, _)| (before > 0.0) != (*after > 0.0))
            .min_by(|a, b| distance(a.2, point).total_cmp(&distance(b.2, point)));
        let Some(&(to, _, _)) = across.filter(|(_, _, end)| distance(*end, point) <= step) else { continue };
        let (mut a, mut b) = (from, to);
        let mut is_hopeless = false;
        for round in 0..50 {
            let middle = [0, 1].map(|k| (a[k] + b[k]) / 2.0);
            let at = model.on_face(one, middle).point;
            let (front, _, uv) = side(at);
            if (front > 0.0) == (before > 0.0) { a = middle } else { b = middle }
            // Most ways lead to a common edge, or to where the other surface goes on beyond its face or ends. That shows early.
            if round == 6 {
                let left = distance(model.on_face(one, a).point, model.on_face(one, b).point);
                is_hopeless = !model.is_within(one, middle) || !model.is_within(other, uv) || !is_free(at, left);
                if is_hopeless {
                    break;
                }
            }
        }
        if is_hopeless {
            continue;
        }
        let at = model.on_face(one, a).point;
        let (_, away, uv) = side(at);
        let normals = [model.on_face(one, a).normal, model.on_face(other, uv).normal];
        let is_across = length(geom_api::vector::cross(normals[0], normals[1])) > 1e-3;
        if away <= gap && is_across && is_free(at, 10.0 * off) {
            return Some(at);
        }
    }
    None
}
