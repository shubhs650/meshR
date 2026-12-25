//! The meshed surface of a model: what surface meshing makes and volume meshing starts from.
//!
//! Each node knows which part of the geometry it lies on, so that either can put a new node on the true curve or surface.
//! Two faces that share an edge share its nodes, and the same holds for edges and vertices.

mod halve;
mod middles;
mod thin;
mod turn;

pub use middles::Middles;
pub use turn::{Turn, turn, turn_diagonals};

use arena::Id;
use exact::Point;
use fault::{Fault, INTERNAL, Subject};
use geom_api::vector::{Vector, between};
use geom_api::{Edge, Face, Geometry, Vertex};
use mesh_core::Frame;

/// What a node lies on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Spot {
    Vertex(Id<Vertex>),
    /// At this parameter of the edge
    Edge(Id<Edge>, f64),
    /// At these parameters of the face
    Face(Id<Face>, [f64; 2]),
    /// In the volume of a body, or in no body at all
    Inside,
}

/// A piece of an edge. The edge's parameter grows from the first node to the second.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Segment {
    pub nodes: [u32; 2],
    pub edge: Id<Edge>,
}

/// A piece of a face. The nodes turn counterclockwise seen with the face's normal pointing at the eye.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Triangle {
    pub nodes: [u32; 3],
    pub face: Id<Face>,
}

/// The same with four corners. Only shells have these.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Quad {
    pub nodes: [u32; 4],
    pub face: Id<Face>,
}

#[derive(Clone)]
pub struct Skin {
    pub frame: Frame,
    pub nodes: Vec<Point>,
    /// One for each node
    pub spots: Vec<Spot>,
    pub segments: Vec<Segment>,
    pub triangles: Vec<Triangle>,
    pub quads: Vec<Quad>,
    /// Two triangles `a b c` and `a c d` that may as well be `b c d` and `b d a`
    pub pairs: Vec<[u32; 4]>,
    /// Whether something else has the same triangles, so that no two of them may take another diagonal
    pub is_shared: bool,
    /// How far rounding to the grid has moved a node at most
    pub snapped: f64,
}

impl Skin {
    pub fn new(frame: Frame) -> Skin {
        let (nodes, spots) = (Vec::new(), Vec::new());
        Skin { frame, nodes, spots, segments: Vec::new(), triangles: Vec::new(), quads: Vec::new(), pairs: Vec::new(), is_shared: false, snapped: 0.0 }
    }

    pub fn add_node(&mut self, position: Vector, spot: Spot) -> Result<u32, Fault> {
        let point = self.frame.snap(position)?;
        self.snapped = self.snapped.max(self.frame.snap_distance(position, point));
        self.nodes.push(point);
        self.spots.push(spot);
        Ok(self.nodes.len() as u32 - 1)
    }

    pub fn position(&self, node: u32) -> Vector {
        self.frame.position(self.nodes[node as usize])
    }

    /// The parameters of a segment's ends. The second is larger, past the period if the segment runs over its end.
    pub fn ends(&self, geometry: &dyn Geometry, segment: Segment) -> Result<[f64; 2], Fault> {
        let range = geometry.edge_range(segment.edge);
        let at = |node: u32, at_vertex: f64| match self.spots[node as usize] {
            Spot::Edge(edge, t) if edge == segment.edge => Ok(t),
            Spot::Vertex(_) => Ok(at_vertex),
            _ => Err(Fault::new(INTERNAL, Subject::Node(node), format!("isn't on edge {}", segment.edge.number()))),
        };
        let start = at(segment.nodes[0], range.low)?;
        let mut end = at(segment.nodes[1], range.high)?;
        if let Some(period) = range.period {
            if end <= start {
                end += period;
            }
        }
        if end > start {
            return Ok([start, end]);
        }
        let detail = format!("a segment of edge {} runs from {} to {}", segment.edge.number(), start, end);
        Err(Fault::new(INTERNAL, Subject::Edge(segment.edge.number()), detail))
    }

    /// Adds a node to the true curve, `part` of the way along the segment's parameters.
    pub fn add_on_segment(&mut self, geometry: &dyn Geometry, segment: Segment, part: f64) -> Result<u32, Fault> {
        let [start, end] = self.ends(geometry, segment)?;
        let range = geometry.edge_range(segment.edge);
        let mut t = start + (end - start) * part;
        if let Some(period) = range.period {
            if t >= range.low + period {
                t -= period;
            }
        }
        self.add_node(geometry.on_edge(segment.edge, t).point, Spot::Edge(segment.edge, t))
    }

    /// Adds a node to the true surface, at the point nearest to `near`.
    pub fn add_on_face(&mut self, geometry: &dyn Geometry, face: Id<Face>, near: Vector) -> Result<u32, Fault> {
        let on = geometry.project_to_face(face, near);
        self.add_node(on.point, Spot::Face(face, on.uv))
    }

    /// The point halfway between two nodes, on neither curve nor surface.
    pub fn middle(&self, a: u32, b: u32) -> Vector {
        between(self.position(a), self.position(b), 0.5)
    }
}
