//! Nodes, elements and their tags.

use exact::Point;

use crate::frame::Frame;
use crate::profile::Profile;
use crate::shape::Shape;

/// The CAD entity that an element or a group stands for, by its number in the geometry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Entity {
    Body(u32),
    Face(u32),
    Edge(u32),
    Vertex(u32),
    /// The side of a face of a sheet that its normal points away from, in groups alone. `Face` is the other side there.
    Back(u32),
}

/// What an element's cross-section adds to its nodes.
#[derive(Clone, Debug, PartialEq)]
pub enum Section {
    Solid,
    /// `offset` is how far the reference surface lies from the middle one, along the normal, in thicknesses.
    Shell { thickness: f64, offset: f64 },
    /// `direction` is the section's first axis. The second one is the direction of the element times the first. `offset` is how far the
    /// middle of the section is from the element's line, along these axes.
    Beam { profile: Profile, direction: [f64; 3], offset: [f64; 2] },
    /// A bar with joints at its ends, which takes no bending
    Truss { area: f64 },
    PlaneStress { thickness: f64 },
    PlaneStrain { thickness: f64 },
    Axisymmetric,
}

/// The name of the material if nobody gave one
pub const MATERIAL: &str = "MATERIAL";

/// The tags that a set of elements shares.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Region {
    pub body: u32,
    pub entity: Entity,
    /// An index of `Mesh::materials`
    pub material: u32,
    /// An index of `Mesh::sections`
    pub section: u32,
}

/// All elements of one shape.
#[derive(Clone, Debug)]
pub struct Block {
    shape: Shape,
    nodes: Vec<u32>,
    regions: Vec<u32>,
}

impl Block {
    pub fn shape(&self) -> Shape {
        self.shape
    }

    pub fn len(&self) -> usize {
        self.regions.len()
    }

    pub fn is_empty(&self) -> bool {
        self.regions.is_empty()
    }

    #[inline]
    pub fn nodes(&self, element: usize) -> &[u32] {
        let size = self.shape.nodes();
        &self.nodes[element * size..(element + 1) * size]
    }

    pub fn region(&self, element: usize) -> u32 {
        self.regions[element]
    }
}

/// A triangle or a quadrilateral on the surface of a body. Its corners turn counterclockwise as seen from the front.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Facet {
    corners: [u32; 4],
    /// The CAD face that it lies on
    pub face: u32,
    /// The body in front of it, or none at the outside
    pub front: Option<u32>,
    pub back: Option<u32>,
}

/// No node has this number.
const NONE: u32 = u32::MAX;

impl Facet {
    pub fn triangle(corners: [u32; 3], face: u32, front: Option<u32>, back: Option<u32>) -> Facet {
        Facet { corners: [corners[0], corners[1], corners[2], NONE], face, front, back }
    }

    pub fn quadrilateral(corners: [u32; 4], face: u32, front: Option<u32>, back: Option<u32>) -> Facet {
        Facet { corners, face, front, back }
    }

    pub fn corners(&self) -> &[u32] {
        if self.corners[3] == NONE { &self.corners[..3] } else { &self.corners }
    }
}

/// A side of facets or shells that lies on a CAD edge, or an element of a beam. It runs as the edge does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Segment {
    pub edge: u32,
    pub nodes: [u32; 2],
}

/// The node at a CAD vertex
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Corner {
    pub vertex: u32,
    pub node: u32,
}

/// Which CAD faces meet at a CAD edge of a sheet, and whether each one's elements run along the edge as its segments do. A face that goes
/// on behind the edge is there twice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Joint {
    pub edge: u32,
    pub sides: Vec<(u32, bool)>,
}

/// A volume, area or length that the geometry states, and what the mesh should have instead.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Measure {
    pub entity: Entity,
    pub value: f64,
    /// What the mesh has more than the geometry, because its elements are flat where that is curved
    pub difference: f64,
    /// How far the mesh may be from `value + difference`
    pub allowance: f64,
}

/// A named set of CAD entities, for loads and supports.
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub name: String,
    pub members: Vec<Entity>,
}

#[derive(Clone)]
pub struct Mesh {
    pub frame: Frame,
    nodes: Vec<Point>,
    /// At most one for each shape, in the order in which the shapes came
    blocks: Vec<Block>,
    pub regions: Vec<Region>,
    pub sections: Vec<Section>,
    /// By name only. What they are, a solver has to be told.
    pub materials: Vec<String>,
    pub facets: Vec<Facet>,
    pub segments: Vec<Segment>,
    pub corners: Vec<Corner>,
    /// One for each CAD edge that has segments, if the mesh has shells
    pub joints: Vec<Joint>,
    pub measures: Vec<Measure>,
    pub groups: Vec<Group>,
}

impl Mesh {
    pub fn new(frame: Frame) -> Mesh {
        Mesh {
            frame,
            nodes: Vec::new(),
            blocks: Vec::new(),
            regions: Vec::new(),
            sections: Vec::new(),
            materials: vec![String::from(MATERIAL)],
            facets: Vec::new(),
            segments: Vec::new(),
            corners: Vec::new(),
            joints: Vec::new(),
            measures: Vec::new(),
            groups: Vec::new(),
        }
    }

    pub fn add_node(&mut self, point: Point) -> u32 {
        assert!(self.nodes.len() < NONE as usize, "a mesh has fewer than 2^32 - 1 nodes");
        self.nodes.push(point);
        (self.nodes.len() - 1) as u32
    }

    pub fn nodes(&self) -> &[Point] {
        &self.nodes
    }

    pub fn set_node(&mut self, node: u32, point: Point) {
        self.nodes[node as usize] = point;
    }

    pub fn position(&self, node: u32) -> [f64; 3] {
        self.frame.position(self.nodes[node as usize])
    }

    /// The region's number, which is an old one if the same tags came before.
    pub fn add_region(&mut self, region: Region) -> u32 {
        for (number, old) in self.regions.iter().enumerate() {
            if *old == region {
                return number as u32;
            }
        }
        self.regions.push(region);
        (self.regions.len() - 1) as u32
    }

    pub fn add_section(&mut self, section: Section) -> u32 {
        for (number, old) in self.sections.iter().enumerate() {
            if *old == section {
                return number as u32;
            }
        }
        self.sections.push(section);
        (self.sections.len() - 1) as u32
    }

    /// The nodes, region and shape have to fit each other, which is a rule for the caller and not for its input.
    pub fn add_element(&mut self, shape: Shape, nodes: &[u32], region: u32) {
        assert!(nodes.len() == shape.nodes(), "an element needs as many nodes as its shape");
        assert!((region as usize) < self.regions.len(), "an element's region has to exist");
        for &node in nodes {
            assert!((node as usize) < self.nodes.len(), "an element's nodes have to exist");
        }
        let found = self.blocks.iter().position(|block| block.shape == shape);
        let place = match found {
            Some(place) => place,
            None => {
                self.blocks.push(Block { shape, nodes: Vec::new(), regions: Vec::new() });
                self.blocks.len() - 1
            }
        };
        let block = &mut self.blocks[place];
        block.nodes.extend_from_slice(nodes);
        block.regions.push(region);
    }

    pub fn blocks(&self) -> &[Block] {
        &self.blocks
    }

    /// An element's number counts through the blocks in their order.
    pub fn element_count(&self) -> usize {
        self.blocks.iter().map(|block| block.len()).sum()
    }
}
