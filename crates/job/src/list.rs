//! Says what a model holds, in words by which a user can select it

use std::collections::BTreeMap;

use fault::Fault;
use geom_api::vector::{Vector, distance};
use geom_api::{BodyKind, Geometry};
use geom_shape::{Basic, Curve, Surface};
use pipeline::Request;
use section::Section;
use survey::Wishes;

use crate::select::{Kind, body, edge, face, name_of, place_of, vertex};
use crate::{Job, Prepared, give_sections};

fn at(point: Vector) -> String {
    // Rounding leaves no zero with a sign.
    let [x, y, z] = point.map(|x| if x.abs() < 5e-7 { 0.0 } else { x });
    format!("{:.6} {:.6} {:.6}", x, y, z)
}

/// The kind of a surface with its measures
fn surface(shape: &Surface) -> String {
    use geom_shape::Kind;
    match shape {
        Surface::Basic(Basic { place, kind }) => match kind {
            Kind::Plane => format!("plane with normal {}", at(place.z)),
            Kind::Cylinder { radius } => format!("cylinder of radius {:.6} around {} along {}", radius, at(place.origin), at(place.z)),
            Kind::Cone { slope, .. } => format!("cone of {:.4} degrees around {} along {}", slope.atan().abs().to_degrees(), at(place.origin), at(place.z)),
            Kind::Sphere { radius } => format!("sphere of radius {:.6} around {}", radius, at(place.origin)),
            Kind::Torus { major, minor } => format!("torus of radii {:.6} and {:.6} around {} along {}", major, minor, at(place.origin), at(place.z)),
        },
        Surface::Fan(_) => String::from("cone"),
        Surface::Turned(_) => String::from("turned surface"),
        Surface::Swept(_) => String::from("swept surface"),
        Surface::Free(_) => String::from("free surface"),
        Surface::Raised(raised) => format!("{:.6} beside: {}", raised.by(), surface(raised.base())),
    }
}

fn curve(curve: &Curve) -> String {
    match curve {
        Curve::Line { .. } => String::from("line"),
        Curve::Ellipse { place, radii: [a, b] } if a == b => format!("circle of radius {:.6} around {}", a, at(place.origin)),
        Curve::Ellipse { radii: [a, b], .. } => format!("ellipse of radii {:.6} and {:.6}", a, b),
        Curve::Hyperbola { .. } => String::from("hyperbola"),
        Curve::Parabola { .. } => String::from("parabola"),
        Curve::Spline(_) => String::from("free curve"),
        Curve::Chain(_) => String::from("chain of curves"),
        Curve::Crossing(_) => String::from("curve where two surfaces meet"),
        Curve::Straight(_) | Curve::Onto(_) => String::from("curve on a surface"),
    }
}

/// A line for one entity: number, name, shape, size, and a point on it
pub fn describe(prepared: &Prepared, kind: Kind, number: u32) -> String {
    let model = prepared.model();
    let (all, unit) = (model.topology(), &prepared.unit);
    let name = name_of(model, kind, number);
    let subject = kind.subject(number);
    let text = match kind {
        Kind::Body => {
            let own = &all.bodies[body(number)];
            let faces: usize = own.shells.iter().map(|&shell| all.shells[shell].faces.len()).sum();
            match own.kind {
                BodyKind::Solid => format!("solid with {} faces, volume {:.9e} {}^3", faces, model.volume(body(number)).value, unit),
                BodyKind::Sheet => format!("sheet with {} faces", faces),
                BodyKind::Wire => String::from("wire"),
            }
        }
        Kind::Face => format!("{}, area {:.6e} {}^2", surface(&model.shape(face(number)).surface), model.area(face(number)).value, unit),
        Kind::Edge => format!("{}, length {:.6e} {}", curve(model.path(edge(number)).curve()), model.length(edge(number)).value, unit),
        Kind::Vertex => String::from("point"),
    };
    let own = match kind {
        Kind::Face => prepared.work.section_of_face(number as usize),
        Kind::Edge => prepared.work.section_of_edge(number as usize),
        _ => None,
    };
    let text = own.map_or(text.clone(), |section| {
        let direction = if let Section::Beam { direction, .. } = section { format!(" along {}", at(*direction)) } else { String::new() };
        format!("{}, {}{}", text, words(section), direction)
    });
    let place = match kind {
        Kind::Vertex => all.vertices[vertex(number)].point,
        _ => place_of(model, kind, number),
    };
    format!("{} \"{}\": {}, at {}", subject, name, text, at(place))
}

