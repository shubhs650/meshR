//! Shells, beams and 2D meshes from bent rectangles and bars, with CAD edges and joints as the caller names them.

use std::collections::{BTreeMap, HashMap};

use exact::Point;
use mesh_core::{Corner, Entity, Frame, Joint, Measure, Mesh, Region, Section, Segment, Shape};

/// A sheet model that grows patch by patch. Nodes in one place are one node.
pub struct Sheets {
    mesh: Mesh,
    nodes: HashMap<Point, u32>,
    joints: BTreeMap<u32, Vec<(u32, bool)>>,
    /// Area or length by the geometry
    sizes: BTreeMap<Entity, f64>,
    /// How far the mesh may be off, as a part
    pub allowance: f64,
}

impl Sheets {
    pub fn new(low: [f64; 3], high: [f64; 3]) -> Sheets {
        let mesh = Mesh::new(Frame::around(low, high).expect("the box is fine"));
        Sheets { mesh, nodes: HashMap::new(), joints: BTreeMap::new(), sizes: BTreeMap::new(), allowance: 1e-9 }
    }

    fn node(&mut self, at: [f64; 3]) -> u32 {
        let point = self.mesh.frame.snap(at).expect("it is in the box");
        match self.nodes.get(&point) {
            Some(&node) => node,
            None => {
                let node = self.mesh.add_node(point);
                self.nodes.insert(point, node);
                node
            }
        }
    }

    fn region(&mut self, entity: Entity, section: Section, size: f64) -> u32 {
        *self.sizes.entry(entity).or_default() += size;
        let section = self.mesh.add_section(section);
        self.mesh.add_region(Region { body: 0, entity, material: 0, section })
    }

    /// Cells of a unit square, bent to `place`. The edges are those at the bottom, right, top and left, each with whether it runs
    /// counterclockwise around the square. Where there is none, the face goes on.
    pub fn patch(&mut self, face: u32, section: &Section, shape: Shape, cells: [usize; 2], size: f64, edges: [Option<(u32, bool)>; 4], place: &dyn Fn([f64; 2]) -> [f64; 3]) {
        let region = self.region(Entity::Face(face), section.clone(), size);
        let [n, m] = cells;
        for i in 0..n {
            for j in 0..m {
                let corners = [[i, j], [i + 1, j], [i + 1, j + 1], [i, j + 1]];
                let all: Vec<Vec<[usize; 2]>> = if shape.corners() == 4 {
                    vec![corners.to_vec()]
                } else if (i + j) % 2 == 0 {
                    vec![vec![corners[0], corners[1], corners[2]], vec![corners[0], corners[2], corners[3]]]
                } else {
                    vec![vec![corners[0], corners[1], corners[3]], vec![corners[1], corners[2], corners[3]]]
                };
                for corners in all {
                    let mut places: Vec<[f64; 2]> = corners.iter().map(|corner| corner.map(|c| c as f64)).collect();
                    if shape.is_second_order() {
                        for [a, b] in shape.edges() {
                            places.push([0, 1].map(|k| (places[*a][k] + places[*b][k]) / 2.0));
                        }
                    }
                    let nodes: Vec<u32> = places.into_iter().map(|[x, y]| self.node(place([x / n as f64, y / m as f64]))).collect();
                    self.mesh.add_element(shape, &nodes, region);
                }
            }
        }
        for (side, edge) in edges.into_iter().enumerate() {
            let Some((edge, is_along)) = edge else { continue };
            self.joints.entry(edge).or_default().push((face, is_along));
            let count = cells[side % 2];
            for k in 0..count {
                let [mut a, mut b] = [k, k + 1].map(|k| {
                    let t = k as f64 / count as f64;
                    self.node(place([[t, 0.0], [1.0, t], [1.0 - t, 1.0], [0.0, 1.0 - t]][side]))
                });
                if !is_along {
                    (a, b) = (b, a);
                }
                self.segment(edge, [a, b]);
            }
        }
    }

    fn segment(&mut self, edge: u32, nodes: [u32; 2]) {
        let segment = Segment { edge, nodes };
        if !self.mesh.segments.contains(&segment) {
            self.mesh.segments.push(segment);
        }
    }

    /// Elements of a beam along an edge, which may have faces as well
    pub fn bar(&mut self, edge: u32, section: &Section, shape: Shape, cells: usize, size: f64, place: &dyn Fn(f64) -> [f64; 3]) {
        let region = self.region(Entity::Edge(edge), section.clone(), size);
        self.joints.entry(edge).or_default();
        for k in 0..cells {
            let at = |t: f64| place(t / cells as f64);
            let mut nodes = vec![self.node(at(k as f64)), self.node(at((k + 1) as f64))];
            if shape.is_second_order() {
                nodes.push(self.node(at(k as f64 + 0.5)));
            }
            self.segment(edge, [nodes[0], nodes[1]]);
            self.mesh.add_element(shape, &nodes, region);
        }
    }

    /// With a vertex at each end of an edge
    pub fn finish(mut self) -> Mesh {
        let mut count: BTreeMap<(u32, u32), usize> = BTreeMap::new();
        for segment in &self.mesh.segments {
            for node in segment.nodes {
                *count.entry((segment.edge, node)).or_default() += 1;
            }
        }
        let mut ends: Vec<u32> = count.into_iter().filter(|&(_, count)| count == 1).map(|((_, node), _)| node).collect();
        ends.sort_unstable();
        ends.dedup();
        self.mesh.corners = ends.into_iter().enumerate().map(|(vertex, node)| Corner { vertex: vertex as u32, node }).collect();
        self.mesh.joints = self.joints.into_iter().map(|(edge, sides)| Joint { edge, sides }).collect();
        let allowance = self.allowance;
        self.mesh.measures =
            self.sizes.into_iter().map(|(entity, value)| Measure { entity, value, difference: 0.0, allowance: allowance * value }).collect();
        self.mesh
    }
}
