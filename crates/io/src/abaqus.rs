//! Input files for Abaqus, CalculiX and what else reads them. `docs/algorithms/writers.md` lists the names and limits.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write;

use fault::{Fault, INTERNAL, NOT_SUPPORTED, Reason, Subject};
use mesh_core::{Entity, Mesh, Section, Shape};

use crate::groups::{check_names, nodes_of};
use crate::joined::{LINK_MATERIAL, has_spokes, put_joined};
use crate::put::{digits, list};
use crate::sections::{Solver, element_type, put_section};

/// A coordinate needs more characters than a solver reads.
pub const NUMBER_TOO_LONG: Reason = Reason("number-too-long");

/// CalculiX ignores what is behind this many characters of a number.
const WIDTH: usize = 20;

fn refuse(detail: &str) -> Fault {
    Fault::new(NOT_SUPPORTED, Subject::Request, format!("Abaqus files can't have {} yet", detail))
}

/// The best text for a number that a solver reads as a whole
pub(crate) fn short(value: f64) -> String {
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

/// An element, and its solver's name for one of its sides
pub(crate) type ElementFace = (u32, &'static str);

const SIDES: [&str; 6] = ["S1", "S2", "S3", "S4", "S5", "S6"];
/// The sides of a shell, where its normal points to and from
const FRONT: &str = "SPOS";
const BACK: &str = "SNEG";

/// The faces and nodes of the mesh on one CAD face
#[derive(Default)]
struct OnFace {
    faces: Vec<ElementFace>,
    nodes: Vec<u32>,
}

/// The whole file. The same mesh gives the same bytes.
pub fn abaqus(mesh: &Mesh, solver: Solver) -> Result<String, Fault> {
    check_names(&mesh.groups, &mesh.materials)?;
    if mesh.nodes().len() > 999_999_999 || mesh.element_count() > 999_999_999 {
        return Err(refuse("numbers of ten digits"));
    }
    let names = Names::of(mesh, solver)?;

    let mut out = String::with_capacity(64 * mesh.nodes().len() + 48 * mesh.element_count());
    let text = "a String takes all text";
    writeln!(out, "*HEADING\nmeshR for {:?}: {} nodes, {} elements", solver, mesh.nodes().len(), mesh.element_count()).expect(text);
    out.push_str("** Define these materials, include this file, and add supports and loads:\n");
    for material in &mesh.materials {
        writeln!(out, "** *MATERIAL, NAME={}", material).expect(text);
    }
    if has_spokes(solver, mesh, &names.sides) {
        writeln!(out, "** *MATERIAL, NAME={}", LINK_MATERIAL).expect(text);
        out.push_str("** The last one is for the beams that join parts here. Make it 1000 times as stiff as those, and give it next to no density.\n");
    }
    if mesh.sections.iter().any(|section| matches!(section, Section::Shell { .. })) {
        out.push_str("** S_FACE_f: where the normal of a shell points to. S_BACK_f: the other side.\n");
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
        let mut of_region: Vec<Vec<u32>> = vec![Vec::new(); mesh.regions.len()];
        for element in 0..block.len() {
            of_region[block.region(element) as usize].push(element as u32);
        }
        for (region, elements) in of_region.iter().enumerate().filter(|(_, elements)| !elements.is_empty()) {
            let tags = &mesh.regions[region];
            let kind = element_type(solver, block.shape(), tags, &mesh.sections[tags.section as usize])?;
            writeln!(out, "*ELEMENT, TYPE={}, ELSET=E_REGION_{}", kind, region).expect(text);
            // The middle node of a line comes between its ends.
            let is_curve = block.shape().dimension() == 1 && block.shape().is_second_order();
            let is_folded = solver == Solver::CalculiX && block.shape() == Shape::Pyramid5;
            for &element in elements {
                let nodes = block.nodes(element as usize);
                let number = std::iter::once(first + element);
                if is_curve {
                    list(&mut out, number.chain([nodes[0] + 1, nodes[2] + 1, nodes[1] + 1]), true);
                } else if is_folded {
                    // A hexahedron whose upper face is one point
                    list(&mut out, number.chain(nodes.iter().chain(&[nodes[4]; 3]).map(|&node| node + 1)), true);
                } else {
                    list(&mut out, number.chain(nodes.iter().map(|&node| node + 1)), true);
                }
            }
        }
        first += block.len() as u32;
    }

    for (name, regions) in &names.regions {
        writeln!(out, "*ELSET, ELSET={}", name).expect(text);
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
            out.push(',');
            out.push_str(side);
            out.push('\n');
        }
    };
    for (entity, (on_entity, sides)) in &names.sides {
        let (kind, number) = named(*entity);
        if !on_entity.is_empty() {
            nodes(&mut out, &format!("N_{}_{}", kind, number), on_entity);
        }
        if !sides.is_empty() {
            surface(&mut out, &format!("S_{}_{}", kind, number), &mut sides.iter());
        }
    }
    for group in &mesh.groups {
        // The back of a face has the same elements.
        let has = |entity: Entity| {
            group.members.contains(&entity) || matches!(entity, Entity::Face(face) if names.has_shells && group.members.contains(&Entity::Back(face)))
        };
        let mut regions = (0..mesh.regions.len()).filter(|&region| names.is_used[region] && {
            let tags = &mesh.regions[region];
            has(Entity::Body(tags.body)) || has(tags.entity)
        }).peekable();
        if regions.peek().is_some() {
            writeln!(out, "*ELSET, ELSET={}", group.name).expect(text);
            for region in regions {
                writeln!(out, "E_REGION_{}", region).expect(text);
            }
        }
        let on_group = nodes_of(mesh, group);
        if !on_group.is_empty() {
            nodes(&mut out, &group.name, &on_group);
        }
        let mut sides = names.sides.iter().filter(|(entity, _)| group.members.contains(entity)).flat_map(|(_, on)| &on.1).peekable();
        if sides.peek().is_some() {
            surface(&mut out, &group.name, &mut sides);
        }
    }
    for region in (0..mesh.regions.len()).filter(|&region| names.is_used[region]) {
        put_section(&mut out, solver, mesh, region)?;
    }
    put_joined(&mut out, solver, mesh, &names.sides, first)?;
    Ok(out)
}

fn named(entity: Entity) -> (&'static str, u32) {
    match entity {
        Entity::Body(id) => ("BODY", id),
        Entity::Face(id) => ("FACE", id),
        Entity::Edge(id) => ("EDGE", id),
        Entity::Vertex(id) => ("VERTEX", id),
        Entity::Back(id) => ("BACK", id),
    }
}

/// What gets a name by its CAD entity
struct Names {
    /// Whether a region has elements
    is_used: Vec<bool>,
    has_shells: bool,
    /// Sets of elements, by their regions
    regions: Vec<(String, Vec<usize>)>,
    /// The nodes and sides of elements on each entity, for those that have any
    sides: BTreeMap<Entity, (Vec<u32>, Vec<ElementFace>)>,
}

impl Names {
    fn of(mesh: &Mesh, solver: Solver) -> Result<Names, Fault> {
        let mut is_used = vec![false; mesh.regions.len()];
        for block in mesh.blocks() {
            for element in 0..block.len() {
                is_used[block.region(element) as usize] = true;
            }
        }
        let mut of_entity: BTreeMap<Entity, Vec<usize>> = BTreeMap::new();
        for (number, region) in mesh.regions.iter().enumerate().filter(|&(number, _)| is_used[number]) {
            let both: BTreeSet<Entity> = [Entity::Body(region.body), region.entity].into_iter().collect();
            both.into_iter().for_each(|entity| of_entity.entry(entity).or_default().push(number));
        }
        let regions = of_entity.into_iter().map(|(entity, regions)| (format!("E_{}_{}", named(entity).0, named(entity).1), regions)).collect();
        let mut sides: BTreeMap<Entity, (Vec<u32>, Vec<ElementFace>)> = BTreeMap::new();
        for (face, on_face) in faces(mesh, solver)? {
            sides.insert(Entity::Face(face), (on_face.nodes, on_face.faces));
        }
        let has_shells = mesh.sections.iter().any(|section| matches!(section, Section::Shell { .. }));
        if mesh.blocks().iter().any(|block| block.shape().dimension() < 3) {
            thin_sides(mesh, &mut sides);
        }
        Ok(Names { is_used, has_shells, regions, sides })
    }
}

/// The faces of shells and 2D elements with both sides, and the edges with the sides of 2D elements. Solids have edges, too, but no sets for them.
fn thin_sides(mesh: &Mesh, sides: &mut BTreeMap<Entity, (Vec<u32>, Vec<ElementFace>)>) {
    let mut is_thin = vec![false; mesh.nodes().len()];
    for block in mesh.blocks().iter().filter(|block| block.shape().dimension() < 3) {
        (0..block.len()).flat_map(|element| block.nodes(element)).for_each(|&node| is_thin[node as usize] = true);
    }
    let mut on_edge: HashMap<[u32; 2], u32> = HashMap::with_capacity(mesh.segments.len());
    for segment in mesh.segments.iter().filter(|segment| segment.nodes.iter().all(|&node| is_thin[node as usize])) {
        let [a, b] = segment.nodes;
        on_edge.insert([a.min(b), a.max(b)], segment.edge);
        sides.entry(Entity::Edge(segment.edge)).or_default().0.extend([a, b]);
    }
    let mut first = 1;
    for block in mesh.blocks() {
        let shape = block.shape();
        for element in (0..block.len()).filter(|_| shape.dimension() < 3) {
            let (nodes, number) = (block.nodes(element), first + element as u32);
            let region = &mesh.regions[block.region(element) as usize];
            let is_shell = matches!(mesh.sections[region.section as usize], Section::Shell { .. });
            if let Entity::Face(face) = region.entity {
                let on_face = sides.entry(Entity::Face(face)).or_default();
                on_face.0.extend_from_slice(nodes);
                if is_shell {
                    on_face.1.push((number, FRONT));
                    sides.entry(Entity::Back(face)).or_default().1.push((number, BACK));
                }
            }
            for (side, &[a, b]) in shape.edges().iter().enumerate() {
                let Some(&edge) = on_edge.get(&[nodes[a].min(nodes[b]), nodes[a].max(nodes[b])]) else { continue };
                let on = sides.entry(Entity::Edge(edge)).or_default();
                if shape.is_second_order() {
                    on.0.push(nodes[shape.corners() + side]);
                }
                if shape.dimension() == 2 && !is_shell {
                    on.1.push((number, SIDES[side]));
                }
            }
        }
        first += block.len() as u32;
    }
    for (nodes, _) in sides.values_mut() {
        nodes.sort_unstable();
        nodes.dedup();
    }
}

fn sorted(corners: &[u32]) -> [u32; 4] {
    let mut key = [u32::MAX; 4];
    key[..corners.len()].copy_from_slice(corners);
    key.sort_unstable();
    key
}

/// What lies on each CAD face that has facets
fn faces(mesh: &Mesh, solver: Solver) -> Result<BTreeMap<u32, OnFace>, Fault> {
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
                // The second side of a folded hexahedron is the point.
                let is_folded = shape == Shape::Pyramid5 && solver == Solver::CalculiX;
                on_face.faces.push((first + element as u32, SIDES[if is_folded && side > 0 { side + 1 } else { side }]));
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
