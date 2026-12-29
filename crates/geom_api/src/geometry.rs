//! What a backend answers about shapes.

use arena::Id;

use crate::topology::{Body, Edge, Face, Topology};
use crate::vector::{Vector, dot};

/// The values that a parameter takes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Range {
    pub low: f64,
    pub high: f64,
    /// If the parameter comes back to the same point, by how much it grows until then
    pub period: Option<f64>,
}

/// A point of a surface and how the surface runs there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SurfacePoint {
    pub point: Vector,
    pub du: Vector,
    pub dv: Vector,
    pub duu: Vector,
    pub duv: Vector,
    pub dvv: Vector,
    /// Of length 1, and good even where `du × dv` is zero, as at a sphere's pole
    pub normal: Vector,
}

impl SurfacePoint {
    /// The principal curvatures, the lesser first, positive where the surface bends towards its normal. None where the
    /// parameters end in a point.
    pub fn bends(&self) -> Option<[f64; 2]> {
        let (e, f, g) = (dot(self.du, self.du), dot(self.du, self.dv), dot(self.dv, self.dv));
        let (l, m, n) = (dot(self.duu, self.normal), dot(self.duv, self.normal), dot(self.dvv, self.normal));
        let area = e * g - f * f;
        if !(area > 1e-18 * (e + g) * (e + g)) {
            return None;
        }
        let mean = (e * n - 2.0 * f * m + g * l) / (2.0 * area);
        let root = (mean * mean - (l * n - m * m) / area).max(0.0).sqrt();
        Some([mean - root, mean + root])
    }
}

/// A point of a curve and how the curve runs there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CurvePoint {
    pub point: Vector,
    pub first: Vector,
    pub second: Vector,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OnSurface {
    pub uv: [f64; 2],
    pub point: Vector,
    pub distance: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OnCurve {
    pub t: f64,
    pub point: Vector,
    pub distance: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Where {
    Inside,
    Outside,
    /// Closer to the boundary than the tolerance that was asked for
    Boundary,
}

/// A volume, an area or a length, and by how much it may be wrong.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Extent {
    pub value: f64,
    pub error: f64,
}

pub trait Geometry: Sync {
    fn topology(&self) -> &Topology;

    /// A box around the whole model. It may be a little too large.
    fn bounds(&self) -> [Vector; 2];

    /// The ranges of u and v that hold the whole face. The loops may leave some of that out.
    fn face_range(&self, face: Id<Face>) -> [Range; 2];

    /// The parameters may be outside of the face's range, but not of the surface's.
    fn on_face(&self, face: Id<Face>, uv: [f64; 2]) -> SurfacePoint;

    /// The nearest point of the face's surface, whose loops this ignores. A periodic parameter is in its range.
    fn project_to_face(&self, face: Id<Face>, point: Vector) -> OnSurface;

    /// Whether a point of a face's surface is within its loops, up to the distance between edges and straight lines from sample to sample. A geometry that
    /// doesn't look at the loops goes by the face's range.
    fn is_within(&self, face: Id<Face>, uv: [f64; 2]) -> bool {
        self.face_range(face).iter().zip(uv).all(|(range, own)| (range.low..=range.high).contains(&own))
    }

    /// How far the edges and vertices of a face may be from its surface, beside rounding. Shapes that a file only gives nearly don't fit
    /// together better than that, and nodes on edges are off the surface as far.
    fn looseness(&self, _face: Id<Face>) -> f64 {
        0.0
    }

    /// How far the vertices of an edge may be from the ends of its curve
    fn looseness_of_edge(&self, _edge: Id<Edge>) -> f64 {
        0.0
    }

    fn edge_range(&self, edge: Id<Edge>) -> Range;

    fn on_edge(&self, edge: Id<Edge>, t: f64) -> CurvePoint;

    /// The nearest point of the edge, ends included.
    fn project_to_edge(&self, edge: Id<Edge>, point: Vector) -> OnCurve;

    /// Where a point lies with respect to a solid.
    fn classify(&self, body: Id<Body>, point: Vector, tolerance: f64) -> Where;

    fn volume(&self, body: Id<Body>) -> Extent;

    fn area(&self, face: Id<Face>) -> Extent;

    fn length(&self, edge: Id<Edge>) -> Extent;
}

/// Whether a surface has no normal at a point, since those around it look in different directions. That is so at a cone's tip.
/// `by` are small steps of the parameters.
pub fn is_tip(geometry: &dyn Geometry, face: Id<Face>, uv: [f64; 2], by: [f64; 2]) -> bool {
    let normals = [[1.0, 0.0], [0.0, 1.0], [-1.0, 0.0], [0.0, -1.0]].map(|way: [f64; 2]| {
        geometry.on_face(face, [uv[0] + way[0] * by[0], uv[1] + way[1] * by[1]]).normal
    });
    (0..4).any(|k| dot(normals[k], normals[(k + 1) % 4]) < 0.99)
}
