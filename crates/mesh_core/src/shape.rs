//! The element shapes and the order of their nodes.
//!
//! Corners come first. A solid's first face, seen from inside the element, turns counterclockwise. A second-order shape
//! then has one node for each edge, in the order of `edges`. The faces are in the order in which Abaqus numbers them,
//! and each one's corners turn counterclockwise as seen from outside.

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Shape {
    Line2,
    Line3,
    Tri3,
    Tri6,
    Quad4,
    Quad8,
    Tet4,
    Tet10,
    Pyramid5,
    Wedge6,
    Wedge15,
    Hex8,
    Hex20,
}

pub const SHAPES: [Shape; 13] = [
    Shape::Line2,
    Shape::Line3,
    Shape::Tri3,
    Shape::Tri6,
    Shape::Quad4,
    Shape::Quad8,
    Shape::Tet4,
    Shape::Tet10,
    Shape::Pyramid5,
    Shape::Wedge6,
    Shape::Wedge15,
    Shape::Hex8,
    Shape::Hex20,
];

const LINE_EDGES: [[usize; 2]; 1] = [[0, 1]];
const TRI_EDGES: [[usize; 2]; 3] = [[0, 1], [1, 2], [2, 0]];
const QUAD_EDGES: [[usize; 2]; 4] = [[0, 1], [1, 2], [2, 3], [3, 0]];
const TET_EDGES: [[usize; 2]; 6] = [[0, 1], [1, 2], [2, 0], [0, 3], [1, 3], [2, 3]];
const PYRAMID_EDGES: [[usize; 2]; 8] = [[0, 1], [1, 2], [2, 3], [3, 0], [0, 4], [1, 4], [2, 4], [3, 4]];
const WEDGE_EDGES: [[usize; 2]; 9] = [[0, 1], [1, 2], [2, 0], [3, 4], [4, 5], [5, 3], [0, 3], [1, 4], [2, 5]];
const HEX_EDGES: [[usize; 2]; 12] =
    [[0, 1], [1, 2], [2, 3], [3, 0], [4, 5], [5, 6], [6, 7], [7, 4], [0, 4], [1, 5], [2, 6], [3, 7]];

const TET_FACES: [&[usize]; 4] = [&[0, 2, 1], &[0, 1, 3], &[1, 2, 3], &[2, 0, 3]];
const PYRAMID_FACES: [&[usize]; 5] = [&[0, 3, 2, 1], &[0, 1, 4], &[1, 2, 4], &[2, 3, 4], &[3, 0, 4]];
const WEDGE_FACES: [&[usize]; 5] = [&[0, 2, 1], &[3, 4, 5], &[0, 1, 4, 3], &[1, 2, 5, 4], &[2, 0, 3, 5]];
const HEX_FACES: [&[usize]; 6] =
    [&[0, 3, 2, 1], &[4, 5, 6, 7], &[0, 1, 5, 4], &[1, 2, 6, 5], &[2, 3, 7, 6], &[3, 0, 4, 7]];

impl Shape {
    /// The name in our own files.
    pub fn name(self) -> &'static str {
        match self {
            Shape::Line2 => "line2",
            Shape::Line3 => "line3",
            Shape::Tri3 => "tri3",
            Shape::Tri6 => "tri6",
            Shape::Quad4 => "quad4",
            Shape::Quad8 => "quad8",
            Shape::Tet4 => "tet4",
            Shape::Tet10 => "tet10",
            Shape::Pyramid5 => "pyramid5",
            Shape::Wedge6 => "wedge6",
            Shape::Wedge15 => "wedge15",
            Shape::Hex8 => "hex8",
            Shape::Hex20 => "hex20",
        }
    }

    pub fn dimension(self) -> usize {
        match self {
            Shape::Line2 | Shape::Line3 => 1,
            Shape::Tri3 | Shape::Tri6 | Shape::Quad4 | Shape::Quad8 => 2,
            _ => 3,
        }
    }

    pub fn is_second_order(self) -> bool {
        match self {
            Shape::Line3 | Shape::Tri6 | Shape::Quad8 | Shape::Tet10 | Shape::Wedge15 | Shape::Hex20 => true,
            _ => false,
        }
    }

    pub fn corners(self) -> usize {
        match self {
            Shape::Line2 | Shape::Line3 => 2,
            Shape::Tri3 | Shape::Tri6 => 3,
            Shape::Quad4 | Shape::Quad8 | Shape::Tet4 | Shape::Tet10 => 4,
            Shape::Pyramid5 => 5,
            Shape::Wedge6 | Shape::Wedge15 => 6,
            Shape::Hex8 | Shape::Hex20 => 8,
        }
    }

    pub fn nodes(self) -> usize {
        if self.is_second_order() { self.corners() + self.edges().len() } else { self.corners() }
    }

    /// Each edge's corners. Node `corners() + k` of a second-order shape lies on edge `k`.
    pub fn edges(self) -> &'static [[usize; 2]] {
        match self {
            Shape::Line2 | Shape::Line3 => &LINE_EDGES,
            Shape::Tri3 | Shape::Tri6 => &TRI_EDGES,
            Shape::Quad4 | Shape::Quad8 => &QUAD_EDGES,
            Shape::Tet4 | Shape::Tet10 => &TET_EDGES,
            Shape::Pyramid5 => &PYRAMID_EDGES,
            Shape::Wedge6 | Shape::Wedge15 => &WEDGE_EDGES,
            Shape::Hex8 | Shape::Hex20 => &HEX_EDGES,
        }
    }

    /// Each face's corners, for a solid. Other shapes have none.
    pub fn faces(self) -> &'static [&'static [usize]] {
        match self {
            Shape::Tet4 | Shape::Tet10 => &TET_FACES,
            Shape::Pyramid5 => &PYRAMID_FACES,
            Shape::Wedge6 | Shape::Wedge15 => &WEDGE_FACES,
            Shape::Hex8 | Shape::Hex20 => &HEX_FACES,
            _ => &[],
        }
    }
}
