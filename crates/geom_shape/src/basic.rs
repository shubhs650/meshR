//! Planes, cylinders, cones, spheres and tori.

use std::f64::consts::TAU;

use geom_api::vector::{Vector, distance};
use geom_api::{OnSurface, Range, SurfacePoint};

use crate::place::Place;

/// Each has its axis or normal along the place's z. For all but the plane, u is the angle around z, and the normal
/// points away from the axis, or from the ring's centre line.
#[derive(Clone, Copy, Debug)]
pub enum Kind {
    Plane,
    /// v is the height.
    Cylinder { radius: f64 },
    /// v is the height. The radius is `radius + slope * v`.
    Cone { radius: f64, slope: f64 },
    /// v is the latitude.
    Sphere { radius: f64 },
    /// v is the angle around the ring's centre line, from the outside up.
    Torus { major: f64, minor: f64 },
}

#[derive(Clone, Copy, Debug)]
pub struct Basic {
    pub place: Place,
    pub kind: Kind,
}

/// From 0 up to, but not including, a full turn.
pub fn angle_of(x: f64, y: f64) -> f64 {
    let angle = y.atan2(x);
    let angle = if angle < 0.0 { angle + TAU } else { angle };
    if angle >= TAU { 0.0 } else { angle }
}

pub fn full_turn() -> Range {
    Range { low: 0.0, high: TAU, period: Some(TAU) }
}

impl Basic {
    pub fn at(&self, uv: [f64; 2]) -> SurfacePoint {
        let [u, v] = uv;
        let (s, c) = (u.sin(), u.cos());
        // A profile (r, z) that turns around the axis, with its first and second derivatives in v and its normal
        let (profile, first, second, normal) = match self.kind {
            Kind::Plane => {
                let place = &self.place;
                return SurfacePoint {
                    point: place.point([u, v, 0.0]),
                    du: place.x,
                    dv: place.y,
                    duu: [0.0; 3],
                    duv: [0.0; 3],
                    dvv: [0.0; 3],
                    normal: place.z,
                };
            }
            Kind::Cylinder { radius } => ([radius, v], [0.0, 1.0], [0.0, 0.0], [1.0, 0.0]),
            Kind::Cone { radius, slope } => {
                let size = (1.0 + slope * slope).sqrt();
                ([radius + slope * v, v], [slope, 1.0], [0.0, 0.0], [1.0 / size, -slope / size])
            }
            Kind::Sphere { radius } => {
                let (sv, cv) = (v.sin(), v.cos());
                ([radius * cv, radius * sv], [-radius * sv, radius * cv], [-radius * cv, -radius * sv], [cv, sv])
            }
            Kind::Torus { major, minor } => {
                let (sv, cv) = (v.sin(), v.cos());
                ([major + minor * cv, minor * sv], [-minor * sv, minor * cv], [-minor * cv, -minor * sv], [cv, sv])
            }
        };
        let turned = |rz: [f64; 2]| self.place.direction([rz[0] * c, rz[0] * s, rz[1]]);
        let sideways = |r: f64| self.place.direction([-r * s, r * c, 0.0]);
        SurfacePoint {
            point: self.place.point([profile[0] * c, profile[0] * s, profile[1]]),
            du: sideways(profile[0]),
            dv: turned(first),
            duu: turned([-profile[0], 0.0]),
            duv: sideways(first[0]),
            dvv: turned(second),
            normal: turned(normal),
        }
    }

    pub fn project(&self, point: Vector) -> OnSurface {
        let [x, y, z] = self.place.local(point);
        let around = (x * x + y * y).sqrt();
        let uv = match self.kind {
            Kind::Plane => [x, y],
            Kind::Cylinder { .. } => [angle_of(x, y), z],
            Kind::Cone { radius, slope } => {
                let height = ((around - radius) * slope + z) / (1.0 + slope * slope);
                // Beyond the tip, the tip is nearest.
                let height = if radius + slope * height < 0.0 { -radius / slope } else { height };
                [angle_of(x, y), height]
            }
            Kind::Sphere { .. } => [angle_of(x, y), z.atan2(around)],
            Kind::Torus { major, .. } => [angle_of(x, y), angle_of(around - major, z)],
        };
        let at = self.at(uv).point;
        OnSurface { uv, point: at, distance: distance(at, point) }
    }

    /// How far a point is from the surface, on its normal's side if positive, and the normal at the nearest place. The same as by `project` and `at`, without any angles.
    pub fn away(&self, point: Vector) -> (f64, Vector) {
        let [x, y, z] = self.place.local(point);
        let around = (x * x + y * y).sqrt();
        // By how much a point (r, z) is outside of a circle around the origin, and the way there
        let from_centre = |r: f64, z: f64, radius: f64| {
            let long = (r * r + z * z).sqrt();
            (long - radius, if long > 0.0 { [r / long, z / long] } else { [1.0, 0.0] })
        };
        let (away, [out, up]) = match self.kind {
            Kind::Plane => return (z, self.place.z),
            Kind::Cylinder { radius } => (around - radius, [1.0, 0.0]),
            Kind::Cone { radius, slope } => {
                let size = (1.0 + slope * slope).sqrt();
                let height = ((around - radius) * slope + z) / (size * size);
                let away = (around - radius - slope * z) / size;
                // Beyond the tip, the tip is nearest.
                let away = if radius + slope * height < 0.0 { (around * around + (z + radius / slope).powi(2)).sqrt() * if away < 0.0 { -1.0 } else { 1.0 } } else { away };
                (away, [1.0 / size, -slope / size])
            }
            Kind::Sphere { radius } => from_centre(around, z, radius),
            Kind::Torus { major, minor } => from_centre(around - major, z, minor),
        };
        let [c, s] = if around > 0.0 { [x / around, y / around] } else { [1.0, 0.0] };
        (away, self.place.direction([out * c, out * s, up]))
    }

    /// The most that a step of 1 in u, and one in v, can move a point while v is in the range.
    pub fn stretch(&self, v: [f64; 2]) -> [f64; 2] {
        match self.kind {
            Kind::Plane => [1.0, 1.0],
            Kind::Cylinder { radius } => [radius, 1.0],
            Kind::Cone { radius, slope } => {
                let widest = (radius + slope * v[0]).abs().max((radius + slope * v[1]).abs());
                [widest, (1.0 + slope * slope).sqrt()]
            }
            Kind::Sphere { radius } => [radius, radius],
            Kind::Torus { major, minor } => [major + minor, minor],
        }
    }
}
