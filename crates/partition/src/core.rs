//! A cylinder around the axis of a solid that is turned, or of a part of it such as a round pit. What is within it is swept along the axis, and what is around it goes around the axis, whatever
//! its section looks like. `docs/algorithms/core.md` has the method.

use geom_api::vector::{Vector, add, cross, dot, length, scale, sub, unit};
use geom_model::Draft;
use geom_shape::{Basic, Curve, Kind, Path, Place, Surface};
use virtual_topo::Region;

use crate::Cut;
use crate::pieces::cut;
use crate::steps::sides;

/// The radius of the core, as a part of the smallest one that an end or anything else has around the axis
const CORE: f64 = 0.5;
/// The most that the piece around a pit is wider than it
const WIDE: f64 = 1.5;
/// Something else beside a pit has to be further from the axis than its edge by this factor.
const ROOM: f64 = 1.1;
/// How far a surface may be off one that turns around an axis: the sine of an angle
const OFF: f64 = 1e-6;
/// A face is looked at in a grid of this many places in each direction.
const GRID: usize = 8;
/// What turns around an axis is thin if its walls are less than this part of its radius. Layers through the walls need far fewer elements there than any around the axis.
const THIN: f64 = 0.2;
/// How many ways to cut a solid the search gets, each for another axis
const AXES: usize = 6;
/// How many directions of the plane that halves a ring are tried
const TURNS: usize = 24;

/// An axis around which something turns
struct Axis {
    at: Vector,
    way: Vector,
    /// What is this near is the same.
    near: f64,
}

impl Axis {
    /// The way from the axis to a point
    fn out(&self, point: Vector) -> Vector {
        let way = sub(point, self.at);
        sub(way, scale(self.way, dot(way, self.way)))
    }

    fn is_on(&self, point: Vector) -> bool {
        length(self.out(point)) <= self.near
    }

    fn is_along(&self, way: Vector) -> bool {
        length(cross(way, self.way)) <= OFF
    }

    /// The radius of an edge that goes around the axis
    fn radius(&self, path: &Path) -> Option<f64> {
        let (place, radius) = circle(path)?;
        (self.is_along(place.z) && self.is_on(place.origin)).then_some(radius)
    }

    /// Whether a face turns around the axis
    fn has(&self, draft: &Draft, face: usize) -> bool {
        let own = &draft.faces[face];
        match &own.surface {
            Surface::Basic(Basic { place, kind: Kind::Plane }) => self.is_along(place.z),
            Surface::Basic(Basic { place, kind: Kind::Sphere { .. } }) => self.is_on(place.origin),
            Surface::Basic(Basic { place, .. }) => self.is_along(place.z) && self.is_on(place.origin),
            surface => Region::new(draft, surface, &own.loops).places(GRID).into_iter().all(|point| {
                let out = self.out(point);
                let normal = surface.at(surface.project(point).uv).normal;
                dot(cross(self.way, out), normal).abs() <= OFF * length(out) * length(normal)
            }),
        }
    }

    fn cylinder(&self, radius: f64) -> Option<Surface> {
        let any = if self.way[0].abs() < 0.6 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
        Some(Surface::Basic(Basic { place: Place::along(self.at, self.way, unit(cross(any, self.way))?)?, kind: Kind::Cylinder { radius } }))
    }
}

/// The circle of which an edge is a part
fn circle(path: &Path) -> Option<(Place, f64)> {
    let range = path.range();
    let size = distance_along(path).max(range.high - range.low).min(length(sub(path.point(range.low), path.point(0.5 * (range.low + range.high)))));
    match path.plain(1e-6 * size)?.curve() {
        Curve::Ellipse { place, radii: [a, b] } if (a - b).abs() <= 1e-9 * a.abs() => Some((*place, *a)),
        _ => None,
    }
}

fn distance_along(path: &Path) -> f64 {
    path.points().windows(2).map(|pair| length(sub(pair[1], pair[0]))).sum()
}

/// How many times the axis goes through faces of a solid that turns around it. A face without a loop has two such places if it is a ball, and one with one loop has one.
fn poles(draft: &Draft, body: usize) -> usize {
    let count = |face: usize| match (draft.faces[face].loops.len(), &draft.faces[face].surface) {
        (0, Surface::Basic(Basic { kind: Kind::Torus { .. }, .. })) => 0,
        (0, _) => 2,
        (1, _) => 1,
        _ => 0,
    };
    sides(draft, body).into_iter().map(|side| count(side.0)).sum()
}

fn edges(draft: &Draft, body: usize) -> Vec<usize> {
    let mut edges: Vec<usize> = sides(draft, body).into_iter().flat_map(|side| draft.faces[side.0].loops.iter().flatten()).map(|step| step.0).collect();
    edges.sort_unstable();
    edges.dedup();
    edges
}

