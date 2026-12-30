//! Looks for cuts until each solid can be swept

use std::cell::{Cell, RefCell};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Debug;
use std::sync::Arc;

use arena::Id;
use assembly::tolerance_of;
use fault::{Fault, Reason, Subject};
use geom_api::vector::{Vector, add, cross, distance, dot, length, scale, sub, unit};
use geom_api::{ACROSS, Body, BodyKind, Edge, Face, Geometry};
use geom_model::{Draft, Model};
use geom_shape::{Basic, Curve, Kind, Path, Place, Surface};
use prep::Work;
use virtual_topo::{Deviation, split_edge, split_ring};

use crate::around::{Ring, cut_around, rings};
use crate::beside::beside_holes;
use crate::between::between;
use crate::blocks::{along_lines, blocked};
use crate::core::{circle, cored};
use crate::layers::{Lead, directions, layers};
use crate::lines::{Cutter, Meeting, middle};
use crate::opposite::{Drawn, draw_lines};
use crate::pieces::{cut, cut_at};
use crate::rims::rimmed;
use crate::square::{cut_square, hosts};
use crate::strip::{WIDE, across, beyond, cut_strips, rows, strips};
use crate::{CUT_UNCLEAR, Cut};

/// No cuts were found that make all pieces simple.
pub const NO_CUTS: Reason = Reason("no-cuts-found");

/// Says of a solid how badly its elements would be shaped, where up to 1 is good enough, or why it can't be swept.
pub type Judge<'a> = &'a (dyn Fn(&Model, Id<Body>) -> Result<f64, Fault> + Sync);

/// An edge that is missing on other faces, across from where it is
#[derive(Clone, Debug)]
pub struct Line {
    pub edge: Id<Edge>,
    pub faces: Vec<Id<Face>>,
    /// Where it belongs there: places from its start to its end, or once around
    pub places: Vec<Vector>,
}

/// What may keep a solid from being swept
#[derive(Clone, Debug)]
pub enum Lack {
    /// Vertices, as places on edges
    Vertices(Vec<(Id<Edge>, Vector)>),
    Lines(Vec<Line>),
}

/// Says of a solid that can't be swept what would help: one of these for each way to sweep it, the most hopeful one first. A solid may lack more once it has these.
pub type Lacking<'a> = &'a dyn Fn(&Model, Id<Body>) -> Vec<Lack>;

/// What is said of all solids together if each of them can be swept
#[derive(Clone, Copy)]
pub struct Together<'a> {
    /// Whether they can be meshed together
    pub fits: &'a (dyn Fn(&Model) -> bool + Sync),
    /// About how many elements they get
    pub count: &'a (dyn Fn(&Model) -> f64 + Sync),
    /// Meshes them, and gives the scaled Jacobian of the worst corner, or none if that can't be done
    pub worst: &'a (dyn Fn(&Model) -> Option<f64> + Sync),
}

/// For whoever asks nothing of all solids together
const ANY: Together = Together { fits: &|_| true, count: &|_| 1.0, worst: &|_| None };

/// An edge has an inner corner if there is more material around it than this, in degrees.
pub(crate) const INNER: f64 = 205.0;

/// Faces go on into each other if the angle between them is less than this off a straight one, in degrees.
pub(crate) const EVEN: f64 = 5.0;

/// Two faces are square if the cosine between their normals is less than this: 5 degrees.
const SQUARE: f64 = 0.087;

/// A plane nearly touches a surface if the cosine between their normals is more than this: 25 degrees.
const ALONG: f64 = 0.906;

/// Faces are on one surface if they are this close to it, as a part of the model's diagonal.
const SAME: f64 = 1e-7;

/// Edges that turn less than this at a vertex, in degrees, go straight on.
const SMOOTH: f64 = 1.0;

/// Cuts that don't let everything be swept have to free this part of what couldn't be.
const WORTH: f64 = 0.05;

/// Of two ways to cut a solid into pieces that can all be swept, the one with more pieces has to leave less than this part of the other one's volume with badly shaped elements.
const GAIN: f64 = 0.5;

/// It mustn't have more than this many times as many elements either.
const MANY: f64 = 2.0;

/// Where elements may be shaped badly, this many of the other ends of the search are meshed as well, if they don't have more elements than this. One of them is taken if its worst corner is better by this much.
const OTHERS: usize = 3;
const MESHED: f64 = 1e4;
const BETTER: f64 = 0.05;

/// A sweep with more strain than this isn't better than one that leaves a small piece to other elements.
const DOUBTFUL: f64 = 1.5;

/// A solid with lines across from others counts for half of one that is shaped badly if it has more strain than this, so that the search goes on to look for something better.
const LINED: f64 = 0.6;

/// Where everything can be swept already, one more cut has to leave this part less strain in the worst of what it makes.
const LESS: f64 = 0.05;

/// The most planes that part the corners of solids from the rest all at once
const PLANES: usize = 24;

/// The most cuts of a model
const MOST: usize = 200;

/// How much a search may do, and as much again once it halves rings: the sum of the numbers of faces of the solids that it tries to cut. This is a
/// minute or two, and doesn't depend on the machine.
pub const WORK: usize = 20_000;

/// In how many directions a solid is cut into layers to see which is best
const WAYS: usize = 4;

/// If the first cut alone would take more than this part of the work that is allowed, the search can't come to an end, so layers are tried before it.
const LONG: usize = 20;

/// Along what a cut goes
enum Tool {
    Surface(Surface),
    /// Walls that aren't round
    Ring(Ring),
    /// Straight lines across a wall
    Strip,
    /// Straight lines through a wall, square to the face on this surface
    Square(Surface),
}

/// A place to cut from: an edge that had an inner corner, and the surface of one of its faces or one that is square to it, or two such edges with a
/// cone between them
struct Start {
    tool: Tool,
    /// None if it goes through all of a solid
    paths: Vec<Path>,
    /// The edges where the cut has to end, if it leads from some to others
    towards: Vec<Path>,
    /// What the surface is, for the report
    what: String,
}

impl Start {
    /// All through a solid, or from an edge
    fn along(surface: Surface, paths: Vec<Path>, what: String) -> Start {
        Start { tool: Tool::Surface(surface), paths, towards: Vec::new(), what }
    }
}

/// How far a model is from a good one: the volume of the solids that can't be swept or only badly, that of those that can't at all, and how many
/// edges with inner corners these have
#[derive(Clone, Copy, Debug)]
struct Rest {
    volume: f64,
    stuck: f64,
    corners: usize,
    /// Of all faces. Short cuts across a wall are better than long ones along it.
    area: f64,
}

impl Rest {
    fn is_less(&self, other: &Rest) -> bool {
        // What can't be swept at all counts twice, since it needs more than one that is only bad.
        let [own, others] = [self, other].map(|rest| rest.volume + rest.stuck);
        if (own - others).abs() > 1e-6 * own.max(others) {
            return own < others;
        }
        if self.corners != other.corners { self.corners < other.corners } else { self.area < other.area * (1.0 - 1e-6) }
    }
}

/// A face's normal at a place of one of its edges, and the direction that leads from there into the face. The loop of the face has the edge as in `step`.
pub(crate) fn beside(draft: &Draft, face: usize, (edge, is_forward): (usize, bool), t: f64) -> Option<(Vector, Vector)> {
    let on = draft.edges[edge].path.at(t);
    let surface = &draft.faces[face].surface;
    let normal = unit(surface.at(surface.project(on.point).uv).normal)?;
    let inward = unit(cross(normal, on.first))?;
    Some((normal, if is_forward { inward } else { scale(inward, -1.0) }))
}

/// The material around a place on an edge, between the two faces that meet there
pub(crate) struct Corner {
    /// The direction from the edge into one of the faces, and the one square to that face into the material
    own: Vector,
    into: Vector,
    /// How far it is through the material to the other face, in degrees
    pub(crate) wide: f64,
}

/// The two faces at an edge of a solid, with whether their normals point out and how the edge runs
type Pair = [(usize, bool, (usize, bool)); 2];

fn pair_at(draft: &Draft, sides: &[(usize, bool)], edge: usize) -> Option<Pair> {
    let mut faces = Vec::new();
    for &(face, is_out) in sides {
        faces.extend(draft.faces[face].loops.iter().flatten().filter(|step| step.0 == edge).map(|&step| (face, is_out, step)));
    }
    faces.try_into().ok()
}

impl Corner {
    fn between(draft: &Draft, [one, other]: &Pair, t: f64) -> Option<Corner> {
        let ((normal, own), (_, b)) = (beside(draft, one.0, one.2, t)?, beside(draft, other.0, other.2, t)?);
        let mut corner = Corner { own, into: scale(normal, if one.1 { -1.0 } else { 1.0 }), wide: 0.0 };
        corner.wide = corner.angle(b);
        Some(corner)
    }

    pub(crate) fn at(draft: &Draft, sides: &[(usize, bool)], edge: usize, t: f64) -> Option<Corner> {
        Corner::between(draft, &pair_at(draft, sides, edge)?, t)
    }

    /// How far it is from the first face to a direction, in degrees
    pub(crate) fn angle(&self, way: Vector) -> f64 {
        let angle = dot(way, self.into).atan2(dot(way, self.own)).to_degrees();
        if angle < 0.0 { angle + 360.0 } else { angle }
    }
}

/// The greatest angle of material at an edge of a solid, at some places along it
pub(crate) fn angle_at(draft: &Draft, sides: &[(usize, bool)], edge: usize) -> Option<(f64, [usize; 2])> {
    let faces = pair_at(draft, sides, edge)?;
    let range = draft.edges[edge].path.range();
    let places = (0..5).map(|k| range.low + (range.high - range.low) * (k as f64 + 0.5) / 5.0);
    let most = places.filter_map(|t| Some(Corner::between(draft, &faces, t)?.wide)).fold(0.0, f64::max);
    Some((most, faces.map(|face| face.0)))
}

/// The surface that goes through a circle or a line square to a plane
fn square_to(normal: Vector, path: &Path) -> Option<Surface> {
    let plain = path.plain(1e-6 * path_size(path))?;
    let at = plain.at(plain.range().low);
    match plain.curve() {
        Curve::Line { .. } => {
            let z = cross(normal, at.first);
            Some(Surface::Basic(Basic { place: Place::along(at.point, z, at.first)?, kind: Kind::Plane }))
        }
        Curve::Ellipse { place, radii: [a, b] } if a == b && dot(place.z, normal).abs() > 0.999_999 => {
            Some(Surface::Basic(Basic { place: place.clone(), kind: Kind::Cylinder { radius: *a } }))
        }
        _ => None,
    }
}

/// The plane in which a curve lies, unless it is straight or nearly touches one of two surfaces with these normals
fn plane_of(path: &Path, normals: [Vector; 2]) -> Option<Surface> {
    let near = 1e-6 * path_size(path);
    let points: Vec<Vector> = path.parameters().into_iter().map(|t| path.point(t)).collect();
    let from = points[0];
    let furthest = |far: &dyn Fn(Vector) -> f64| points.iter().map(|&point| (far(point), point)).max_by(|a, b| a.0.total_cmp(&b.0));
    let x = unit(sub(furthest(&|point| distance(point, from))?.1, from))?;
    let aside = |point: Vector| cross(x, sub(point, from));
    let (off, third) = furthest(&|point| length(aside(point)))?;
    if off < 1e3 * near {
        return None;
    }
    let z = unit(aside(third))?;
    let is_flat = points.iter().all(|&point| dot(sub(point, from), z).abs() <= near);
    let is_near = normals.iter().any(|&normal| dot(z, normal).abs() > ALONG);
    (is_flat && !is_near).then(|| Some(Surface::Basic(Basic { place: Place::along(from, z, x)?, kind: Kind::Plane })))?
}

/// A circle where an edge or the middle of a ring is
struct Circle {
    place: Place,
    radius: f64,
}

impl Circle {
    fn of(path: &Path) -> Option<Circle> {
        path.range().period?;
        match path.plain(1e-6 * path_size(path))?.curve() {
            Curve::Ellipse { place, radii: [a, b] } if (a - b).abs() <= 1e-9 * a.abs() => Some(Circle { place: place.clone(), radius: *a }),
            _ => None,
        }
    }

