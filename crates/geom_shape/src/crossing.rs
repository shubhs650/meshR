//! Curves that surfaces define: where two of them meet, and lines that are straight in the parameters of one

use geom_api::{CurvePoint, OnSurface, SurfacePoint};
use geom_api::vector::{Vector, add, cross, distance, dot, length, scale, sub, unit};

use crate::{Curve, Surface};

/// Where two surfaces meet. A guide that runs beside the place gives the parameter: the point at t is in the plane across the guide there.
#[derive(Clone, Debug)]
pub struct Crossing {
    surfaces: [Surface; 2],
    pub(crate) guide: Curve,
    pub range: [f64; 2],
    /// Places of the guide, from which those beside them are found quickly. Only B-spline surfaces need them.
    marks: Vec<Mark>,
}

/// A place of a guide, and what is nearest to it on both surfaces
#[derive(Clone, Copy, Debug)]
struct Mark {
    point: Vector,
    on: [OnSurface; 2],
}

/// How many pieces the marks make of a guide
const PIECES: usize = 32;

/// The vector whose products with three others are given
fn solved(rows: [Vector; 3], right: Vector) -> Option<Vector> {
    let [a, b, c] = rows;
    let size = dot(a, cross(b, c));
    let sum = add(add(scale(cross(b, c), right[0]), scale(cross(c, a), right[1])), scale(cross(a, b), right[2]));
    (size.abs() > 1e-9 * length(a) * length(b) * length(c)).then(|| scale(sum, 1.0 / size))
}

impl Crossing {
    pub fn new(surfaces: [Surface; 2], guide: Curve, range: [f64; 2]) -> Crossing {
        let is_slow = surfaces.iter().any(|surface| matches!(surface, Surface::Free(_)));
        let mark = |k: usize| {
            let point = guide.point(range[0] + (range[1] - range[0]) * k as f64 / PIECES as f64);
            Mark { point, on: surfaces.each_ref().map(|surface| surface.project(point)) }
        };
        let marks = if is_slow { (0..=PIECES).map(mark).collect() } else { Vec::new() };
        Crossing { surfaces, guide, range, marks }
    }

    /// The parameters on both surfaces of what is nearest to a point of the guide
    fn nearest(&self, t: f64, point: Vector) -> [[f64; 2]; 2] {
        let part = (t - self.range[0]) / (self.range[1] - self.range[0]);
        // A closed guide goes on beyond its range, and so may one that is asked a little too far.
        let Some(mark) = self.marks.get((part * PIECES as f64).round().max(0.0) as usize) else {
            return self.surfaces.each_ref().map(|surface| surface.project(point).uv);
        };
        [0, 1].map(|k| {
            // The distance to a surface changes by no more than the way, and by less where a guide runs beside it. What is farther may be on
            // another part of the surface, and is looked for on all of it.
            let close = mark.on[k].distance + 0.5 * distance(point, mark.point);
            self.surfaces[k].project_near(point, mark.on[k].uv, close).uv
        })
    }

    /// The point, and both surfaces' normals there. If the surfaces don't meet, it is some point that is off at least one of them.
    fn meet(&self, t: f64) -> (Vector, [Vector; 2]) {
        let on = self.guide.at(t);
        let way = unit(on.first).unwrap_or([0.0; 3]);
        let mut point = on.point;
        let mut uvs = self.nearest(t, point);
        let mut normals = [[0.0; 3]; 2];
        let mut last = f64::INFINITY;
        let size = length(on.first) * (self.range[1] - self.range[0]) + length(point);
        for _ in 0..40 {
            let mut gaps = [0.0; 2];
            for k in 0..2 {
                let near = self.surfaces[k].project_near(point, uvs[k], f64::INFINITY);
                uvs[k] = near.uv;
                normals[k] = self.surfaces[k].at(near.uv).normal;
                gaps[k] = dot(sub(near.point, point), normals[k]);
            }
            let Some(step) = solved([normals[0], normals[1], way], [gaps[0], gaps[1], dot(sub(on.point, point), way)]) else { break };
            let long = length(step);
            // It gets no better than rounding.
            if !(long > 0.0) || long >= last && long < 1e-9 * size {
                break;
            }
            point = add(point, step);
            last = long;
        }
        (point, normals)
    }

    fn first(&self, t: f64) -> (Vector, Vector) {
        let (point, normals) = self.meet(t);
        let on = self.guide.at(t);
        // The point keeps to the plane across the guide: (point - on.point) · on.first = 0, and that stays so.
        let right = dot(on.first, on.first) - dot(sub(point, on.point), on.second);
        (point, solved([normals[0], normals[1], on.first], [0.0, 0.0, right]).unwrap_or(on.first))
    }

    pub fn point(&self, t: f64) -> Vector {
        self.meet(t).0
    }

    pub fn at(&self, t: f64) -> CurvePoint {
        let (point, first) = self.first(t);
        let step = 1e-5 * (self.range[1] - self.range[0]);
        let second = scale(sub(self.first(t + step).1, self.first(t - step).1), 0.5 / step);
        CurvePoint { point, first, second }
    }

    /// Whether the surfaces meet all along it, up to a distance
    pub fn holds(&self, near: f64) -> bool {
        (0..=32).all(|k| {
            let (point, _) = self.meet(self.range[0] + (self.range[1] - self.range[0]) * k as f64 / 32.0);
            self.surfaces.iter().all(|surface| surface.project(point).distance <= near)
        })
    }
}

