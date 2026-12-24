//! A position and three axes at right angles.

use geom_api::vector::{Vector, add, cross, dot, length, scale, sub, unit};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub origin: Vector,
    pub x: Vector,
    pub y: Vector,
    pub z: Vector,
}

impl Place {
    pub const HOME: Place = Place { origin: [0.0; 3], x: [1.0, 0.0, 0.0], y: [0.0, 1.0, 0.0], z: [0.0, 0.0, 1.0] };

    pub fn at(origin: Vector) -> Place {
        Place { origin, ..Place::HOME }
    }

    /// With the given z axis, and x near `x`. None if those two are parallel.
    pub fn along(origin: Vector, z: Vector, x: Vector) -> Option<Place> {
        let z = unit(z)?;
        let across = sub(x, scale(z, dot(x, z)));
        if length(across) <= 1e-9 * length(x) {
            return None;
        }
        let x = unit(across)?;
        Some(Place { origin, x, y: cross(z, x), z })
    }

    /// The same axes, with the origin moved along them.
    pub fn moved(&self, by: Vector) -> Place {
        Place { origin: self.point(by), ..*self }
    }

    pub fn point(&self, local: Vector) -> Vector {
        add(self.origin, self.direction(local))
    }

    pub fn direction(&self, local: Vector) -> Vector {
        add(add(scale(self.x, local[0]), scale(self.y, local[1])), scale(self.z, local[2]))
    }

    pub fn local(&self, point: Vector) -> Vector {
        let away = sub(point, self.origin);
        [dot(away, self.x), dot(away, self.y), dot(away, self.z)]
    }
}