    /// Halfway between the two edges of a flat ring
    fn within(draft: &Draft, face: usize) -> Option<Circle> {
        let own = &draft.faces[face];
        let (Surface::Basic(Basic { kind: Kind::Plane, .. }), [one, other]) = (&own.surface, &own.loops[..]) else { return None };
        let ([(a, _)], [(b, _)]) = (&one[..], &other[..]) else { return None };
        let [one, other] = [Circle::of(&draft.edges[*a].path)?, Circle::of(&draft.edges[*b].path)?];
        let is_ring = distance(one.place.origin, other.place.origin) <= 1e-6 * (one.radius + other.radius);
        is_ring.then(|| Circle { radius: 0.5 * (one.radius + other.radius), place: one.place })
    }

    /// The point in the half plane through the axis in which another point is
    fn beside(&self, point: Vector) -> Option<Vector> {
        let way = sub(point, self.place.origin);
        let across = unit(sub(way, scale(self.place.z, dot(way, self.place.z))))?;
        Some(add(self.place.origin, scale(across, self.radius)))
    }
}

/// An edge with an inner corner that is a circle, with its middle and the directions from there into the two faces beside it
struct Crease {
    edge: usize,
    path: Path,
    circle: Circle,
    at: Vector,
    ways: [Vector; 2],
}

/// The cone or cylinder through a crease and a circle around the same axis. None if it nearly touches a face at the crease or at one of `ways`, which
/// are the directions into the faces at the circle.
fn cone_between(from: &Crease, to: &Circle, ways: &[Vector]) -> Option<Surface> {
    let (place, radius) = (&from.circle.place, from.circle.radius);
    let way = sub(to.place.origin, place.origin);
    let high = dot(way, place.z);
    let aside = length(sub(way, scale(place.z, high)));
    let near = 1e-6 * (radius + to.radius);
    if dot(place.z, to.place.z).abs() < 0.999_999 || aside > near || high.abs() <= near {
        return None;
    }
    let across = unit(sub(to.beside(from.at)?, from.at))?;
    if from.ways.iter().any(|&way| dot(across, way) > ALONG) || ways.iter().any(|&way| -dot(across, way) > ALONG) {
        return None;
    }
    let kind = if (radius - to.radius).abs() <= near { Kind::Cylinder { radius } } else { Kind::Cone { radius, slope: (to.radius - radius) / high } };
    Some(Surface::Basic(Basic { place: place.clone(), kind }))
}

/// The cone through a crease that is square to a face with this normal there. None if it is a plane or a cylinder, or nearly touches the other face.
fn cone_square_to(from: &Crease, normal: Vector) -> Option<Surface> {
    let place = &from.circle.place;
    let out = scale(sub(from.at, place.origin), 1.0 / from.circle.radius);
    let (up, across) = (dot(normal, place.z), dot(normal, out));
    let is_near = from.ways.iter().any(|&way| dot(normal, way).abs() > ALONG);
    let is_plain = up.abs() < 1e-3 || across.abs() < 1e-3 || up * up + across * across < 0.999_999;
    (!is_near && !is_plain).then(|| Surface::Basic(Basic { place: place.clone(), kind: Kind::Cone { radius: from.circle.radius, slope: across / up } }))
}

/// A direction turned around an axis by the angle that leads from one point to another
fn turned(way: Vector, axis: &Place, from: Vector, to: Vector) -> Vector {
    let flat = |point: Vector| {
        let way = sub(point, axis.origin);
        unit(sub(way, scale(axis.z, dot(way, axis.z)))).unwrap_or(axis.x)
    };
    let (one, other) = (flat(from), flat(to));
    let (up, out, along) = (dot(way, axis.z), dot(way, one), dot(way, cross(axis.z, one)));
    add(scale(axis.z, up), add(scale(other, out), scale(cross(axis.z, other), along)))
}

fn path_size(path: &Path) -> f64 {
    path.parameters().windows(2).map(|pair| distance(path.point(pair[0]), path.point(pair[1]))).sum()
}

/// Whether another surface goes along paths on this one
pub(crate) fn is_same(surface: &Surface, other: &Surface, paths: &[Path], near: f64) -> bool {
    let normal = |surface: &Surface, at: Vector| unit(surface.at(surface.project(at).uv).normal);
    paths.iter().all(|path| path.points().into_iter().all(|at| {
        other.project(at).distance <= near && matches!((normal(surface, at), normal(other, at)), (Some(a), Some(b)) if dot(a, b).abs() > 0.999_999)
    }))
}

/// The planes through the axes of the round faces of a solid, one for each axis, where every edge closes or goes around that axis. They make two halves of a ring, which can be
/// swept around where the ring has no end to start from.
fn halves(draft: &Draft, sides: &[(usize, bool)], cutter: &Cutter) -> Vec<Start> {
    let mut halves: Vec<Start> = Vec::new();
    let open: Vec<usize> = cutter.edges().into_iter().filter(|&edge| !cutter.is_ring(edge)).collect();
    for &(face, _) in sides {
        let Some(place) = draft.faces[face].surface.axis().cloned() else { continue };
        let goes_around = |edge: &usize| {
            let own = circle(&draft.edges[*edge].path);
            own.is_some_and(|(own, _)| dot(own.z, place.z).abs() > 0.999_999 && length(cross(sub(own.origin, place.origin), place.z)) <= cutter.near)
        };
        if !open.iter().all(goes_around) {
            continue;
        }
        let is_known = halves.iter().any(|known| {
            let Tool::Surface(Surface::Basic(Basic { place: known, .. })) = &known.tool else { return false };
            // The other one's axis is its x.
            dot(known.x, place.z).abs() > 0.999_999 && length(cross(sub(place.origin, known.origin), known.x)) <= cutter.near
        });
        let Some(plane) = Place::along(place.origin, place.x, place.z).filter(|_| !is_known) else { continue };
        let what = format!("through the axis of {}", draft.faces[face].name);
        halves.push(Start::along(Surface::Basic(Basic { place: plane, kind: Kind::Plane }), Vec::new(), what));
    }
    halves
}

/// All places to cut from in some solids
fn starts(draft: &Draft, bodies: &[usize]) -> Vec<Start> {
    let mut starts: Vec<Start> = Vec::new();
    // They come last, since a plane through both edges leads farther than the strip between them, and has to be tried too.
    let mut last: Vec<Start> = Vec::new();
    for &body in bodies {
        let sides: Vec<(usize, bool)> = draft.bodies[body].shells.iter().flatten().copied().collect();
        // Any surface will do to learn about edges and sizes.
        let Some(first) = sides.first() else { continue };
        let cutter = Cutter::new(draft, body, &draft.faces[first.0].surface);
        let mut creases: Vec<Crease> = Vec::new();
        let mut inner: Vec<usize> = Vec::new();
        let before = starts.len();
        let mut has_known = false;
        for edge in cutter.edges() {
            let Some((angle, faces)) = angle_at(draft, &sides, edge) else { continue };
            // Where a head begins at a shell, nothing may be across from the edge.
            let is_smooth = (angle - 180.0).abs() < EVEN;
            if angle < INNER && !is_smooth {
                continue;
            }
            let path = &draft.edges[edge].path;
            let at = path.point(middle(path));
            let normals = faces.map(|face| unit(draft.faces[face].surface.at(draft.faces[face].surface.project(at).uv).normal).unwrap_or([0.0; 3]));
            let way = |face: usize| {
                let step = draft.faces[face].loops.iter().flatten().find(|step| step.0 == edge)?;
                beside(draft, face, *step, middle(path)).map(|found| found.1)
            };
            let crease = match (faces.map(way), Circle::of(path)) {
                ([Some(a), Some(b)], Some(circle)) => Some(Crease { edge, path: path.clone(), circle, at, ways: [a, b] }),
                _ => None,
            };
            let is_square = dot(normals[0], normals[1]).abs() < SQUARE;
            let is_plane = |face: usize| matches!(&draft.faces[face].surface, Surface::Basic(Basic { kind: Kind::Plane, .. }));
            let mut found: Vec<(Surface, String)> = Vec::new();
            for side in (0..2).filter(|_| !is_smooth) {
                let (own, other) = (faces[side], faces[1 - side]);
                // A slope that goes on under a flat face makes sharp elements there. One that is square to it doesn't.
                let square = if !is_square && is_plane(other) && !is_plane(own) { square_to(normals[1 - side], path) } else { None };
                let what = match &square {
                    Some(_) => format!("square to {} at {}", draft.faces[other].name, draft.edges[edge].name),
                    None => format!("along {}", draft.faces[own].name),
                };
                found.push((square.unwrap_or_else(|| draft.faces[own].surface.clone()), what));
            }
            if !is_smooth {
                inner.push(edge);
            }
            if let Some(plane) = plane_of(path, normals) {
                found.push((plane, format!("in the plane of {}", draft.edges[edge].name)));
            }
            for side in 0..2 {
                if let Some(cone) = crease.as_ref().and_then(|crease| cone_square_to(crease, normals[side])) {
                    found.push((cone, format!("square to {} at {}", draft.faces[faces[side]].name, draft.edges[edge].name)));
                }
            }
            creases.extend(crease.filter(|_| !is_smooth));
            for (surface, what) in found {
                // Those through the axis of another solid begin at no edge.
                let is_known = |start: &&mut Start| {
                    let (Some(own), Tool::Surface(known)) = (start.paths.first(), &start.tool) else { return false };
                    is_same(&surface, known, std::slice::from_ref(path), cutter.near) && is_same(known, &surface, std::slice::from_ref(own), cutter.near)
                };
                match starts.iter_mut().find(is_known) {
                    Some(start) => {
                        has_known = true;
                        start.paths.push(path.clone());
                    }
                    None => starts.push(Start::along(surface, vec![path.clone()], what)),
                }
            }
        }
        for (surface, what) in beside_holes(draft, &sides, cutter.near) {
            starts.push(Start::along(surface, Vec::new(), what));
        }
        if starts.len() == before && !has_known {
            starts.extend(halves(draft, &sides, &cutter));
        }
        for ring in rings(draft, &sides, cutter.near) {
            if starts.iter().any(|start| matches!(&start.tool, Tool::Ring(known) if known.is_same(&ring))) {
                continue;
            }
            let face = ring.first();
            let what = format!("around the walls that {} is one of", draft.faces[face].name);
            starts.push(Start { tool: Tool::Ring(ring), paths: Vec::new(), towards: Vec::new(), what });
        }
        last.extend(strips_from(draft, &sides, &inner, cutter.near));
        let rings: Vec<(usize, Circle)> = sides.iter().filter_map(|side| Some((side.0, Circle::within(draft, side.0)?))).collect();
        for (k, one) in creases.iter().enumerate() {
            let name = &draft.edges[one.edge].name;
            for other in &creases[k + 1..] {
                // The ways into the faces are those in the half plane of the other one's middle, so both have to be round.
                let ways = other.ways.map(|way| turned(way, &one.circle.place, other.at, one.at));
                if let Some(surface) = cone_between(one, &other.circle, &ways) {
                    let what = format!("on a cone from {} to {}", name, draft.edges[other.edge].name);
                    starts.push(Start { towards: vec![other.path.clone()], ..Start::along(surface, vec![one.path.clone()], what) });
                }
            }
            for (face, ring) in &rings {
                if let Some(surface) = cone_between(one, ring, &[]) {
                    let what = format!("on a cone from {} to the middle of {}", name, draft.faces[*face].name);
                    starts.push(Start::along(surface, vec![one.path.clone()], what));
                }
            }
        }
    }
    starts.extend(last);
    starts
}

