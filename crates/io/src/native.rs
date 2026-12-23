//! Our own format, which `docs/FORMAT.md` defines.

use std::fmt::Write;

use mesh_core::{Entity, Mesh, Section};

fn entity(entity: Entity) -> (&'static str, u32) {
    match entity {
        Entity::Body(id) => ("body", id),
        Entity::Face(id) => ("face", id),
        Entity::Edge(id) => ("edge", id),
        Entity::Vertex(id) => ("vertex", id),
    }
}

/// Appends an integer and a space. Most of a file goes through here, and `write!` takes several times as long.
fn put(out: &mut String, number: i64) {
    let mut digits = [0u8; 20];
    let mut place = digits.len();
    let mut left = number.unsigned_abs();
    loop {
        place -= 1;
        digits[place] = b'0' + (left % 10) as u8;
        left /= 10;
        if left == 0 {
            break;
        }
    }
    if number < 0 {
        out.push('-');
    }
    for &digit in &digits[place..] {
        out.push(digit as char);
    }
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
    writeln!(out, "meshr-mesh 2\nframe {:e} {:e} {:e} {:e}", x, y, z, mesh.frame.step())?;

    writeln!(out, "nodes {}", mesh.nodes().len())?;
    for node in mesh.nodes() {
        put(out, node.x());
        put(out, node.y());
        put(out, node.z());
        end_line(out);
    }

    writeln!(out, "sections {}", mesh.sections.len())?;
    for section in mesh.sections.iter() {
        match section {
            Section::Solid => writeln!(out, "solid")?,
            Section::Shell { thickness, offset } => writeln!(out, "shell {:e} {:e}", thickness, offset)?,
            Section::Beam { profile, direction: [x, y, z], offset: [a, b] } => {
                writeln!(out, "beam {:e} {:e} {:e} {:e} {:e} {}", x, y, z, a, b, line(profile))?
            }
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
