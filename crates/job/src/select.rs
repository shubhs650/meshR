//! Picks entities of a model, as a job file or a user says which

use arena::Id;
use fault::{Fault, Reason, Subject};
use geom_api::vector::{Vector, add, cross, distance, dot, length, scale, sub, unit};
use geom_api::{Body, Edge, Face, Geometry, Vertex};
use geom_model::Model;
use prep::Group;

/// A selection picks nothing.
pub const NOTHING_SELECTED: Reason = Reason("nothing-selected");
/// Two entities are about as near to a point as each other.
pub const NOT_CLEAR: Reason = Reason("not-clear");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Body,
    Face,
    Edge,
    Vertex,
}

impl Kind {
    pub fn subject(self, number: u32) -> Subject {
        match self {
            Kind::Body => Subject::Body(number),
            Kind::Face => Subject::Face(number),
            Kind::Edge => Subject::Edge(number),
            Kind::Vertex => Subject::Vertex(number),
        }
    }

    pub fn plural(self) -> &'static str {
        match self {
            Kind::Body => "bodies",
            Kind::Face => "faces",
            Kind::Edge => "edges",
            Kind::Vertex => "vertices",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Rule {
    All,
    /// From the first to the second, with both
    Numbers(Vec<[u32; 2]>),
    Named(String),
    /// The nearest one
    At(Vector),
    /// Wholly between two corners, the lower one first
    Box([Vector; 2]),
    Plane { point: Vector, normal: Vector },
    Cylinder { point: Vector, axis: Vector, radius: f64 },
    Sphere { centre: Vector, radius: f64 },
    Group(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Selection {
    pub kind: Kind,
    pub rule: Rule,
}

/// The nearest one can't be further away than this part of the model's diagonal.
const NEAR: f64 = 1e-3;
/// Entities lie on a shape up to this part of the diagonal, or up to their gaps.
const CLOSE: f64 = 1e-6;
/// Places within a face, along each parameter
const PLACES: usize = 12;

fn count(model: &Model, kind: Kind) -> u32 {
    let all = model.topology();
    (match kind {
        Kind::Body => all.bodies.len(),
        Kind::Face => all.faces.len(),
        Kind::Edge => all.edges.len(),
        Kind::Vertex => all.vertices.len(),
    }) as u32
}

pub(crate) fn body(number: u32) -> Id<Body> {
    Id::new(number as usize)
}

pub(crate) fn face(number: u32) -> Id<Face> {
    Id::new(number as usize)
}

pub(crate) fn edge(number: u32) -> Id<Edge> {
    Id::new(number as usize)
}

pub(crate) fn vertex(number: u32) -> Id<Vertex> {
    Id::new(number as usize)
}

/// The name in the file
pub fn name_of(model: &Model, kind: Kind, number: u32) -> &str {
    let all = model.topology();
    match kind {
        Kind::Body => &all.bodies[body(number)].name,
        Kind::Face => &all.faces[face(number)].name,
        Kind::Edge => &all.edges[edge(number)].name,
        Kind::Vertex => &all.vertices[vertex(number)].name,
    }
}

/// Whether a file gives this name. The second thing of a name and all later ones have a number behind it here.
fn has_name(own: &str, name: &str) -> bool {
    let is_number = |rest: &str| rest.strip_prefix(':').is_some_and(|number| !number.is_empty() && number.bytes().all(|digit| digit.is_ascii_digit()));
    own == name || own.strip_prefix(name).is_some_and(is_number)
}

fn faces_of(model: &Model, number: u32) -> Vec<u32> {
    let all = model.topology();
    all.bodies[body(number)].shells.iter().flat_map(|&shell| &all.shells[shell].faces).map(|side| side.face.number()).collect()
}

fn edges_of(model: &Model, number: u32) -> Vec<u32> {
    let mut edges: Vec<u32> = model.topology().faces[face(number)].loops.iter().flat_map(|ring| &ring.edges).map(|step| step.edge.number()).collect();
    edges.sort_unstable();
    edges.dedup();
    edges
}

/// Samples all over an entity, and how far its parts may be from each other
fn samples(model: &Model, kind: Kind, number: u32) -> (Vec<Vector>, f64) {
    match kind {
        Kind::Vertex => (vec![model.topology().vertices[vertex(number)].point], 0.0),
        Kind::Edge => {
            let path = model.path(edge(number));
            (path.points(), 0.0)
        }
        Kind::Face => {
            let shape = model.shape(face(number));
            let within = virtual_topo::places(&shape.surface, &shape.trace, PLACES).into_iter().map(|uv| shape.surface.at(uv).point);
            let around = edges_of(model, number).into_iter().flat_map(|edge| samples(model, Kind::Edge, edge).0);
            (within.chain(around).collect(), model.gap_of_face(face(number)).0)
        }
        Kind::Body => {
            let all = faces_of(model, number).into_iter().map(|face| samples(model, Kind::Face, face));
            all.fold((Vec::new(), 0.0), |(mut points, gap), more| {
                points.extend(more.0);
                (points, gap.max(more.1))
            })
        }
    }
}

/// How far a point is from an entity
fn away(model: &Model, kind: Kind, number: u32, point: Vector) -> f64 {
    let least = |all: Vec<u32>, kind: Kind| all.into_iter().map(|number| away(model, kind, number, point)).fold(f64::INFINITY, f64::min);
    match kind {
        Kind::Vertex => distance(model.topology().vertices[vertex(number)].point, point),
        Kind::Edge => model.project_to_edge(edge(number), point).distance,
        Kind::Face => {
            let on = model.project_to_face(face(number), point);
            if model.is_within(face(number), on.uv) { on.distance } else { least(edges_of(model, number), Kind::Edge) }
        }
        Kind::Body => least(faces_of(model, number), Kind::Face),
    }
}

/// The numbers of what a selection picks, in their order. It picks something, or there is a reason.
pub fn select(model: &Model, groups: &[Group], selection: &Selection) -> Result<Vec<u32>, Fault> {
    let kind = selection.kind;
    let count = count(model, kind);
    let [low, high] = model.bounds();
    let diagonal = distance(low, high);
    let nothing = |detail: String| Fault::new(NOTHING_SELECTED, Subject::Request, detail);
    let all_on = |off: &dyn Fn(Vector) -> f64| -> Vec<u32> {
        let is_on = |number: &u32| {
            let (points, gap) = samples(model, kind, *number);
            points.into_iter().all(|point| off(point) <= gap.max(CLOSE * diagonal))
        };
        (0..count).filter(is_on).collect()
    };
    let direction = |way: Vector| unit(way).ok_or_else(|| nothing(String::from("a direction is 0")));
    let found: Vec<u32> = match &selection.rule {
        Rule::All => (0..count).collect(),
        Rule::Numbers(ranges) => {
            if let Some([_, to]) = ranges.iter().find(|range| range[1] >= count) {
                return Err(nothing(format!("there is no number {} among the {} {}, which count from 0", to, count, kind.plural())));
            }
            (0..count).filter(|number| ranges.iter().any(|[from, to]| from <= number && number <= to)).collect()
        }
        Rule::Named(name) => (0..count).filter(|&number| has_name(name_of(model, kind, number), name)).collect(),
        Rule::At(point) => {
            let mut near: Vec<(f64, u32)> = (0..count).map(|number| (away(model, kind, number, *point), number)).collect();
            near.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            let Some(&(least, first)) = near.first() else { return Err(nothing(format!("there are no {}", kind.plural()))) };
            if least > NEAR * diagonal {
                let detail = format!("the nearest of the {}, number {}, is {:.3e} away from there", kind.plural(), first, least);
                return Err(nothing(detail).at(*point));
            }
            if let Some(&(next, other)) = near.get(1).filter(|other| other.0 < 2.0 * least.max(CLOSE * diagonal)) {
                let detail = format!("of the {}, number {} is {:.3e} away from there and number {} is {:.3e}", kind.plural(), first, least, other, next);
                return Err(Fault::new(NOT_CLEAR, Subject::Request, detail).at(*point));
            }
            vec![first]
        }
        Rule::Box([low, high]) => all_on(&|p| (0..3).map(|k| (low[k] - p[k]).max(p[k] - high[k])).fold(0.0, f64::max)),
        Rule::Plane { point, normal } => {
            let normal = direction(*normal)?;
            all_on(&|p| dot(sub(p, *point), normal).abs())
        }
        Rule::Cylinder { point, axis, radius } => {
            let axis = direction(*axis)?;
            all_on(&|p| (length(cross(sub(p, *point), axis)) - radius).abs())
        }
        Rule::Sphere { centre, radius } => all_on(&|p| (distance(p, *centre) - radius).abs()),
        Rule::Group(name) => {
            let Some(group) = groups.iter().find(|group| group.name.eq_ignore_ascii_case(name)) else {
                return Err(nothing(format!("there is no group {}", name)));
            };
            let mut found: Vec<u32> = Vec::new();
            for member in &group.members {
                let own = match *member {
                    Subject::Body(number) => (Kind::Body, number),
                    Subject::Face(number) => (Kind::Face, number),
                    Subject::Edge(number) => (Kind::Edge, number),
                    Subject::Vertex(number) => (Kind::Vertex, number),
                    _ => continue,
                };
                found.extend(within(model, own, kind));
            }
            found.sort_unstable();
            found.dedup();
            found
        }
    };
    if found.is_empty() {
        return Err(nothing(format!("none of the {} {} is meant", count, kind.plural())));
    }
    Ok(found)
}

/// The entities of a kind that belong to another one: itself, or what bounds it
pub(crate) fn within(model: &Model, (own, number): (Kind, u32), kind: Kind) -> Vec<u32> {
    if own == kind {
        return vec![number];
    }
    let all = model.topology();
    match own {
        Kind::Body => {
            let of_faces = faces_of(model, number).into_iter().flat_map(|number| within(model, (Kind::Face, number), kind));
            of_faces.chain(all.bodies[body(number)].edges.iter().flat_map(|edge| within(model, (Kind::Edge, edge.number()), kind))).collect()
        }
        Kind::Face if kind == Kind::Edge => edges_of(model, number),
        Kind::Face if kind == Kind::Vertex => {
            let ends = edges_of(model, number).into_iter().flat_map(|number| within(model, (Kind::Edge, number), kind));
            ends.chain(all.faces[face(number)].points.iter().map(|point| point.number())).collect()
        }
        Kind::Edge if kind == Kind::Vertex => all.edges[edge(number)].ends.iter().flatten().map(|end| end.number()).collect(),
        _ => Vec::new(),
    }
}

/// A point of an entity by which a selection with `at` finds it, if it is far enough from all others
pub fn place_of(model: &Model, kind: Kind, number: u32) -> Vector {
    if let Kind::Face = kind {
        return place_in_face(model, number);
    }
    let (points, _) = samples(model, kind, number);
    let total = points.iter().fold([0.0; 3], |sum, point| [0, 1, 2].map(|k| sum[k] + point[k]));
    let middle = scale(total, 1.0 / points.len().max(1) as f64);
    points.iter().copied().min_by(|&a, &b| distance(a, middle).total_cmp(&distance(b, middle))).unwrap_or(middle)
}

/// The place on a face that is furthest from its edges, of some that are looked at: on a grid, and beside the middle of each edge
fn place_in_face(model: &Model, number: u32) -> Vector {
    let shape = model.shape(face(number));
    let mut places: Vec<Vector> = virtual_topo::places(&shape.surface, &shape.trace, PLACES).into_iter().map(|uv| shape.surface.at(uv).point).collect();
    let edges = edges_of(model, number);
    let around: f64 = edges.iter().map(|&number| model.length(edge(number)).value).sum();
    // How far the middle of a long face is from its edges
    let inwards = if around > 0.0 { shape.area.value / around } else { 0.0 };
    for ring in &model.topology().faces[face(number)].loops {
        for step in &ring.edges {
            let path = model.path(step.edge);
            let on = path.at((path.range().low + path.range().high) / 2.0);
            let normal = shape.surface.at(model.project_to_face(face(number), on.point).uv).normal;
            // The face is on the left of its loops.
            let way = cross(normal, scale(on.first, if step.is_forward { 1.0 } else { -1.0 }));
            let Some(way) = unit(way) else { continue };
            let beside = model.project_to_face(face(number), add(on.point, scale(way, inwards)));
            if model.is_within(face(number), beside.uv) {
                places.push(beside.point);
            }
            if places.is_empty() {
                places.push(on.point);
            }
        }
    }
    let free = |point: Vector| edges.iter().map(|&number| model.project_to_edge(edge(number), point).distance).fold(f64::INFINITY, f64::min);
    let mut best = (f64::NEG_INFINITY, [0.0; 3]);
    for point in places {
        let free = free(point);
        if free > best.0 {
            best = (free, point);
        }
    }
    best.1
}