/// How close something comes to the axis: the edges and faces of a solid that don't turn around it, and all others
fn closest(draft: &Draft, body: usize, axis: &Axis) -> [f64; 2] {
    let mut least = [f64::INFINITY; 2];
    let mut offer = |turns: bool, far: f64| least[usize::from(turns)] = least[usize::from(turns)].min(far);
    for edge in edges(draft, body) {
        let path = &draft.edges[edge].path;
        match axis.radius(path) {
            Some(radius) => offer(true, radius),
            None => path.points().into_iter().for_each(|at| offer(false, length(axis.out(at)))),
        }
    }
    for (face, _) in sides(draft, body) {
        let own = &draft.faces[face];
        let turns = axis.has(draft, face);
        // The axis goes through those with one loop, and through a whole ball twice.
        if let (true, 0, Surface::Basic(Basic { kind: Kind::Sphere { radius }, .. })) = (turns, own.loops.len(), &own.surface) {
            offer(true, *radius);
        }
        if turns && own.loops.len() <= 1 {
            continue;
        }
        for at in Region::new(draft, &own.surface, &own.loops).places(GRID) {
            offer(turns, length(axis.out(at)));
        }
    }
    least
}

/// How far a solid goes from the axis
fn widest(draft: &Draft, body: usize, axis: &Axis) -> f64 {
    let on_edges = edges(draft, body).into_iter().flat_map(|edge| draft.edges[edge].path.points());
    let on_faces = sides(draft, body).into_iter().flat_map(|(face, _)| Region::new(draft, &draft.faces[face].surface, &draft.faces[face].loops).places(GRID));
    on_edges.chain(on_faces).map(|at| length(axis.out(at))).fold(0.0, f64::max)
}

/// A solid that turns around an axis, cut along a cylinder around it if it has material there, with halves of what is around that
fn turned(draft: &mut Draft, body: usize, axis: &Axis) -> Option<()> {
    let all = poles(draft, body);
    if all == 0 {
        return halved(draft, body, axis);
    }
    if all % 2 == 1 {
        return None;
    }
    let radius = CORE * closest(draft, body, axis)[1];
    let pieces = cut(draft, body, &Cut::through(axis.cylinder(radius)?)).ok()?;
    let around: Vec<usize> = pieces.into_iter().filter(|&piece| poles(draft, piece) == 0).collect();
    around.into_iter().try_for_each(|piece| halved(draft, piece, axis))
}

/// A ring cut into halves
fn halved(draft: &mut Draft, body: usize, axis: &Axis) -> Option<()> {
    let starts: Vec<Vector> = edges(draft, body).into_iter().filter_map(|edge| unit(axis.out(draft.vertices[draft.edges[edge].ends[0]].point))).collect();
    let Surface::Basic(Basic { place, .. }) = axis.cylinder(1.0)? else { return None };
    // No edge should begin on the plane.
    let normal = |turn: usize| {
        let (sin, cos) = (std::f64::consts::PI * turn as f64 / TURNS as f64).sin_cos();
        add(scale(place.x, cos), scale(cross(place.z, place.x), sin))
    };
    let clear = |normal: Vector| starts.iter().map(|&start| dot(start, normal).abs()).fold(1.0, f64::min);
    let normal = (0..TURNS).map(normal).reduce(|best, next| if clear(next) > clear(best) + 1e-9 { next } else { best })?;
    let plane = Surface::Basic(Basic { place: Place::along(axis.at, normal, axis.way)?, kind: Kind::Plane });
    cut(draft, body, &Cut::through(plane)).ok().map(|_| ())
}

/// The solid with cores along the axes of what is turned on it, for each axis where that can be done. A solid that turns around an axis but isn't there needs no core: it is a
/// ring, which can be halved if no other cut helps it. With `is_whole` only an axis around which all of the solid turns counts. If the thickness of its walls is given, what is thin
/// gets no core.
pub(crate) fn cored(draft: &Draft, body: usize, near: f64, is_whole: bool, wall: Option<f64>) -> Vec<Draft> {
    let mut axes: Vec<Axis> = Vec::new();
    for edge in edges(draft, body) {
        let Some((place, _)) = circle(&draft.edges[edge].path) else { continue };
        if !axes.iter().any(|axis| axis.is_along(place.z) && axis.is_on(place.origin)) {
            axes.push(Axis { at: place.origin, way: place.z, near });
        }
    }
    let is_thin = |radius: f64| wall.is_some_and(|wall| wall < THIN * radius);
    let one = |axis: Axis| {
        let mut draft = draft.clone();
        let [other, _] = closest(&draft, body, &axis);
        if other == f64::INFINITY {
            if poles(&draft, body) == 0 || is_thin(widest(&draft, body, &axis)) {
                return None;
            }
            return turned(&mut draft, body, &axis).map(|_| draft);
        }
        if is_whole {
            return None;
        }
        // The widest edge around the axis that has room around it
        let own = edges(&draft, body).into_iter().filter_map(|edge| axis.radius(&draft.edges[edge].path)).filter(|radius| radius * ROOM < other).fold(0.0, f64::max);
        let radius = (0.5 * (own + other)).min(WIDE * own);
        if own == 0.0 || is_thin(radius) {
            return None;
        }
        let pieces = cut(&mut draft, body, &Cut::through(axis.cylinder(radius)?)).ok()?;
        let within = pieces.into_iter().find(|&piece| closest(&draft, piece, &axis)[0] == f64::INFINITY)?;
        turned(&mut draft, within, &axis).map(|_| draft)
    };
    axes.into_iter().filter_map(one).take(AXES).collect()
}
