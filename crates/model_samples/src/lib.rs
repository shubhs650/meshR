//! Models for tests of whatever changes them, built face by face, with or without gaps between the faces. Only tests use it.

mod changed;
mod frames;
mod sheets;
mod standing;
mod sweeps;
mod thin;
mod touching;
mod vessels;

pub use changed::changed;
pub use frames::{Bar, Expected, FrameSample, Shape, frames, hollow, i_beam, other_solids, pipe, rectangle, round, strip};
pub use sheets::{SheetSample, sheets};
pub use standing::{Standing, can, flat, line, moved, standing, tube_beam, wall};
pub use sweeps::{Bend, SweepSample, flat_bar, head, head_solid, no_sweeps, rounded_box, sweeps};
pub use thin::{ThinSample, thick_solids, thin_solids};
pub use touching::{Touching, alone, bar, boxed, halved_bar, hollowed, holed, together, touching, whole_ball, plugged};
pub use vessels::{Flange, Neck, flange, head_with_neck, head_with_skirt, shell_with_neck};

use std::f64::consts::{FRAC_PI_2, TAU};

use fault::Subject;
use geom_api::{BodyKind, Geometry};
use geom_api::vector::{Vector, add, cross, distance, dot, scale, sub, unit};
use geom_model::{Draft, DraftBody, DraftEdge, DraftFace, DraftVertex, Model};
use geom_shape::{Basic, Crossing, Curve, Free, Kind, Path, Place, SplineCurve, SplineSurface, Surface, Swept};
use prep::Work;

pub type Step = (usize, bool);

pub const X: Vector = [1.0, 0.0, 0.0];
pub const Y: Vector = [0.0, 1.0, 0.0];
pub const Z: Vector = [0.0, 0.0, 1.0];

/// Builds a draft. The same line or arc asked for twice is one edge, unless `gap` is set: then each face has its own edges and vertices, which
/// are up to that far from where they should be.
#[derive(Clone, Default)]
pub struct Maker {
    pub draft: Draft,
    pub gap: f64,
    seed: u64,
    /// The edges and vertices before these belong to other faces.
    own: [usize; 2],
}

/// The place of a cylinder or a circle around a way, with the angle 0 towards another way
pub fn place(origin: Vector, z: Vector, x: Vector) -> Place {
    Place::along(origin, z, x).expect("these aren't parallel")
}

pub fn cylinder(origin: Vector, z: Vector, radius: f64) -> Surface {
    let x = if z[0].abs() < 0.9 { X } else { Y };
    Surface::Basic(Basic { place: place(origin, z, x), kind: Kind::Cylinder { radius } })
}

/// Along the x axis from 0 to 2.2, but nothing of it is between 1 and 1.04: the guide has a corner there, and it is a way off the line.
pub fn jumping(is_forward: bool) -> Path {
    let mut guide = vec![[0.0, 0.1, 0.0], [1.0, 0.1, 0.0], [2.0, 0.5, 0.0]];
    if !is_forward {
        guide.reverse();
    }
    let guide = Curve::Spline(SplineCurve::through(&guide).expect("three points"));
    let range = guide.range();
    Path::new(Curve::Crossing(Box::new(Crossing::new([plane([0.0; 3], [0.0, 1.0, 0.0]), plane([0.0; 3], [0.0, 0.0, 1.0])], guide, range))), range, false)
}

/// A sphere whose poles are on an axis. An importer keeps them away from edges as well.
pub fn ball(centre: Vector, axis: Vector, radius: f64) -> Surface {
    let x = if axis[0].abs() < 0.9 { X } else { Y };
    Surface::Basic(Basic { place: place(centre, axis, x), kind: Kind::Sphere { radius } })
}

pub fn plane(origin: Vector, z: Vector) -> Surface {
    let x = if z[0].abs() < 0.9 { X } else { Y };
    Surface::Basic(Basic { place: place(origin, z, x), kind: Kind::Plane })
}

impl Maker {
    pub fn with_gaps(gap: f64, seed: u64) -> Maker {
        Maker { gap, seed: seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1, ..Maker::default() }
    }

