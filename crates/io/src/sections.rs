//! Which element and which section keyword a solver wants for lines, triangles and quadrilaterals. `docs/algorithms/writers.md` has the sources.

use std::fmt::Write;

use fault::{Fault, NOT_SUPPORTED, Subject};
use mesh_core::{Entity, Mesh, Profile, Region, Section, Shape};

use crate::abaqus::short;

/// Whose dialect a file is in
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Solver {
    Abaqus,
    CalculiX,
}

fn refuse(region: &Region, detail: String) -> Fault {
    let subject = match region.entity {
        Entity::Body(id) => Subject::Body(id),
        Entity::Face(id) | Entity::Back(id) => Subject::Face(id),
        Entity::Edge(id) => Subject::Edge(id),
        Entity::Vertex(id) => Subject::Vertex(id),
    };
    Fault::new(NOT_SUPPORTED, subject, detail)
}

pub(crate) fn element_type(solver: Solver, shape: Shape, region: &Region, section: &Section) -> Result<&'static str, Fault> {
    let place = match shape {
        Shape::Tri3 => 0,
        Shape::Quad4 => 1,
        Shape::Tri6 => 2,
        _ => 3,
    };
    let name = match (section, shape) {
        (Section::Solid, Shape::Tet4) => "C3D4",
        (Section::Solid, Shape::Tet10) => "C3D10",
        // CalculiX has none. It takes a hexahedron with the top as all four upper corners.
        (Section::Solid, Shape::Pyramid5) => if solver == Solver::CalculiX { "C3D8" } else { "C3D5" },
        (Section::Solid, Shape::Wedge6) => "C3D6",
        (Section::Solid, Shape::Wedge15) => "C3D15",
        (Section::Solid, Shape::Hex8) => "C3D8",
        (Section::Solid, Shape::Hex20) => "C3D20R",
        // CalculiX has pipes and boxes as quadratic beams with reduced integration only, and bars as quadratic ones.
        (Section::Beam { profile: Profile::Pipe { .. } | Profile::Box { .. }, .. }, shape) if solver == Solver::CalculiX => {
            if shape == Shape::Line3 { "B32R" } else { "" }
        }
        (Section::Beam { profile: Profile::Circle { .. }, .. }, Shape::Line2) if solver == Solver::CalculiX => "",
        (Section::Beam { .. }, Shape::Line2) => "B31",
        (Section::Beam { .. }, Shape::Line3) => "B32",
        (Section::Truss { .. }, Shape::Line2) => "T3D2",
        (Section::Truss { .. }, Shape::Line3) => "T3D3",
        (_, shape) if shape.dimension() != 2 => "",
        (Section::Shell { .. }, _) => ["S3", "S4", if solver == Solver::Abaqus { "STRI65" } else { "S6" }, "S8R"][place],
        (Section::PlaneStress { .. }, _) => ["CPS3", "CPS4", "CPS6", "CPS8"][place],
        (Section::PlaneStrain { .. }, _) => ["CPE3", "CPE4", "CPE6", "CPE8"][place],
        (Section::Axisymmetric, _) => ["CAX3", "CAX4", "CAX6", "CAX8"][place],
        _ => "",
    };
    if name.is_empty() {
        return Err(refuse(region, format!("{:?} has no {} for the section {:?}", solver, shape.name(), section)));
    }
    Ok(name)
}

