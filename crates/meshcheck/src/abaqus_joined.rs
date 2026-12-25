//! What a solver's file has to say about ties, links, springs and masses. `docs/algorithms/writers.md` says what CalculiX gets instead of a link.

use std::collections::{BTreeMap, BTreeSet};

use crate::abaqus_thin::{FRONT, Stated};
use crate::bricks::edges_of;
use crate::curved::EDGES;
use crate::file::{File, Link, Section};
use crate::joined::Held;
use crate::refusal::Refusals;

const JOINT: &str = "input-joint-differs";
/// The material of the beams that CalculiX gets for a link
const MATERIAL: &str = "MESHR_LINK";
/// Held nodes this near to the one that holds them, in parts of the longest way there, need no beam
const NEAR: f64 = 1e-3;

/// *TIE with the names of its surfaces
#[derive(Debug, PartialEq)]
pub(crate) struct TieOf {
    pub tolerance: f64,
    pub sides: Vec<String>,
}

/// *COUPLING with what follows it
#[derive(Debug, PartialEq)]
pub(crate) struct Coupling {
    pub node: u32,
    pub surface: String,
    /// *KINEMATIC or *DISTRIBUTING
    pub kind: String,
    /// The first and the last direction
    pub directions: Vec<u32>,
}

/// An element that the mesh doesn't have as one
#[derive(Debug)]
pub(crate) struct Extra {
    pub kind: String,
    pub nodes: Vec<u32>,
}

/// What a file says of joints, by names in capitals
#[derive(Default)]
pub(crate) struct Joints {
    pub ties: BTreeMap<String, TieOf>,
    pub couplings: BTreeMap<String, Coupling>,
    /// Surfaces that are the nodes of a set
    pub node_surfaces: BTreeMap<String, String>,
    /// By their set
    pub extras: BTreeMap<String, Vec<Extra>>,
    /// The directions of a spring and its stiffness
    pub springs: BTreeMap<String, (Vec<u32>, f64)>,
    pub masses: BTreeMap<String, f64>,
    /// Each term is a node, a direction and a factor.
    pub equations: Vec<Vec<(u32, u32, f64)>>,
}

/// How a link has to be in the file
#[derive(Clone, Copy, PartialEq)]
enum Form {
    Coupling,
    Beams,
    /// The solver has nothing for it.
    None,
}

fn near(p: f64, q: f64) -> bool {
    (p - q).abs() <= 1e-11 * (p.abs() + q.abs())
}

fn way(file: &File, a: u32, b: u32) -> [f64; 3] {
    let (a, b) = (file.place(a), file.place(b));
    [b[0] - a[0], b[1] - a[1], b[2] - a[2]]
}

fn size([x, y, z]: [f64; 3]) -> f64 {
    (x * x + y * y + z * z).sqrt()
}

/// Which nodes belong to solids, and which ones to other elements
struct Owners {
    is_solid: Vec<bool>,
    is_thin: Vec<bool>,
}

impl Owners {
    fn of(file: &File) -> Owners {
        let mut of = Owners { is_solid: vec![false; file.nodes.len()], is_thin: vec![false; file.nodes.len()] };
        file.tets.iter().flatten().chain(file.middles.iter().flatten()).for_each(|&node| of.is_solid[node as usize] = true);
        file.bricks.iter().flat_map(|brick| brick.nodes()).for_each(|&node| of.is_solid[node as usize] = true);
        file.flats.iter().flat_map(|flat| flat.nodes()).for_each(|&node| of.is_thin[node as usize] = true);
        file.lines.iter().flat_map(|line| line.ends.iter().chain(&line.middle)).for_each(|&node| of.is_thin[node as usize] = true);
        of
    }

