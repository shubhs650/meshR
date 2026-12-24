//! Says what a model holds, in words by which a user can select it

use geom_api::vector::Vector;
use geom_api::{BodyKind, Geometry};
use geom_shape::{Basic, Curve, Surface};

use crate::Prepared;
use crate::select::{Kind, body, edge, face, name_of, place_of, vertex};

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
    let place = match kind {
        Kind::Vertex => all.vertices[vertex(number)].point,
        _ => place_of(model, kind, number),
    };
    format!("{} \"{}\": {}, at {}", subject, name, text, at(place))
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
        let volume: f64 = all.bodies.ids().filter(|&body| all.bodies[body].kind == BodyKind::Solid).map(|body| model.volume(body).value).sum();
        lines.push(format!("volume {:?} {}^3", volume, unit));
    }
    let area: f64 = all.faces.ids().map(|face| model.area(face).value).sum();
    let gap = all.faces.ids().map(|face| model.gap_of_face(face).0).fold(0.0, f64::max);
    lines.push(format!("area {:?} {}^2", area, unit));
    lines.push(format!("within {} and {}", at(low), at(high)));
    lines.push(format!("edges are up to {:.1e} {} away from their faces", gap, unit));
    for group in prepared.work.groups() {
        let members: Vec<String> = group.members.iter().map(|member| member.to_string()).collect();
        lines.push(format!("group {}: {}", group.name, members.join(", ")));
    }
    lines.join("\n")
}
