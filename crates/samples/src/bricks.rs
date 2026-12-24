//! Hexahedra and wedges from a bent lattice, with pyramids and tetrahedra beside them, and what a file of them holds, open to every kind of damage

use std::collections::BTreeMap;

use mesh_core::{Corner, Entity, Facet, Frame, Measure, Mesh, Region, Section, Segment, Shape};

use crate::draft::{EDGES, Random, UNJOINED, part};

type Cell = [usize; 3];

/// Corners of each edge of a solid, in the order of the nodes in their middles
pub const HEX_EDGES: [[usize; 2]; 12] = [[0, 1], [1, 2], [2, 3], [3, 0], [4, 5], [5, 6], [6, 7], [7, 4], [0, 4], [1, 5], [2, 6], [3, 7]];
pub const WEDGE_EDGES: [[usize; 2]; 9] = [[0, 1], [1, 2], [2, 0], [3, 4], [4, 5], [5, 3], [0, 3], [1, 4], [2, 5]];

const PYRAMID_EDGES: [[usize; 2]; 8] = [[0, 1], [1, 2], [2, 3], [3, 0], [0, 4], [1, 4], [2, 4], [3, 4]];

const TET_FACES: [&[usize]; 4] = [&[0, 2, 1], &[0, 1, 3], &[1, 2, 3], &[2, 0, 3]];
const PYRAMID_FACES: [&[usize]; 5] = [&[0, 3, 2, 1], &[0, 1, 4], &[1, 2, 4], &[2, 3, 4], &[3, 0, 4]];
const HEX_FACES: [&[usize]; 6] = [&[0, 3, 2, 1], &[4, 5, 6, 7], &[0, 1, 5, 4], &[1, 2, 6, 5], &[2, 3, 7, 6], &[3, 0, 4, 7]];
const WEDGE_FACES: [&[usize]; 5] = [&[0, 2, 1], &[3, 4, 5], &[0, 1, 4, 3], &[1, 2, 5, 4], &[2, 0, 3, 5]];

/// The corners of a cell, by how far they are along each axis
const CUBE: [[usize; 3]; 8] = [[0, 0, 0], [1, 0, 0], [1, 1, 0], [0, 1, 0], [0, 0, 1], [1, 0, 1], [1, 1, 1], [0, 1, 1]];

/// The number of corners of an element with so many nodes
pub fn corners(nodes: usize) -> usize {
    match nodes {
        4 | 10 => 4,
        5 => 5,
        6 | 15 => 6,
        _ => 8,
    }
}

pub fn edges(nodes: usize) -> &'static [[usize; 2]] {
    match corners(nodes) {
        4 => &EDGES,
        5 => &PYRAMID_EDGES,
        6 => &WEDGE_EDGES,
        _ => &HEX_EDGES,
    }
}

pub fn faces(nodes: usize) -> &'static [&'static [usize]] {
    match corners(nodes) {
        4 => &TET_FACES,
        5 => &PYRAMID_FACES,
        6 => &WEDGE_FACES,
        _ => &HEX_FACES,
    }
}

/// Cells that become a hexahedron each, or two wedges
pub struct Grid<'a> {
    pub cells: Cell,
    /// Directions in which the last cell is next to the first
    pub closed: [bool; 3],
    /// The body of each cell, or none for a hole
    pub body: &'a dyn Fn(Cell) -> Option<u32>,
    /// Which become two wedges with their triangles across the third axis
    pub is_halved: &'a dyn Fn(Cell) -> bool,
    pub is_second_order: bool,
    /// Where a point goes, in steps. Its coordinates count cells.
    pub place: &'a dyn Fn([f64; 3]) -> [f64; 3],
}

/// What a file holds
#[derive(Clone)]
pub struct BrickDraft {
    pub frame: String,
    pub nodes: Vec<[i64; 3]>,
    /// Bodies
    pub regions: Vec<u32>,
    /// Region and nodes
    pub bricks: Vec<(u32, Vec<u32>)>,
    /// Face, front, back and corners
    pub facets: Vec<(u32, Option<u32>, Option<u32>, Vec<u32>)>,
    /// Edge and nodes
    pub segments: Vec<(u32, [u32; 2])>,
    /// Vertex and node
    pub points: Vec<(u32, u32)>,
    pub measures: Vec<String>,
    pub groups: Vec<String>,
}

