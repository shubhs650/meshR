//! A mesh file that a test can damage in any way it likes, which the engine's own `Mesh` wouldn't allow.

use std::collections::{BTreeMap, BTreeSet};

use mesh_core::Mesh;

/// Appends a part of a file: its name, how many lines it has, and those.
pub(crate) fn part(out: &mut String, name: &str, lines: Vec<String>) {
    *out += &format!("{} {}\n", name, lines.len());
    for line in lines {
        *out += &line;
        *out += "\n";
    }
}

/// What a file says if nothing is joined that shares no nodes
pub(crate) const UNJOINED: &str = "ties 0\noverlaps 0\nlinks 0\nsprings 0\nmasses 0\nparts -\n";

/// xorshift64*, from Vigna's paper
pub struct Random(pub u64);

impl Random {
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    /// `count` has to be below 2^32.
    pub fn below(&mut self, count: usize) -> usize {
        ((self.next() >> 32) as usize * count) >> 32
    }

    /// From `-most` to `most`
    pub fn around(&mut self, most: i64) -> i64 {
        self.below(2 * most as usize + 1) as i64 - most
    }

    pub fn shuffled(&mut self, count: usize) -> Vec<usize> {
        let mut all: Vec<usize> = (0..count).collect();
        for k in (1..count).rev() {
            all.swap(k, self.below(k + 1));
        }
        all
    }
}

/// Which corners each middle node lies between
pub const EDGES: [[usize; 2]; 6] = [[0, 1], [1, 2], [2, 0], [0, 3], [1, 3], [2, 3]];

/// What a file holds, open to every kind of damage
#[derive(Clone)]
pub struct Draft {
    pub frame: String,
    pub nodes: Vec<[i64; 3]>,
    /// Bodies
    pub regions: Vec<u32>,
    /// Region and nodes
    pub tets: Vec<(u32, [u32; 4])>,
    /// The nodes in the middle of the edges of each, or nothing for a mesh of first order
    pub middles: Vec<[u32; 6]>,
    /// Face, front, back and nodes
    pub facets: Vec<(u32, Option<u32>, Option<u32>, [u32; 3])>,
    /// Edge and nodes
    pub segments: Vec<(u32, [u32; 2])>,
    /// Vertex and node
    pub points: Vec<(u32, u32)>,
    pub measures: Vec<String>,
    /// Each with its name's line and that of its members
    pub groups: Vec<String>,
}

impl Draft {
    pub fn of(mesh: &Mesh) -> Draft {
        let [x, y, z] = mesh.frame.origin();
        let block = &mesh.blocks()[0];
        let triangle = |nodes: &[u32]| [nodes[0], nodes[1], nodes[2]];
        let tet = |nodes: &[u32]| [nodes[0], nodes[1], nodes[2], nodes[3]];
        let text = io::native(mesh);
        let measures = text.lines().skip_while(|line| !line.starts_with("measures ")).skip(1);
        Draft {
            frame: format!("{:e} {:e} {:e} {:e}", x, y, z, mesh.frame.step()),
            nodes: mesh.nodes().iter().map(|node| [node.x(), node.y(), node.z()]).collect(),
            regions: mesh.regions.iter().map(|region| region.body).collect(),
            tets: (0..block.len()).map(|k| (block.region(k), tet(block.nodes(k)))).collect(),
            middles: match block.shape() {
                mesh_core::Shape::Tet10 => (0..block.len()).map(|k| [4, 5, 6, 7, 8, 9].map(|m| block.nodes(k)[m])).collect(),
                _ => Vec::new(),
            },
            facets: mesh.facets.iter().map(|f| (f.face, f.front, f.back, triangle(f.corners()))).collect(),
            segments: mesh.segments.iter().map(|segment| (segment.edge, segment.nodes)).collect(),
            points: mesh.corners.iter().map(|corner| (corner.vertex, corner.node)).collect(),
            measures: measures.take_while(|line| !line.starts_with("groups ")).map(|line| line.to_string()).collect(),
            groups: Vec::new(),
        }
    }

