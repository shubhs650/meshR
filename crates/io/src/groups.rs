//! Named groups in files for other programs

use std::collections::HashMap;

use fault::{Fault, Reason, Subject};
use mesh_core::{Entity, Group, Mesh};

/// A solver would change the name of a group, or mix it up with another one.
pub const BAD_NAME: Reason = Reason("bad-name");

/// With this and what is around it, a line has up to 80 characters.
const LONGEST: usize = 50;

/// How the names start that every file has
const TAKEN: [&str; 16] = [
    "E_REGION_", "E_BODY_", "E_FACE_", "E_EDGE_", "E_LINK_", "E_SPRING_", "E_MASS_", "N_FACE_", "N_EDGE_", "N_LINK_", "S_FACE_", "S_BACK_",
    "S_EDGE_", "S_TIE_", "S_LINK_", "MESHR_",
];

/// Whether all solvers would take the name as it is
pub fn check_name(name: &str) -> Result<(), Fault> {
    let is_plain = name.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-');
    let what = if !is_plain || !name.bytes().next().is_some_and(|byte| byte.is_ascii_alphabetic()) {
        String::from("doesn't start with a letter or has other characters than letters, digits, `_` and `-`")
    } else if name.len() > LONGEST {
        format!("has more than {} characters", LONGEST)
    } else if let Some(start) = TAKEN.iter().find(|start| name.to_ascii_uppercase().starts_with(*start)) {
        format!("starts with `{}`, as names do that every file has", start)
    } else {
        return Ok(());
    };
    Err(Fault::new(BAD_NAME, Subject::Request, format!("the name `{}` {}", name, what)))
}

/// Whether the groups and materials of a mesh can go into a file for a solver
pub(crate) fn check_names(groups: &[Group], materials: &[String]) -> Result<(), Fault> {
    for (what, names) in [("groups", groups.iter().map(|group| &group.name).collect()), ("materials", materials.iter().collect::<Vec<_>>())] {
        let mut known: HashMap<String, &str> = HashMap::new();
        for name in names {
            check_name(name)?;
            if let Some(other) = known.insert(name.to_ascii_uppercase(), name) {
                let detail = format!("the {} `{}` and `{}` have the same name for a solver", what, other, name);
                return Err(Fault::new(BAD_NAME, Subject::Request, detail));
            }
        }
    }
    Ok(())
}

/// The nodes on the faces, edges and vertices of a group, in their order, with those in the middle of sides
pub(crate) fn nodes_of(mesh: &Mesh, group: &Group) -> Vec<u32> {
    let mut sides: HashMap<[u32; 2], Option<u32>> = HashMap::new();
    let mut nodes = Vec::new();
    for facet in mesh.facets.iter().filter(|facet| group.members.contains(&Entity::Face(facet.face))) {
        let corners = facet.corners();
        nodes.extend_from_slice(corners);
        for (k, &a) in corners.iter().enumerate() {
            let b = corners[(k + 1) % corners.len()];
            sides.insert([a.min(b), a.max(b)], None);
        }
    }
    for block in mesh.blocks().iter().filter(|block| block.shape().dimension() == 2) {
        for element in 0..block.len() {
            if let Entity::Face(face) = mesh.regions[block.region(element) as usize].entity {
                if group.members.contains(&Entity::Face(face)) || group.members.contains(&Entity::Back(face)) {
                    nodes.extend_from_slice(block.nodes(element));
                }
            }
        }
    }
    for segment in mesh.segments.iter().filter(|segment| group.members.contains(&Entity::Edge(segment.edge))) {
        let [a, b] = segment.nodes;
        nodes.extend([a, b]);
        sides.insert([a.min(b), a.max(b)], None);
    }
    nodes.extend(mesh.corners.iter().filter(|corner| group.members.contains(&Entity::Vertex(corner.vertex))).map(|corner| corner.node));

    for block in mesh.blocks().iter().filter(|block| block.shape().is_second_order()) {
        let shape = block.shape();
        for element in 0..block.len() {
            let all = block.nodes(element);
            for (place, &[a, b]) in shape.edges().iter().enumerate() {
                let (a, b) = (all[a], all[b]);
                if let Some(middle) = sides.get_mut(&[a.min(b), a.max(b)]) {
                    *middle = Some(all[shape.corners() + place]);
                }
            }
        }
    }
    nodes.extend(sides.values().flatten());
    nodes.sort_unstable();
    nodes.dedup();
    nodes
}