impl Grid<'_> {
    pub fn draft(&self) -> BrickDraft {
        let mut draft = BrickDraft::plain(Vec::new(), Vec::new(), 0);
        let mut known: BTreeMap<[usize; 3], u32> = BTreeMap::new();
        for i in 0..self.cells[0] {
            for j in 0..self.cells[1] {
                for k in 0..self.cells[2] {
                    let cell = [i, j, k];
                    let Some(body) = (self.body)(cell) else { continue };
                    let region = draft.regions.iter().position(|&other| other == body).unwrap_or_else(|| {
                        draft.regions.push(body);
                        draft.regions.len() - 1
                    }) as u32;
                    let parts: &[&[usize]] = if (self.is_halved)(cell) { &[&[0, 1, 2, 4, 5, 6], &[0, 2, 3, 4, 6, 7]] } else { &[&[0, 1, 2, 3, 4, 5, 6, 7]] };
                    for part in parts {
                        // Places in half cells
                        let mut places: Vec<[usize; 3]> = part.iter().map(|&corner| [0, 1, 2].map(|x| 2 * (cell[x] + CUBE[corner][x]))).collect();
                        if self.is_second_order {
                            let middles: Vec<[usize; 3]> = edges(part.len()).iter().map(|&[a, b]| [0, 1, 2].map(|x| (places[a][x] + places[b][x]) / 2)).collect();
                            places.extend(middles);
                        }
                        let nodes = places.iter().map(|at| {
                            let at = [0, 1, 2].map(|x| if self.closed[x] { at[x] % (2 * self.cells[x]) } else { at[x] });
                            *known.entry(at).or_insert_with(|| {
                                draft.nodes.push((self.place)(at.map(|x| x as f64 / 2.0)).map(|x| x.round() as i64));
                                draft.nodes.len() as u32 - 1
                            })
                        }).collect();
                        draft.bricks.push((region, nodes));
                    }
                }
            }
        }
        let ways = self.ways();
        draft.close_by(&|brick, face| ways[brick][face]);
        draft
    }

    /// Where the faces of each element look on the lattice
    fn ways(&self) -> Vec<Vec<u32>> {
        let mut all = Vec::new();
        for i in 0..self.cells[0] {
            for j in 0..self.cells[1] {
                for k in 0..self.cells[2] {
                    if (self.body)([i, j, k]).is_none() {
                        continue;
                    }
                    // Down, up, and then around: towards -y, x, y and -x. The faces of the wedges between them are 9.
                    if (self.is_halved)([i, j, k]) {
                        all.push(vec![0, 1, 2, 3, 9]);
                        all.push(vec![0, 1, 9, 4, 5]);
                    } else {
                        all.push(vec![0, 1, 2, 3, 4, 5]);
                    }
                }
            }
        }
        all
    }
}

fn find(leader: &[usize], mut number: usize) -> usize {
    while leader[number] != number {
        number = leader[number];
    }
    number
}

impl BrickDraft {
    /// Without facets and with coordinates as they are
    pub fn plain(nodes: Vec<[i64; 3]>, bricks: Vec<(u32, Vec<u32>)>, bodies: u32) -> BrickDraft {
        let (facets, segments, points) = (Vec::new(), Vec::new(), Vec::new());
        let frame = "0e0 0e0 0e0 1e0".to_string();
        BrickDraft { frame, nodes, regions: (0..bodies).collect(), bricks, facets, segments, points, measures: Vec::new(), groups: Vec::new() }
    }

    pub fn body(&self, brick: usize) -> u32 {
        self.regions[self.bricks[brick].0 as usize]
    }

