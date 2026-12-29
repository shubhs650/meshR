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

/// A ball seen from an axis that both loops of a face on it run around, or that the only loop runs around and along, as with half of the bottom of a round pit. The ball's own parameters may
/// have a pole in the face, and ways that are straight in them bend around it.
#[derive(Clone, Copy, Debug)]
struct Ball {
    centre: Vector,
    radius: f64,
    /// Square to each other, with the axis last
    frame: [Vector; 3],
    /// For a face that doesn't go around the axis, the angle in its middle
    middle: Option<f64>,
}

/// How far places may be off a ball, as a part of its radius
const ROUND: f64 = 1e-6;

impl Ball {
    /// `loops` are places along both of them, with the surface's normal.
    fn between(loops: &[Vec<(Vector, Vector)>]) -> Option<Ball> {
        let [one, other] = loops else { return None };
        let (centre, radius) = Ball::through(one.first()?, other.first()?, one.iter().chain(other))?;
        let from = one.first()?;
        let middle = |places: &[(Vector, Vector)]| scale(places.iter().fold([0.0; 3], |sum, place| add(sum, place.0)), 1.0 / places.len() as f64);
        let axis = unit(sub(middle(other), middle(one)))?;
        let x = unit(sub(sub(from.0, centre), scale(axis, dot(sub(from.0, centre), axis))))?;
        let ball = Ball { centre, radius, frame: [x, cross(axis, x), axis], middle: None };
        let goes_around = |places: &[(Vector, Vector)]| {
            let angles: Vec<f64> = places.iter().map(|place| ball.angles(place.0)[0]).collect();
            let turns: f64 = (0..angles.len()).map(|k| (angles[(k + 1) % angles.len()] - angles[k]) / TAU).map(|by| by - by.round()).sum();
            turns.abs() > 0.5
        };
        (goes_around(one) && goes_around(other)).then_some(ball)
    }

    /// The centre and the radius of the ball through two places, if the others are on it too
    fn through<'p>(from: &(Vector, Vector), to: &(Vector, Vector), mut others: impl Iterator<Item = &'p (Vector, Vector)>) -> Option<(Vector, f64)> {
        let turn = sub(from.1, to.1);
        // Its sign says to which side the normal points.
        let radius = dot(sub(from.0, to.0), turn) / dot(turn, turn);
        let centre = sub(from.0, scale(from.1, radius));
        let is_on = |place: &(Vector, Vector)| distance(sub(place.0, scale(place.1, radius)), centre) < ROUND * radius.abs();
        (radius.is_finite() && others.all(is_on)).then_some((centre, radius.abs()))
    }

    /// The same for a loop whose edges are parts of circles around one axis, or lead along it. `edges` has places on each of them, in the order of the loop.
    fn beside(edges: &[Vec<(Vector, Vector)>]) -> Option<Ball> {
        let all = || edges.iter().flatten();
        let from = all().next()?;
        let to = all().min_by(|a, b| dot(a.1, from.1).total_cmp(&dot(b.1, from.1)))?;
        let (centre, radius) = Ball::through(from, to, all())?;
        let near = 1e3 * ROUND * radius;
        edges.iter().find_map(|edge| {
            let [start, middle, end] = [0, edge.len() / 2, edge.len() - 1].map(|k| edge[k].0);
            let axis = unit(cross(sub(middle, start), sub(end, start)))?;
            let x = unit(sub(sub(start, centre), scale(axis, dot(sub(start, centre), axis))))?;
            let mut ball = Ball { centre, radius, frame: [x, cross(axis, x), axis], middle: None };
            // How far a place is from the axis, and up along it
            let far = |place: &(Vector, Vector)| {
                let [x, y, z] = ball.frame.map(|axis| dot(sub(place.0, centre), axis));
                (x.hypot(y), z)
            };
            let turn = |from: f64, to: f64| (to - from) / TAU - ((to - from) / TAU).round();
            let mut angle = 0.0;
            let mut last: Option<f64> = None;
            let (mut low, mut high) = (0.0f64, 0.0f64);
            for edge in edges {
                let (first, up) = (ball.angles(edge[0].0)[0], far(&edge[0]).1);
                let is_around = edge.iter().all(|place| (far(place).1 - up).abs() < near);
                let is_along = edge.iter().all(|place| {
                    let (away, _) = far(place);
                    away > near && TAU * turn(first, ball.angles(place.0)[0]).abs() * away < near
                });
                if !is_around && !is_along {
                    return None;
                }
                for place in edge {
                    let own = ball.angles(place.0)[0];
                    angle += turn(last.unwrap_or(own), own);
                    last = Some(own);
                    (low, high) = (low.min(angle), high.max(angle));
                }
            }
            // It ends where it began, and less than one turn away on the way.
            let first = ball.angles(from.0)[0];
            ball.middle = Some(first + 0.5 * (low + high) * TAU);
            (angle.abs() < 0.5 && high - low < 1.0 - 1e-6).then_some(ball)
        })
    }

    /// Around the axis, and up from its equator
    fn angles(&self, point: Vector) -> [f64; 2] {
        let [x, y, z] = self.frame.map(|axis| dot(sub(point, self.centre), axis));
        let around = y.atan2(x);
        let turns = self.middle.map_or(0.0, |middle| ((around - middle) / TAU).round());
        [around - turns * TAU, z.atan2(x.hypot(y))]
    }

    fn at(&self, from: Vector, to: Vector, part: f64) -> Vector {
        let (from, to) = (self.angles(from), self.angles(to));
        let around = (to[0] - from[0]) / TAU;
        // Around a face that goes all around, the shorter way is meant.
        let around = if self.middle.is_some() { around } else { around - around.round() };
        let (angle, up) = (from[0] + part * TAU * around, from[1] + part * (to[1] - from[1]));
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
        let mut edges: Vec<Vec<(Vector, Vector)>> = Vec::new();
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
            edges.extend(own.chunks(STEPS + 1).map(|edge| edge.to_vec()));
            for x in 0..2 {
                let is_around = turns[x].abs() > 0.5;
                way.is_around[x] |= is_around;
                goes_along[x] &= is_around;
            }
            places.push(own);
        }
        if places.len() == 1 {
            // Its loop runs around the ball's own pole if that is within the face.
            way.ball = Ball::beside(&edges);
        } else if goes_along == [false; 2] {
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