    fn random(&mut self) -> f64 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        (self.seed >> 11) as f64 / (1u64 << 52) as f64 - 1.0
    }

    pub fn vertex(&mut self, at: Vector) -> usize {
        let near = 1e-9_f64.max(2.0 * self.gap);
        let first = if self.gap > 0.0 { self.own[1] } else { 0 };
        if let Some(found) = (first..self.draft.vertices.len()).find(|&vertex| distance(self.draft.vertices[vertex].point, at) < near) {
            return found;
        }
        let point = self.astray(at);
        self.draft.vertices.push(DraftVertex { name: format!("v{}", self.draft.vertices.len()), point, from: Vec::new() });
        self.draft.vertices.len() - 1
    }

    /// Up to half of the gap away along each axis, so that the whole is within the gap
    fn astray(&mut self, at: Vector) -> Vector {
        if self.gap > 0.0 { add(at, [0; 3].map(|_| self.gap * self.random() / 2.0)) } else { at }
    }

    pub fn edge(&mut self, ends: [usize; 2], path: Path) -> Step {
        let middle = |path: &Path| path.at((path.range().low + path.range().high) / 2.0).point;
        let first = if self.gap > 0.0 { self.own[0] } else { 0 };
        for (number, edge) in self.draft.edges.iter().enumerate().skip(first) {
            let is_same = edge.ends == ends || edge.ends == [ends[1], ends[0]];
            if is_same && distance(middle(&edge.path), middle(&path)) < 1e-9_f64.max(2.0 * self.gap) {
                let is_forward = if ends[0] == ends[1] {
                    let at = edge.path.project(path.point(path.range().low)).t;
                    dot(edge.path.at(at).first, path.at(path.range().low).first) > 0.0
                } else {
                    edge.ends == ends
                };
                return (number, is_forward);
            }
        }
        let name = format!("e{}", self.draft.edges.len());
        let range = path.range();
        let off = [(range.low, ends[0]), (range.high, ends[1])].map(|(t, end)| distance(path.point(t), self.draft.vertices[end].point));
        self.draft.edges.push(DraftEdge { name, ends, path, off: off[0].max(off[1]), from: Vec::new(), length: None });
        (self.draft.edges.len() - 1, true)
    }

    pub fn line(&mut self, a: Vector, b: Vector) -> Step {
        let ends = [self.vertex(a), self.vertex(b)];
        let [start, end] = ends.map(|end| self.draft.vertices[end].point);
        self.edge(ends, Path::new(Curve::Line { start, direction: sub(end, start) }, [0.0, 1.0], false))
    }

    /// Around a way by the right hand, from one point to another
    pub fn arc(&mut self, centre: Vector, z: Vector, a: Vector, b: Vector) -> Step {
        let ends = [self.vertex(a), self.vertex(b)];
        let own = place(centre, z, sub(a, centre));
        let [x, y, _] = own.local(b);
        let turn = y.atan2(x).rem_euclid(TAU);
        let radius = distance(a, centre);
        self.edge(ends, Path::new(Curve::Ellipse { place: own, radii: [radius; 2] }, [0.0, turn], false))
    }

    /// A quarter of an ellipse whose axes lead from its centre to its ends
    pub fn oval(&mut self, centre: Vector, a: Vector, b: Vector) -> Step {
        let ends = [self.vertex(a), self.vertex(b)];
        self.edge(ends, Path::new(oval(centre, a, b), [0.0, FRAC_PI_2], false))
    }

    /// The outline of what a curve leaves when it moves along z, seen with the way of the curve across z towards the eye
    pub fn strip(&mut self, curve: Curve, range: [f64; 2], height: f64) -> Vec<Step> {
        let mut along = |by: Vector| {
            let path = Path::new(curve.moved(&Place::at(by), 1.0), range, false);
            let ends = range.map(|t| self.vertex(path.point(t)));
            self.edge(ends, path)
        };
        let [low, high] = [along([0.0; 3]), along([0.0, 0.0, height])];
        let [a, b] = range.map(|t| curve.at(t).point);
        let [start, end] = [a, b].map(|at| self.line(at, add(at, [0.0, 0.0, height])));
        vec![low, end, (high.0, !high.1), (start.0, !start.1)]
    }

    /// A face with one Bézier surface, whose control points are `points[i][j]` along u and v
    pub fn patch(&mut self, name: &str, points: &[Vec<Vector>]) -> usize {
        let across = |j: usize| points.iter().map(|line| line[j]).collect::<Vec<Vector>>();
        let back = |points: Vec<Vector>| points.into_iter().rev().collect();
        let [end, high] = [points.len() - 1, points[0].len() - 1];
        self.part_of_patch(name, points, &[across(0), points[end].clone(), back(across(high)), back(points[0].clone())])
    }

    /// The same with another outline, by the control points of its sides
    pub fn part_of_patch(&mut self, name: &str, points: &[Vec<Vector>], sides: &[Vec<Vector>]) -> usize {
        let knots = |count: usize| [vec![0.0; count], vec![1.0; count]].concat();
        let steps = sides.iter().map(|side| {
            let curve = SplineCurve::new(side.len() - 1, knots(side.len()), side, None).expect("a curve");
            let ends = [side[0], side[side.len() - 1]].map(|point| self.vertex(point));
            self.edge(ends, Path::new(Curve::Spline(curve), [0.0, 1.0], false))
        });
        let steps: Vec<Step> = steps.collect();
        let (long, wide) = (points.len(), points[0].len());
        let spline = SplineSurface::new([long - 1, wide - 1], [knots(long), knots(wide)], points, None).expect("a surface");
        self.face(name, Surface::Free(Box::new(Free::new(spline, [false; 2]))), vec![steps])
    }

    /// Around a way by the right hand
    pub fn circle(&mut self, centre: Vector, z: Vector, radius: f64) -> Step {
        self.circle_from(centre, z, if z[0].abs() < 0.9 { X } else { Y }, radius)
    }

    /// The same, from where another way leads
    pub fn circle_from(&mut self, centre: Vector, z: Vector, x: Vector, radius: f64) -> Step {
        let own = place(self.astray(centre), z, x);
        let start = own.point([radius, 0.0, 0.0]);
        let ends = [self.vertex(start); 2];
        self.edge(ends, Path::new(Curve::Ellipse { place: own, radii: [radius; 2] }, [0.0, TAU], true))
    }

    /// Adds a face, whose loops keep it on their left as seen with the surface's normal towards the eye.
    pub fn face(&mut self, name: &str, surface: Surface, loops: Vec<Vec<Step>>) -> usize {
        let number = self.draft.faces.len();
        self.draft.faces.push(DraftFace {
            name: String::from(name), source: Subject::Face(number as u32), label: String::from(name), surface, loops, inner: Vec::new(),
            from: Vec::new(), known: None,
        });
        self.own = [self.draft.edges.len(), self.draft.vertices.len()];
        number
    }

    /// A flat face with a polygon as its outline, counterclockwise as seen from outside, and other loops in it
    pub fn flat(&mut self, name: &str, corners: &[Vector], others: Vec<Vec<Step>>) -> usize {
        // Twice the area, as a vector
        let normal = (1..corners.len() - 1).fold([0.0; 3], |sum, k| {
            add(sum, cross(sub(corners[k], corners[0]), sub(corners[k + 1], corners[0])))
        });
        let mut loops = vec![(0..corners.len()).map(|k| self.line(corners[k], corners[(k + 1) % corners.len()])).collect::<Vec<Step>>()];
        loops.extend(others);
        self.face(name, plane(corners[0], unit(normal).expect("it has an area")), loops)
    }

    /// Makes one body of all faces since the last one. The normals of those in `inwards` point into it.
    pub fn body(&mut self, name: &str, kind: BodyKind, inwards: &[usize]) {
        let first = self.draft.bodies.iter().flat_map(|body| body.shells.iter().flatten()).map(|side| side.0 + 1).max().unwrap_or(0);
        let faces = (first..self.draft.faces.len()).map(|face| (face, !inwards.contains(&face))).collect();
        self.draft.bodies.push(DraftBody { name: String::from(name), kind, shells: vec![faces], edges: Vec::new(), from: Vec::new() });
    }

    /// Makes a wire of edges, which faces may have as well.
    pub fn wire(&mut self, name: &str, edges: &[Step]) {
        let edges = edges.iter().map(|step| step.0).collect();
        self.draft.bodies.push(DraftBody { name: String::from(name), kind: BodyKind::Wire, shells: Vec::new(), edges, from: Vec::new() });
    }

    /// The six faces of a box, which are below, above, and then around it from the one at the lowest y
    pub fn block(&mut self, [a, b, c]: Vector, holes: [Vec<Vec<Step>>; 2]) -> Vec<usize> {
        let [below, above] = holes;
        let mut faces = vec![
            self.flat("below", &[[0.0, 0.0, 0.0], [0.0, b, 0.0], [a, b, 0.0], [a, 0.0, 0.0]], below),
            self.flat("above", &[[0.0, 0.0, c], [a, 0.0, c], [a, b, c], [0.0, b, c]], above),
        ];
        let around = [[0.0, 0.0], [a, 0.0], [a, b], [0.0, b]];
        for k in 0..4 {
            let ([x, y], [p, q]) = (around[k], around[(k + 1) % 4]);
            faces.push(self.flat(&format!("side {}", k), &[[x, y, 0.0], [p, q, 0.0], [p, q, c], [x, y, c]], Vec::new()));
        }
        faces
    }
}