    /// The elements at each face, by its sorted corners: the element's number, the face's among its own, and the corners as seen from outside
    pub fn faces(&self) -> BTreeMap<Vec<u32>, Vec<(usize, usize, Vec<u32>)>> {
        let mut all: BTreeMap<Vec<u32>, Vec<(usize, usize, Vec<u32>)>> = BTreeMap::new();
        for (number, (_, nodes)) in self.bricks.iter().enumerate() {
            for (face, places) in faces(nodes.len()).iter().enumerate() {
                let corners: Vec<u32> = places.iter().map(|&k| nodes[k]).collect();
                let mut key = corners.clone();
                key.sort_unstable();
                all.entry(key).or_default().push((number, face, corners));
            }
        }
        all
    }

    /// Gives it the facets that its elements call for, segments, points, and measures that allow everything. Facets that look the same way by
    /// `way` and have a side in common are on one face.
    pub fn close_by(&mut self, way: &dyn Fn(usize, usize) -> u32) {
        let mut keys = Vec::new();
        self.facets.clear();
        for owners in self.faces().into_values() {
            let (one, other) = (&owners[0], owners.get(1));
            let (back, front) = (self.body(one.0), other.map(|other| self.body(other.0)));
            if front != Some(back) {
                self.facets.push((0, front, Some(back), one.2.clone()));
                keys.push((way(one.0, one.1), front, back));
            }
        }
        let mut sides: BTreeMap<[u32; 2], Vec<usize>> = BTreeMap::new();
        for (number, (_, _, _, corners)) in self.facets.iter().enumerate() {
            for k in 0..corners.len() {
                let (a, b) = (corners[k], corners[(k + 1) % corners.len()]);
                sides.entry([a.min(b), a.max(b)]).or_default().push(number);
            }
        }
        let mut leader: Vec<usize> = (0..self.facets.len()).collect();
        for facets in sides.values().filter(|facets| facets.len() == 2 && keys[facets[0]] == keys[facets[1]]) {
            let (one, other) = (find(&leader, facets[0]), find(&leader, facets[1]));
            leader[one.max(other)] = one.min(other);
        }
        let mut faces: Vec<usize> = Vec::new();
        for number in 0..self.facets.len() {
            let first = find(&leader, number);
            let face = faces.iter().position(|&other| other == first).unwrap_or_else(|| {
                faces.push(first);
                faces.len() - 1
            });
            self.facets[number].0 = face as u32;
        }
        self.add_segments();
        self.measures = self.regions.iter().map(|body| format!("body {} 1e0 0e0 1e300", body)).collect();
        self.measures.extend((0..faces.len()).map(|face| format!("face {} 1e0 0e0 1e300", face)));
    }

    /// The same with all facets of one face
    pub fn close(&mut self) {
        self.close_by(&|_, _| 0);
    }

    /// Each side that needs a segment gets one. Segments between the same faces that follow each other are on one edge.
    pub fn add_segments(&mut self) {
        let mut sides: BTreeMap<[u32; 2], Vec<u32>> = BTreeMap::new();
        for (face, _, _, corners) in &self.facets {
            for k in 0..corners.len() {
                let (a, b) = (corners[k], corners[(k + 1) % corners.len()]);
                sides.entry([a.min(b), a.max(b)]).or_default().push(*face);
            }
        }
        sides.values_mut().for_each(|faces| faces.sort_unstable());
        sides.retain(|_, faces| faces.len() != 2 || faces[0] != faces[1]);
        let mut at_node: BTreeMap<u32, Vec<[u32; 2]>> = BTreeMap::new();
        for &side in sides.keys() {
            side.iter().for_each(|&node| at_node.entry(node).or_default().push(side));
        }
        let goes_on = |node: u32| match &at_node[&node][..] {
            [one, other] => sides[one] == sides[other],
            _ => false,
        };
        self.points = at_node.keys().filter(|&&node| !goes_on(node)).enumerate().map(|(vertex, &node)| (vertex as u32, node)).collect();
        let mut edges: BTreeMap<[u32; 2], u32> = BTreeMap::new();
        let mut count = 0;
        for &first in sides.keys() {
            if edges.contains_key(&first) {
                continue;
            }
            let mut open = vec![first];
            while let Some(side) = open.pop() {
                if edges.contains_key(&side) {
                    continue;
                }
                edges.insert(side, count);
                side.iter().filter(|&&node| goes_on(node)).for_each(|node| open.extend(&at_node[node]));
            }
            count += 1;
        }
        self.segments = edges.into_iter().map(|(nodes, edge)| (edge, nodes)).collect();
    }

