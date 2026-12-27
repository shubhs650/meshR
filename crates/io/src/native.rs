//! Our own format, which `docs/FORMAT.md` defines.

use std::fmt::Write;

use mesh_core::{Entity, Mesh, Reach, Section};

use crate::put::digits;

fn entity(entity: Entity) -> (&'static str, u32) {
    match entity {
        Entity::Body(id) => ("body", id),
        Entity::Face(id) => ("face", id),
        Entity::Edge(id) => ("edge", id),
        Entity::Vertex(id) => ("vertex", id),
        Entity::Back(id) => ("back", id),
    }
}

/// Appends an integer and a space.
fn put(out: &mut String, number: i64) {
    digits(out, number);
    out.push(' ');
}

/// Replaces the last space.
fn end_line(out: &mut String) {
    out.pop();
    out.push('\n');
}

fn put_side(out: &mut String, body: Option<u32>) {
    match body {
        Some(body) => put(out, body as i64),
        None => out.push_str("- "),
    }
}

/// The whole file. The same mesh gives the same bytes.
pub fn native(mesh: &Mesh) -> String {
    let mut out = String::with_capacity(48 * mesh.nodes().len() + 40 * mesh.element_count());
    write(mesh, &mut out).expect("a String takes all text");
    out
}

fn write(mesh: &Mesh, out: &mut String) -> std::fmt::Result {
    let [x, y, z] = mesh.frame.origin();
    writeln!(out, "meshr-mesh 6\nframe {:e} {:e} {:e} {:e}", x, y, z, mesh.frame.step())?;

    writeln!(out, "nodes {}", mesh.nodes().len())?;
    for node in mesh.nodes() {
        put(out, node.x());
        put(out, node.y());
        put(out, node.z());
        end_line(out);
    }

    writeln!(out, "materials {}", mesh.materials.len())?;
    for name in mesh.materials.iter() {
        writeln!(out, "{}", line(name))?;
    }
    writeln!(out, "sections {}", mesh.sections.len())?;
    for section in mesh.sections.iter() {
        match section {
            Section::Solid => writeln!(out, "solid")?,
            Section::Shell { thickness, offset } => writeln!(out, "shell {:e} {:e}", thickness, offset)?,
            Section::Beam { profile, direction: [x, y, z], offset: [a, b] } => {
                let sizes = profile.sizes();
                write!(out, "beam {:e} {:e} {:e} {:e} {:e} {} {}", x, y, z, a, b, profile.name(), sizes.len())?;
                for size in sizes {
                    write!(out, " {:e}", size)?;
                }
                out.push('\n');
            }
            Section::Truss { area } => writeln!(out, "truss {:e}", area)?,
            Section::PlaneStress { thickness } => writeln!(out, "plane-stress {:e}", thickness)?,
            Section::PlaneStrain { thickness } => writeln!(out, "plane-strain {:e}", thickness)?,
            Section::Axisymmetric => writeln!(out, "axisymmetric")?,
        }
    }

    writeln!(out, "regions {}", mesh.regions.len())?;
    for region in mesh.regions.iter() {
        let (kind, id) = entity(region.entity);
        writeln!(out, "{} {} {} {} {}", region.body, kind, id, region.material, region.section)?;
    }

    for block in mesh.blocks() {
        writeln!(out, "elements {} {}", block.shape().name(), block.len())?;
        for element in 0..block.len() {
            put(out, block.region(element) as i64);
            for &node in block.nodes(element) {
                put(out, node as i64);
            }
            end_line(out);
        }
    }

    writeln!(out, "facets {}", mesh.facets.len())?;
    for facet in mesh.facets.iter() {
        put(out, facet.face as i64);
        put_side(out, facet.front);
        put_side(out, facet.back);
        put(out, facet.corners().len() as i64);
        for &node in facet.corners() {
            put(out, node as i64);
        }
        end_line(out);
    }

    writeln!(out, "segments {}", mesh.segments.len())?;
    for segment in mesh.segments.iter() {
        writeln!(out, "{} {} {}", segment.edge, segment.nodes[0], segment.nodes[1])?;
    }
    writeln!(out, "points {}", mesh.corners.len())?;
    for corner in mesh.corners.iter() {
        writeln!(out, "{} {}", corner.vertex, corner.node)?;
    }

    writeln!(out, "joints {}", mesh.joints.len())?;
    for joint in mesh.joints.iter() {
        write!(out, "{} {}", joint.edge, joint.sides.len())?;
        for &(face, is_forward) in &joint.sides {
            write!(out, " {} {}", face, if is_forward { '+' } else { '-' })?;
        }
        out.push('\n');
    }

    let list = |out: &mut String, numbers: &[u32]| {
        put(out, numbers.len() as i64);
        numbers.iter().for_each(|&number| put(out, number as i64));
    };
    writeln!(out, "ties {}", mesh.ties.len())?;
    for tie in mesh.ties.iter() {
        write!(out, "{:e} ", tie.tolerance)?;
        list(out, &tie.first);
        list(out, &tie.second);
        end_line(out);
    }
    writeln!(out, "overlaps {}", mesh.overlaps.len())?;
    for [one, other] in mesh.overlaps.iter() {
        writeln!(out, "{} {}", one, other)?;
    }
    writeln!(out, "links {}", mesh.links.len())?;
    for link in mesh.links.iter() {
        let (what, numbers) = match &link.reach {
            Reach::Nodes(nodes) => ("nodes", nodes),
            Reach::Faces(faces) => ("faces", faces),
        };
        write!(out, "{} {} {} ", link.hold.name(), link.node, what)?;
        list(out, numbers);
        end_line(out);
    }
    writeln!(out, "springs {}", mesh.springs.len())?;
    for spring in mesh.springs.iter() {
        put(out, spring.node as i64);
        put_side(out, spring.other);
        let [x, y, z] = spring.stiffness;
        writeln!(out, "{:e} {:e} {:e}", x, y, z)?;
    }
    writeln!(out, "masses {}", mesh.masses.len())?;
    for point in mesh.masses.iter() {
        writeln!(out, "{} {:e}", point.node, point.mass)?;
    }
    out.push_str("parts ");
    put_side(out, mesh.parts);
    end_line(out);

    writeln!(out, "measures {}", mesh.measures.len())?;
    for measure in mesh.measures.iter() {
        let (kind, id) = entity(measure.entity);
        writeln!(out, "{} {} {:e} {:e} {:e}", kind, id, measure.value, measure.difference, measure.allowance)?;
    }

    writeln!(out, "groups {}", mesh.groups.len())?;
    for group in mesh.groups.iter() {
        write!(out, "{}\n{}", line(&group.name), group.members.len())?;
        for &member in group.members.iter() {
            let (kind, id) = entity(member);
            write!(out, " {} {}", kind, id)?;
        }
        out.push('\n');
    }
    out.push_str("end\n");
    Ok(())
}

/// A name that fits on a line.
fn line(name: &str) -> String {
    name.chars().map(|c| if c.is_control() { ' ' } else { c }).collect()
}