fn oval(centre: Vector, a: Vector, b: Vector) -> Curve {
    let (x, y) = (sub(a, centre), sub(b, centre));
    Curve::Ellipse { place: place(centre, cross(x, y), x), radii: [distance(a, centre), distance(b, centre)] }
}

/// The steps of a loop the other way around
pub fn reversed(steps: &[Step]) -> Vec<Step> {
    steps.iter().rev().map(|&(edge, is_forward)| (edge, !is_forward)).collect()
}

pub fn scaled(way: Vector, by: f64) -> Vector {
    scale(way, by)
}

/// One side of a prism's outline, from its corner to the next one
#[derive(Clone, Copy, Debug)]
pub enum Side {
    Straight(Vector),
    /// Around a centre by the right hand, or against it
    Around(Vector, Vector, bool),
    /// A quarter of an ellipse around a centre, by the right hand
    Oval(Vector, Vector),
}

impl Side {
    fn start(&self) -> Vector {
        match self {
            Side::Straight(start) | Side::Around(start, _, _) | Side::Oval(start, _) => *start,
        }
    }
}

impl Maker {
    /// A prism over an outline in the plane of x and y, counterclockwise as seen from above. The faces are below, above, and then one for each
    /// side.
    pub fn prism(&mut self, outline: &[Side], height: f64) -> Vec<usize> {
        self.prism_between(outline, [0.0, height])
    }