/// The planes that part a corner of a solid from the rest where three roundings or chamfers meet in a face with three edges, or two roundings in an edge. Each goes along the line between a flat face
/// and a rounding or a chamfer, square to the flat face, and that flat face has to be larger than the corner. With `is_round` only corners between roundings count.
fn beside_corners(draft: &Draft, body: usize, near: f64, is_round: bool) -> Vec<Surface> {
    let sides: Vec<(usize, bool)> = draft.bodies[body].shells.iter().flatten().copied().collect();
    let edges_of = |face: usize| draft.faces[face].loops.iter().flatten().map(|step| step.0);
    let plane_at = |face: usize| match &draft.faces[face].surface {
        Surface::Basic(Basic { place, kind: Kind::Plane }) => Some(place.z),
        _ => None,
    };
    let edges: BTreeSet<usize> = sides.iter().flat_map(|side| edges_of(side.0)).collect();
    let longest = |edges: &mut dyn Iterator<Item = usize>| edges.map(|edge| path_size(&draft.edges[edge].path)).fold(0.0, f64::max);
    let faces_at = |edge: usize| sides.iter().map(|side| side.0).filter(|&face| edges_of(face).any(|own| own == edge)).collect::<BTreeSet<usize>>();
    // The edges at each corner
    let small = sides.iter().filter(|side| draft.faces[side.0].loops.len() == 1).map(|side| edges_of(side.0).collect::<Vec<usize>>()).filter(|own| own.len() == 3);
    let shared = edges.iter().filter(|&&edge| angle_at(draft, &sides, edge).is_some_and(|(angle, faces)| angle < 180.0 - EVEN && faces.iter().all(|&face| plane_at(face).is_none())));
    let mut planes: Vec<(Surface, Path)> = Vec::new();
    for own in small.chain(shared.map(|&edge| vec![edge])) {
        let ends: BTreeSet<usize> = own.iter().flat_map(|&edge| draft.edges[edge].ends).collect();
        let beside: BTreeSet<usize> = own.iter().flat_map(|&edge| faces_at(edge)).collect();
        if is_round && beside.iter().any(|&face| plane_at(face).is_some()) {
            continue;
        }
        let size = longest(&mut own.iter().copied());
        for &edge in edges.iter().filter(|edge| !own.contains(edge) && draft.edges[**edge].ends.iter().any(|end| ends.contains(end))) {
            let faces = faces_at(edge);
            let Some((normal, flat)) = faces.iter().find(|face| !beside.contains(face)).and_then(|&face| Some((plane_at(face)?, face))) else { continue };
            if size > 0.5 * longest(&mut edges_of(flat)) {
                continue;
            }
            let path = &draft.edges[edge].path;
            let line = path.plain(1e-6 * path_size(path)).filter(|plain| matches!(plain.curve(), Curve::Line { .. }));
            let (Some(plain), true) = (line, faces.iter().any(|face| beside.contains(face))) else { continue };
            if own.len() == 1 && !angle_at(draft, &sides, edge).is_some_and(|(angle, _)| (angle - 180.0).abs() < EVEN) {
                continue;
            }
            let at = plain.at(plain.range().low);
            let Some(place) = Place::along(at.point, cross(normal, at.first), normal) else { continue };
            let plane = Surface::Basic(Basic { place, kind: Kind::Plane });
            let is_known = planes.iter().any(|(known, from)| is_same(&plane, known, std::slice::from_ref(path), near) && is_same(known, &plane, std::slice::from_ref(from), near));
            if !is_known {
                planes.push((plane, path.clone()));
            }
        }
    }
    planes.into_iter().map(|plane| plane.0).collect()
}

/// Places to cut roundings off: along the straight lines where a flat face goes on into one, square to that face, and in the planes of the curves where two of them meet
fn beside_roundings(draft: &Draft, body: usize) -> Vec<Start> {
    let sides: Vec<(usize, bool)> = draft.bodies[body].shells.iter().flatten().copied().collect();
    let mut edges: Vec<usize> = sides.iter().flat_map(|side| draft.faces[side.0].loops.iter().flatten()).map(|step| step.0).collect();
    edges.sort_unstable();
    edges.dedup();
    let mut starts = Vec::new();
    for edge in edges {
        let Some((angle, faces)) = angle_at(draft, &sides, edge) else { continue };
        let path = &draft.edges[edge].path;
        let at = path.at(middle(path));
        let normals = faces.map(|face| unit(draft.faces[face].surface.at(draft.faces[face].surface.project(at.point).uv).normal).unwrap_or([0.0; 3]));
        let is_flat = faces.map(|face| matches!(&draft.faces[face].surface, Surface::Basic(Basic { kind: Kind::Plane, .. })));
        let is_straight = matches!(path.plain(1e-6 * path_size(path)).as_ref().map(Path::curve), Some(Curve::Line { .. }));
        let surface = if (angle - 180.0).abs() < EVEN && is_straight && is_flat[0] != is_flat[1] {
            let normal = normals[usize::from(is_flat[1])];
            Place::along(at.point, cross(normal, at.first), normal).map(|place| Surface::Basic(Basic { place, kind: Kind::Plane }))
        } else if angle < 180.0 - EVEN && is_flat == [false; 2] {
            plane_of(path, normals)
        } else {
            None
        };
        if let Some(surface) = surface {
            starts.push(Start::along(surface, vec![path.clone()], format!("beside the rounding at {}", draft.edges[edge].name)));
        }
    }
    starts
}

/// The rows of edges with inner corners that have another row across a wall. For those that are straight or round the surfaces in `starts` do.
fn strips_from(draft: &Draft, sides: &[(usize, bool)], inner: &[usize], near: f64) -> Vec<Start> {
    let is_plain = |edge: &usize| draft.edges[*edge].path.plain(1e-6 * path_size(&draft.edges[*edge].path)).is_some();
    let mut from = rows(draft, inner);
    for row in from.clone().iter().filter(|row| !row.closes() && row.edges().len() > 1) {
        from.extend(row.edges().into_iter().flat_map(|edge| rows(draft, &[edge])));
    }
    let mut starts = Vec::new();
    let paths = |edges: &BTreeSet<usize>| edges.iter().map(|&edge| draft.edges[edge].path.clone()).collect::<Vec<Path>>();
    let names = |edges: &BTreeSet<usize>| edges.iter().map(|&edge| draft.edges[edge].name.as_str()).collect::<Vec<&str>>().join(" and ");
    for row in &from {
        for (face, surface) in hosts(draft, sides, row, near) {
            let what = format!("square to {} from {}", draft.faces[face].name, names(&row.edges()));
            starts.push(Start { tool: Tool::Square(surface), paths: paths(&row.edges()), towards: Vec::new(), what });
        }
    }
    for row in from {
        let others = beyond(draft, sides, &row);
        let Some(other) = across(draft, sides, &row, &others, WIDE) else { continue };
        let [own, there] = [row.edges(), others[other].edges()];
        if own.iter().chain(&there).all(is_plain) {
            continue;
        }
        let what = format!("along straight lines from {} to {}", names(&own), names(&there));
        starts.push(Start { tool: Tool::Strip, paths: paths(&own), towards: paths(&there), what });
    }
    starts
}

/// A model with what is left to do in each solid
#[derive(Clone)]
struct Judged {
    draft: Draft,
    /// None if a solid can't be swept, or how badly its elements would be shaped
    strain: Vec<Option<f64>>,
    known: Vec<Known>,
    /// The number of `known` among all that there were
    state: usize,
    rest: Rest,
}

/// A solid by its name, volume, area and the ends of its edges
type Known = (String, u64, u64, Vec<[u64; 3]>);

impl Judged {
    /// Whether two ends have the same pieces, whatever their names are. The same cuts in another order give them others.
    fn has_same_pieces(&self, other: &Judged) -> bool {
        let sizes = |own: &Judged| {
            let mut sizes: Vec<[f64; 2]> = own.known.iter().map(|known| [known.1, known.2].map(f64::from_bits)).collect();
            sizes.sort_by(|one, other| one[0].total_cmp(&other[0]));
            sizes
        };
        let is_near = |one: f64, other: f64| (one - other).abs() <= 1e-9 * one.abs().max(other.abs());
        self.known.len() == other.known.len() && sizes(self).iter().zip(sizes(other)).all(|(one, other)| is_near(one[0], other[0]) && is_near(one[1], other[1]))
    }

    /// Whether some solid that wasn't there before has nearly as much strain as all that are gone, or more. The worst elements count, however few there are.
    fn is_worse(&self, before: &Judged) -> bool {
        let worst = |own: &Judged, other: &Judged| {
            let new = own.strain.iter().zip(&own.known).filter(|(_, known)| !other.known.contains(known));
            new.map(|(strain, _)| strain.unwrap_or(f64::INFINITY)).fold(0.0, f64::max)
        };
        worst(self, before) > worst(before, self) * (1.0 - LESS)
    }
}

/// Something that is done to a solid, whoever judges what comes out
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Step {
    /// The number of a start. Those of the search come first.
    Start(usize),
    /// The number of the direction, and whether lines are led on
    Layers(usize, bool),
    Rims,
    Blocks,
    Cores { is_whole: bool, may_be_thin: bool },
}

/// What comes out of a step: no model if it isn't possible, or one for each way to do it
#[derive(Default)]
struct Outcome {
    drafts: Vec<Draft>,
    /// Whether layers led a line on to a sloped side
    has_led: bool,
}

impl Outcome {
    /// Whoever takes it again doesn't have to measure what is new once more.
    fn settled(mut self) -> Outcome {
        for draft in &mut self.drafts {
            let mut own = draft.clone();
            if own.settle().is_ok() {
                *draft = own;
            }
        }
        self
    }
}

/// What came out of steps. The search takes many of them again: with another judge, or because several ways to go on begin alike.
#[derive(Default)]
struct Made {
    /// The numbers of the states that there were
    states: BTreeMap<Vec<Known>, usize>,
    /// The numbers of starts that aren't the search's own, by their surface, and places on their paths and on those that they lead to
    others: BTreeMap<(String, [Vec<[[u64; 3]; 4]>; 2]), usize>,
    /// By the state, the solid and the step
    outcomes: BTreeMap<(usize, usize, Step), Arc<Outcome>>,
    faces: usize,
    /// Which starts can't cut a solid, whatever is beside it
    failed: BTreeSet<(Known, usize)>,
    /// Where the surfaces of starts meet a solid, whatever is beside it
    meetings: BTreeMap<(Known, usize), (Shape, Meeting)>,
    /// What a solid lacks
    lacking: BTreeMap<Known, (Shape, Vec<Wanted>)>,
}

/// The most faces of all drafts that are kept, which take about a kilobyte each
const KEPT: usize = 100_000;

/// What a solid lacks, by the numbers of the draft
#[derive(Clone, Debug)]
enum Wanted {
    Vertices(Vec<(usize, Vector)>),
    Lines(Vec<Drawn>),
}

impl Wanted {
    fn renumbered(&self, edge: &dyn Fn(usize) -> usize, face: &dyn Fn(usize) -> usize) -> Wanted {
        match self {
            Wanted::Vertices(list) => Wanted::Vertices(list.iter().map(|&(own, at)| (edge(own), at)).collect()),
            Wanted::Lines(list) => Wanted::Lines(list.iter().map(|line| Drawn { edge: edge(line.edge), faces: line.faces.iter().map(|&own| face(own)).collect(), places: line.places.clone() }).collect()),
        }
    }
}

/// The numbers in a draft of all that bounds a solid. The same solid may have others in another draft, and what is known of it is kept by the places in
/// these lists.
struct Numbers {
    /// In the order of the solid
    faces: Vec<usize>,
    /// In the order of their numbers
    edges: Vec<usize>,
    vertices: Vec<usize>,
}

/// What these lists stand for: the loops of the faces, the ends of each edge with a place within it and its range, and the places of the vertices. Only if all are the same, bit by
/// bit, is it the same solid in the same order. An edge may also be the same line with another range, and then what follows from it differs in its last bits.
#[derive(Clone, PartialEq)]
struct Shape {
    faces: Vec<(Vec<Vec<(usize, bool)>>, Vec<usize>)>,
    edges: Vec<([usize; 2], [u64; 3], [u64; 2])>,
    vertices: Vec<[u64; 3]>,
}

fn place_in(numbers: &[usize], number: usize) -> usize {
    numbers.iter().position(|&own| own == number).expect("it bounds the solid")
}

impl Numbers {
    fn of(draft: &Draft, body: usize) -> Numbers {
        let sorted = |mut list: Vec<usize>| {
            list.sort_unstable();
            list.dedup();
            list
        };
        let faces: Vec<usize> = draft.bodies[body].shells.iter().flatten().map(|side| side.0).collect();
        let edges = sorted(faces.iter().flat_map(|&face| draft.faces[face].loops.iter().flatten()).map(|step| step.0).collect());
        let vertices = edges.iter().flat_map(|&edge| draft.edges[edge].ends).chain(faces.iter().flat_map(|&face| draft.faces[face].inner.iter().copied())).collect();
        Numbers { faces, edges, vertices: sorted(vertices) }
    }