    /// Without facets and with coordinates as they are
    pub fn plain(nodes: Vec<[i64; 3]>, tets: Vec<(u32, [u32; 4])>, bodies: u32) -> Draft {
        let frame = "0e0 0e0 0e0 1e0".to_string();
        let regions = (0..bodies).collect();
        let (middles, facets, segments, points) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        Draft { frame, nodes, regions, tets, middles, facets, segments, points, measures: Vec::new(), groups: Vec::new() }
    }

    pub fn text(&self) -> String {
        let mut out = format!("meshr-mesh 6\nframe {}\nnodes {}\n", self.frame, self.nodes.len());
        for [x, y, z] in &self.nodes {
            out += &format!("{} {} {}\n", x, y, z);
        }
        out += &format!("materials 1\nSTEEL\nsections 1\nsolid\nregions {}\n", self.regions.len());
        for body in &self.regions {
            out += &format!("{} body {} 0 0\n", body, body);
        }
        out += &format!("elements {} {}\n", if self.middles.is_empty() { "tet4" } else { "tet10" }, self.tets.len());
        for (number, (region, [a, b, c, d])) in self.tets.iter().enumerate() {
            out += &format!("{} {} {} {} {}", region, a, b, c, d);
            for middle in self.middles.get(number).iter().flat_map(|all| all.iter()) {
                out += &format!(" {}", middle);
            }
            out += "\n";
        }
        out += &format!("facets {}\n", self.facets.len());
        let side = |body: Option<u32>| body.map_or("-".to_string(), |body| body.to_string());
        for (face, front, back, [a, b, c]) in &self.facets {
            out += &format!("{} {} {} 3 {} {} {}\n", face, side(*front), side(*back), a, b, c);
        }
        out += &format!("segments {}\n", self.segments.len());
        for (edge, [a, b]) in &self.segments {
            out += &format!("{} {} {}\n", edge, a, b);
        }
        out += &format!("points {}\n", self.points.len());
        for (vertex, node) in &self.points {
            out += &format!("{} {}\n", vertex, node);
        }
        out += &format!("joints 0\n{}measures {}\n", UNJOINED, self.measures.len());
        for measure in &self.measures {
            out += measure;
            out += "\n";
        }
        out += &format!("groups {}\n", self.groups.len());
        for group in &self.groups {
            out += group;
            out += "\n";
        }
        out + "end\n"
    }

    pub fn body(&self, tet: usize) -> u32 {
        self.regions[self.tets[tet].0 as usize]
    }

    /// The elements of each triangle, with whether its sorted nodes turn counterclockwise seen from outside the element
    pub fn faces(&self) -> BTreeMap<[u32; 3], Vec<(usize, bool)>> {
        let mut faces: BTreeMap<[u32; 3], Vec<(usize, bool)>> = BTreeMap::new();
        for (number, (_, tet)) in self.tets.iter().enumerate() {
            for left in 0..4 {
                let mut face = [0, 1, 2].map(|k| tet[(left + 1 + k) % 4]);
                // Leaving out one node after the other turns the rest around each time.
                let mut is_even = left % 2 == 0;
                for [a, b] in [[0, 1], [1, 2], [0, 1]] {
                    if face[a] > face[b] {
                        face.swap(a, b);
                        is_even = !is_even;
                    }
                }
                faces.entry(face).or_default().push((number, is_even));
            }
        }
        faces
    }

    /// Each side that needs a segment gets one, on an edge of its own.
    pub fn add_segments(&mut self) {
        let mut faces: BTreeMap<[u32; 2], Vec<u32>> = BTreeMap::new();
        for (face, _, _, nodes) in &self.facets {
            for k in 0..3 {
                let (a, b) = (nodes[k], nodes[(k + 1) % 3]);
                faces.entry([a.min(b), a.max(b)]).or_default().push(*face);
            }
        }
        let needed = |faces: &[u32]| faces.len() != 2 || faces[0] != faces[1];
        let sides: Vec<[u32; 2]> = faces.into_iter().filter(|(_, faces)| needed(faces)).map(|(side, _)| side).collect();
        let nodes: BTreeSet<u32> = sides.iter().flatten().copied().collect();
        self.segments = sides.into_iter().enumerate().map(|(edge, nodes)| (edge as u32, nodes)).collect();
        self.points = nodes.into_iter().enumerate().map(|(vertex, node)| (vertex as u32, node)).collect();
    }

