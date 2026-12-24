//! Shells, beams and 2D meshes, and what a file of them holds, open to every kind of damage

use mesh_core::{Mesh, Profile, Section, Shape};

use crate::sheets::Sheets;

/// A mesh file line by line. Lists of nodes are numbers, and all else is as it is in the file.
#[derive(Clone)]
pub struct ThinDraft {
    pub frame: String,
    pub nodes: Vec<[i64; 3]>,
    pub materials: Vec<String>,
    pub sections: Vec<String>,
    pub regions: Vec<String>,
    /// By shape, each element with its region and nodes
    pub blocks: Vec<(String, Vec<(u32, Vec<u32>)>)>,
    /// Edge and nodes
    pub segments: Vec<(u32, [u32; 2])>,
    pub points: Vec<(u32, u32)>,
    pub joints: Vec<(u32, Vec<(u32, bool)>)>,
    pub measures: Vec<String>,
    pub groups: Vec<String>,
}

impl ThinDraft {
    pub fn of(mesh: &Mesh) -> ThinDraft {
        let text = io::native(mesh);
        let part = |name: &str| -> Vec<String> {
            let mut lines = text.lines().skip_while(|line| line.split(' ').next() != Some(name));
            let count: usize = lines.next().and_then(|line| line.split(' ').nth(1)).and_then(|count| count.parse().ok()).unwrap_or(0);
            lines.take(count).map(|line| line.to_string()).collect()
        };
        let [x, y, z] = mesh.frame.origin();
        ThinDraft {
            frame: format!("{:e} {:e} {:e} {:e}", x, y, z, mesh.frame.step()),
            nodes: mesh.nodes().iter().map(|node| [node.x(), node.y(), node.z()]).collect(),
            materials: part("materials"),
            sections: part("sections"),
            regions: part("regions"),
            blocks: mesh
                .blocks()
                .iter()
                .map(|block| (block.shape().name().to_string(), (0..block.len()).map(|k| (block.region(k), block.nodes(k).to_vec())).collect()))
                .collect(),
            segments: mesh.segments.iter().map(|segment| (segment.edge, segment.nodes)).collect(),
            points: mesh.corners.iter().map(|corner| (corner.vertex, corner.node)).collect(),
            joints: mesh.joints.iter().map(|joint| (joint.edge, joint.sides.clone())).collect(),
            measures: part("measures"),
            groups: Vec::new(),
        }
    }

    pub fn text(&self) -> String {
        let mut out = format!("meshr-mesh 4\nframe {}\n", self.frame);
        let mut part = |name: &str, lines: Vec<String>| {
            out += &format!("{} {}\n", name, lines.len());
            for line in lines {
                out += &line;
                out += "\n";
            }
        };
        part("nodes", self.nodes.iter().map(|[x, y, z]| format!("{} {} {}", x, y, z)).collect());
        part("materials", self.materials.clone());
        part("sections", self.sections.clone());
        part("regions", self.regions.clone());
        for (shape, elements) in &self.blocks {
            let line = |(region, nodes): &(u32, Vec<u32>)| nodes.iter().fold(region.to_string(), |line, node| format!("{} {}", line, node));
            part(&format!("elements {}", shape), elements.iter().map(line).collect());
        }
        part("facets", Vec::new());
        part("segments", self.segments.iter().map(|(edge, [a, b])| format!("{} {} {}", edge, a, b)).collect());
        part("points", self.points.iter().map(|(vertex, node)| format!("{} {}", vertex, node)).collect());
        let joint = |(edge, sides): &(u32, Vec<(u32, bool)>)| {
            sides.iter().fold(format!("{} {}", edge, sides.len()), |line, (face, is_along)| format!("{} {} {}", line, face, if *is_along { "+" } else { "-" }))
        };
        part("joints", self.joints.iter().map(joint).collect());
        part("measures", self.measures.clone());
        part("groups", self.groups.clone());
        out + "end\n"
    }

    /// The number of a node near a place, in steps
    pub fn node_at(&self, at: [f64; 3], mesh: &Mesh) -> u32 {
        let point = mesh.frame.snap(at).expect("it is on the grid");
        let at = [point.x(), point.y(), point.z()];
        self.nodes.iter().position(|node| *node == at).expect("a node is there") as u32
    }
}

pub fn shell(thickness: f64) -> Section {
    Section::Shell { thickness, offset: 0.0 }
}

pub fn pipe(direction: [f64; 3]) -> Section {
    Section::Beam { profile: Profile::Pipe { radius: 0.05, wall: 0.005 }, direction, offset: [0.0; 2] }
}