    fn shape(&self, draft: &Draft) -> Shape {
        let place = |list: &[usize], number: usize| list.binary_search(&number).expect("it bounds the solid");
        let bits = |point: Vector| point.map(f64::to_bits);
        Shape {
            faces: self.faces.iter().map(|&face| &draft.faces[face]).map(|own| {
                let loops = own.loops.iter().map(|ring| ring.iter().map(|&(edge, is_forward)| (place(&self.edges, edge), is_forward)).collect()).collect();
                (loops, own.inner.iter().map(|&vertex| place(&self.vertices, vertex)).collect())
            }).collect(),
            edges: self.edges.iter().map(|&edge| &draft.edges[edge]).map(|own| {
                let (points, range) = (own.path.points(), own.path.range());
                (own.ends.map(|end| place(&self.vertices, end)), bits(points[points.len() / 2]), [range.low, range.high].map(f64::to_bits))
            }).collect(),
            vertices: self.vertices.iter().map(|&vertex| bits(draft.vertices[vertex].point)).collect(),
        }
    }
}

/// What the search needs at each step
struct Search<'a> {
    starts: Vec<Start>,
    /// Whether a solid with this name is one to cut, or a piece of one
    is_mine: &'a (dyn Fn(&str) -> bool + Sync),
    judge: Judge<'a>,
    together: Together<'a>,
    lacking: Lacking<'a>,
    /// What was said of solids, since most stay the same after a cut, and how many inner corners those have that can't be swept
    known: RefCell<BTreeMap<Known, (Option<f64>, usize)>>,
    made: RefCell<Made>,
    /// Whether lines across from others are looked for after each cut, and not only once no cut helps any more
    is_lined: Cell<bool>,
    /// Whether lines from others are drawn also where the elements lean much with them. That is only right if nothing else is left.
    may_lean: Cell<bool>,
    /// Whether a solid was left as it is only because of that
    has_leaning: Cell<bool>,
    /// Whether there are small faces at corners, where edges of two or three roundings or chamfers meet
    has_corners: Cell<bool>,
    /// Where the search ended with solids that can all be swept, and by which cuts
    ends: RefCell<Vec<(Judged, Vec<String>)>>,
    /// How many elements were expected of all solids after some cuts
    counted: RefCell<Vec<(Vec<Known>, f64)>>,
    /// Those that can't be swept with any vertices or lines
    hopeless: RefCell<BTreeSet<Known>>,
    /// What is left of the work
    left: Cell<usize>,
    /// Whether any search ended since nothing was left of it
    is_short: Cell<bool>,
    /// The same for edges around round ends, which have as much work of their own
    left_for_rims: Cell<usize>,
    /// What is this near is the same.
    tolerance: f64,
    /// For tests: how often a meeting and what a solid lacks were taken from what is kept, and worked out again to compare
    checks: Option<&'a Cell<[usize; 2]>>,
}

/// How many tries are made at once, whatever the number of threads. All of them are kept until each is judged.
const LOT: usize = 32;

/// A model after some cuts, with all that has to be known of its solids before someone can say how good they are
struct Weighed {
    draft: Draft,
    model: Model,
    area: f64,
    /// Those to cut and their pieces, by the numbers of the bodies, and none for others
    solids: Vec<Option<Solid>>,
}

struct Solid {
    volume: f64,
    key: Known,
    sides: Vec<(usize, bool)>,
    /// In the order of their numbers
    edges: Vec<usize>,
}

/// What a start cuts of a solid
struct Chosen {
    edges: Vec<usize>,
    vertices: Vec<usize>,
    towards: Vec<usize>,
}

/// What came out of a cut
struct Tried {
    outcome: Arc<Outcome>,
    /// Whether it wasn't kept from before
    is_new: bool,
    met: Option<Met>,
    weighed: Option<Weighed>,
}

/// Where the surface of a start meets a solid
enum Met {
    /// To be kept, by the places in the lists of the solid
    New((Known, usize), Shape, Meeting),
    /// For a test
    Kept(Meeting),
}

/// What the search has that never changes, so that threads can share it
#[derive(Clone, Copy)]
struct Tools<'a> {
    is_mine: &'a (dyn Fn(&str) -> bool + Sync),
    judge: Judge<'a>,
    tolerance: f64,
    is_checked: bool,
}

impl Tools<'_> {
    fn weighed(&self, mut draft: Draft) -> Option<Weighed> {
        draft.settle().ok()?;
        // The draft goes on knowing what everything stands for in the model before all cuts.
        let finished = draft.clone().finish().ok()?;
        if !finished.open.is_empty() {
            return None;
        }
        let model = finished.model;
        let topology = model.topology();
        let area = topology.faces.ids().map(|face| model.area(face).value).sum();
        let solids = topology.bodies.ids().map(|body| {
            let own = &topology.bodies[body];
            if own.kind != BodyKind::Solid || !(self.is_mine)(&own.name) {
                return None;
            }
            let volume = model.volume(body).value;
            let sides: Vec<(usize, bool)> = draft.bodies[body.index()].shells.iter().flatten().copied().collect();
            let mut edges: Vec<usize> = sides.iter().flat_map(|side| draft.faces[side.0].loops.iter().flatten()).map(|step| step.0).collect();
            edges.sort();
            edges.dedup();
            let area: f64 = own.shells.iter().flat_map(|&shell| &topology.shells[shell].faces).map(|side| model.area(side.face).value).sum();
            // An edge without a vertex counts too.
            let ends: Vec<[u64; 3]> = edges.iter().map(|&edge| draft.vertices[draft.edges[edge].ends[1]].point.map(f64::to_bits)).collect();
            Some(Solid { volume, key: (own.name.clone(), volume.to_bits(), area.to_bits(), ends), sides, edges })
        }).collect();
        Some(Weighed { area, solids, draft, model })
    }

    /// How badly the elements of a solid would be shaped, or none if it can't be swept, and then how many inner corners it has
    fn said(&self, weighed: &Weighed, body: usize, solid: &Solid) -> (Option<f64>, usize) {
        let strain = (self.judge)(&weighed.model, Id::new(body)).ok();
        let is_inner = |edge: &&usize| angle_at(&weighed.draft, &solid.sides, **edge).is_some_and(|found| found.0 >= INNER);
        (strain, if strain.is_none() { solid.edges.iter().filter(is_inner).count() } else { 0 })
    }

    /// The edges and vertices of a solid from which a start cuts it, or none if there are none
    fn chosen(&self, now: &Judged, cutter: &Cutter, start: &Start) -> Option<Chosen> {
        // A path is no further from its points than half the way between two of them.
        let is_far = |from: &Path, at: Vector| {
            let points = from.points();
            let gap = points.windows(2).map(|pair| distance(pair[0], pair[1])).fold(0.0, f64::max);
            points.iter().all(|&point| distance(point, at) > gap + cutter.near)
        };
        let on = |from: &Path, edge: usize| {
            let path = &now.draft.edges[edge].path;
            let places = [0.2, 0.5, 0.8].map(|part| path.point(path.range().low + part * (path.range().high - path.range().low)));
            places.iter().all(|&at| !is_far(from, at) && from.project(at).distance <= cutter.near)
        };
        let edges: Vec<usize> = cutter.edges().into_iter().filter(|&edge| start.paths.iter().any(|from| on(from, edge))).collect();
        let towards: Vec<usize> = start.towards.iter().flat_map(|to| cutter.edges().into_iter().filter(|&edge| on(to, edge))).collect();
        if !start.towards.is_empty() && towards.is_empty() {
            return None;
        }
        // Or from where it ended, on what a cut before this one parted from it
        let is_end = |vertex: &usize| {
            let at = now.draft.vertices[*vertex].point;
            let ends = start.paths.iter().filter(|path| path.range().period.is_none()).flat_map(|path| [path.range().low, path.range().high].map(|t| path.point(t)));
            ends.into_iter().any(|end| distance(end, at) <= cutter.near)
        };
        let mut vertices: Vec<usize> = if edges.is_empty() { cutter.edges().into_iter().flat_map(|edge| now.draft.edges[edge].ends).filter(is_end).collect() } else { Vec::new() };
        vertices.sort();
        vertices.dedup();
        let is_nowhere = edges.is_empty() && (vertices.is_empty() || matches!(start.tool, Tool::Strip | Tool::Square(_))) && !start.paths.is_empty();
        (!is_nowhere).then_some(Chosen { edges, vertices, towards })
    }

    /// Makes a cut, if nobody did it before, and weighs what comes out
    fn tried(&self, made: &Made, now: &Judged, body: usize, start: &Start, number: Option<usize>, chosen: &Chosen) -> Tried {
        let known = number.and_then(|number| made.outcomes.get(&(now.state, body, Step::Start(number))));
        let mut met = None;
        let outcome = known.cloned().unwrap_or_else(|| {
            let mut draft = now.draft.clone();
            let Chosen { edges, vertices, towards } = chosen;
            let done = match &start.tool {
                Tool::Ring(ring) => cut_around(&mut draft, body, ring, self.tolerance),
                Tool::Surface(surface) => {
                    let found = self.meeting(made, &draft, body, surface, number.map(|number| (now.known[body].clone(), number)));
                    found.and_then(|(meeting, own)| {
                        met = own;
                        cut_at(&mut draft, body, &Cut { surface: surface.clone(), edges: edges.clone(), vertices: vertices.clone(), towards: towards.clone() }, &meeting)
                    })
                }
                Tool::Square(surface) => cut_square(&mut draft, body, edges, surface, self.tolerance).map(|_| Vec::new()).ok_or_else(|| Fault::new(CUT_UNCLEAR, Subject::Body(body as u32), String::new())),
                Tool::Strip => strips(&draft, body, edges, towards).and_then(|strips| cut_strips(&mut draft, body, &strips)),
            };
            Arc::new(Outcome { drafts: done.ok().map(|_| draft).into_iter().collect(), has_led: false }.settled())
        });
        let weighed = outcome.drafts.first().and_then(|draft| self.weighed(draft.clone()));
        Tried { outcome, is_new: known.is_none(), met, weighed }
    }

    /// Where a surface meets a solid. That of a start with a number is only worked out once for each solid.
    fn meeting(&self, made: &Made, draft: &Draft, body: usize, surface: &Surface, key: Option<(Known, usize)>) -> Result<(Meeting, Option<Met>), Fault> {
        let numbers = Numbers::of(draft, body);
        let shape = numbers.shape(draft);
        if let Some((own, meeting)) = key.as_ref().and_then(|key| made.meetings.get(key)) {
            if *own == shape {
                let kept = meeting.renumbered(&|vertex| numbers.vertices[vertex], &|edge| numbers.edges[edge], &|face| numbers.faces[face]);
                let met = self.is_checked.then(|| Met::Kept(kept.clone()));
                return Ok((kept, met));
            }
        }
        let meeting = Cutter::new(draft, body, surface).meeting()?;
        let met = key.map(|key| {
            let own = meeting.renumbered(&|vertex| place_in(&numbers.vertices, vertex), &|edge| place_in(&numbers.edges, edge), &|face| place_in(&numbers.faces, face));
            Met::New(key, shape, own)
        });
        Ok((meeting, met))
    }
}

/// How many first cuts are gone on from, the best ones first, as long as some solid isn't good in the end
const TRIES: usize = 3;

/// How many times a solid may get vertices that it lacks, one lot after the other
const LOTS: usize = 8;

/// How many solids may get vertices because those beside them did
const REACH: usize = 60;

