//! Ties, links, springs and masses as solvers want them. `docs/algorithms/writers.md` says why a link isn't the same in both dialects.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

use fault::{Fault, NOT_SUPPORTED, Subject};
use mesh_core::{Entity, Hold, Link, Mesh, Reach};

use crate::abaqus::{ElementFace, short};
use crate::put::{digits, list};
use crate::sections::Solver;

/// What the stiff beams are made of that CalculiX gets instead of some links
pub(crate) const LINK_MATERIAL: &str = "MESHR_LINK";

/// A held node this near to the one that holds it, in parts of the longest way there, moves with it as if it were in the same place.
const NEAR: f64 = 1e-3;

/// The nodes and sides of elements on each CAD entity
type Sides = BTreeMap<Entity, (Vec<u32>, Vec<ElementFace>)>;

/// What a node belongs to
#[derive(Clone, Copy, PartialEq, Eq)]
enum Of {
    Nothing,
    Solid,
    Thin,
}

fn refuse(mesh: &Mesh, node: u32, detail: String) -> Fault {
    Fault::new(NOT_SUPPORTED, Subject::Request, detail).at(mesh.position(node))
}

/// The nodes that a link holds
fn held(link: &Link, sides: &Sides) -> Vec<u32> {
    match &link.reach {
        Reach::Nodes(nodes) => nodes.clone(),
        Reach::Faces(faces) => {
            let mut nodes: Vec<u32> = faces.iter().filter_map(|&face| sides.get(&Entity::Face(face))).flat_map(|(nodes, _)| nodes).copied().collect();
            nodes.sort_unstable();
            nodes.dedup();
            nodes
        }
    }
}

/// Stiff beams for CalculiX by their size and direction, and pairs of nodes in one place, each with the one that holds the other first
#[derive(Default)]
struct Spokes {
    beams: BTreeMap<(i32, bool), Vec<[u32; 2]>>,
    pairs: Vec<[u32; 2]>,
}

impl Spokes {
    fn add(&mut self, mesh: &Mesh, of: &[Of], node: u32, held: &[u32]) -> Result<(), Fault> {
        let at = mesh.position(node);
        let way = |to: u32| {
            let to = mesh.position(to);
            [to[0] - at[0], to[1] - at[1], to[2] - at[2]]
        };
        let long = |[x, y, z]: [f64; 3]| (x * x + y * y + z * z).sqrt();
        let longest = held.iter().map(|&other| long(way(other))).fold(0.0, f64::max);
        for &other in held {
            let way = way(other);
            let arm = long(way);
            if arm > NEAR * longest {
                // About half as thick as it is long
                let size = arm.log2().round() as i32 - 1;
                let is_along_x = way[0].abs() >= way[1].abs() && way[0].abs() >= way[2].abs();
                self.beams.entry((size, is_along_x)).or_default().push([node, other]);
            } else if of[other as usize] == Of::Solid {
                self.pairs.push([node, other]);
            } else {
                return Err(refuse(mesh, node, format!("CalculiX can't have a link between nodes {} and {}, which are in one place and both turn", node, other)));
            }
        }
        Ok(())
    }

    fn put(&self, out: &mut String, first: &mut u32) {
        let text = "a String takes all text";
        for (number, ((size, is_along_x), beams)) in self.beams.iter().enumerate() {
            writeln!(out, "*ELEMENT, TYPE=B31, ELSET=E_LINK_{}", number).expect(text);
            for [a, b] in beams {
                list(out, [*first, a + 1, b + 1].into_iter(), true);
                *first += 1;
            }
            let width = short(2f64.powi(*size));
            writeln!(out, "*BEAM SECTION, ELSET=E_LINK_{}, MATERIAL={}, SECTION=RECT\n{},{}", number, LINK_MATERIAL, width, width).expect(text);
            out.push_str(if *is_along_x { "0.0,1.0,0.0\n" } else { "1.0,0.0,0.0\n" });
        }
        for [a, b] in &self.pairs {
            for direction in 1..4 {
                writeln!(out, "*EQUATION\n2\n{},{},1.0,{},{},-1.0", b + 1, direction, a + 1, direction).expect(text);
            }
        }
    }
}

/// How CalculiX gets a link: a coupling holds nothing but loads if its node belongs to a shell or beam, since that could turn freely.
fn is_coupling(solver: Solver, link: &Link, of: &[Of], held: &[u32]) -> bool {
    let is_plain = matches!(link.reach, Reach::Faces(_)) && of[link.node as usize] == Of::Nothing && held.iter().all(|&node| of[node as usize] == Of::Solid);
    solver == Solver::Abaqus || is_plain
}

/// Whether the file needs the material of stiff beams
pub(crate) fn has_spokes(solver: Solver, mesh: &Mesh, sides: &Sides) -> bool {
    let of = owners(mesh);
    mesh.links.iter().any(|link| !is_coupling(solver, link, &of, &held(link, sides)))
}

/// How far the middle nodes on some faces are from the middles of their sides at most, and 0 for elements of first order
fn bulge(mesh: &Mesh, faces: &[u32]) -> f64 {
    let faces: BTreeSet<u32> = faces.iter().copied().collect();
    let mut sides: BTreeSet<[u32; 2]> = BTreeSet::new();
    for facet in mesh.facets.iter().filter(|facet| faces.contains(&facet.face)) {
        let corners = facet.corners();
        sides.extend((0..corners.len()).map(|k| (corners[k], corners[(k + 1) % corners.len()])).map(|(a, b)| [a.min(b), a.max(b)]));
    }
    let mut most = 0.0f64;
    for block in mesh.blocks().iter().filter(|block| block.shape().is_second_order() && block.shape().dimension() == 3) {
        let shape = block.shape();
        for nodes in (0..block.len()).map(|element| block.nodes(element)) {
            for (place, &[a, b]) in shape.edges().iter().enumerate() {
                let (a, b) = (nodes[a], nodes[b]);
                if sides.contains(&[a.min(b), a.max(b)]) {
                    let [p, q, middle] = [a, b, nodes[shape.corners() + place]].map(|node| mesh.position(node));
                    let off = [0, 1, 2].map(|k| middle[k] - (p[k] + q[k]) / 2.0);
                    most = most.max((off[0] * off[0] + off[1] * off[1] + off[2] * off[2]).sqrt());
                }
            }
        }
    }
    most
}