    /// The same between two heights
    pub fn prism_between(&mut self, outline: &[Side], heights: [f64; 2]) -> Vec<usize> {
        let [base, up] = heights.map(|height| [0.0, 0.0, height]);
        let count = outline.len();
        let ring = |maker: &mut Maker, by: Vector| {
            (0..count).map(|k| {
                let [a, b] = [outline[k].start(), outline[(k + 1) % count].start()].map(|at| add(at, by));
                match outline[k] {
                    Side::Straight(_) => maker.line(a, b),
                    Side::Oval(_, centre) => maker.oval(add(centre, by), a, b),
                    Side::Around(_, centre, true) => maker.arc(add(centre, by), Z, a, b),
                    Side::Around(_, centre, false) => {
                        let (edge, is_forward) = maker.arc(add(centre, by), Z, b, a);
                        (edge, !is_forward)
                    }
                }
            }).collect::<Vec<Step>>()
        };
        let low = ring(self, base);
        let mut faces = vec![self.face("below", plane(base, scale(Z, -1.0)), vec![reversed(&low)])];
        let high = ring(self, up);
        faces.push(self.face("above", plane(up, Z), vec![high]));
        for k in 0..count {
            let (a, b) = (outline[k].start(), outline[(k + 1) % count].start());
            let [low, high] = [base, up].map(|by| match outline[k] {
                Side::Straight(_) => self.line(add(a, by), add(b, by)),
                Side::Oval(_, centre) => self.oval(add(centre, by), add(a, by), add(b, by)),
                Side::Around(_, centre, true) => self.arc(add(centre, by), Z, add(a, by), add(b, by)),
                Side::Around(_, centre, false) => {
                    let (edge, is_forward) = self.arc(add(centre, by), Z, add(b, by), add(a, by));
                    (edge, !is_forward)
                }
            });
            let posts = [self.line(add(b, base), add(b, up)), self.line(add(a, base), add(a, up))];
            let mut loops = vec![low, posts[0], (high.0, !high.1), (posts[1].0, !posts[1].1)];
            let surface = match outline[k] {
                Side::Straight(_) => plane(a, unit(cross(sub(b, a), Z)).expect("it has a length")),
                Side::Oval(_, centre) => {
                    let swept = Swept::new(oval(centre, a, b), Z, [0.0, FRAC_PI_2], false).expect("it has a direction");
                    Surface::Swept(Box::new(swept))
                }
                Side::Around(_, centre, is_out) => {
                    // The normal of a cylinder points away from its axis, which is into the solid at a hollow side.
                    if !is_out {
                        loops = reversed(&loops);
                    }
                    cylinder(centre, Z, distance(a, centre))
                }
            };
            faces.push(self.face(&format!("side {}", k), surface, vec![loops]));
        }
        faces
    }