impl Search<'_> {
    fn judged(&self, draft: Draft) -> Option<Judged> {
        self.tools().weighed(draft).map(|weighed| self.taken(weighed))
    }

    fn tools(&self) -> Tools<'_> {
        Tools { is_mine: self.is_mine, judge: self.judge, tolerance: self.tolerance, is_checked: self.checks.is_some() }
    }

    fn taken(&self, weighed: Weighed) -> Judged {
        let mut all = Judged { draft: Draft::default(), strain: Vec::new(), known: Vec::new(), state: 0, rest: Rest { volume: 0.0, stuck: 0.0, corners: 0, area: weighed.area } };
        for (body, solid) in weighed.solids.iter().enumerate() {
            let Some(solid) = solid else {
                all.strain.push(Some(0.0));
                all.known.push(Known::default());
                continue;
            };
            let known = self.known.borrow().get(&solid.key).copied();
            let (strain, corners) = known.unwrap_or_else(|| {
                let own = self.tools().said(&weighed, body, solid);
                self.known.borrow_mut().insert(solid.key.clone(), own);
                own
            });
            all.known.push(solid.key.clone());
            if strain.is_none_or(|strain| strain > 1.0) {
                // Up to twice for what is worst
                all.rest.volume += solid.volume * strain.map_or(1.0, |strain| 2.0 - 1.0 / strain);
            }
            // Lines from another end may make elements lean that would be straight between cuts.
            let is_lined = || solid.edges.iter().any(|&edge| weighed.draft.edges[edge].name.starts_with(ACROSS));
            if strain.is_some_and(|strain| strain > LINED && strain <= 1.0) && is_lined() {
                all.rest.volume += 0.5 * solid.volume;
            }
            if strain.is_none() {
                all.rest.stuck += solid.volume;
                all.rest.corners += corners;
            }
            all.strain.push(strain);
        }
        all.draft = weighed.draft;
        let made = &mut *self.made.borrow_mut();
        let next = made.states.len();
        all.state = *made.states.entry(all.known.clone()).or_insert(next);
        all
    }

    /// What comes out of a step, which is only done if nobody did it before
    fn done(&self, now: &Judged, body: usize, step: Step, make: impl FnOnce() -> Outcome) -> Arc<Outcome> {
        let key = (now.state, body, step);
        if let Some(known) = self.made.borrow().outcomes.get(&key) {
            return known.clone();
        }
        self.keep(key, Arc::new(make().settled()))
    }

    fn keep(&self, key: (usize, usize, Step), outcome: Arc<Outcome>) -> Arc<Outcome> {
        let made = &mut *self.made.borrow_mut();
        let faces: usize = outcome.drafts.iter().map(|draft| draft.faces.len()).sum();
        // What came out of a step that ran out of work isn't all.
        let is_all = key.2 != Step::Rims || self.left_for_rims.get() > 0;
        if is_all && made.faces + faces <= KEPT {
            made.faces += faces;
            made.outcomes.insert(key, outcome.clone());
        }
        outcome
    }

    /// The cuts of a solid that leave the least, up to `most` of them, each with what it was
    fn cuts(&self, now: &Judged, body: usize, starts: &[Start], most: usize) -> Vec<(Judged, String)> {
        let mut best: Vec<(Judged, String)> = Vec::new();
        self.each_cut(now, body, starts, &mut |next, what| {
            let place = best.iter().position(|other| next.rest.is_less(&other.0.rest)).unwrap_or(best.len());
            best.insert(place, (next, String::from(what)));
            best.truncate(most);
        });
        best
    }

    /// Takes the cut that is the smallest for what it frees, again and again, as long as one frees something that can be swept then. A flange comes off
    /// where it is joined, while the cut that leaves the least may go along the largest side of a solid.
    fn freed(&self, mut now: Judged) -> (Judged, Vec<String>) {
        let mut done = Vec::new();
        let mut given_up: Vec<String> = Vec::new();
        while done.len() < MOST {
            let is_open = |body: &usize| now.strain[*body].is_none() && !given_up.contains(&now.draft.bodies[*body].name);
            let Some(body) = (0..now.strain.len()).find(is_open) else { break };
            let mut best: Option<(f64, Judged, String)> = None;
            self.each_cut(&now, body, &self.starts, &mut |next, what| {
                let free = now.rest.stuck - next.rest.stuck;
                if free > 1e-6 * now.rest.stuck {
                    // Without a unit, so that it doesn't depend on the size
                    let size = (next.rest.area - now.rest.area) / free.powf(2.0 / 3.0);
                    if best.as_ref().is_none_or(|best| size < best.0 * (1.0 - 1e-6)) {
                        best = Some((size, next, String::from(what)));
                    }
                }
            });
            match best {
                Some((_, next, what)) => {
                    now = next;
                    done.push(what);
                }
                None => given_up.push(now.draft.bodies[body].name.clone()),
            }
        }
        (now, done)
    }

    /// Makes the cuts of a solid that help, or all that are possible if it can't be swept, since it may need several before that shows, and gives each to `take`
    /// with what it was.
    fn each_cut(&self, now: &Judged, body: usize, starts: &[Start], take: &mut dyn FnMut(Judged, &str)) {
        let is_own = starts.as_ptr() == self.starts.as_ptr();
        let tools = self.tools();
        let Some(first) = now.draft.bodies[body].shells.iter().flatten().next() else { return };
        let cutter = Cutter::new(&now.draft, body, &now.draft.faces[first.0].surface);
        // Threads share the tries of a lot, and what is kept only changes between them, in the order of the starts. So the result is the same for any number of threads.
        for (lot, starts) in starts.chunks(LOT).enumerate() {
            let chosen = crew::map(starts.len(), &|k| tools.chosen(now, &cutter, &starts[k]));
            let mut todo: Vec<(usize, Option<usize>, Chosen)> = Vec::new();
            let mut is_over = false;
            for (k, chosen) in chosen.into_iter().enumerate() {
                let Some(chosen) = chosen else { continue };
                if !self.may_spend(cutter.sides.len()) {
                    is_over = true;
                    break;
                }
                // Others are made for one step, but may be the same as before.
                let number = if is_own { Some(lot * LOT + k) } else { self.number_of(&starts[k]) };
                if number.is_none_or(|number| !self.made.borrow().failed.contains(&(now.known[body].clone(), number))) {
                    todo.push((k, number, chosen));
                }
            }
            let tried = {
                let made = self.made.borrow();
                let made: &Made = &made;
                crew::map(todo.len(), &|k| tools.tried(made, now, body, &starts[todo[k].0], todo[k].1, &todo[k].2))
            };
            // Each solid that nobody knows yet is judged once, as the first try has it.
            let mut asked: Vec<(&Weighed, usize, &Solid)> = Vec::new();
            let mut keys: BTreeSet<&Known> = BTreeSet::new();
            for weighed in tried.iter().filter_map(|tried| tried.weighed.as_ref()) {
                for (body, solid) in weighed.solids.iter().enumerate() {
                    let Some(solid) = solid else { continue };
                    if !self.known.borrow().contains_key(&solid.key) && keys.insert(&solid.key) {
                        asked.push((weighed, body, solid));
                    }
                }
            }
            let said = crew::map(asked.len(), &|k| tools.said(asked[k].0, asked[k].1, asked[k].2));
            self.known.borrow_mut().extend(asked.iter().map(|own| own.2.key.clone()).zip(said));

            for ((k, number, _), tried) in todo.iter().zip(tried) {
                let start = &starts[*k];
                match tried.met {
                    Some(Met::New(key, shape, meeting)) => {
                        self.made.borrow_mut().meetings.insert(key, (shape, meeting));
                    }
                    Some(Met::Kept(meeting)) => {
                        if let Tool::Surface(surface) = &start.tool {
                            self.check(0, &meeting, || Cutter::new(&now.draft, body, surface).meeting().ok());
                        }
                    }
                    None => {}
                }
                if let Some(number) = *number {
                    if tried.is_new {
                        self.keep((now.state, body, Step::Start(number)), tried.outcome.clone());
                    }
                    if tried.outcome.drafts.is_empty() {
                        self.made.borrow_mut().failed.insert((now.known[body].clone(), number));
                    }
                }
                let Some(next) = tried.weighed.map(|weighed| self.taken(weighed)) else { continue };
                // A cut from one side of a wall leaves lines there that its other side needs too.
                let next = if next.rest.volume > 0.0 && self.is_lined.get() { self.matched(&next, &now.known).map_or(next, |more| more.0) } else { next };
                if now.strain[body].is_some() && !(next.rest.is_less(&now.rest) && !next.is_worse(now)) {
                    continue;
                }
                take(next, &start.what);
            }
            if is_over {
                break;
            }
        }
    }

    /// The number of a start that isn't one of the search's own, or none if it isn't sure to be the same as another one
    fn number_of(&self, start: &Start) -> Option<usize> {
        let Tool::Surface(Surface::Basic(surface)) = &start.tool else { return None };
        let bits = |path: &Path| {
            let range = path.range();
            [0.0, 0.3, 0.7, 1.0].map(|part| path.point(range.low + part * (range.high - range.low)).map(f64::to_bits))
        };
        // Two numbers that differ are never written alike.
        let key = (format!("{:?}", surface), [&start.paths, &start.towards].map(|paths| paths.iter().map(bits).collect()));
        let made = &mut *self.made.borrow_mut();
        let next = self.starts.len() + made.others.len();
        Some(*made.others.entry(key).or_insert(next))
    }

    /// What a solid lacks, which is only asked once for each
    fn wanted(&self, now: &Judged, body: usize) -> Vec<Wanted> {
        let numbers = Numbers::of(&now.draft, body);
        let shape = numbers.shape(&now.draft);
        let known = self.made.borrow().lacking.get(&now.known[body]).cloned();
        if let Some((_, lists)) = known.filter(|known| known.0 == shape) {
            let kept = lists.iter().map(|wanted| wanted.renumbered(&|edge| numbers.edges[edge], &|face| numbers.faces[face])).collect();
            self.check(1, &kept, || self.asked(now, body));
            return kept;
        }
        let Some(lists) = self.asked(now, body) else { return Vec::new() };
        let own = lists.iter().map(|wanted| wanted.renumbered(&|edge| place_in(&numbers.edges, edge), &|face| place_in(&numbers.faces, face))).collect();
        self.made.borrow_mut().lacking.insert(now.known[body].clone(), (shape, own));
        lists
    }

    fn asked(&self, now: &Judged, body: usize) -> Option<Vec<Wanted>> {
        let finished = now.draft.clone().finish().ok()?;
        let edge = |edge: Id<Edge>| finished.edges[edge.index()];
        let face = |face: Id<Face>| finished.faces.iter().position(|own| *own == Some(face.index())).expect("each face of the model is one of the draft");
        let line = |line: Line| Drawn { edge: edge(line.edge), faces: line.faces.into_iter().map(face).collect(), places: line.places };
        Some((self.lacking)(&finished.model, Id::new(body)).into_iter().map(|list| match list {
            Lack::Vertices(list) => Wanted::Vertices(list.into_iter().map(|(own, at)| (edge(own), at)).collect()),
            Lack::Lines(list) => Wanted::Lines(list.into_iter().map(line).collect()),
        }).collect())
    }

    /// In a test, whether what was kept is what comes out now
    fn check<T: Debug>(&self, kind: usize, kept: &T, make: impl FnOnce() -> Option<T>) {
        let Some(checks) = self.checks else { return };
        let (kept, now) = (format!("{:?}", Some(kept)), format!("{:?}", make()));
        assert!(kept == now, "what was kept is {}, and now it is {}", kept, now);
        let mut counts = checks.get();
        counts[kind] += 1;
        checks.set(counts);
    }

    /// Vertices at places on edges, for a solid that lacks them. Those that it had may be on edges that are parted by now.
    fn with_vertices(&self, draft: &Draft, places: &[(usize, Vector)]) -> Option<Draft> {
        let mut draft = draft.clone();
        let mut parts: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for &(edge, at) in places {
            // An edge that closes without a vertex begins at the first one.
            let is_new = !parts.contains_key(&edge);
            let start = if is_new { let t = draft.edges[edge].path.project(at).t; split_ring(&mut draft, edge, t, None).ok() } else { None };
            let own = parts.entry(edge).or_insert_with(|| vec![edge]);
            let vertex = match start {
                Some(vertex) => vertex,
                None => {
                    let on = own.iter().map(|&part| (part, draft.edges[part].path.project(at)));
                    let (part, on) = on.min_by(|a, b| a.1.distance.total_cmp(&b.1.distance))?;
                    // Two faces may lack the same vertex on the edge between them.
                    if draft.edges[part].ends.iter().any(|&end| distance(draft.vertices[end].point, on.point) <= 2.0 * self.tolerance) {
                        continue;
                    }
                    let (new, vertex) = split_edge(&mut draft, part, on.t, None).ok()?;
                    own.push(new);
                    vertex
                }
            };
            draft.vertices[vertex].name = format!("{}a vertex, on {}", ACROSS, draft.edges[edge].name);
        }
        Some(draft)
    }

    /// One solid with the vertices that it lacks, if it can be swept with them. Its neighbours get them too, and of several choices the one is taken
    /// that leaves the most of them as they can be swept.
    fn completed(&self, now: &Judged, body: usize) -> Option<Judged> {
        // Vertices alone come first, since they leave the faces as they are.
        let (vertices, lines): (Vec<Wanted>, Vec<Wanted>) = self.wanted(now, body).into_iter().partition(|wanted| matches!(wanted, Wanted::Vertices(_)));
        let mut best: Option<Judged> = None;
        // In the end, what can be swept, but not well, is better than what can't.
        let mut poor: Option<Judged> = None;
        for first in vertices.into_iter().take(TRIES).chain(lines.into_iter().take(TRIES)) {
            let mut places = Some(first);
            let mut state = now.draft.clone();
            let mut known = now.known.clone();
            for _ in 0..LOTS {
                let Some(own) = places.take() else { break };
                if !self.may_spend(now.draft.bodies[body].shells.iter().map(Vec::len).sum()) {
                    return best.or(poor);
                }
                let made = match &own {
                    Wanted::Vertices(own) => self.with_vertices(&state, own),
                    Wanted::Lines(own) => {
                        let mut draft = state.clone();
                        draw_lines(&mut draft, own, self.tolerance).map(|_| draft)
                    }
                };
                let Some(next) = made.and_then(|draft| self.judged(draft)) else { break };
                match next.strain[body] {
                    Some(strain) if strain <= 1.0 => {
                        if next.rest.stuck < now.rest.stuck {
                            return Some(next);
                        }
                        if best.as_ref().is_none_or(|best| next.rest.stuck < best.rest.stuck) {
                            best = Some(next);
                        }
                        break;
                    }
                    // Outlines of both ends that aren't across from each other make the layers lean, until each end has those of the other.
                    _ => {}
                }
                // Lines that end within a face divide nothing, and would be asked for again.
                places = if next.known == known { None } else { self.wanted(&next, body).into_iter().next() };
                if places.is_none() && now.strain[body].is_none() && next.strain[body].is_some() {
                    if !self.may_lean.get() {
                        self.has_leaning.set(true);
                    } else if poor.as_ref().is_none_or(|poor| next.rest.is_less(&poor.rest)) {
                        poor = Some(next.clone());
                    }
                }
                known = next.known;
                state = next.draft;
            }
        }
        best.or(poor)
    }

    /// Solids that can't be swept only because a vertex has none across from it get these, and so do those beside them, which lack them then. What was cut across a wall from one side
    /// ends in such vertices.
    fn matched(&self, now: &Judged, others: &[Known]) -> Option<(Judged, String)> {
        let mut best: Option<Judged> = None;
        for body in 0..now.strain.len() {
            let from = best.as_ref().unwrap_or(now);
            if from.strain[body].is_some_and(|strain| strain <= 1.0) || others.contains(&from.known[body]) || self.hopeless.borrow().contains(&from.known[body]) {
                continue;
            }
            let Some(mut next) = self.completed(from, body) else {
                if self.left.get() > 0 {
                    self.hopeless.borrow_mut().insert(from.known[body].clone());
                }
                continue;
            };
            for _ in 0..REACH {
                let Some(beside) = (0..next.strain.len()).find(|&other| next.strain[other].is_none() && from.strain[other].is_some()) else { break };
                match self.completed(&next, beside) {
                    Some(more) => next = more,
                    None => break,
                }
            }
            let is_enough = next.rest.stuck < from.rest.stuck || from.strain[body].is_some() && next.rest.stuck <= from.rest.stuck;
            if next.rest.is_less(&from.rest) && is_enough {
                best = Some(next);
            }
        }
        let best = best?;
        let count = |list: &[String]| list.iter().filter(|name| name.starts_with(ACROSS)).count();
        let names = |own: &Judged| (own.draft.vertices.iter().map(|vertex| vertex.name.clone()).collect::<Vec<_>>(), own.draft.edges.iter().map(|edge| edge.name.clone()).collect::<Vec<_>>());
        let [old, new] = [now, &best].map(|own| names(own)).map(|(vertices, edges)| [count(&vertices), count(&edges)]);
        let what = match [new[0].saturating_sub(old[0]), new[1].saturating_sub(old[1])] {
            [vertices, 0] => format!("{} vertices across from others", vertices),
            [_, lines] => format!("{} lines across from others", lines),
        };
        Some((best, what))
    }

    /// Solids that can be swept once a round end or a tip is a face of its own
    fn rimmed(&self, now: &Judged) -> Option<(Judged, String)> {
        let mut best: Option<Judged> = None;
        for body in 0..now.strain.len() {
            let from = best.as_ref().unwrap_or(now);
            let started = from.strain.len();
            if from.strain[body].is_some() {
                continue;
            }
            let faces: usize = from.draft.bodies[body].shells.iter().map(Vec::len).sum();
            let may_try = || {
                self.left_for_rims.set(self.left_for_rims.get().saturating_sub(faces));
                self.left_for_rims.get() > 0
            };
            let made = self.done(from, body, Step::Rims, || Outcome { drafts: rimmed(&from.draft, body, &may_try), has_led: false });
            let ways = made.drafts.iter().filter_map(|draft| self.judged(draft.clone()));
            if let Some(next) = ways.filter(|next| next.strain[body].is_some()).reduce(|best, next| if next.rest.is_less(&best.rest) { next } else { best }) {
                best = Some(next);
            }
        }
        let best = best?;
        let count = best.draft.edges.len() - now.draft.edges.len();
        Some((best, format!("{} edges around round ends", count)))
    }

    /// Solids that can't be swept, but have three sides at each corner, get a block at each of these. The lines of the blocks are led through those beside them.
    fn blocked(&self, now: &Judged) -> Option<(Judged, String)> {
        let mut best: Option<Judged> = None;
        let mut count = 0;
        for body in 0..now.strain.len() {
            let from = best.as_ref().unwrap_or(now);
            let started = from.strain.len();
            if from.strain[body].is_some() || !self.may_spend(from.draft.bodies[body].shells.iter().map(Vec::len).sum()) {
                continue;
            }
            let made = self.done(from, body, Step::Blocks, || Outcome { drafts: blocked(&from.draft, body, self.tolerance).into_iter().collect(), has_led: false });
            let Some(mut next) = made.drafts.first().and_then(|draft| self.judged(draft.clone())) else { continue };
            for _ in 0..REACH {
                // The pieces of those beside it that are cut have the last numbers.
                let is_lost = |next: &Judged, other: usize| next.strain[other].is_none() && (other >= started || from.strain[other].is_some());
                let Some(beside) = (0..next.strain.len()).find(|&other| is_lost(&next, other)) else { break };
                let Some(more) = self.completed(&next, beside).or_else(|| self.along_lines(&next, beside)).or_else(|| {
                    let made = blocked(&next.draft, beside, self.tolerance).and_then(|draft| self.judged(draft));
                    made.filter(|more| more.strain[beside].is_some())
                }) else { break };
                next = more;
            }
            if next.rest.is_less(&from.rest) {
                count += 1;
                best = Some(next);
            }
        }
        Some((best?, format!("{} solids in blocks at their corners", count)))
    }

    /// A solid cut through a line across one of its sides, which leaves the least of it that can't be swept. What is left may need another cut or lines of its own.
    fn along_lines(&self, now: &Judged, body: usize) -> Option<Judged> {
        let mut best: Option<Judged> = None;
        for plane in along_lines(&now.draft, body, self.tolerance) {
            let mut draft = now.draft.clone();
            if !self.may_spend(draft.bodies[body].shells.iter().map(Vec::len).sum()) || cut(&mut draft, body, &Cut::through(plane)).is_err() {
                continue;
            }
            if let Some(next) = self.judged(draft).filter(|next| best.as_ref().is_none_or(|best| next.rest.is_less(&best.rest))) {
                best = Some(next);
            }
        }
        best
    }

    /// All solids cut by planes that go all the way through them, whether that alone helps or not
    fn parted(&self, start: &Judged, planes: &[Surface]) -> Option<Judged> {
        let mut draft = start.draft.clone();
        for plane in planes {
            for body in 0..draft.bodies.len() {
                if (self.is_mine)(&draft.bodies[body].name) && self.may_spend(draft.bodies[body].shells.iter().map(Vec::len).sum()) {
                    let mut next = draft.clone();
                    if cut(&mut next, body, &Cut::through(plane.clone())).is_ok() {
                        draft = next;
                    }
                }
            }
        }
        self.judged(draft)
    }

    /// A solid with a core along something that is turned on it, if that leaves less to do. With `is_whole` that has to be all of it.
    fn cored(&self, now: &Judged, body: usize, is_whole: bool, may_be_thin: bool) -> Option<(Judged, String)> {
        if now.strain[body].is_some() {
            return None;
        }
        // A wall has nearly all of its surface on its two sides.
        let (_, volume, area, _) = &now.known[body];
        let wall = Some(2.0 * f64::from_bits(*volume) / f64::from_bits(*area)).filter(|_| !may_be_thin);
        let made = self.done(now, body, Step::Cores { is_whole, may_be_thin }, || Outcome { drafts: cored(&now.draft, body, self.tolerance, is_whole, wall), has_led: false });
        let ways = made.drafts.iter().filter_map(|draft| self.judged(draft.clone())).filter(|next| next.rest.stuck < now.rest.stuck);
        let best = ways.reduce(|best, next| if next.rest.is_less(&best.rest) { next } else { best })?;
        Some((best, String::from("a core along an axis")))
    }

    /// A solid whose edges all close or go around an axis, cut through that
    fn halved(&self, now: &Judged, body: usize, planes: &mut Vec<Start>) -> Option<(Judged, String)> {
        let sides: Vec<(usize, bool)> = now.draft.bodies[body].shells.iter().flatten().copied().collect();
        let cutter = Cutter::new(&now.draft, body, &now.draft.faces[sides.first()?.0].surface);
        let own = halves(&now.draft, &sides, &cutter);
        let found = self.cuts(now, body, &own, 1).pop()?;
        planes.extend(own.into_iter().filter(|start| start.what == found.1));
        Some(found)
    }

    /// The first solid that needs a cut and may get one. One comes after the other, since a cut hardly matters to those beside it.
    fn open(now: &Judged, given_up: &[String]) -> Option<usize> {
        (0..now.strain.len()).find(|&body| now.strain[body].is_none_or(|strain| strain > 1.0) && !given_up.contains(&now.draft.bodies[body].name))
    }

    /// A solid cut into layers along each direction in which that helps, with what was done. The one that leaves the least to do comes first.
    fn layers(&self, now: &Judged, body: usize, tolerance: f64) -> Vec<(Judged, String)> {
        let mut found: Vec<(Judged, String)> = Vec::new();
        for (number, way) in directions(&now.draft, body).into_iter().take(WAYS).enumerate() {
            // Lines that end at a sloped side are led on to it, as beside a countersunk hole. Beside a lug on a round shell that spoils the sides, so both are tried.
            let mut best: Option<Judged> = None;
            for leads_on in [true, false] {
                let made = self.done(now, body, Step::Layers(number, leads_on), || {
                    let mut draft = now.draft.clone();
                    let mut lead = if leads_on { Lead::Always } else { Lead::Never };
                    let is_done = layers(&mut draft, body, way, tolerance, &mut lead).is_ok();
                    Outcome { drafts: is_done.then_some(draft).into_iter().collect(), has_led: lead == Lead::Did }
                });
                let next = made.drafts.first().and_then(|draft| self.judged(draft.clone()));
                if let Some(next) = next.filter(|next| next.rest.is_less(best.as_ref().map_or(&now.rest, |best| &best.rest))) {
                    best = Some(next);
                }
                if !made.has_led {
                    break;
                }
            }
            if let Some(best) = best {
                let place = found.iter().position(|other| best.rest.is_less(&other.0.rest)).unwrap_or(found.len());
                found.insert(place, (best, format!("in layers square to {:.6} {:.6} {:.6}", way[0], way[1], way[2])));
            }
        }
        found
    }

    /// Cuts what can't be swept into layers, each solid along the direction that leaves the least to do, as long as that helps.
    fn layered(&self, mut now: Judged, mut done: Vec<String>, tolerance: f64) -> (Judged, Vec<String>) {
        let mut given_up: Vec<String> = Vec::new();
        while done.len() < MOST {
            let is_open = |body: &usize| now.strain[*body].is_none() && !given_up.contains(&now.draft.bodies[*body].name);
            let Some(body) = (0..now.strain.len()).find(is_open) else { break };
            match self.layers(&now, body, tolerance).into_iter().next() {
                Some((next, what)) => {
                    now = next;
                    done.push(what);
                }
                None => given_up.push(now.draft.bodies[body].name.clone()),
            }
        }
        (now, done)
    }

    /// Takes the best cut again and again until nothing is left to do, or nothing helps. A ring that no cut helps may be halved as a last resort,
    /// and is then swept around, whatever its section looks like. What turns around an axis on which it has material may get a core.
    fn go_on(&self, mut now: Judged, mut done: Vec<String>, starts: &[Start], at_last: bool) -> (Judged, Vec<String>) {
        // Solids whose elements will be shaped badly, and no cut helps
        let mut given_up: Vec<String> = Vec::new();
        let mut planes: Vec<Start> = Vec::new();
        while done.len() < MOST {
            let Some(body) = Search::open(&now, &given_up) else { break };
            // Those beside a halved ring have the ends of its halves on their faces, so what halved it comes first.
            let beside = self.cuts(&now, body, &planes, 1).pop().filter(|next| next.0.rest.stuck < now.rest.stuck);
            let next = beside.or_else(|| self.cuts(&now, body, starts, 1).pop());
            match next.or_else(|| if at_last && now.strain[body].is_none() { self.halved(&now, body, &mut planes) } else { None }) {
                Some((next, what)) => {
                    now = next;
                    done.push(what);
                }
                None => match self.matched(&now, &[]).or_else(|| if now.strain[body].is_none() { self.rimmed(&now).or_else(|| self.blocked(&now)) } else { None }).or_else(|| if at_last { self.cored(&now, body, false, true) } else { None }) {
                    Some((next, what)) => {
                        now = next;
                        done.push(what);
                    }
                    None if now.strain[body].is_none() => break,
                    None => given_up.push(now.draft.bodies[body].name.clone()),
                },
            }
        }
        if now.rest.stuck == 0.0 && !self.ends.borrow().iter().any(|end| end.0.has_same_pieces(&now)) {
            self.ends.borrow_mut().push((now.clone(), done.clone()));
        }
        (now, done)
    }

    /// Of an end of the search and the others, the one whose elements are shaped best. The strain is only a guide: where it is high, nodes that slide along faces and edges may mend one end and not the other.
    fn measured(&self, now: Judged, done: Vec<String>) -> (Judged, Vec<String>) {
        let mut others = self.ends.take();
        others.retain(|end| !end.0.has_same_pieces(&now));
        others.sort_by(|one, other| (one.0.rest.volume, one.0.rest.area).partial_cmp(&(other.0.rest.volume, other.0.rest.area)).expect("volumes are numbers"));
        others.truncate(OTHERS);
        if others.is_empty() {
            return (now, done);
        }
        let mut ends = vec![(now, done)];
        ends.extend(others);
        let (is_mine, together) = (self.is_mine, self.together);
        let models = crew::map(ends.len(), &|k| {
            let mut draft = ends[k].0.draft.clone();
            draft.bodies.retain(|body| is_mine(&body.name));
            let model = draft.exact().finish().ok()?.model;
            let count = (together.count)(&model);
            Some((model, count))
        });
        // The first one stays unless another one is better, so there is nothing to choose without it.
        let count = models[0].as_ref().map_or(f64::INFINITY, |own| own.1);
        let mut best = 0;
        if count <= MESHED {
            let worst = crew::map(ends.len(), &|k| models[k].as_ref().filter(|own| own.1 <= MANY * count).and_then(|own| (together.worst)(&own.0)));
            for k in 1..ends.len() {
                if worst[k].is_some_and(|own| worst[best].is_none_or(|worst| own > worst + BETTER)) {
                    best = k;
                }
            }
        }
        ends.swap_remove(best)
    }

    /// Looks for cuts of some solids, first with lines across from others after each cut. If elements are shaped badly in the end, or something is left, the cuts alone may do better.
    fn run(&self, draft: &Draft, bodies: &[usize], is_partly: bool) -> Result<(Rest, Judged, Vec<String>), Fault> {
        let most = self.left.get();
        self.is_lined.set(true);
        let (before, now, done) = self.pass(draft, bodies, is_partly)?;
        self.is_lined.set(false);
        if now.rest.volume == 0.0 {
            return Ok((before, now, done));
        }
        self.left.set(most);
        let (_, other, cuts) = self.pass(draft, bodies, is_partly)?;
        Ok(if is_better(&now, &other, is_partly) { (before, now, done) } else { (before, other, cuts) })
    }

    /// Layers of all solids, and whatever cuts they need then. `pass` only goes on from layers where they leave less to do than the best cuts, and these may be a dead end.
    fn from_layers(&self, draft: &Draft) -> Result<(Judged, Vec<String>), Fault> {
        let most = self.left.get();
        let (now, done) = self.layered(self.first(draft)?, Vec::new(), self.tolerance);
        self.left.set(most);
        Ok(self.go_on(now, done, &self.starts, true))
    }

    /// Cores along everything that is turned, one after the other
    fn with_cores(&self, start: &Judged) -> Option<(Judged, String)> {
        let mut now = self.cored(start, Search::open(start, &[])?, false, false)?;
        while let Some(next) = Search::open(&now.0, &[]).and_then(|body| self.cored(&now.0, body, false, false)) {
            now = (next.0, format!("{} and {}", now.1, next.1));
        }
        Some(now)
    }

    /// Takes some of the work that is left. If nothing is left then, the search has to end.
    fn may_spend(&self, work: usize) -> bool {
        self.left.set(self.left.get().saturating_sub(work));
        self.is_short.set(self.is_short.get() || self.left.get() == 0);
        self.left.get() > 0
    }

    /// Whether all solids can be swept, but not past the faces between them in one way
    fn is_unfit(&self, end: &Judged) -> bool {
        end.rest.stuck == 0.0 && end.draft.clone().finish().is_ok_and(|finished| !(self.together.fits)(&finished.model))
    }

    /// About how many elements the solids and their pieces get if they can be swept
    fn count(&self, end: &Judged) -> f64 {
        if let Some(own) = self.counted.borrow().iter().find(|own| own.0 == end.known) {
            return own.1;
        }
        let mut draft = end.draft.clone();
        draft.bodies.retain(|body| (self.is_mine)(&body.name));
        let count = draft.finish().map_or(f64::INFINITY, |finished| (self.together.count)(&finished.model));
        self.counted.borrow_mut().push((end.known.clone(), count));
        count
    }

    /// The solids as they are. All tries of a search are measured roughly, and what comes out exactly.
    fn first(&self, draft: &Draft) -> Result<Judged, Fault> {
        let judged = self.judged(Draft { rough: Some(Vec::new()), ..draft.clone() });
        judged.ok_or_else(|| Fault::new(NO_CUTS, Subject::Request, String::from("the model isn't closed")))
    }

    /// Looks for cuts of some solids in all ways that there are. Gives what was left before, and the best end with its cuts.
    fn pass(&self, draft: &Draft, bodies: &[usize], is_partly: bool) -> Result<(Rest, Judged, Vec<String>), Fault> {
        let most = self.left.get();
        let first = || self.first(draft);
        let mut start = first()?;
        let before = start.rest;
        let mut has_all: Vec<String> = Vec::new();
        // Nothing has to be cut if vertices are enough.
        let is_done = |next: &(Judged, String)| next.0.rest.volume == 0.0;
        // Everything that turns as a whole gets a core first, unless one cut does the same and its pieces lean far less than the core and the halves around it.
        let worst = |end: &Judged| end.strain.iter().flatten().copied().fold(0.0, f64::max);
        let has_core = || {
            let body = Search::open(&start, &[])?;
            let next = self.cored(&start, body, true, false).filter(is_done)?;
            let is_better = |one: &(Judged, String)| is_done(one) && worst(&one.0) < GAIN * worst(&next.0);
            (!self.cuts(&start, body, &self.starts, TRIES).iter().any(is_better)).then_some(next)
        };
        if let Some((next, what)) = self.matched(&start, &[]).filter(is_done).or_else(|| self.rimmed(&start).filter(is_done)).or_else(has_core) {
            start = next;
            has_all.push(what);
        }
        let is_better = |one: &Judged, other: &Judged| is_better(one, other, is_partly);
        // Where everything can be swept, each piece more makes the elements less regular. So more of them have to be worth it.
        let is_worth = |one: &Judged, other: &Judged| {
            let [own, others] = [one, other].map(|end| if end.rest.stuck == 0.0 { end.rest.volume } else { f64::INFINITY });
            match one.strain.len().cmp(&other.strain.len()) {
                _ if own.max(others) == f64::INFINITY => is_better(one, other),
                Ordering::Less => own * GAIN <= others || self.count(other) > MANY * self.count(one),
                Ordering::Equal => is_better(one, other),
                Ordering::Greater => own <= others * GAIN && self.count(one) <= MANY * self.count(other),
            }
        };
        let open = Search::open(&start, &[]);
        let faces: usize = open.map_or(0, |body| start.draft.bodies[body].shells.iter().map(Vec::len).sum());
        let mut best: Option<(Judged, Vec<String>)> = None;
        if faces * self.starts.len() * LONG > most {
            best = Some(self.layered(first()?, Vec::new(), self.tolerance)).filter(|end| end.0.rest.volume == 0.0);
        }
        let choices = open.filter(|_| best.is_none()).map_or(Vec::new(), |body| self.cuts(&start, body, &self.starts, TRIES));
        for (next, what) in choices {
            let end = self.go_on(next, vec![what], &self.starts, false);
            if best.as_ref().is_none_or(|best| is_worth(&end.0, &best.0)) {
                best = Some(end);
            }
            if best.as_ref().is_some_and(|best| best.0.rest.volume == 0.0) {
                break;
            }
        }
        if best.as_ref().is_some_and(|best| best.0.rest.stuck > 0.0) {
            // The first cut may already be the wrong one. Small cuts that free something go wrong less often.
            let rest = self.left.replace(most);
            let (now, done) = self.freed(first()?);
            if !done.is_empty() {
                let end = self.go_on(now, done, &self.starts, false);
                if best.as_ref().is_some_and(|best| is_worth(&end.0, &best.0)) && !self.is_unfit(&end.0) {
                    best = Some(end);
                }
            }
            self.left.set(rest);
        }
        if best.as_ref().is_none_or(|best| best.0.rest.volume > 0.0) {
            // Cores along everything that is turned, if nothing is left then. Other cuts come first, since a pin on a plate needs only one, and elements around holes are more regular without halves.
            let rest = self.left.replace(most);
            best = self.with_cores(&start).filter(is_done).map(|(next, what)| (next, vec![what])).or(best);
            self.left.set(rest);
        }
        let (mut now, mut done) = best.unwrap_or((start, has_all));
        if now.rest.volume > 0.0 {
            // Layers of the whole or of what is left, with more cuts if they need them
            let whole = self.layered(first()?, Vec::new(), self.tolerance);
            let rest = now.rest;
            let parts = self.layered(now, done, self.tolerance);
            let (one, other) = if is_worth(&whole.0, &parts.0) { (whole, parts) } else { (parts, whole) };
            self.left.set(most);
            (now, done) = if one.0.rest.stuck > 0.0 && one.0.rest.is_less(&rest) { self.go_on(one.0, one.1, &self.starts, false) } else { one };
            if now.rest.stuck > 0.0 && is_better(&other.0, &now) {
                (now, done) = other;
            }
        }
        // Features that cross are parted first, and then the pieces are cut like the whole was.
        let mut planes: Vec<Start> = Vec::new();
        let parted = |start: Judged, cuts: Vec<String>, planes: &[Start], at_last: bool| {
            self.left.set(most);
            let (apart, cuts) = self.go_on(start, cuts, planes, false);
            let (apart, cuts) = self.layered(apart, cuts, self.tolerance);
            self.go_on(apart, cuts, &self.starts, at_last)
        };
        if now.rest.stuck > 0.0 {
            planes.extend(bodies.iter().flat_map(|&body| between(draft, body)).map(|(surface, what)| Start::along(surface, Vec::new(), what)));
            if !planes.is_empty() {
                let end = parted(first()?, Vec::new(), &planes, false);
                if is_better(&end.0, &now) {
                    (now, done) = end;
                }
            }
        }
        if now.rest.stuck > 0.0 {
            // The layers that leave the least to do aren't always those that can be gone on from.
            let start = first()?;
            let stuck = start.strain.iter().position(|strain| strain.is_none());
            self.left.set(most);
            for (next, what) in stuck.map_or(Vec::new(), |body| self.layers(&start, body, self.tolerance)).into_iter().skip(1) {
                let (next, cuts) = self.layered(next, vec![what], self.tolerance);
                let end = self.go_on(next, cuts, &self.starts, false);
                if is_better(&end.0, &now) {
                    (now, done) = end;
                }
                if now.rest.stuck == 0.0 {
                    break;
                }
            }
        }
        if now.rest.stuck > 0.0 {
            self.left.set(most);
            (now, done) = self.go_on(now, done, &self.starts, true);
        }
        // A round corner may have been swept with a layer around it, whose elements are narrow. Blocks may do better there, whatever the strain is.
        let is_swept = now.rest.stuck == 0.0;
        let corners: Vec<Surface> = bodies.iter().flat_map(|&body| beside_corners(draft, body, self.tolerance, is_swept)).collect();
        if !corners.is_empty() && corners.len() <= PLANES {
            self.has_corners.set(is_swept);
            self.left.set(most);
            if let Some(apart) = self.parted(&first()?, &corners) {
                let end = self.go_on(apart, vec![format!("in {} planes beside corners", corners.len())], &self.starts, true);
                if now.rest.stuck > 0.0 && is_better(&end.0, &now) {
                    (now, done) = end;
                }
            }
        }
        if now.rest.stuck > 0.0 {
            let roundings: Vec<Start> = bodies.iter().flat_map(|&body| beside_roundings(draft, body)).collect();
            if !roundings.is_empty() {
                self.left.set(most);
                let end = self.go_on(now.clone(), done.clone(), &roundings, true);
                if is_better(&end.0, &now) {
                    (now, done) = end;
                }
            }
        }
        if now.rest.stuck > 0.0 {
            // What turns around an axis comes out first, and then the rest is cut.
            let start = first()?;
            let body = start.strain.iter().position(|strain| strain.is_none());
            if let Some((next, what)) = body.and_then(|body| self.cored(&start, body, false, true)) {
                self.left.set(most);
                let end = self.go_on(next.clone(), vec![what.clone()], &self.starts, true);
                if is_better(&end.0, &now) {
                    (now, done) = end;
                }
                if now.rest.stuck > 0.0 && !planes.is_empty() {
                    let end = parted(next, vec![what], &planes, true);
                    if is_better(&end.0, &now) {
                        (now, done) = end;
                    }
                }
            }
        }
        Ok((before, now, done))
    }
}

