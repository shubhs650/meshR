//! A finished model, which answers as `geom_api` asks

use std::sync::Arc;

use arena::Id;
use geom_api::vector::{Vector, distance, sub};
use geom_api::{
    Body, BodyKind, CurvePoint, Edge, Extent, Face, Geometry, OnCurve, OnSurface, Range, SurfacePoint, Topology, Where,
};
use geom_shape::{Basic, Kind, Path, Surface};

use crate::integrals::{Density, enclosed};
use crate::trace::Trace;

#[derive(Clone, Debug)]
pub struct FaceShape {
    pub surface: Surface,
    pub range: [Range; 2],
    pub trace: Trace,
    pub area: Extent,
    /// Of the volume, if the normal points out, as seen from the model's centre
    pub share: Extent,
    /// How often the whole surface counts in integrals along the loops
    pub times: f64,
    pub size: f64,
    /// A box around its loops and samples of it
    pub bounds: [Vector; 2],
}

#[derive(Clone, Debug)]
pub(crate) struct EdgeShape {
    pub path: Path,
    pub length: Extent,
    /// How far its vertices are from the ends of its curve
    pub off: f64,
}

#[derive(Clone, Debug, Default)]
pub struct Model {
    pub(crate) topology: Topology,
    pub(crate) faces: Vec<Arc<FaceShape>>,
    pub(crate) edges: Vec<EdgeShape>,
    pub(crate) volumes: Vec<Extent>,
    pub(crate) bounds: [Vector; 2],
    /// How exact the file said it is
    pub uncertainty: f64,
    /// Gaps up to this are fine, because someone asked for that.
    pub tolerance: f64,
    /// The faces' shares of the volume are seen from here.
    pub(crate) centre: Vector,
}

impl Model {
    /// How far the vertices of an edge are from its curve in the file, at the most
    pub fn gap_of_edge(&self, edge: Id<Edge>) -> f64 {
        self.edges[edge.index()].off
    }

    /// How far the edges of a face are from its surface in the file, at the most, and where
    pub fn gap_of_face(&self, face: Id<Face>) -> (f64, Vector) {
        let trace = &self.faces[face.index()].trace;
        (trace.off, trace.off_at)
    }

    pub fn shape(&self, face: Id<Face>) -> &FaceShape {
        &self.faces[face.index()]
    }

    pub fn path(&self, edge: Id<Edge>) -> &Path {
        &self.edges[edge.index()].path
    }

    /// A box around samples of all edges, and of all faces within their loops, with some room for what is between them
    pub(crate) fn find_bounds(&mut self) {
        let all = around(self.edges.iter().flat_map(|edge| edge.path.points().into_iter()));
        let all = self.faces.iter().fold(all, |all, shape| [0, 1].map(|end| [0, 1, 2].map(|k| {
            if end == 0 { all[0][k].min(shape.bounds[0][k]) } else { all[1][k].max(shape.bounds[1][k]) }
        })));
        self.bounds = grown(all, 0.01 * diagonal(all));
    }

    /// Whether a point of a face's surface is within its loops, up to the distance between edges and straight lines from sample to
    /// sample
    pub fn is_within(&self, face: Id<Face>, uv: [f64; 2]) -> bool {
        let shape = &self.faces[face.index()];
        shape.trace.contains(&shape.surface, uv)
    }
}

impl Geometry for Model {
    fn topology(&self) -> &Topology {
        &self.topology
    }