    pub fn text(&self) -> String {
        let mut out = format!("meshr-mesh 5\nframe {}\n", self.frame);
        let list = |nodes: &[u32]| nodes.iter().map(|node| format!(" {}", node)).collect::<String>();
        part(&mut out, "nodes", self.nodes.iter().map(|[x, y, z]| format!("{} {} {}", x, y, z)).collect());
        part(&mut out, "materials", vec!["STEEL".to_string()]);
        part(&mut out, "sections", vec!["solid".to_string()]);
        part(&mut out, "regions", self.regions.iter().map(|body| format!("{} body {} 0 0", body, body)).collect());
        for (count, name) in [(4, "tet4"), (10, "tet10"), (6, "wedge6"), (15, "wedge15"), (8, "hex8"), (20, "hex20"), (5, "pyramid5")] {
            let lines: Vec<String> = self.bricks.iter().filter(|brick| brick.1.len() == count).map(|(region, nodes)| format!("{}{}", region, list(nodes))).collect();
            if !lines.is_empty() {
                part(&mut out, &format!("elements {}", name), lines);
            }
        }
        let side = |body: Option<u32>| body.map_or("-".to_string(), |body| body.to_string());
        let facet = |(face, front, back, corners): &(u32, Option<u32>, Option<u32>, Vec<u32>)| {
            format!("{} {} {} {}{}", face, side(*front), side(*back), corners.len(), list(corners))
        };
        part(&mut out, "facets", self.facets.iter().map(facet).collect());
        part(&mut out, "segments", self.segments.iter().map(|(edge, [a, b])| format!("{} {} {}", edge, a, b)).collect());
        part(&mut out, "points", self.points.iter().map(|(vertex, node)| format!("{} {}", vertex, node)).collect());
        part(&mut out, "joints", Vec::new());
        out += UNJOINED;
        part(&mut out, "measures", self.measures.clone());
        part(&mut out, "groups", self.groups.clone());
        out + "end\n"
    }

    /// With all middles halfway between the corners
    pub fn straightened(&self) -> BrickDraft {
        let mut straight = self.clone();
        for (_, nodes) in &self.bricks {
            for (&[a, b], &middle) in edges(nodes.len()).iter().zip(&nodes[corners(nodes.len())..]) {
                let (p, q) = (self.nodes[nodes[a] as usize], self.nodes[nodes[b] as usize]);
                straight.nodes[middle as usize] = [0, 1, 2].map(|k| (p[k] + q[k]) / 2);
            }
        }
        straight
    }

    /// As the engine has it, with places that are the draft's steps times `unit`, and measures that allow everything
    pub fn mesh(&self, unit: f64) -> Mesh {
        let places: Vec<[f64; 3]> = self.nodes.iter().map(|node| node.map(|x| x as f64 * unit)).collect();
        let bound = |of: fn(f64, f64) -> f64, start: f64| places.iter().fold([start; 3], |most, at| [0, 1, 2].map(|k| of(most[k], at[k])));
        self.mesh_in(Frame::for_curves(bound(f64::min, f64::INFINITY), bound(f64::max, f64::NEG_INFINITY)).expect("it has a size"), unit)
    }