/// Of two ends of a search, one where all can be swept is better than one that leaves a small piece. Where what is left may be filled otherwise, that only holds if none of its elements will
/// be shaped much worse than is good without a doubt.
fn is_better(one: &Judged, other: &Judged, is_partly: bool) -> bool {
    let [is_whole, others] = [one, other].map(|end| end.rest.stuck == 0.0 && (!is_partly || end.strain.iter().flatten().all(|&strain| strain <= DOUBTFUL)));
    if is_whole == others { one.rest.is_less(&other.rest) } else { is_whole }
}

/// Cuts solids until each one can be swept, by one step of the work, and says what it did. Solids whose names begin with that of one of `bodies` are
/// its pieces. What can be swept already stays as it is.
pub fn decompose(work: &mut Work, bodies: &[usize], judge: Judge) -> Result<Vec<String>, Fault> {
    cut_corners(work, bodies, &[judge], &|_, _| Vec::new(), WORK, false)
}

/// The same, also with vertices that solids lack, and with a limit of its own for the work, usually `WORK`. Each of `judges` takes more solids than the one before, and only has a say if that one leaves some.
/// With `is_partly` it goes as far as it can, with the cuts that leave the least that can't be swept, and does nothing if they let hardly anything be swept that couldn't be before.
pub fn cut_corners(work: &mut Work, bodies: &[usize], judges: &[Judge], lacking: Lacking, most: usize, is_partly: bool) -> Result<Vec<String>, Fault> {
    cut_all(work, bodies, judges, lacking, ANY, most, is_partly, None)
}

