//! Straight ways on a face

use std::f64::consts::TAU;

use arena::Id;
use geom_api::vector::{Vector, add, cross, distance, dot, length, scale, sub, unit};
use geom_api::{Face, Geometry, OnSurface, Range};

/// Into how many pieces a way is cut where it is followed
pub const PIECES: usize = 8;

/// Where a way starts, at a loop
#[derive(Clone, Copy, Debug)]
pub struct Start {
    pub on: OnSurface,
    /// For each parameter, whether it has to grow or to fall on the way into the face, or None if the way leads mostly across it
    grows: [Option<bool>; 2],
}

/// A way leads along a parameter if the cosine of the angle between them is above this.
const ALONG: f64 = 0.7;

/// A ball seen from an axis that both loops of a face on it run around. The ball's own parameters may have a pole between the loops, and ways that are
/// straight in them bend around it.
#[derive(Clone, Copy, Debug)]
struct Ball {
    centre: Vector,
    radius: f64,
    /// Square to each other, with the axis last
    frame: [Vector; 3],
}

/// How far places may be off a ball, as a part of its radius
const ROUND: f64 = 1e-6;

impl Ball {
    /// `loops` are places along both of them, with the surface's normal.
    fn between(loops: &[Vec<(Vector, Vector)>]) -> Option<Ball> {
        let [one, other] = loops else { return None };
        let (from, to) = (one.first()?, other.first()?);
        let turn = sub(from.1, to.1);
        // Its sign says to which side the normal points.
        let radius = dot(sub(from.0, to.0), turn) / dot(turn, turn);
        let centre = sub(from.0, scale(from.1, radius));
        let is_on = |place: &(Vector, Vector)| distance(sub(place.0, scale(place.1, radius)), centre) < ROUND * radius.abs();
        if !radius.is_finite() || !one.iter().chain(other).all(is_on) {
            return None;
        }
        let middle = |places: &[(Vector, Vector)]| scale(places.iter().fold([0.0; 3], |sum, place| add(sum, place.0)), 1.0 / places.len() as f64);
        let axis = unit(sub(middle(other), middle(one)))?;
        let x = unit(sub(sub(from.0, centre), scale(axis, dot(sub(from.0, centre), axis))))?;
        let ball = Ball { centre, radius: radius.abs(), frame: [x, cross(axis, x), axis] };
        let goes_around = |places: &[(Vector, Vector)]| {
            let angles: Vec<f64> = places.iter().map(|place| ball.angles(place.0)[0]).collect();
            let turns: f64 = (0..angles.len()).map(|k| (angles[(k + 1) % angles.len()] - angles[k]) / TAU).map(|by| by - by.round()).sum();
            turns.abs() > 0.5
        };
        (goes_around(one) && goes_around(other)).then_some(ball)
    }

    /// Around the axis, and up from its equator
    fn angles(&self, point: Vector) -> [f64; 2] {
        let [x, y, z] = self.frame.map(|axis| dot(sub(point, self.centre), axis));
        [y.atan2(x), z.atan2(x.hypot(y))]
    }

    fn at(&self, from: Vector, to: Vector, part: f64) -> Vector {
        let (from, to) = (self.angles(from), self.angles(to));
        let around = (to[0] - from[0]) / TAU;
        let (angle, up) = (from[0] + part * TAU * (around - around.round()), from[1] + part * (to[1] - from[1]));
        let [x, y, z] = self.frame;
        let out = add(scale(x, angle.cos()), scale(y, angle.sin()));
        add(self.centre, scale(add(scale(out, up.cos()), scale(z, up.sin())), self.radius))
    }
}

/// Ways from one loop of a face to another, or between two sides of a loop. On a surface that closes, they are straight in its parameters, and so they are on a bent face with a side
/// that goes back, like a strip around half a pipe. On others they are straight in space, and then on the surface.
pub struct Way<'a> {
    geometry: &'a dyn Geometry,
    face: Id<Face>,
    ranges: [Range; 2],
    /// Whether the loops of the face run around the surface along u, and along v
    is_around: [bool; 2],
    ball: Option<Ball>,
    /// Whether ways are straight in space first
    is_direct: bool,
}

/// A side of a face goes back if its direction turns by more than this, as a cosine: 120 degrees. The middle between its ends is as near to one of them as to the other then.
const BACK: f64 = -0.5;

/// It goes straight on at a vertex if it turns by less than this there, as a cosine: 45 degrees.
const ON: f64 = 0.7;

/// How many steps along an edge tell whether it runs around
const STEPS: usize = 16;