    /// In CalculiX, a coupling at a node of a beam or shell would leave that free to turn, and one that spreads loads knows no masses or springs.
    fn form(&self, file: &File, link: &Link, held: &BTreeSet<u32>, is_calculix: bool) -> Form {
        let is_solid = held.iter().all(|&node| self.is_solid[node as usize]);
        if !is_calculix {
            return if is_solid || held.iter().all(|&node| self.is_thin[node as usize]) { Form::Coupling } else { Form::None };
        }
        let is_free = !self.is_solid[link.node as usize] && !self.is_thin[link.node as usize];
        let is_loaded = file.masses.iter().any(|mass| mass.0 == link.node)
            || file.springs.iter().any(|spring| spring.node == link.node || spring.other == Some(link.node));
        match (link.is_rigid, is_free && link.has_faces && is_solid) {
            (true, true) => Form::Coupling,
            (true, false) => Form::Beams,
            (false, true) if !is_loaded => Form::Coupling,
            _ => Form::None,
        }
    }
}

/// The surfaces that ties and links need: by name, their CAD faces
pub(crate) fn surfaces(file: &File, held: &Held, is_calculix: bool) -> BTreeMap<String, BTreeSet<u32>> {
    let mut all = BTreeMap::new();
    for (number, tie) in file.ties.iter().enumerate() {
        all.insert(format!("S_TIE_{}_FIRST", number), tie.first.iter().copied().collect());
        all.insert(format!("S_TIE_{}_SECOND", number), tie.second.iter().copied().collect());
    }
    let owners = Owners::of(file);
    for (number, (link, nodes)) in file.links.iter().zip(&held.links).enumerate() {
        if link.has_faces && owners.form(file, link, nodes, is_calculix) == Form::Coupling {
            all.insert(format!("S_LINK_{}", number), link.held.iter().copied().collect());
        }
    }
    all
}

/// How far a middle node on some faces is from the middle of its side at most
fn bulge(file: &File, faces: &[u32]) -> f64 {
    let mut sides: BTreeSet<[u32; 2]> = BTreeSet::new();
    for (_, corners) in file.panels().iter().filter(|(facet, _)| faces.contains(&facet.face)) {
        sides.extend((0..corners.len()).map(|k| [corners[k], corners[(k + 1) % corners.len()]]).map(|[a, b]| [a.min(b), a.max(b)]));
    }
    let off = |[a, b]: [u32; 2], middle: u32| {
        let ([p, q], at) = ([file.place(a), file.place(b)], file.place(middle));
        if sides.contains(&[a.min(b), a.max(b)]) { size([0, 1, 2].map(|k| at[k] - (p[k] + q[k]) / 2.0)) } else { 0.0 }
    };
    let of_tets = file.tets.iter().zip(&file.middles).flat_map(|(tet, middles)| EDGES.iter().zip(middles).map(|(&[a, b], &middle)| ([tet[a], tet[b]], middle)));
    let of_bricks = file.bricks.iter().flat_map(|brick| {
        let corners = brick.corners();
        edges_of(brick).iter().zip(brick.middles()).map(|(&[a, b], &middle)| ([corners[a], corners[b]], middle))
    });
    of_tets.chain(of_bricks).map(|(ends, middle)| off(ends, middle)).fold(0.0, f64::max)
}

/// The upper sides of the shells on some faces
pub(crate) fn fronts(file: &File, faces: &BTreeSet<u32>) -> Vec<(u32, u8)> {
    let is_there = |region: u32| matches!(file.tags(region), (face, Section::Shell { .. }) if faces.contains(&face));
    file.flats.iter().filter(|flat| is_there(flat.region)).map(|flat| (flat.number, FRONT)).collect()
}