/// The same, with a word on all solids together: whether they can be meshed as each of them alone can, and with how many elements. If not, or with far more of them than others need, other cuts are looked for.
pub fn cut_corners_to_fit(work: &mut Work, bodies: &[usize], judges: &[Judge], lacking: Lacking, together: Together, most: usize, is_partly: bool) -> Result<Vec<String>, Fault> {
    cut_all(work, bodies, judges, lacking, together, most, is_partly, None)
}

/// The same for tests. Whatever the search has kept is worked out again where it is taken, and it is a panic if that isn't the same. Also gives how often a surface's
/// way through a solid was taken so, and what a solid lacks.
pub fn cut_corners_twice(work: &mut Work, bodies: &[usize], judges: &[Judge], lacking: Lacking) -> (Result<Vec<String>, Fault>, [usize; 2]) {
    let checks = Cell::new([0; 2]);
    let done = cut_all(work, bodies, judges, lacking, ANY, WORK, false, Some(&checks));
    (done, checks.get())
}

/// Bodies by their names, in groups where each one has a face in common with another one of its group
fn groups(draft: &Draft, bodies: &[usize]) -> Vec<Vec<String>> {
    let faces = |body: usize| draft.bodies[body].shells.iter().flatten().map(|side| side.0);
    let mut left: BTreeSet<usize> = bodies.iter().copied().collect();
    let mut groups = Vec::new();
    while let Some(first) = left.pop_first() {
        let (mut group, mut known) = (vec![first], faces(first).collect::<BTreeSet<usize>>());
        while let Some(next) = left.iter().copied().find(|&body| faces(body).any(|face| known.contains(&face))) {
            left.remove(&next);
            group.push(next);
            known.extend(faces(next));
        }
        groups.push(group.into_iter().map(|body| draft.bodies[body].name.clone()).collect());
    }
    groups
}