    /// The same in a frame that other meshes have as well
    pub fn mesh_in(&self, frame: Frame, unit: f64) -> Mesh {
        let places: Vec<[f64; 3]> = self.nodes.iter().map(|node| node.map(|x| x as f64 * unit)).collect();
        let mut mesh = Mesh::new(frame);
        for &place in &places {
            let point = mesh.frame.snap(place).expect("it is on the grid");
            mesh.add_node(point);
        }
        let section = mesh.add_section(Section::Solid);
        for &body in &self.regions {
            mesh.add_region(Region { body, entity: Entity::Body(body), material: 0, section });
        }
        // In the order of the file
        let shapes = [(4, Shape::Tet4), (10, Shape::Tet10), (6, Shape::Wedge6), (15, Shape::Wedge15), (8, Shape::Hex8), (20, Shape::Hex20), (5, Shape::Pyramid5)];
        for (count, shape) in shapes {
            self.bricks.iter().filter(|brick| brick.1.len() == count).for_each(|(region, nodes)| mesh.add_element(shape, nodes, *region));
        }
        mesh.facets = self.facets.iter().map(|&(face, front, back, ref corners)| match corners[..] {
            [a, b, c] => Facet::triangle([a, b, c], face, front, back),
            _ => Facet::quadrilateral([corners[0], corners[1], corners[2], corners[3]], face, front, back),
        }).collect();
        mesh.segments = self.segments.iter().map(|&(edge, nodes)| Segment { edge, nodes }).collect();
        mesh.corners = self.points.iter().map(|&(vertex, node)| Corner { vertex, node }).collect();
        let mut entities: Vec<Entity> = self.regions.iter().map(|&body| Entity::Body(body)).chain(self.facets.iter().map(|facet| Entity::Face(facet.0))).collect();
        entities.sort_unstable();
        entities.dedup();
        mesh.measures = entities.into_iter().map(|entity| Measure { entity, value: 1.0, difference: 0.0, allowance: 1e300 }).collect();
        mesh
    }

    /// The same mesh with everything in another order, elements that start at other corners, and facets seen from either side
    pub fn renumbered(&self, random: &mut Random) -> BrickDraft {
        let mut moved = self.clone();
        let order = random.shuffled(self.nodes.len());
        for (old, &new) in order.iter().enumerate() {
            moved.nodes[new] = self.nodes[old];
        }
        let new = |node: u32| order[node as usize] as u32;
        moved.bricks = random.shuffled(self.bricks.len()).iter().map(|&k| self.bricks[k].clone()).collect();
        for (_, nodes) in moved.bricks.iter_mut() {
            // Two turns that make all others
            let ways: [&[usize]; 2] = match corners(nodes.len()) {
                4 => [&[1, 2, 0, 3], &[0, 2, 3, 1]],
                5 => [&[1, 2, 3, 0, 4], &[0, 1, 2, 3, 4]],
                6 => [&[1, 2, 0, 4, 5, 3], &[3, 5, 4, 0, 2, 1]],
                _ => [&[1, 2, 3, 0, 5, 6, 7, 4], &[4, 5, 1, 0, 7, 6, 2, 3]],
            };
            let edges = edges(nodes.len());
            for _ in 0..random.below(8) {
                let way = ways[random.below(2)];
                let mut turned: Vec<u32> = way.iter().map(|&k| nodes[k]).collect();
                if nodes.len() > way.len() {
                    turned.extend(edges.iter().map(|&[a, b]| {
                        let (a, b) = (way[a], way[b]);
                        nodes[way.len() + edges.iter().position(|edge| *edge == [a, b] || *edge == [b, a]).unwrap()]
                    }));
                }
                *nodes = turned;
            }
            nodes.iter_mut().for_each(|node| *node = new(*node));
        }
        moved.facets = random.shuffled(self.facets.len()).iter().map(|&k| self.facets[k].clone()).collect();
        for (_, front, back, corners) in moved.facets.iter_mut() {
            if random.below(2) == 0 {
                std::mem::swap(front, back);
                corners.reverse();
            }
            let start = random.below(corners.len());
            *corners = (0..corners.len()).map(|k| new(corners[(start + k) % corners.len()])).collect();
        }
        moved.segments = random.shuffled(self.segments.len()).iter().map(|&k| self.segments[k]).collect();
        moved.segments.iter_mut().for_each(|(_, nodes)| *nodes = nodes.map(new));
        moved.points = random.shuffled(self.points.len()).iter().map(|&k| self.points[k]).collect();
        moved.points.iter_mut().for_each(|(_, node)| *node = new(*node));
        moved
    }
}
