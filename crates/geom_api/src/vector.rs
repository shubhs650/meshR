//! Vectors of three floats, for places where rounding decides nothing.

pub type Vector = [f64; 3];

#[inline]
pub fn add(a: Vector, b: Vector) -> Vector {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

#[inline]
pub fn sub(a: Vector, b: Vector) -> Vector {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
pub fn scale(a: Vector, by: f64) -> Vector {
    [a[0] * by, a[1] * by, a[2] * by]
}

#[inline]
pub fn dot(a: Vector, b: Vector) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[inline]
pub fn cross(a: Vector, b: Vector) -> Vector {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

#[inline]
pub fn length(a: Vector) -> f64 {
    dot(a, a).sqrt()
}

#[inline]
pub fn distance(a: Vector, b: Vector) -> f64 {
    length(sub(a, b))
}

/// None for the zero vector, and for one that isn't finite.
pub fn unit(a: Vector) -> Option<Vector> {
    let size = length(a);
    if size > 0.0 && size.is_finite() { Some(scale(a, 1.0 / size)) } else { None }
}

/// The point that lies `t` of the way from `a` to `b`.
#[inline]
pub fn between(a: Vector, b: Vector, t: f64) -> Vector {
    add(scale(a, 1.0 - t), scale(b, t))
}