fn owners(mesh: &Mesh) -> Vec<Of> {
    let mut of = vec![Of::Nothing; mesh.nodes().len()];
    for block in mesh.blocks() {
        let kind = if block.shape().dimension() == 3 { Of::Solid } else { Of::Thin };
        (0..block.len()).flat_map(|element| block.nodes(element)).for_each(|&node| of[node as usize] = kind);
    }
    of
}

/// All of them, with elements from the number `first` on
pub(crate) fn put_joined(out: &mut String, solver: Solver, mesh: &Mesh, sides: &Sides, mut first: u32) -> Result<(), Fault> {
    let text = "a String takes all text";
    let surface = |out: &mut String, name: &str, faces: &[u32]| {
        writeln!(out, "*SURFACE, NAME={}, TYPE=ELEMENT", name).expect(text);
        for (element, side) in faces.iter().filter_map(|&face| sides.get(&Entity::Face(face))).flat_map(|(_, sides)| sides) {
            writeln!(out, "{},{}", element, side).expect(text);
        }
    };
    for (number, tie) in mesh.ties.iter().enumerate() {
        surface(out, &format!("S_TIE_{}_FIRST", number), &tie.first);
        surface(out, &format!("S_TIE_{}_SECOND", number), &tie.second);
        // A solver measures from flat triangles through the nodes of the second side. No node hangs because of that, and none is tied that shouldn't be.
        let tolerance = tie.tolerance + 2.0 * bulge(mesh, &tie.second);
        writeln!(out, "*TIE, NAME=TIE_{}, POSITION TOLERANCE={}", number, short(tolerance)).expect(text);
        writeln!(out, "S_TIE_{}_FIRST,S_TIE_{}_SECOND", number, number).expect(text);
    }

    let of = owners(mesh);
    let mut spokes = Spokes::default();
    for (number, link) in mesh.links.iter().enumerate() {
        let held = held(link, sides);
        if !is_coupling(solver, link, &of, &held) {
            if link.hold == Hold::Distributing {
                let detail = "CalculiX has distributing links only from a node in no element to faces of solids";
                return Err(refuse(mesh, link.node, detail.to_string()));
            }
            spokes.add(mesh, &of, link.node, &held)?;
            continue;
        }
        let is_loaded_only = solver == Solver::CalculiX && link.hold == Hold::Distributing;
        if is_loaded_only && (mesh.masses.iter().any(|mass| mass.node == link.node) || mesh.springs.iter().any(|spring| spring.node == link.node || spring.other == Some(link.node))) {
            let detail = "CalculiX ignores masses and springs at a node with a distributing link";
            return Err(refuse(mesh, link.node, detail.to_string()));
        }
        let turns = held.iter().filter(|&&node| of[node as usize] == Of::Thin).count();
        if turns > 0 && turns < held.len() {
            return Err(refuse(mesh, link.node, format!("link {} holds nodes of solids and of others, which are held in different ways", number)));
        }
        match &link.reach {
            Reach::Faces(faces) => surface(out, &format!("S_LINK_{}", number), faces),
            Reach::Nodes(_) => {
                writeln!(out, "*NSET, NSET=N_LINK_{}", number).expect(text);
                list(out, held.iter().map(|&node| node + 1), false);
                writeln!(out, "*SURFACE, NAME=S_LINK_{}, TYPE=NODE\nN_LINK_{}", number, number).expect(text);
            }
        }
        writeln!(out, "*COUPLING, CONSTRAINT NAME=LINK_{}, REF NODE={}, SURFACE=S_LINK_{}", number, link.node + 1, number).expect(text);
        out.push_str(match link.hold {
            Hold::Distributing => "*DISTRIBUTING\n1,6\n",
            Hold::Rigid if turns > 0 => "*KINEMATIC\n1,6\n",
            Hold::Rigid => "*KINEMATIC\n1,3\n",
        });
    }
    spokes.put(out, &mut first);

    for (number, spring) in mesh.springs.iter().enumerate() {
        for (direction, &stiffness) in (1..).zip(&spring.stiffness).filter(|(_, stiffness)| **stiffness > 0.0) {
            let kind = if spring.other.is_some() { "SPRING2" } else { "SPRING1" };
            writeln!(out, "*ELEMENT, TYPE={}, ELSET=E_SPRING_{}_{}", kind, number, direction).expect(text);
            list(out, [Some(first), Some(spring.node + 1), spring.other.map(|node| node + 1)].into_iter().flatten(), true);
            first += 1;
            writeln!(out, "*SPRING, ELSET=E_SPRING_{}_{}", number, direction).expect(text);
            digits(out, direction);
            if spring.other.is_some() {
                out.push(',');
                digits(out, direction);
            }
            writeln!(out, "\n{}", short(stiffness)).expect(text);
        }
    }
    for (number, mass) in mesh.masses.iter().enumerate() {
        writeln!(out, "*ELEMENT, TYPE=MASS, ELSET=E_MASS_{}\n{},{}", number, first, mass.node + 1).expect(text);
        writeln!(out, "*MASS, ELSET=E_MASS_{}\n{}", number, short(mass.mass)).expect(text);
        first += 1;
    }
    Ok(())
}