/// A flat rectangle from (0, 0, 0) to (2, 1, 0) with an edge on each side
pub fn plate(shape: Shape, section: &Section) -> Mesh {
    let mut sheets = Sheets::new([0.0; 3], [2.0, 1.0, 1.0]);
    sheets.patch(0, section, shape, [4, 2], 2.0, [0, 1, 2, 3].map(|edge| Some((edge, true))), &|[u, v]| [2.0 * u, v, 0.0]);
    sheets.finish()
}

/// An open cylinder of radius and height 1, with nothing at its seam
pub fn barrel(shape: Shape, around: usize) -> Mesh {
    let mut sheets = Sheets::new([-1.0, -1.0, 0.0], [1.0; 3]);
    sheets.allowance = 0.05;
    let full = 2.0 * std::f64::consts::PI;
    let place = |[u, v]: [f64; 2]| {
        let angle = if u == 1.0 { 0.0 } else { full * u };
        [angle.cos(), angle.sin(), v]
    };
    sheets.patch(0, &shell(0.01), shape, [around, 3], full, [Some((0, true)), None, Some((1, true)), None], &place);
    sheets.finish()
}

/// A plate with another one standing on its middle: face 0 on both sides of edge 6, and face 1 above it
pub fn tee(shape: Shape) -> Mesh {
    let mut sheets = Sheets::new([0.0; 3], [2.0, 1.0, 1.0]);
    let part = |k: u32| Some((k, true));
    sheets.patch(0, &shell(0.02), shape, [2, 2], 1.0, [part(0), part(6), part(1), part(2)], &|[u, v]| [u, v, 0.0]);
    sheets.patch(0, &shell(0.02), shape, [2, 2], 1.0, [part(3), part(4), part(5), Some((6, false))], &|[u, v]| [1.0 + u, v, 0.0]);
    sheets.patch(1, &shell(0.01), shape, [2, 2], 1.0, [part(6), part(7), part(8), part(9)], &|[u, v]| [1.0, u, v]);
    sheets.finish()
}

/// Two plates that meet at a right angle in edge 1
pub fn angle(shape: Shape) -> Mesh {
    let mut sheets = Sheets::new([0.0; 3], [1.0; 3]);
    let part = |k: u32| Some((k, true));
    sheets.patch(0, &shell(0.02), shape, [2, 2], 1.0, [part(0), part(1), part(2), part(3)], &|[u, v]| [u, v, 0.0]);
    sheets.patch(1, &shell(0.02), shape, [2, 2], 1.0, [Some((1, false)), part(4), part(5), part(6)], &|[u, v]| [1.0, 1.0 - u, v]);
    sheets.finish()
}

/// Two columns, a beam over them with an arch, and a brace from foot to foot of the beam
pub fn portal(shape: Shape, finer: usize) -> Mesh {
    let mut sheets = Sheets::new([0.0; 3], [2.0, 1.0, 2.0]);
    sheets.allowance = 0.01;
    let across = [0.0, 1.0, 0.0];
    sheets.bar(0, &pipe(across), shape, 3 * finer, 1.0, &|t| [0.0, 0.0, t]);
    sheets.bar(1, &pipe(across), shape, 3 * finer, 1.0, &|t| [2.0, 0.0, 1.0 - t]);
    let flat = Section::Beam { profile: Profile::Rectangle { width: 0.05, height: 0.1 }, direction: across, offset: [0.0, 0.01] };
    sheets.bar(2, &flat, shape, 4 * finer, 2.0, &|t| [2.0 * t, 0.0, 1.0]);
    let pi = std::f64::consts::PI;
    sheets.bar(3, &pipe(across), shape, 8 * finer, pi, &|t| [1.0 - (pi * t).cos(), 0.0, 1.0 + (pi * t).sin().max(0.0) * if t == 1.0 { 0.0 } else { 1.0 }]);
    sheets.bar(4, &Section::Truss { area: 1e-4 }, shape, finer, 5f64.sqrt(), &|t| [2.0 * t, 0.0, t]);
    sheets.finish()
}

/// The plate on a column, with a stiffener along its edge 0
pub fn table(flat: Shape, line: Shape) -> Mesh {
    let mut sheets = Sheets::new([0.0, 0.0, -1.0], [2.0, 1.0, 1.0]);
    sheets.patch(0, &shell(0.02), flat, [4, 2], 2.0, [0, 1, 2, 3].map(|edge| Some((edge, true))), &|[u, v]| [2.0 * u, v, 0.0]);
    sheets.bar(0, &pipe([0.0, 1.0, 0.0]), line, 4, 2.0, &|t| [2.0 * t, 0.0, 0.0]);
    sheets.bar(4, &pipe([0.0, 1.0, 0.0]), line, 2, 1.0, &|t| [0.0, 0.0, t - 1.0]);
    sheets.finish()
}