/// Solids that share no face don't matter to each other, so each group of them has a search of its own, with as much work as if it were alone.
fn cut_all(work: &mut Work, bodies: &[usize], judges: &[Judge], lacking: Lacking, together: Together, most: usize, is_partly: bool, checks: Option<&Cell<[usize; 2]>>) -> Result<Vec<String>, Fault> {
    let mut done = Vec::new();
    for group in groups(&work.model().draft(), bodies) {
        let all = &work.model().topology().bodies;
        let own: Vec<usize> = all.ids().filter(|&body| group.contains(&all[body].name)).map(Id::index).collect();
        done.extend(cut_group(work, &own, judges, lacking, together, most, is_partly, checks)?);
    }
    Ok(done)
}

fn cut_group(work: &mut Work, bodies: &[usize], judges: &[Judge], lacking: Lacking, together: Together, most: usize, is_partly: bool, checks: Option<&Cell<[usize; 2]>>) -> Result<Vec<String>, Fault> {
    let judge = *judges.last().expect("someone has to judge");
    let is_simple = |work: &Work, judge: Judge| bodies.iter().all(|&body| judge(work.model(), Id::new(body)).is_ok_and(|strain| strain <= 1.0));
    // Only the first judge is asked here. Another one may be content with steps on a side that are gone once its faces are one.
    if is_simple(work, judges[0]) {
        return Ok(Vec::new());
    }
    // Files often have edges on surfaces and vertices on curves that go straight on there. Nothing is across from them.
    // What an earlier search has put across from others has to stay. Other solids stay as they are altogether, since what is left of them after their own cuts may need each of its faces.
    let [low, high] = work.model().bounds();
    let is_ours = |draft: &Draft, faces: &[usize]| {
        faces.iter().all(|face| bodies.iter().any(|&body| draft.bodies[body].shells.iter().flatten().any(|side| side.0 == *face)))
    };
    let is_undrawn = |draft: &Draft, faces: [usize; 2]| {
        if !is_ours(draft, &faces) {
            return false;
        }
        let [one, other] = faces.map(|face| draft.faces[face].loops.iter().flatten().map(|step| step.0).collect::<Vec<usize>>());
        !one.iter().any(|edge| other.contains(edge) && draft.edges[*edge].name.starts_with(ACROSS))
    };
    work.merge_faces_where(SAME * distance(low, high), &is_undrawn);
    let is_free = |draft: &Draft, edges: [usize; 2]| {
        let [one, other] = edges.map(|edge| draft.edges[edge].ends);
        is_ours(draft, &draft.faces_at(edges[0])) && !one.iter().any(|end| other.contains(end) && draft.vertices[*end].name.starts_with(ACROSS))
    };
    work.merge_edges_where(SMOOTH, &is_free);
    // Two arcs of one circle may be curves that are only near it, and turn more than that where they meet. Corners between straight edges stay.
    work.merge_edges_where(EVEN, &|draft, edges| is_free(draft, edges) && edges.iter().all(|&edge| !matches!(draft.edges[edge].path.curve(), Curve::Line { .. } | Curve::Straight(_))));
    if is_simple(work, judge) {
        return Ok(Vec::new());
    }
    let draft = work.model().draft();
    let names: Vec<String> = bodies.iter().map(|&body| draft.bodies[body].name.clone()).collect();
    let is_mine = |name: &str| names.iter().any(|own| name.strip_prefix(own.as_str()).is_some_and(|rest| rest.is_empty() || rest.starts_with('/')));
    let tolerance = tolerance_of(work.model());
    let mut search = Search { starts: starts(&draft, bodies), is_mine: &is_mine, judge: judges[0], lacking, together, known: RefCell::default(), made: RefCell::default(), ends: RefCell::default(), counted: RefCell::default(), hopeless: RefCell::default(), is_lined: Cell::new(false), has_corners: Cell::new(false), may_lean: Cell::new(false), has_leaning: Cell::new(false), left: Cell::new(most), is_short: Cell::new(false), left_for_rims: Cell::new(most), tolerance, checks };
    let (mut before, mut now, mut done) = search.run(&draft, bodies, is_partly)?;
    // Pieces that don't fit each other are kept only for want of better ones.
    let mut unfit: Option<(Judged, Vec<String>)> = None;
    for (place, &judge) in judges.iter().enumerate() {
        if place > 0 {
            search = Search { judge, known: RefCell::default(), hopeless: RefCell::default(), left: Cell::new(most), left_for_rims: Cell::new(most), ..search };
            // First from where the last one ended, and then all over again
            if let Some(start) = search.judged(now.draft.clone()) {
                (now, done) = search.go_on(start, done, &search.starts, false);
            }
            search.left.set(most);
            if now.rest.stuck > 0.0 || search.is_unfit(&now) {
                let (own, end, cuts) = search.run(&draft, bodies, is_partly)?;
                before = own;
                if search.is_unfit(&now) || is_better(&end, &now, is_partly) {
                    (now, done) = (end, cuts);
                }
            }
        }
        if now.rest.stuck == 0.0 {
            if !search.is_unfit(&now) {
                break;
            }
            unfit.get_or_insert((now.clone(), done.clone()));
            (now, done) = (search.first(&draft)?, Vec::new());
        }
    }
    for is_lined in [true, false] {
        if now.rest.stuck > 0.0 && unfit.is_none() && !is_partly {
            search.is_lined.set(is_lined);
            search.left.set(most);
            let (end, cuts) = search.from_layers(&draft)?;
            if is_better(&end, &now, is_partly) {
                (now, done) = (end, cuts);
            }
        }
    }
    if now.rest.stuck > 0.0 && unfit.is_none() && !is_partly && search.has_leaning.get() {
        // Once more, with lines from others also where the elements lean much with them. The first judge is the one that knows best how they lean.
        search = Search { judge: judges[0], known: RefCell::default(), hopeless: RefCell::default(), may_lean: Cell::new(true), left: Cell::new(most), left_for_rims: Cell::new(most), ..search };
        let (_, end, cuts) = search.run(&draft, bodies, is_partly)?;
        if end.rest.stuck == 0.0 {
            (now, done) = (end, cuts);
        }
    }
    if now.rest.stuck > 0.0 {
        (now, done) = unfit.unwrap_or((now, done));
    }
    if now.rest.stuck == 0.0 && (now.rest.volume > 0.0 || search.has_corners.get()) {
        (now, done) = search.measured(now, done);
    }
    if now.rest.stuck > 0.0 && !is_partly {
        let body = now.strain.iter().position(|strain| strain.is_none()).expect("one can't be swept");
        let finished = now.draft.finish()?;
        let fault = judge(&finished.model, Id::new(body)).err().expect("it can't be swept");
        let why = if search.is_short.get() { " after as much work as one search may do" } else { "" };
        let detail = format!("{} cuts at inner corners leave a piece that can't be swept{}: {}", done.len(), why, fault.detail);
        return Err(Fault { reason: NO_CUTS, detail, ..fault });
    }
    if now.rest.stuck > (1.0 - WORTH) * before.stuck {
        done.clear();
    }
    if !done.is_empty() {
        let mut result = Some(now.draft.exact());
        work.apply("cut-corners", &mut |draft| {
            *draft = result.take().expect("it runs once");
            Ok(Deviation::default())
        })?;
    }
    Ok(done)
}
