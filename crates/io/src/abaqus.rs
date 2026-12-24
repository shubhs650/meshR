//! Input files for Abaqus, CalculiX and what else reads them. `docs/algorithms/writers.md` lists the names and limits.

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write;

use fault::{Fault, INTERNAL, NOT_SUPPORTED, Reason, Subject};
use mesh_core::{Entity, Mesh, Section, Shape};

use crate::groups::{check_names, nodes_of};
use crate::put::digits;

/// A coordinate needs more characters than a solver reads.
pub const NUMBER_TOO_LONG: Reason = Reason("number-too-long");

/// CalculiX ignores what is behind this many characters of a number.
const WIDTH: usize = 20;

/// Numbers in a line. With nine digits and a comma each, that stays within 80 characters.
const IN_LINE: usize = 8;

fn element_type(shape: Shape) -> Option<&'static str> {
    match shape {
        Shape::Tet4 => Some("C3D4"),
        Shape::Tet10 => Some("C3D10"),
        Shape::Pyramid5 => Some("C3D5"),
        Shape::Wedge6 => Some("C3D6"),
        Shape::Wedge15 => Some("C3D15"),
        Shape::Hex8 => Some("C3D8"),
        Shape::Hex20 => Some("C3D20"),
        Shape::Line2 | Shape::Line3 | Shape::Tri3 | Shape::Tri6 | Shape::Quad4 | Shape::Quad8 => None,
    }
}

fn refuse(detail: &str) -> Fault {
    Fault::new(NOT_SUPPORTED, Subject::Request, format!("Abaqus files can't have {} yet", detail))
}

/// The best text for a number that a solver reads as a whole
fn short(value: f64) -> String {
    let shortest = format!("{:?}", value);
    if shortest.len() <= WIDTH {
        return shortest;
    }
    let is_fixed = value.abs() >= 1e-4 && value.abs() < 1e15;
    // One digit less each time, until it fits
    for digits in (0..WIDTH).rev() {
        let text = if is_fixed { format!("{:.*}", digits, value) } else { format!("{:.*e}", digits, value) };
        if text.len() <= WIDTH {
            return text;
        }
    }
    shortest
}

/// Integers, eight in a line. A comma at a line's end says that the record goes on.
fn list(out: &mut String, numbers: impl Iterator<Item = u32>, goes_on: bool) {
    let mut count = 0;
    for number in numbers {
        if count > 0 {
            if count % IN_LINE != 0 || goes_on {
                out.push(',');
            }
            if count % IN_LINE == 0 {
                out.push('\n');
            }
        }
        digits(out, number as i64);
        count += 1;
    }
    out.push('\n');
}

/// An element's face, by its solver's numbers from 1
type ElementFace = (u32, u8);

/// The faces and nodes of the mesh on one CAD face
#[derive(Default)]
struct OnFace {
    faces: Vec<ElementFace>,
    nodes: Vec<u32>,
}