    /// A solid that turns around z. The profile has the radius and the height of each corner, from below to above, with no corner on the
    /// axis. Where it has a radius, the corner is rounded with that. The faces are below, above, and then those around.
    pub fn turned(&mut self, profile: &[(f64, f64)]) -> Vec<usize> {
        let count = profile.len();
        let at = |z: f64| [0.0, 0.0, z];
        let (low, high) = (profile[0], profile[count - 1]);
        let below = self.circle(at(low.1), Z, low.0);
        let mut faces = vec![self.face("below", plane(at(low.1), scale(Z, -1.0)), vec![reversed(&[below])])];
        let above = self.circle(at(high.1), Z, high.0);
        faces.push(self.face("above", plane(at(high.1), Z), vec![vec![above]]));
        for k in 0..count - 1 {
            let ((a, y), (b, z)) = (profile[k], profile[k + 1]);
            let rings = [self.circle(at(y), Z, a), self.circle(at(z), Z, b)];
            let around = vec![vec![rings[0]], reversed(&[rings[1]])];
            let (surface, loops) = if y == z {
                // A step outwards looks down, and one inwards up.
                (plane(at(y), if b > a { scale(Z, -1.0) } else { Z }), if b > a { vec![reversed(&[rings[1]]), vec![rings[0]]] } else { vec![vec![rings[0]], reversed(&[rings[1]])] })
            } else if a == b {
                (cylinder(at(y), Z, a), around)
            } else {
                (Surface::Basic(Basic { place: Place::at(at(y)), kind: Kind::Cone { radius: a, slope: (b - a) / (z - y) } }), around)
            };
            faces.push(self.face(&format!("ring {}", k), surface, loops));
        }
        faces
    }
}

/// Starts work on what was built.
pub fn work(maker: Maker) -> Work {
    let finished = maker.draft.clone().finish().unwrap_or_else(|fault| panic!("a sample can't be finished: {}", fault));
    Work::new(finished.model, finished.open)
}

/// Of all bodies together
pub fn volume(model: &Model) -> f64 {
    model.topology().bodies.ids().map(|body| model.volume(body).value).sum()
}

/// Faces, edges and vertices
pub fn counts(model: &Model) -> [usize; 3] {
    let all = model.topology();
    [all.faces.len(), all.edges.len(), all.vertices.len()]
}

pub fn is_close(what: &str, value: f64, truth: f64) {
    assert!((value - truth).abs() <= 1e-9 * truth.abs(), "{}: {} in place of {}", what, value, truth);
}

/// Checks that a model knows how far its vertices are from its curves, and its curves from its surfaces.
pub fn fits(what: &str, model: &Model) {
    let all = model.topology();
    for edge in all.edges.ids() {
        let Some(ends) = all.edges[edge].ends else { continue };
        let (range, gap) = (model.edge_range(edge), model.gap_of_edge(edge));
        for (end, t) in ends.into_iter().zip([range.low, range.high]) {
            let away = distance(all.vertices[end].point, model.on_edge(edge, t).point);
            assert!(away <= gap + 1e-12, "{}: {} ends {:.3e} away from its vertex, and says {:.3e}", what, all.edges[edge].name, away, gap);
        }
    }
    for face in all.faces.ids() {
        let gap = model.gap_of_face(face).0;
        for stretch in model.shape(face).trace.loops.iter().flatten() {
            let Some(edge) = stretch.edge else { continue };
            let range = model.edge_range(arena::Id::new(edge));
            for &(t, uv) in &stretch.samples {
                assert!(t >= range.low && t <= range.high, "{}: {} was measured with another path of its edges", what, all.faces[face].name);
                let away = distance(model.on_edge(arena::Id::new(edge), t).point, model.on_face(face, uv).point);
                assert!(away <= gap + 1e-9, "{}: the loops of {} are {:.3e} away from its edges, and it says {:.3e}", what, all.faces[face].name, away, gap);
            }
        }
    }
}

/// Checks the result of the last step, and that one step back everything is as it was.
pub fn check(what: &str, work: &mut Work, truth: f64, expected: [usize; 3], before: (f64, [usize; 3])) {
    let model = work.model();
    assert!(work.open().is_empty() && model.topology().faults().is_empty(), "{}: {:?}", what, work.open());
    fits(what, model);
    is_close(what, volume(model), truth);
    assert_eq!(counts(model), expected, "{}: faces, edges and vertices", what);
    let last = &work.changes()[work.changes().len() - 1];
    assert!(last.volume == [before.0, volume(model)], "{}: {}", what, last);
    assert!(work.undo(), "{}: there is a step", what);
    assert_eq!((volume(work.model()), counts(work.model())), before, "{}: after a step back", what);
}

pub fn state(work: &Work) -> (f64, [usize; 3]) {
    (volume(work.model()), counts(work.model()))
}