/// A line that is straight in the parameters of a surface, from 0 to 1
#[derive(Clone, Debug)]
pub struct Straight {
    pub surface: Surface,
    pub from: [f64; 2],
    pub to: [f64; 2],
}

impl Straight {
    pub fn uv(&self, t: f64) -> [f64; 2] {
        [0, 1].map(|k| self.from[k] + t * (self.to[k] - self.from[k]))
    }

    pub fn at(&self, t: f64) -> CurvePoint {
        let on = self.surface.at(self.uv(t));
        let [du, dv] = [0, 1].map(|k| self.to[k] - self.from[k]);
        let bends = add(add(scale(on.duu, du * du), scale(on.duv, 2.0 * du * dv)), scale(on.dvv, dv * dv));
        CurvePoint { point: on.point, first: add(scale(on.du, du), scale(on.dv, dv)), second: bends }
    }
}

/// The points of a surface that are nearest to those of a curve, with the curve's parameter
#[derive(Clone, Debug)]
pub struct Onto {
    pub curve: Curve,
    pub surface: Surface,
}

impl Onto {
    fn first(&self, t: f64) -> (Vector, Vector) {
        let from = self.curve.at(t);
        let on = self.surface.project(from.point);
        let at = self.surface.at(on.uv);
        let [u, v] = self.surface.moves(on.uv, &at, from.first, sub(from.point, on.point));
        let first = add(scale(at.du, u), scale(at.dv, v));
        (on.point, if first.iter().all(|part| part.is_finite()) { first } else { from.first })
    }

    pub fn point(&self, t: f64) -> Vector {
        self.surface.project(self.curve.point(t)).point
    }

    pub fn at(&self, t: f64) -> CurvePoint {
        let (point, first) = self.first(t);
        let [low, high] = self.curve.range();
        let step = 1e-5 * if (high - low).is_finite() { high - low } else { 1.0 };
        let second = scale(sub(self.first(t + step).1, self.first(t - step).1), 0.5 / step);
        CurvePoint { point, first, second }
    }
}

/// How u and v of the nearest point of a surface without an end change along a curve that moves by `first` and is `away` from that point: the
/// way there stays square to the surface.
pub(crate) fn speed(at: &SurfacePoint, first: Vector, away: Vector) -> [f64; 2] {
    let (e, f, g) = (dot(at.du, at.du) - dot(away, at.duu), dot(at.du, at.dv) - dot(away, at.duv), dot(at.dv, at.dv) - dot(away, at.dvv));
    let (p, q) = (dot(first, at.du), dot(first, at.dv));
    let size = e * g - f * f;
    [(g * p - f * q) / size, (e * q - f * p) / size]
}

/// The parameter at which the plane across a curve passes a point, near another parameter. The way there along the curve is up to twice as
/// long as the straight one, and so never goes around a circle.
pub fn across(curve: &Curve, near: f64, point: Vector) -> Option<f64> {
    let mut t = near;
    let start = curve.at(near).point;
    let far = 2.0 * distance(start, point);
    for _ in 0..60 {
        let at = curve.at(t);
        let gap = sub(at.point, point);
        let slope = dot(at.first, at.first) + dot(gap, at.second);
        if !(slope > 0.0) {
            return None;
        }
        let step = dot(gap, at.first) / slope;
        t -= step;
        if (t - near).abs() * length(at.first) > far {
            return None;
        }
        if step.abs() <= 1e-15 * (1.0 + t.abs()) {
            break;
        }
    }
    Some(t)
}

/// The point where a curve that goes on beyond its end meets a surface, near a parameter, and the parameter there
pub fn meets(curve: &Curve, surface: &Surface, near: f64, reach: f64) -> Option<(f64, Vector)> {
    let mut t = near;
    let start = curve.at(near).point;
    let size = reach + length(start);
    for _ in 0..60 {
        let at = curve.at(t);
        let on = surface.project(at.point);
        let normal = surface.at(on.uv).normal;
        let speed = dot(at.first, normal);
        let gap = dot(sub(on.point, at.point), normal);
        if speed.abs() < 1e-6 * length(at.first) {
            return None;
        }
        let step = gap / speed;
        if step.abs() * length(at.first) > reach {
            return None;
        }
        let next = t + step;
        let is_done = curve.at(next).point == at.point || (next - t).abs() <= 1e-15 * (1.0 + t.abs());
        t = next;
        if is_done {
            break;
        }
    }
    let point = curve.at(t).point;
    let is_there = surface.project(point).distance <= 1e-10 * size && distance(point, start) <= reach;
    is_there.then_some((t, point))
}

/// The point where three surfaces meet, near another one
pub fn corner(surfaces: [&Surface; 3], near: Vector, reach: f64) -> Option<Vector> {
    let mut point = near;
    let size = reach + length(near);
    for _ in 0..60 {
        let mut rows = [[0.0; 3]; 3];
        let mut gaps = [0.0; 3];
        for k in 0..3 {
            let on = surfaces[k].project(point);
            rows[k] = surfaces[k].at(on.uv).normal;
            gaps[k] = dot(sub(on.point, point), rows[k]);
        }
        let step = solved(rows, gaps)?;
        point = add(point, step);
        if distance(point, near) > reach {
            return None;
        }
        if length(step) <= 1e-15 * size {
            break;
        }
    }
    surfaces.iter().all(|surface| surface.project(point).distance <= 1e-10 * size).then_some(point)
}
