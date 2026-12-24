//! A model of analytic faces and edges, which answers as `geom_api` asks.

use arena::Id;
use fault::{Fault, Reason, Subject};
use geom_api::vector::Vector;
use geom_api::{
    Body, BodyKind, CurvePoint, Edge, Extent, Face, FaceUse, Geometry, OnCurve, OnSurface, Range, Shell, SurfacePoint,
    Topology, Where,
};

use crate::curve::Curve;
use crate::solid::Solid;
use geom_shape::Basic as Surface;

/// A cavity, a hole or a nozzle that isn't well inside the part in which it is made, or that reaches another one.
pub const NOT_WITHIN: Reason = Reason("not-within");

#[derive(Clone, Debug)]
pub(crate) struct FaceShape {
    pub surface: Surface,
    pub range: [Range; 2],
    pub area: Extent,
}

#[derive(Clone, Debug)]
pub(crate) struct EdgeShape {
    pub curve: Curve,
    pub length: Extent,
}

#[derive(Clone, Debug)]
struct BodyShape {
    solid: Solid,
    volume: Extent,
}

/// Faces that bound a solid and don't belong to a body yet.
#[derive(Clone, Debug)]
pub struct Part {
    pub(crate) shells: Vec<Vec<FaceUse>>,
    pub(crate) solid: Solid,
    pub(crate) volume: Extent,
}

#[derive(Clone, Debug, Default)]
pub struct Model {
    pub(crate) topology: Topology,
    pub(crate) faces: Vec<FaceShape>,
    pub(crate) edges: Vec<EdgeShape>,
    bodies: Vec<BodyShape>,
}

/// How many units in the last place a closed formula's result may be off, generously
pub(crate) const FORMULA: f64 = 16.0 * f64::EPSILON;

/// What a closed formula gave
pub(crate) fn formula(value: f64) -> Extent {
    Extent { value, error: value.abs() * FORMULA }
}

/// `a + sign * b`
pub(crate) fn combined(a: Extent, sign: f64, b: Extent) -> Extent {
    let value = a.value + sign * b.value;
    Extent { value, error: a.error + b.error + value.abs() * f64::EPSILON }
}

impl Model {
    pub fn new() -> Model {
        Model::default()
    }

    /// The first face with this name, which has the part's name in front, as in `flange.top`.
    pub fn face(&self, name: &str) -> Option<Id<Face>> {
        self.topology.faces.ids().find(|&face| self.topology.faces[face].name == name)
    }

    pub fn add_body(&mut self, name: &str, part: Part) -> Id<Body> {
        let mut shells = Vec::new();
        for faces in part.shells {
            shells.push(self.topology.shells.push(Shell { faces }));
        }
        self.bodies.push(BodyShape { solid: part.solid, volume: part.volume });
        self.topology.bodies.push(Body {
            name: String::from(name),
            kind: BodyKind::Solid,
            shells,
            edges: Vec::new(),
        })
    }

    /// `whole` with a closed cavity in the shape of `hole`, which has to lie within it and touch it nowhere.
    pub fn hollow(&self, whole: Part, hole: Part) -> Result<Part, Fault> {
        for face_use in hole.shells.iter().flatten() {
            let shape = &self.faces[face_use.face.index()];
            let [u, v] = shape.range;
            self.check_within(&whole.solid, &hole.solid, face_use.face, [[u.low, u.high], [v.low, v.high]], 0)?;
        }
        let mut shells = whole.shells;
        for faces in hole.shells {
            shells.push(faces.iter().map(|face_use| FaceUse { is_outward: !face_use.is_outward, ..*face_use }).collect());
        }
        Ok(Part {
            shells,
            solid: Solid::Without(Box::new(whole.solid), Box::new(hole.solid)),
            volume: combined(whole.volume, -1.0, hole.volume),
        })
    }