/// The whole file. The same mesh gives the same bytes.
pub fn abaqus(mesh: &Mesh) -> Result<String, Fault> {
    check_names(&mesh.groups)?;
    if mesh.sections.iter().any(|section| *section != Section::Solid) {
        return Err(refuse("sections other than solid ones"));
    }
    if mesh.nodes().len() > 999_999_999 || mesh.element_count() > 999_999_999 {
        return Err(refuse("numbers of ten digits"));
    }
    let on_faces = faces(mesh)?;

    let mut out = String::with_capacity(64 * mesh.nodes().len() + 48 * mesh.element_count());
    let text = "a String takes all text";
    writeln!(out, "*HEADING\nmeshR: {} nodes, {} elements", mesh.nodes().len(), mesh.element_count()).expect(text);
    out.push_str("** Include this file first. Then define materials, and for each region:\n");
    for (number, region) in mesh.regions.iter().enumerate() {
        writeln!(out, "** *SOLID SECTION, ELSET=E_REGION_{}, MATERIAL=...", number).expect(text);
        writeln!(out, "**   for body {}, material {}", region.body, region.material).expect(text);
    }

    out.push_str("*NODE\n");
    for node in 0..mesh.nodes().len() as u32 {
        digits(&mut out, node as i64 + 1);
        let at = mesh.position(node);
        for x in at {
            let number = short(x);
            let read: f64 = number.parse().unwrap_or(f64::NAN);
            if number.len() > WIDTH || !((read - x).abs() <= 0.25 * mesh.frame.step()) {
                let detail = format!("{:e} needs more than {} characters for a step of {:e}", x, WIDTH, mesh.frame.step());
                return Err(Fault::new(NUMBER_TOO_LONG, Subject::Request, detail).at(at));
            }
            out.push(',');
            out.push_str(&number);
        }
        out.push('\n');
    }

    let mut first = 1;
    for block in mesh.blocks() {
        let kind = element_type(block.shape()).ok_or_else(|| refuse(block.shape().name()))?;
        let mut of_region: Vec<Vec<u32>> = vec![Vec::new(); mesh.regions.len()];
        for element in 0..block.len() {
            of_region[block.region(element) as usize].push(element as u32);
        }
        for (region, elements) in of_region.iter().enumerate().filter(|(_, elements)| !elements.is_empty()) {
            writeln!(out, "*ELEMENT, TYPE={}, ELSET=E_REGION_{}", kind, region).expect(text);
            for &element in elements {
                let nodes = block.nodes(element as usize).iter().map(|&node| node + 1);
                list(&mut out, std::iter::once(first + element).chain(nodes), true);
            }
        }
        first += block.len() as u32;
    }

    let mut bodies: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
    let mut is_used = vec![false; mesh.regions.len()];
    for block in mesh.blocks() {
        for element in 0..block.len() {
            is_used[block.region(element) as usize] = true;
        }
    }
    for (number, region) in mesh.regions.iter().enumerate().filter(|&(number, _)| is_used[number]) {
        bodies.entry(region.body).or_default().push(number);
    }
    for (body, regions) in &bodies {
        writeln!(out, "*ELSET, ELSET=E_BODY_{}", body).expect(text);
        for region in regions {
            writeln!(out, "E_REGION_{}", region).expect(text);
        }
    }
    let nodes = |out: &mut String, name: &str, nodes: &[u32]| {
        writeln!(out, "*NSET, NSET={}", name).expect(text);
        list(out, nodes.iter().map(|&node| node + 1), false);
    };
    let surface = |out: &mut String, name: &str, faces: &mut dyn Iterator<Item = &ElementFace>| {
        writeln!(out, "*SURFACE, NAME={}, TYPE=ELEMENT", name).expect(text);
        for &(element, side) in faces {
            digits(out, element as i64);
            out.push_str(",S");
            digits(out, side as i64);
            out.push('\n');
        }
    };
    for (face, on_face) in &on_faces {
        nodes(&mut out, &format!("N_FACE_{}", face), &on_face.nodes);
        surface(&mut out, &format!("S_FACE_{}", face), &mut on_face.faces.iter());
    }
    for group in &mesh.groups {
        let mut of_bodies = bodies.iter().filter(|(&body, _)| group.members.contains(&Entity::Body(body))).peekable();
        if of_bodies.peek().is_some() {
            writeln!(out, "*ELSET, ELSET={}", group.name).expect(text);
            for (body, _) in of_bodies {
                writeln!(out, "E_BODY_{}", body).expect(text);
            }
        }
        let on_group = nodes_of(mesh, group);
        if !on_group.is_empty() {
            nodes(&mut out, &group.name, &on_group);
        }
        let mut faces = on_faces.iter().filter(|(&face, _)| group.members.contains(&Entity::Face(face))).peekable();
        if faces.peek().is_some() {
            surface(&mut out, &group.name, &mut faces.flat_map(|(_, on_face)| &on_face.faces));
        }
    }
    Ok(out)
}

fn sorted(corners: &[u32]) -> [u32; 4] {
    let mut key = [u32::MAX; 4];
    key[..corners.len()].copy_from_slice(corners);
    key.sort_unstable();
    key
}

/// What lies on each CAD face that has facets
fn faces(mesh: &Mesh) -> Result<BTreeMap<u32, OnFace>, Fault> {
    let mut facets: HashMap<[u32; 4], u32> = HashMap::with_capacity(mesh.facets.len());
    let mut is_outer = vec![false; mesh.nodes().len()];
    for (number, facet) in mesh.facets.iter().enumerate() {
        facets.insert(sorted(facet.corners()), number as u32);
        for &node in facet.corners() {
            is_outer[node as usize] = true;
        }
    }

    let mut on_faces: BTreeMap<u32, OnFace> = BTreeMap::new();
    let mut is_found = vec![false; mesh.facets.len()];
    let mut first = 1;
    for block in mesh.blocks() {
        let shape = block.shape();
        for element in 0..block.len() {
            let nodes = block.nodes(element);
            for (side, face) in shape.faces().iter().enumerate() {
                if !face.iter().all(|&corner| is_outer[nodes[corner] as usize]) {
                    continue;
                }
                let corners: Vec<u32> = face.iter().map(|&corner| nodes[corner]).collect();
                let Some(&number) = facets.get(&sorted(&corners)) else { continue };
                let facet = &mesh.facets[number as usize];
                // Both turn counterclockwise, the element's face as seen from outside of it. If they turn alike, it is behind the facet.
                let start = corners.iter().position(|&node| node == facet.corners()[0]).unwrap_or(0);
                let is_behind = corners[(start + 1) % corners.len()] == facet.corners()[1];
                if is_behind != facet.back.is_some() {
                    continue;
                }
                is_found[number as usize] = true;
                let on_face = on_faces.entry(facet.face).or_default();
                on_face.faces.push((first + element as u32, side as u8 + 1));
                on_face.nodes.extend_from_slice(&corners);
                if shape.is_second_order() {
                    for (place, [a, b]) in shape.edges().iter().enumerate() {
                        if face.contains(a) && face.contains(b) {
                            on_face.nodes.push(nodes[shape.corners() + place]);
                        }
                    }
                }
            }
        }
        first += block.len() as u32;
    }
    if let Some(number) = is_found.iter().position(|is_found| !is_found) {
        let facet = &mesh.facets[number];
        let detail = format!("facet {} is no element's face", number);
        return Err(Fault::new(INTERNAL, Subject::Face(facet.face), detail).at(mesh.position(facet.corners()[0])));
    }
    for on_face in on_faces.values_mut() {
        on_face.nodes.sort_unstable();
        on_face.nodes.dedup();
    }
    Ok(on_faces)
}