impl Joints {
    /// Takes what the mesh has out of the file's joints, its sets of nodes and its sections, and names what is missing, different or left.
    pub fn check(mut self, file: &File, held: &Held, is_calculix: bool, sets: &mut BTreeMap<String, Vec<u32>>, sections: &mut BTreeMap<String, Stated>, found: &mut Refusals) {
        for (number, tie) in file.ties.iter().enumerate() {
            let sides = vec![format!("S_TIE_{}_FIRST", number), format!("S_TIE_{}_SECOND", number)];
            let stated = self.ties.remove(&format!("TIE_{}", number));
            // Solvers measure from flat triangles, and only warn of a node that they leave out.
            let tolerance = tie.tolerance + 2.0 * bulge(file, &tie.second);
            if !stated.as_ref().is_some_and(|stated| (stated.tolerance - tolerance).abs() <= 1e-9 * tolerance && stated.sides == sides) {
                found.add(JOINT, None, || format!("tie {} is {:?} in the input file, and should have a tolerance of {:e}", number, stated, tolerance));
            }
        }
        self.check_links(file, held, is_calculix, sets, sections, found);
        self.check_points(file, found);

        let rest = self.ties.keys().chain(self.couplings.keys()).chain(self.node_surfaces.keys()).chain(self.extras.keys());
        for name in rest.chain(self.springs.keys()).chain(self.masses.keys()) {
            found.add(JOINT, None, || format!("the mesh knows nothing of the joint {}", name));
        }
    }

    fn check_links(&mut self, file: &File, held: &Held, is_calculix: bool, sets: &mut BTreeMap<String, Vec<u32>>, sections: &mut BTreeMap<String, Stated>, found: &mut Refusals) {
        let owners = Owners::of(file);
        // Pairs of nodes that need a beam, and those that have to move together
        let (mut arms, mut pairs) = (Vec::new(), Vec::new());
        for (number, (link, nodes)) in file.links.iter().zip(&held.links).enumerate() {
            let place = Some(file.place(link.node));
            match owners.form(file, link, nodes, is_calculix) {
                Form::None => found.add(JOINT, place, || format!("the solver has nothing that is like link {}", number)),
                Form::Beams => {
                    let longest = nodes.iter().map(|&node| size(way(file, link.node, node))).fold(0.0, f64::max);
                    for &node in nodes {
                        if size(way(file, link.node, node)) > NEAR * longest {
                            arms.push([link.node, node]);
                        } else if owners.is_solid[node as usize] {
                            pairs.extend((1..4).map(|direction| (node, link.node, direction)));
                        } else {
                            found.add(JOINT, place, || format!("nodes {} and {} of link {} both turn, and are in one place", link.node, node, number));
                        }
                    }
                }
                Form::Coupling => {
                    let turns = nodes.iter().any(|&node| owners.is_thin[node as usize]);
                    let kind = if link.is_rigid { "*KINEMATIC" } else { "*DISTRIBUTING" };
                    let last = if link.is_rigid && !turns { 3 } else { 6 };
                    let should = Coupling { node: link.node, surface: format!("S_LINK_{}", number), kind: kind.to_string(), directions: vec![1, last] };
                    let stated = self.couplings.remove(&format!("LINK_{}", number));
                    if stated.as_ref() != Some(&should) {
                        found.add(JOINT, place, || format!("link {} is {:?} in the input file, and should be {:?}", number, stated, should));
                    }
                    if link.has_faces {
                        continue;
                    }
                    let set = self.node_surfaces.remove(&should.surface).unwrap_or_default();
                    let mut has = sets.remove(&set).unwrap_or_default();
                    has.sort_unstable();
                    if set != format!("N_LINK_{}", number) || !has.iter().eq(nodes) {
                        found.add(JOINT, place, || format!("link {} holds {} nodes in the input file, and should hold {}", number, has.len(), nodes.len()));
                    }
                }
            }
        }
        self.check_beams(file, arms, sections, found);

        // Two nodes with one displacement: 1 times the one and -1 times the other is 0.
        let mut stated: Vec<(u32, u32, u32)> = Vec::new();
        for terms in std::mem::take(&mut self.equations) {
            match terms[..] {
                [(a, i, p), (b, j, q)] if i == j && p == 1.0 && q == -1.0 => stated.push((a, b, i)),
                _ => found.add(JOINT, None, || format!("the mesh knows nothing of an equation {:?}", terms)),
            }
        }
        stated.sort_unstable();
        pairs.sort_unstable();
        if stated != pairs {
            found.add(JOINT, None, || format!("the input file joins {} displacements, and should join {}", stated.len(), pairs.len()));
        }
    }