impl<'a> Way<'a> {
    pub fn new(geometry: &'a dyn Geometry, face: Id<Face>) -> Way<'a> {
        let mut way = Way { geometry, face, ranges: geometry.face_range(face), is_around: [false; 2], ball: None, is_direct: false };
        if way.ranges.iter().all(|range| range.period.is_none()) {
            way.is_direct = !way.goes_back();
            return way;
        }
        // Whether some parameter grows along all loops
        let mut goes_along = [true; 2];
        let mut places = Vec::new();
        for ring in &geometry.topology().faces[face].loops {
            let mut own = Vec::new();
            let mut turns = [0.0; 2];
            let mut last: Option<[f64; 2]> = None;
            for step in &ring.edges {
                let range = geometry.edge_range(step.edge);
                for k in 0..=STEPS {
                    let part = if step.is_forward { k as f64 } else { (STEPS - k) as f64 } / STEPS as f64;
                    let on = way.on(geometry.on_edge(step.edge, range.low + part * (range.high - range.low)).point);
                    own.push((on.point, geometry.on_face(face, on.uv).normal));
                    let uv = on.uv;
                    let before = last.replace(uv).unwrap_or(uv);
                    for x in 0..2 {
                        let by = way.ranges[x].period.map_or(0.0, |period| (uv[x] - before[x]) / period);
                        turns[x] += by - by.round();
                    }
                }
            }
            for x in 0..2 {
                let is_around = turns[x].abs() > 0.5;
                way.is_around[x] |= is_around;
                goes_along[x] &= is_around;
            }
            places.push(own);
        }
        if goes_along == [false; 2] {
            way.ball = Ball::between(&places);
        }
        way
    }

    /// Whether the only loop of a bent face has a side whose direction turns so far that it goes back
    fn goes_back(&self) -> bool {
        let [ring] = &self.geometry.topology().faces[self.face].loops[..] else { return false };
        let mut goes_back = false;
        let mut normals: Vec<Vector> = Vec::new();
        // The directions since the last corner
        let mut ways: Vec<Vector> = Vec::new();
        for step in &ring.edges {
            let range = self.geometry.edge_range(step.edge);
            for k in 0..=STEPS {
                let part = if step.is_forward { k as f64 } else { (STEPS - k) as f64 } / STEPS as f64;
                let at = self.geometry.on_edge(step.edge, range.low + part * (range.high - range.low));
                let Some(way) = unit(if step.is_forward { at.first } else { scale(at.first, -1.0) }) else { continue };
                if k == 0 && ways.last().is_some_and(|last| dot(*last, way) < ON) {
                    ways.clear();
                }
                goes_back |= ways.iter().any(|other| dot(*other, way) < BACK);
                ways.push(way);
                normals.extend(unit(self.geometry.on_face(self.face, self.geometry.project_to_face(self.face, at.point).uv).normal));
            }
        }
        // On a flat face both kinds of ways are the same.
        goes_back && normals.iter().any(|normal| dot(*normal, normals[0]) < ON)
    }

    /// The nearest point of the surface. A parameter that is just below its range, by rounding, isn't taken for one a period above.
    pub fn on(&self, point: Vector) -> OnSurface {
        let mut on = self.geometry.project_to_face(self.face, point);
        for (x, range) in on.uv.iter_mut().zip(self.ranges) {
            if let Some(period) = range.period {
                if *x > range.high && *x - range.high > range.low + period - *x {
                    *x -= period;
                }
            }
        }
        on
    }

    /// `along` is the direction of the loop there, with the face on its left.
    pub fn start(&self, point: Vector, along: Vector) -> Start {
        let on = self.on(point);
        let at = self.geometry.on_face(self.face, on.uv);
        let inward = cross(at.normal, along);
        let grows = [(at.du, self.is_around[0]), (at.dv, self.is_around[1])].map(|(way, is_around)| {
            let cos = dot(way, inward) / (length(way) * length(inward));
            // Between loops that run around, no way has to.
            (!is_around && cos.abs() > ALONG).then_some(cos > 0.0)
        });
        Start { on, grows }
    }

    /// The place at a part of the way
    pub fn at(&self, start: &Start, to: &OnSurface, part: f64) -> (Vector, [f64; 2]) {
        let from = &start.on;
        if let Some(ball) = self.ball {
            let on = self.on(ball.at(from.point, to.point, part));
            return (on.point, on.uv);
        }
        if self.is_direct {
            let on = self.on(add(scale(from.point, 1.0 - part), scale(to.point, part)));
            return (on.point, on.uv);
        }
        let uv = [0, 1].map(|x| {
            let range = self.ranges[x];
            let step = to.uv[x] - from.uv[x];
            // On a face that goes all around, two ways lead there. The one into the face is meant, and otherwise the shorter one.
            let is_whole = |period: f64| range.high - range.low > 0.999_999 * period;
            let step = range.period.filter(|&period| is_whole(period)).map_or(step, |period| {
                let step = step - period * (step / period).round();
                match start.grows[x] {
                    Some(true) if step < 0.0 => step + period,
                    Some(false) if step > 0.0 => step - period,
                    _ => step,
                }
            });
            let at = from.uv[x] + part * step;
            range.period.map_or(at, |period| range.low + (at - range.low).rem_euclid(period))
        });
        (self.geometry.on_face(self.face, uv).point, uv)
    }

    /// The places after each piece, from the start to the end
    pub fn places(&self, from: &Start, to: &OnSurface) -> [Vector; PIECES + 1] {
        std::array::from_fn(|piece| match piece {
            0 => from.on.point,
            PIECES => to.point,
            _ => self.at(from, to, piece as f64 / PIECES as f64).0,
        })
    }

    pub fn length(&self, from: &Start, to: &OnSurface) -> f64 {
        self.places(from, to).windows(2).map(|pair| distance(pair[0], pair[1])).sum()
    }
}
