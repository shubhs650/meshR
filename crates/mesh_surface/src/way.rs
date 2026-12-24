//! Straight ways on a face

use arena::Id;
use geom_api::vector::{Vector, add, cross, distance, dot, length, scale};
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

/// Ways from one loop of a face to another. On a surface that closes, they are straight in its parameters, and on others in space and then on the surface.
pub struct Way<'a> {
    geometry: &'a dyn Geometry,
    face: Id<Face>,
    ranges: [Range; 2],
    /// Whether the loops of the face run around the surface along u, and along v
    is_around: [bool; 2],
}

/// How many steps along an edge tell whether it runs around
const STEPS: usize = 16;

impl<'a> Way<'a> {
    pub fn new(geometry: &'a dyn Geometry, face: Id<Face>) -> Way<'a> {
        let mut way = Way { geometry, face, ranges: geometry.face_range(face), is_around: [false; 2] };
        if way.ranges.iter().all(|range| range.period.is_none()) {
            return way;
        }
        for ring in &geometry.topology().faces[face].loops {
            let mut turns = [0.0; 2];
            let mut last: Option<[f64; 2]> = None;
            for step in &ring.edges {
                let range = geometry.edge_range(step.edge);
                for k in 0..=STEPS {
                    let part = if step.is_forward { k as f64 } else { (STEPS - k) as f64 } / STEPS as f64;
                    let uv = way.on(geometry.on_edge(step.edge, range.low + part * (range.high - range.low)).point).uv;
                    let before = last.replace(uv).unwrap_or(uv);
                    for x in 0..2 {
                        let by = way.ranges[x].period.map_or(0.0, |period| (uv[x] - before[x]) / period);
                        turns[x] += by - by.round();
                    }
                }
            }
            for x in 0..2 {
                way.is_around[x] |= turns[x].abs() > 0.5;
            }
        }
        way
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
        if self.ranges.iter().all(|range| range.period.is_none()) {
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
