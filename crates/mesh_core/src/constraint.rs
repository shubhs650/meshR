//! What holds parts of a mesh together that share no nodes, and what is at single nodes.

/// CAD faces that are glued onto others, whose elements need not match theirs
#[derive(Clone, Debug, PartialEq)]
pub struct Tie {
    /// Every node here follows the others. So these have to lie on the second ones wholly, and should have the smaller elements.
    pub first: Vec<u32>,
    pub second: Vec<u32>,
    /// How far a node of the first ones may be from the second ones
    pub tolerance: f64,
}

/// How a link holds its nodes
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hold {
    /// They move with the first node as on a stiff body.
    Rigid,
    /// What acts on the first node is spread over them, and they can move against each other.
    Distributing,
}

impl Hold {
    /// The name in our own files
    pub fn name(self) -> &'static str {
        match self {
            Hold::Rigid => "rigid",
            Hold::Distributing => "distributing",
        }
    }
}

/// The nodes that a link holds
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reach {
    Nodes(Vec<u32>),
    /// All nodes on some CAD faces
    Faces(Vec<u32>),
}

/// A node that holds others. It may belong to a shell or a beam, or to nothing else.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub hold: Hold,
    pub node: u32,
    pub reach: Reach,
}

/// A spring for each direction of the axes, between two nodes or from one to the ground
#[derive(Clone, Debug, PartialEq)]
pub struct Spring {
    pub node: u32,
    pub other: Option<u32>,
    /// Force over distance. 0 is no spring in that direction.
    pub stiffness: [f64; 3],
}

/// A mass at a node
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointMass {
    pub node: u32,
    pub mass: f64,
}