    /// Halves the patch until each piece is too small to reach the boundary of `whole` from its middle.
    fn check_within(
        &self, whole: &Solid, hole: &Solid, face: Id<Face>, patch: [[f64; 2]; 2], depth: u32,
    ) -> Result<(), Fault> {
        let surface = &self.faces[face.index()].surface;
        let middle = surface.at([(patch[0][0] + patch[0][1]) / 2.0, (patch[1][0] + patch[1][1]) / 2.0]).point;
        let stretch = surface.stretch(patch[1]);
        let reach = [stretch[0] * (patch[0][1] - patch[0][0]) / 2.0, stretch[1] * (patch[1][1] - patch[1][0]) / 2.0];
        let radius = reach[0] + reach[1];
        // Loops may leave out the patch.
        if whole.excess(middle) + radius < 0.0 || hole.excess(middle) > radius {
            return Ok(());
        }
        if whole.excess(middle) >= 0.0 && hole.excess(middle) <= 0.0 || depth == 40 {
            let detail = String::from("the cavity reaches the boundary of its solid, or almost");
            return Err(Fault::new(NOT_WITHIN, Subject::Face(face.number()), detail).at(middle));
        }
        let long = if reach[0] > reach[1] { 0 } else { 1 };
        let half = (patch[long][0] + patch[long][1]) / 2.0;
        let (mut low, mut high) = (patch, patch);
        low[long][1] = half;
        high[long][0] = half;
        self.check_within(whole, hole, face, low, depth + 1)?;
        self.check_within(whole, hole, face, high, depth + 1)
    }
}

impl Geometry for Model {
    fn topology(&self) -> &Topology {
        &self.topology
    }

    fn bounds(&self) -> [Vector; 2] {
        let (mut low, mut high) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for shape in self.faces.iter() {
            let [u, v] = shape.range;
            let stretch = shape.surface.stretch([v.low, v.high]);
            // Samples of the face, each with room for all that lies nearer to it than to the others
            let pieces = 16;
            let room = (stretch[0] * (u.high - u.low) + stretch[1] * (v.high - v.low)) / (2 * pieces) as f64;
            for i in 0..=pieces {
                for j in 0..=pieces {
                    let s = u.low + (u.high - u.low) * i as f64 / pieces as f64;
                    let t = v.low + (v.high - v.low) * j as f64 / pieces as f64;
                    let point = shape.surface.at([s, t]).point;
                    for k in 0..3 {
                        low[k] = low[k].min(point[k] - room);
                        high[k] = high[k].max(point[k] + room);
                    }
                }
            }
        }
        [low, high]
    }

    fn face_range(&self, face: Id<Face>) -> [Range; 2] {
        self.faces[face.index()].range
    }

    fn on_face(&self, face: Id<Face>, uv: [f64; 2]) -> SurfacePoint {
        self.faces[face.index()].surface.at(uv)
    }

    fn project_to_face(&self, face: Id<Face>, point: Vector) -> OnSurface {
        self.faces[face.index()].surface.project(point)
    }

    fn edge_range(&self, edge: Id<Edge>) -> Range {
        self.edges[edge.index()].curve.range()
    }

    fn on_edge(&self, edge: Id<Edge>, t: f64) -> CurvePoint {
        self.edges[edge.index()].curve.at(t)
    }

    fn project_to_edge(&self, edge: Id<Edge>, point: Vector) -> OnCurve {
        self.edges[edge.index()].curve.project(point)
    }

    fn classify(&self, body: Id<Body>, point: Vector, tolerance: f64) -> Where {
        let excess = self.bodies[body.index()].solid.excess(point);
        if excess.abs() <= tolerance {
            Where::Boundary
        } else if excess < 0.0 {
            Where::Inside
        } else {
            Where::Outside
        }
    }

    fn volume(&self, body: Id<Body>) -> Extent {
        self.bodies[body.index()].volume
    }

    fn area(&self, face: Id<Face>) -> Extent {
        self.faces[face.index()].area
    }

    fn length(&self, edge: Id<Edge>) -> Extent {
        self.edges[edge.index()].length
    }
}