    /// The beams of all links are there once each, thick enough to be stiff, and don't lie along the direction of their section.
    fn check_beams(&mut self, file: &File, mut arms: Vec<[u32; 2]>, sections: &mut BTreeMap<String, Stated>, found: &mut Refusals) {
        let mut beams: Vec<[u32; 2]> = Vec::new();
        let names: Vec<String> = self.extras.iter().filter(|(_, all)| all.iter().any(|extra| extra.kind == "B31")).map(|(name, _)| name.clone()).collect();
        for name in names {
            let all = self.extras.remove(&name).unwrap_or_default();
            let Some(stated) = sections.remove(&name).filter(|_| name.starts_with("E_LINK_")) else {
                found.add(JOINT, None, || format!("the beams {} have no section, or a name that they shouldn't have", name));
                continue;
            };
            let &[width, height, x, y, z] = &stated.numbers[..] else {
                found.add(JOINT, None, || format!("{} has the section {:?}", name, stated));
                continue;
            };
            if stated.word != "*BEAM SECTION" || stated.material != MATERIAL || stated.profile != "RECT" || !stated.offsets.is_empty() || width != height {
                found.add(JOINT, None, || format!("{} has the section {:?}", name, stated));
            }
            for extra in &all {
                let &[a, b] = &extra.nodes[..] else {
                    found.add(JOINT, None, || format!("{} has an element with {} nodes", name, extra.nodes.len()));
                    continue;
                };
                let [u, v, w] = way(file, a, b);
                let long = size([u, v, w]);
                let across = size([v * z - w * y, w * x - u * z, u * y - v * x]);
                if extra.kind != "B31" || !(width >= 0.3 * long && width <= 0.8 * long) || !(across >= 0.5 * long * size([x, y, z])) {
                    let detail = || format!("the beam from node {} to {} is {} long, and its section is {:?}", a, b, long, stated.numbers);
                    found.add(JOINT, Some(file.place(a)), detail);
                }
                beams.push([a, b]);
            }
        }
        beams.sort_unstable();
        arms.sort_unstable();
        if beams != arms {
            found.add(JOINT, None, || format!("the input file has {} beams for links, and should have {} from other nodes or to others", beams.len(), arms.len()));
        }
    }

    /// Springs and masses
    fn check_points(&mut self, file: &File, found: &mut Refusals) {
        for (number, spring) in file.springs.iter().enumerate() {
            for (direction, &stiffness) in (1u32..).zip(&spring.stiffness).filter(|(_, stiffness)| **stiffness > 0.0) {
                let name = format!("E_SPRING_{}_{}", number, direction);
                let nodes: Vec<u32> = [Some(spring.node), spring.other].into_iter().flatten().collect();
                let elements = self.extras.remove(&name).unwrap_or_default();
                let is_one = elements.len() == 1 && elements[0].nodes == nodes && elements[0].kind == format!("SPRING{}", nodes.len());
                let stated = self.springs.remove(&name);
                if !is_one || !stated.as_ref().is_some_and(|(directions, of)| *directions == vec![direction; nodes.len()] && near(*of, stiffness)) {
                    let detail = || format!("spring {} is {:?} with {:?} in the input file, and should be {:?} with {}", number, elements, stated, nodes, stiffness);
                    found.add(JOINT, Some(file.place(spring.node)), detail);
                }
            }
        }
        for (number, &(node, mass)) in file.masses.iter().enumerate() {
            let name = format!("E_MASS_{}", number);
            let elements = self.extras.remove(&name).unwrap_or_default();
            let stated = self.masses.remove(&name);
            if !(elements.len() == 1 && elements[0].nodes == [node] && elements[0].kind == "MASS") || !stated.is_some_and(|stated| near(stated, mass)) {
                found.add(JOINT, Some(file.place(node)), || format!("mass {} is {:?} with {:?} in the input file, and should be {} at node {}", number, elements, stated, mass, node));
            }
        }
    }
}