    fn bounds(&self) -> [Vector; 2] {
        self.bounds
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

    /// Twice what the samples show, since they may miss the worst place, and what the vertices are off
    fn looseness(&self, face: Id<Face>) -> f64 {
        let edges = self.topology.faces[face].loops.iter().flat_map(|ring| &ring.edges);
        2.0 * self.faces[face.index()].trace.off + edges.map(|step| self.edges[step.edge.index()].off).fold(0.0, f64::max)
    }

    fn looseness_of_edge(&self, edge: Id<Edge>) -> f64 {
        self.edges[edge.index()].off
    }

    fn edge_range(&self, edge: Id<Edge>) -> Range {
        self.edges[edge.index()].path.range()
    }

    fn on_edge(&self, edge: Id<Edge>, t: f64) -> CurvePoint {
        self.edges[edge.index()].path.at(t)
    }

    fn project_to_edge(&self, edge: Id<Edge>, point: Vector) -> OnCurve {
        self.edges[edge.index()].path.project(point)
    }

    /// By the part of all directions that the boundary hides, which takes a while
    fn classify(&self, body: Id<Body>, point: Vector, tolerance: f64) -> Where {
        let mut hidden = 0.0;
        for &shell in &self.topology.bodies[body].shells {
            for face_use in &self.topology.shells[shell].faces {
                let shape = &self.faces[face_use.face.index()];
                let on = shape.surface.project(point);
                let is_at_edge = || {
                    let mut edges = self.topology.faces[face_use.face].loops.iter().flat_map(|ring| &ring.edges);
                    edges.any(|step| self.project_to_edge(step.edge, point).distance <= tolerance)
                };
                if on.distance <= tolerance && self.is_within(face_use.face, on.uv) || is_at_edge() {
                    return Where::Boundary;
                }
                let view = enclosed(
                    &shape.surface, shape.range, &shape.trace, &|edge| &self.edges[edge].path, Density::View(point), shape.size, 1e-13, Some(shape.times),
                );
                if let Ok(view) = view {
                    hidden += if face_use.is_outward { view.sums[0].value } else { -view.sums[0].value };
                }
            }
        }
        if hidden > 0.5 { Where::Inside } else { Where::Outside }
    }

    fn volume(&self, body: Id<Body>) -> Extent {
        self.volumes[body.index()]
    }

    fn area(&self, face: Id<Face>) -> Extent {
        self.faces[face.index()].area
    }

    fn length(&self, edge: Id<Edge>) -> Extent {
        self.edges[edge.index()].length
    }
}

/// The box around the loops of a face, made larger where samples of the face are outside of it
pub(crate) fn bounds_of(surface: &Surface, trace: &Trace, range: [Range; 2], around_loops: [Vector; 2]) -> [Vector; 2] {
    if let Surface::Basic(Basic { kind: Kind::Plane, .. }) = surface {
        return around_loops;
    }
    let extent = trace.extent(surface.range());
    let samples = 24;
    // A surface that doesn't close ends at its loops, or before. One that does may go on behind them, around a pole.
    let closes = range.iter().any(|range| range.period.is_some());
    let ends = [0, 1].map(|k| {
        let Range { low, high, .. } = range[k];
        if closes || trace.loops.is_empty() { [low, high] } else { [extent[k][0].max(low), extent[k][1].min(high)] }
    });
    let at = |k: usize, i: usize| ends[k][0] + (ends[k][1] - ends[k][0]) * i as f64 / samples as f64;
    let [mut low, mut high] = around_loops;
    for (i, j) in (0..=samples).flat_map(|i| (0..=samples).map(move |j| (i, j))) {
        let uv = [at(0, i), at(1, j)];
        let point = surface.at(uv).point;
        // Whether the face has it only matters outside.
        if (0..3).any(|k| point[k] < low[k] || point[k] > high[k]) && trace.contains(surface, uv) {
            for k in 0..3 {
                (low[k], high[k]) = (low[k].min(point[k]), high[k].max(point[k]));
            }
        }
    }
    [low, high]
}

/// The volume that shells enclose, seen from a common centre
pub(crate) fn volume(topology: &Topology, faces: &[Arc<FaceShape>], body: Id<Body>) -> Extent {
    let mut sum = Extent { value: 0.0, error: 0.0 };
    if topology.bodies[body].kind != BodyKind::Solid {
        return sum;
    }
    for &shell in &topology.bodies[body].shells {
        for face_use in &topology.shells[shell].faces {
            let share = faces[face_use.face.index()].share;
            sum.value += if face_use.is_outward { share.value } else { -share.value };
            sum.error += share.error;
        }
    }
    sum
}

/// The length of a box's diagonal
pub fn diagonal([low, high]: [Vector; 2]) -> f64 {
    if low[0] <= high[0] { distance(low, high) } else { 0.0 }
}

pub fn around(points: impl Iterator<Item = Vector>) -> [Vector; 2] {
    let mut bounds = [[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]];
    for point in points {
        for k in 0..3 {
            bounds[0][k] = bounds[0][k].min(point[k]);
            bounds[1][k] = bounds[1][k].max(point[k]);
        }
    }
    bounds
}

pub(crate) fn grown([low, high]: [Vector; 2], by: f64) -> [Vector; 2] {
    [sub(low, [by; 3]), sub(high, [-by; 3])]
}