    /// Gives it the facets that its elements call for, all on face 0, segments, and measures that allow everything.
    pub fn close(&mut self) {
        self.facets.clear();
        for ([a, b, c], owners) in self.faces() {
            let behind = |side| owners.iter().find(|owner| owner.1 == side).map(|owner| self.body(owner.0));
            if behind(true) != behind(false) {
                self.facets.push((0, behind(false), behind(true), [a, b, c]));
            }
        }
        self.add_segments();
        self.measures = self.regions.iter().map(|body| format!("body {} 1e0 0e0 1e300", body)).collect();
        self.measures.push("face 0 1e0 0e0 1e300".to_string());
    }

    /// With nodes in the middles of straight edges, on a grid that is four times as fine
    pub fn raised(&self) -> Draft {
        let mut raised = self.clone();
        for node in raised.nodes.iter_mut().flatten() {
            *node *= 4;
        }
        let mut known = BTreeMap::new();
        for (_, tet) in &self.tets {
            raised.middles.push(EDGES.map(|[a, b]| {
                let (a, b) = (tet[a].min(tet[b]), tet[a].max(tet[b]));
                *known.entry((a, b)).or_insert_with(|| {
                    let (p, q) = (raised.nodes[a as usize], raised.nodes[b as usize]);
                    raised.nodes.push([0, 1, 2].map(|k| (p[k] + q[k]) / 2));
                    raised.nodes.len() as u32 - 1
                })
            }));
        }
        raised
    }

    pub fn renumbered(&self, random: &mut Random) -> Draft {
        let mut moved = self.clone();
        let order = random.shuffled(self.nodes.len());
        for (old, &new) in order.iter().enumerate() {
            moved.nodes[new] = self.nodes[old];
        }
        let new = |node: u32| order[node as usize] as u32;
        // Even permutations keep an element as it is.
        const EVEN: [[usize; 4]; 4] = [[0, 1, 2, 3], [1, 2, 0, 3], [1, 0, 3, 2], [3, 0, 2, 1]];
        let order = random.shuffled(self.tets.len());
        moved.tets = order.iter().map(|&k| self.tets[k]).collect();
        moved.middles.clear();
        for (place, (_, tet)) in moved.tets.iter_mut().enumerate() {
            let turned = EVEN[random.below(4)];
            *tet = turned.map(|k| new(tet[k]));
            if let Some(middles) = self.middles.get(order[place]) {
                moved.middles.push(EDGES.map(|[a, b]| {
                    let (a, b) = (turned[a], turned[b]);
                    new(middles[EDGES.iter().position(|edge| *edge == [a, b] || *edge == [b, a]).unwrap()])
                }));
            }
        }
        moved.facets = random.shuffled(self.facets.len()).iter().map(|&k| self.facets[k]).collect();
        for (_, _, _, nodes) in moved.facets.iter_mut() {
            let start = random.below(3);
            *nodes = [0, 1, 2].map(|k| new(nodes[(start + k) % 3]));
        }
        moved.segments = random.shuffled(self.segments.len()).iter().map(|&k| self.segments[k]).collect();
        for (_, nodes) in moved.segments.iter_mut() {
            let start = random.below(2);
            *nodes = [0, 1].map(|k| new(nodes[(start + k) % 2]));
        }
        moved.points = random.shuffled(self.points.len()).iter().map(|&k| self.points[k]).collect();
        for (_, node) in moved.points.iter_mut() {
            *node = new(*node);
        }
        moved
    }
}
