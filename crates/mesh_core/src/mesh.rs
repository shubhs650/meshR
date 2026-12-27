//! Nodes, elements and their tags.

use std::collections::{BTreeMap, BTreeSet};

use exact::Point;
use section::Section;

use crate::constraint::{Link, PointMass, Reach, Spring, Tie};
use crate::frame::Frame;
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
    /// At most one for each shape: tetrahedra, then other solids, then the rest, and otherwise in the order in which the shapes came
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
    pub ties: Vec<Tie>,
    /// Pairs of bodies that may be in the same place, the lesser number first. Nothing joins them there.
    pub overlaps: Vec<[u32; 2]>,
    pub links: Vec<Link>,
    pub springs: Vec<Spring>,
    pub masses: Vec<PointMass>,
    /// How many parts there should be that nothing joins, if somebody knows
    pub parts: Option<u32>,
    pub measures: Vec<Measure>,
    pub groups: Vec<Group>,
}

fn rank(shape: Shape) -> usize {
    match shape {
        Shape::Tet4 | Shape::Tet10 => 0,
        _ if shape.dimension() == 3 => 1,
        _ => 2,
    }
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
            ties: Vec::new(),
            overlaps: Vec::new(),
            links: Vec::new(),
            springs: Vec::new(),
            masses: Vec::new(),
            parts: None,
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
                let place = self.blocks.iter().position(|block| rank(block.shape) > rank(shape)).unwrap_or(self.blocks.len());
                self.blocks.insert(place, Block { shape, nodes: Vec::new(), regions: Vec::new() });
                place
            }
        };
        let block = &mut self.blocks[place];
        block.nodes.extend_from_slice(nodes);
        block.regions.push(region);
    }

    /// Adds all of another mesh with the same frame. `named` gives its entities the numbers that they get here. A group with a name that is here
    /// already goes on.
    pub fn append(&mut self, other: &Mesh, named: &dyn Fn(Entity) -> Entity) {
        self.append_onto(other, named, &BTreeMap::new());
    }

    /// The same for a mesh that has some nodes in common with this one: `same` gives the nodes here that stand for some of its own. A facet that both have
    /// is there once, with a body on each side. So are segments, and what the geometry says of them. The numbers are those that its nodes get here.
    pub fn append_onto(&mut self, other: &Mesh, named: &dyn Fn(Entity) -> Entity, same: &BTreeMap<u32, u32>) -> Vec<u32> {
        assert!(self.frame == other.frame, "both meshes need the same frame");
        let number = |entity: Entity| match named(entity) {
            Entity::Body(id) | Entity::Face(id) | Entity::Edge(id) | Entity::Vertex(id) | Entity::Back(id) => id,
        };
        let new: Vec<u32> = other.nodes.iter().enumerate().map(|(node, &point)| match same.get(&(node as u32)) {
            Some(&here) => here,
            None => self.add_node(point),
        }).collect();
        let node_of = |node: u32| new[node as usize];
        let materials: Vec<u32> = other.materials.iter().map(|name| {
            let place = self.materials.iter().position(|known| known == name).unwrap_or(self.materials.len());
            if place == self.materials.len() {
                self.materials.push(name.clone());
            }
            place as u32
        }).collect();
        let sections: Vec<u32> = other.sections.iter().map(|section| self.add_section(section.clone())).collect();
        let regions: Vec<u32> = other.regions.iter().map(|region| self.add_region(Region {
            body: number(Entity::Body(region.body)), entity: named(region.entity),
            material: materials[region.material as usize], section: sections[region.section as usize],
        })).collect();
        for block in &other.blocks {
            for element in 0..block.len() {
                let nodes: Vec<u32> = block.nodes(element).iter().map(|&node| node_of(node)).collect();
                self.add_element(block.shape, &nodes, regions[block.region(element) as usize]);
            }
        }

        let is_common = |nodes: &[u32]| nodes.iter().all(|node| same.contains_key(node));
        let sorted = |corners: &[u32]| {
            let mut corners = corners.to_vec();
            corners.sort_unstable();
            corners
        };
        let mut facets: BTreeMap<(u32, Vec<u32>), usize> = BTreeMap::new();
        let (mut segments, mut corners): (BTreeSet<(u32, [u32; 2])>, BTreeSet<u32>) = (BTreeSet::new(), BTreeSet::new());
        if !same.is_empty() {
            facets.extend(self.facets.iter().enumerate().map(|(place, facet)| ((facet.face, sorted(facet.corners())), place)));
            segments.extend(self.segments.iter().map(|segment| (segment.edge, segment.nodes)));
            corners.extend(self.corners.iter().map(|corner| corner.vertex));
        }
        let body = |body: Option<u32>| body.map(|body| number(Entity::Body(body)));
        for facet in &other.facets {
            let own = Facet {
                corners: facet.corners.map(|node| if node == NONE { NONE } else { node_of(node) }),
                face: number(Entity::Face(facet.face)), front: body(facet.front), back: body(facet.back),
            };
            let known = if is_common(facet.corners()) { facets.get(&(own.face, sorted(own.corners()))) } else { None };
            match known {
                Some(&place) => {
                    let known = &mut self.facets[place];
                    known.front = known.front.or(own.front);
                    known.back = known.back.or(own.back);
                }
                None => self.facets.push(own),
            }
        }
        for segment in &other.segments {
            let own = Segment { edge: number(Entity::Edge(segment.edge)), nodes: segment.nodes.map(node_of) };
            if !segments.contains(&(own.edge, own.nodes)) {
                self.segments.push(own);
            }
        }
        for corner in &other.corners {
            let own = Corner { vertex: number(Entity::Vertex(corner.vertex)), node: node_of(corner.node) };
            if !corners.contains(&own.vertex) {
                self.corners.push(own);
            }
        }
        let faces = |faces: &[u32]| faces.iter().map(|&face| number(Entity::Face(face))).collect::<Vec<u32>>();
        self.joints.extend(other.joints.iter().map(|joint| Joint {
            edge: number(Entity::Edge(joint.edge)), sides: joint.sides.iter().map(|&(face, is_along)| (number(Entity::Face(face)), is_along)).collect(),
        }));
        self.ties.extend(other.ties.iter().map(|tie| Tie { first: faces(&tie.first), second: faces(&tie.second), tolerance: tie.tolerance }));
        self.overlaps.extend(other.overlaps.iter().map(|pair| {
            let [a, b] = pair.map(|body| number(Entity::Body(body)));
            [a.min(b), a.max(b)]
        }));
        self.links.extend(other.links.iter().map(|link| Link {
            hold: link.hold, node: node_of(link.node),
            reach: match &link.reach {
                Reach::Nodes(nodes) => Reach::Nodes(nodes.iter().map(|&node| node_of(node)).collect()),
                Reach::Faces(all) => Reach::Faces(faces(all)),
            },
        }));
        self.springs.extend(other.springs.iter().map(|spring| Spring { node: node_of(spring.node), other: spring.other.map(node_of), stiffness: spring.stiffness }));
        self.masses.extend(other.masses.iter().map(|point| PointMass { node: node_of(point.node), mass: point.mass }));
        let measured: BTreeSet<Entity> = if same.is_empty() { BTreeSet::new() } else { self.measures.iter().map(|measure| measure.entity).collect() };
        self.measures.extend(other.measures.iter().map(|measure| Measure { entity: named(measure.entity), ..*measure }).filter(|measure| !measured.contains(&measure.entity)));
        for group in &other.groups {
            let members: Vec<Entity> = group.members.iter().map(|&member| named(member)).collect();
            match self.groups.iter_mut().find(|known| known.name == group.name) {
                Some(known) => members.into_iter().for_each(|member| if !known.members.contains(&member) { known.members.push(member) }),
                None => self.groups.push(Group { name: group.name.clone(), members }),
            }
        }
        new
    }

    pub fn blocks(&self) -> &[Block] {
        &self.blocks
    }

    /// An element's number counts through the blocks in their order.
    pub fn element_count(&self) -> usize {
        self.blocks.iter().map(|block| block.len()).sum()
    }
}