/// A number without what rounding left in its last digits
fn short(value: f64) -> f64 {
    format!("{:.8e}", value).parse().unwrap_or(value)
}

/// A section in the words of a job file, but without the direction of a beam
pub fn words(section: &Section) -> String {
    match section {
        Section::Solid => String::from("solid"),
        Section::Shell { thickness, offset } if short(*offset) == 0.0 => format!("shell {}", short(*thickness)),
        Section::Shell { thickness, offset } => format!("shell {} offset {}", short(*thickness), short(*offset)),
        Section::PlaneStress { thickness } => format!("plane-stress {}", short(*thickness)),
        Section::PlaneStrain { thickness } => format!("plane-strain {}", short(*thickness)),
        Section::Axisymmetric => String::from("axisymmetric"),
        Section::Truss { area } => format!("truss {}", short(*area)),
        Section::Beam { profile, offset, .. } => {
            let sizes: Vec<String> = profile.sizes().into_iter().map(|size| short(size).to_string()).collect();
            let aside = if *offset == [0.0; 2] { String::new() } else { format!(" offset {} {}", short(offset[0]), short(offset[1])) };
            format!("beam {} {}{}", profile.name(), sizes.join(" "), aside)
        }
    }
}

/// A line for each section and material that faces or edges will have in the mesh, with how much of the model has them
pub fn sections(job: &Job, prepared: &Prepared) -> Result<Vec<String>, Fault> {
    let model = prepared.model();
    let mut request = Request::with(Wishes::new(1.0));
    give_sections(job, prepared, &mut request)?;
    let name = |material: u32| request.materials.get(material as usize).map_or(String::new(), |name| format!(", material {}", name));
    // How many, and their area or length
    let mut found: BTreeMap<(String, String), (usize, f64, bool)> = BTreeMap::new();
    let mut add = |section: &Section, material: u32, size: f64, is_face: bool| {
        let own = found.entry((words(section), name(material))).or_insert((0, 0.0, is_face));
        (own.0, own.1) = (own.0 + 1, own.1 + size);
    };
    request.faces.iter().for_each(|(face, section, material)| add(section, *material, model.area(*face).value, true));
    request.edges.iter().for_each(|(edge, section, material)| add(section, *material, model.length(*edge).value, false));
    let unit = &prepared.unit;
    Ok(found.into_iter().map(|((section, material), (count, size, is_face))| {
        let (what, power) = if is_face { ("faces, area", "^2") } else { ("edges, length", "") };
        format!("section {}: {} {} {:.6e} {}{}{}", section, count, what, size, unit, power, material)
    }).collect())
}

/// Counts, volume, area and box of the whole model
pub fn summary(prepared: &Prepared) -> String {
    let (model, unit) = (prepared.model(), &prepared.unit);
    let all = model.topology();
    let [low, high] = model.bounds();
    let mut lines = vec![format!(
        "model: {} bodies, {} faces, {} edges, {} vertices, unit {}", all.bodies.len(), all.faces.len(), all.edges.len(), all.vertices.len(), unit
    )];
    if prepared.work.open().is_empty() {
        lines.push(format!("volume {:?} {}^3", prepared.work.volume(), unit));
    }
    let area: f64 = all.faces.ids().map(|face| model.area(face).value).fold(0.0, |sum, area| sum + area);
    let gap = all.faces.ids().map(|face| model.gap_of_face(face).0).fold(0.0, f64::max);
    lines.push(format!("area {:?} {}^2", area, unit));
    lines.push(format!("within {} and {}", at(low), at(high)));
    lines.push(format!("edges are up to {:.1e} {} away from their faces", gap, unit));
    let gap = all.edges.ids().map(|edge| model.gap_of_edge(edge)).fold(0.0, f64::max);
    if gap > 1e-9 * distance(low, high) {
        lines.push(format!("vertices are up to {:.1e} {} away from their edges", gap, unit));
    }
    for group in prepared.work.groups() {
        let members: Vec<String> = group.members.iter().map(|member| member.to_string()).collect();
        lines.push(format!("group {}: {}", group.name, members.join(", ")));
    }
    lines.join("\n")
}