/// The solver's name of a profile, its sizes, and how far the line of the elements is off the middle, in parts of the outline
fn profile(solver: Solver, region: &Region, profile: &Profile, [x, y]: [f64; 2]) -> Result<(&'static str, Vec<f64>, [f64; 2]), Fault> {
    let is_centred = x == 0.0 && y == 0.0;
    let all = |of: &Profile| of.sizes();
    let (name, sizes, outline) = match profile {
        // In CalculiX that is an ellipse with two diameters.
        Profile::Circle { radius } if solver == Solver::CalculiX => ("CIRC", vec![2.0 * radius; 2], [2.0 * radius; 2]),
        Profile::Circle { .. } => ("CIRC", all(profile), [1.0; 2]),
        Profile::Pipe { radius, .. } => ("PIPE", all(profile), [2.0 * radius; 2]),
        Profile::Rectangle { width, height } => ("RECT", all(profile), [*width, *height]),
        Profile::Box { width, height, wall } => ("BOX", vec![*width, *height, *wall, *wall, *wall, *wall], [*width, *height]),
        // Its sizes start with how far the line of the elements is above the lower edge.
        Profile::I { .. } if solver == Solver::Abaqus && x == 0.0 => {
            let mut sizes = vec![profile.middle()[1] - y];
            sizes.extend(all(profile));
            return Ok(("I", sizes, [0.0; 2]));
        }
        Profile::Path { points, walls } if solver == Solver::Abaqus => {
            let moved: Vec<[f64; 2]> = points.iter().map(|[a, b]| [a + x, b + y]).collect();
            let mut sizes = vec![walls.len() as f64];
            sizes.extend(all(&Profile::Path { points: moved, walls: walls.clone() }));
            return Ok(("ARBITRARY", sizes, [0.0; 2]));
        }
        _ => ("", Vec::new(), [1.0; 2]),
    };
    if name.is_empty() || (!is_centred && solver == Solver::Abaqus) {
        let what = if is_centred { "" } else { " beside the line of its elements" };
        return Err(refuse(region, format!("{:?} has no beam section `{}`{}", solver, profile.name(), what)));
    }
    // Not how far the middle is from the line, but the line from the middle
    Ok((name, sizes, if is_centred { [0.0; 2] } else { [-x / outline[0], -y / outline[1]] }))
}

/// The keyword with its sizes for a region
pub(crate) fn put_section(out: &mut String, solver: Solver, mesh: &Mesh, number: usize) -> Result<(), Fault> {
    let region = &mesh.regions[number];
    let material = &mesh.materials[region.material as usize];
    let line = |numbers: &[f64]| numbers.iter().map(|&number| short(number)).collect::<Vec<_>>().join(",");
    let tags = [format!("ELSET=E_REGION_{}", number), format!("MATERIAL={}", material)];
    let text = "a String takes all text";
    let keyword = |out: &mut String, word: &str, more: &[String]| {
        // All in one line, since CalculiX knows no keyword that goes on in the next one.
        out.push_str(word);
        for part in tags.iter().chain(more) {
            out.push_str(", ");
            out.push_str(part);
        }
        out.push('\n');
    };
    match &mesh.sections[region.section as usize] {
        Section::Solid | Section::Axisymmetric => keyword(out, "*SOLID SECTION", &[]),
        Section::PlaneStress { thickness: size } | Section::PlaneStrain { thickness: size } | Section::Truss { area: size } => {
            keyword(out, "*SOLID SECTION", &[]);
            writeln!(out, "{}", line(&[*size])).expect(text);
        }
        Section::Shell { thickness, offset } => {
            let offset = if *offset == 0.0 { Vec::new() } else { vec![format!("OFFSET={}", short(*offset))] };
            keyword(out, "*SHELL SECTION", &offset);
            writeln!(out, "{}", line(&[*thickness])).expect(text);
        }
        Section::Beam { profile: of_beam, direction, offset } => {
            let (name, sizes, [x, y]) = profile(solver, region, of_beam, *offset)?;
            let mut more = vec![format!("SECTION={}", name)];
            if [x, y] != [0.0; 2] {
                more.extend([format!("OFFSET1={}", short(x)), format!("OFFSET2={}", short(y))]);
            }
            keyword(out, "*BEAM SECTION", &more);
            if name == "ARBITRARY" {
                // The count and the first wall, and then a line for each other one
                writeln!(out, "{},{}", sizes[0] as usize, line(&sizes[1..6])).expect(text);
                sizes[6..].chunks(3).for_each(|wall| writeln!(out, "{}", line(wall)).expect(text));
            } else {
                writeln!(out, "{}", line(&sizes)).expect(text);
            }
            writeln!(out, "{}", line(direction)).expect(text);
        }
    }
    Ok(())
}
