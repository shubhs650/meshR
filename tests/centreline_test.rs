//! crates: section arena fault geom_api geom_shape geom_model virtual_topo prep idealise model_samples
//! build: release
//! Straight members become lines with the right profiles, which meet where they should, and others are refused.

use arena::Id;
use fault::Subject;
use geom_api::vector::{Vector, add, cross, distance, dot, length, scale, sub};
use geom_api::{BodyKind, Geometry};
use geom_model::Model;
use idealise::{Limits, beams};
use geom_shape::{Basic, Surface};
use model_samples::{Expected, FrameSample, frames, other_solids, plane, reversed};
use prep::Work;
use section::{Profile, Section};

/// Points that say how a profile lies in space, apart from the middle of its area
fn marks(profile: &Profile, axis: Vector, along: Vector) -> Vec<Vector> {
    let up = cross(along, axis);
    let flat: Vec<[f64; 2]> = match profile {
        Profile::Circle { .. } | Profile::Pipe { .. } => Vec::new(),
        Profile::Rectangle { width, height } | Profile::Box { width, height, .. } => {
            [[1.0, 1.0], [-1.0, 1.0], [-1.0, -1.0], [1.0, -1.0]].map(|[x, y]| [x * width / 2.0, y * height / 2.0]).to_vec()
        }
        Profile::I { height, widths: [low, high], .. } => {
            let y = -profile.middle()[1];
            [[-low, y], [*low, y], [-high, y + height], [*high, y + height]].map(|[x, y]| [x / 2.0, y]).to_vec()
        }
        Profile::Path { points, .. } => points.clone(),
    };
    flat.into_iter().map(|[x, y]| add(scale(axis, x), scale(up, y))).collect()
}

/// The numbers of a profile that don't depend on its axes
fn thicknesses(profile: &Profile) -> Vec<f64> {
    match profile {
        Profile::I { flanges, web, .. } => vec![flanges[0], flanges[1], *web],
        Profile::Path { walls, .. } => walls.clone(),
        Profile::Circle { .. } | Profile::Pipe { .. } => profile.sizes(),
        Profile::Rectangle { .. } => Vec::new(),
        Profile::Box { wall, .. } => vec![*wall],
    }
}

fn check_member(what: &str, work: &Work, body: usize, wanted: &Expected) {
    let model = work.model();
    let all = model.topology();
    let wire = &all.bodies[Id::new(body)];
    assert_eq!(wire.kind, BodyKind::Wire, "{}", what);
    let mut points: Vec<Vector> = Vec::new();
    for &edge in &wire.edges {
        let ends = all.edges[edge].ends.expect("a line has two ends").map(|end| all.vertices[end].point);
        if let Some(&last) = points.last() {
            assert_eq!(last, ends[0], "{}: its lines follow each other", what);
        } else {
            points.push(ends[0]);
        }
        points.push(ends[1]);
    }
    let along = sub(points[points.len() - 1], points[0]);
    let along = scale(along, 1.0 / length(along));
    if dot(along, sub(wanted.points[wanted.points.len() - 1], wanted.points[0])) < 0.0 {
        points.reverse();
    }
    let is_same = points.len() == wanted.points.len() && points.iter().zip(&wanted.points).all(|(&a, &b)| distance(a, b) < 1e-9);
    assert!(is_same, "{}: it goes through {:?} in place of {:?}", what, points, wanted.points);
    let own = scale(sub(wanted.points[wanted.points.len() - 1], wanted.points[0]), 1.0);
    let own = scale(own, 1.0 / length(own));
    for &edge in &wire.edges {
        let Some(Section::Beam { profile, direction, offset }) = work.section_of_edge(edge.index()) else { panic!("{}: no profile", what) };
        assert_eq!(profile.name(), wanted.profile.name(), "{}", what);
        if let Profile::Rectangle { width, height } | Profile::Box { width, height, .. } = profile {
            assert!(*width <= *height * (1.0 + 1e-9), "{}: the first axis is along the longer side", what);
        }
        assert!((length(*direction) - 1.0).abs() < 1e-9 && dot(*direction, along).abs() < 1e-9, "{}: its axis is {:?}", what, direction);
        let (found, truth) = (marks(profile, *direction, along), marks(&wanted.profile, wanted.axis, own));
        let is_same = found.len() == truth.len() && found.iter().all(|&a| truth.iter().any(|&b| distance(a, b) < 1e-9));
        assert!(is_same, "{}: its section lies at {:?} in place of {:?}", what, found, truth);
        let is_same = |a: &[f64], b: &[f64]| a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-9);
        let (found, truth) = (thicknesses(profile), thicknesses(&wanted.profile));
        let turned: Vec<f64> = if let Profile::I { .. } = profile { vec![truth[1], truth[0], truth[2]] } else { truth.iter().rev().copied().collect() };
        assert!(is_same(&found, &truth) || !matches!(profile, Profile::Pipe { .. }) && is_same(&found, &turned), "{}: {:?} in place of {:?}", what, found, truth);
        let moved = add(scale(*direction, offset[0]), scale(cross(along, *direction), offset[1]));
        assert!(distance(moved, wanted.offset) < 1e-9, "{}: its middle is {:?} from its line in place of {:?}", what, moved, wanted.offset);
    }
}

/// The same solids, whose flat faces have their normals the other way
fn turned_over(model: &Model) -> Model {
    let mut draft = model.draft();
    let is_flat: Vec<bool> = draft.faces.iter().map(|face| matches!(&face.surface, Surface::Basic(Basic { kind: geom_shape::Kind::Plane, .. }))).collect();
    for face in draft.faces.iter_mut() {
        if let Surface::Basic(Basic { place, kind: geom_shape::Kind::Plane }) = &face.surface {
            face.surface = plane(place.origin, scale(place.z, -1.0));
            face.loops.iter_mut().for_each(|ring| *ring = reversed(ring));
            face.known = None;
        }
    }
    draft.bodies.iter_mut().flat_map(|body| body.shells.iter_mut().flatten()).for_each(|side| side.1 = side.1 != is_flat[side.0]);
    draft.finish().unwrap_or_else(|fault| panic!("turned over: {}", fault)).model
}

fn check(sample: &FrameSample, model: &Model) {
    let name = sample.name;
    let mut work = Work::new(model.clone(), Vec::new());
    let bodies: Vec<usize> = (0..sample.members.len()).collect();
    let before = (model_samples::counts(work.model()), model_samples::volume(work.model()));
    let change = beams(&mut work, &bodies, &Limits::default()).unwrap_or_else(|fault| panic!("{}: {}", name, fault)).clone();
    for (body, wanted) in sample.members.iter().enumerate() {
        check_member(&format!("{}, member {}", name, body), &work, body, wanted);
    }
    // Members share the points where they meet, and there are no others.
    let mut points: Vec<Vector> = Vec::new();
    for &point in sample.members.iter().flat_map(|member| &member.points) {
        if !points.iter().any(|&other| distance(point, other) < 1e-9) {
            points.push(point);
        }
    }
    assert_eq!(work.model().topology().vertices.len(), points.len(), "{}: points", name);
    assert!((change.volume[0] - before.1).abs() < 1e-12 && (change.volume[1] - before.1).abs() < 0.1 * before.1, "{}: {}", name, change);
    // No line moved further than its end, and none of these ends moved by more than the depth of the largest section and a half.
    let aside = sample.members.iter().map(|member| length(member.offset)).fold(0.0, f64::max);
    assert!(change.deviation.distance >= aside - 1e-12 && change.deviation.distance < 0.45, "{}: {}", name, change);
    let faces = work.model().topology().faces.len();
    assert_eq!(faces, 0, "{}", name);
    assert!(work.undo());
    assert_eq!((model_samples::counts(work.model()), model_samples::volume(work.model())), before, "{}: one step back", name);
}

/// What is around a member goes to its lines, and what is at an end to the point there. A body that isn't named stays as it is.
fn groups() {
    let sample = frames().into_iter().find(|sample| sample.name == "purlin").expect("it is there");
    let mut work = Work::new(sample.model.clone(), Vec::new());
    let model = sample.model;
    let all = model.topology();
    // The first rafter goes from x = -1 to 1 at y = 0 and z = 0.
    let of_edge = |edge: Id<geom_api::Edge>| {
        let range = model.edge_range(edge);
        [range.low, range.high].map(|t| model.on_edge(edge, t).point)
    };
    let own: Vec<Id<geom_api::Face>> = all.bodies[Id::new(0)].shells.iter().flat_map(|&shell| &all.shells[shell].faces).map(|side| side.face).collect();
    let points = |face: Id<geom_api::Face>| -> Vec<Vector> { all.faces[face].loops.iter().flat_map(|ring| &ring.edges).flat_map(|step| of_edge(step.edge)).collect() };
    let mut put = |name: &str, members: Vec<Subject>| {
        assert!(!members.is_empty(), "{}", name);
        work.add_to_group(name, &members).unwrap_or_else(|fault| panic!("{}: {}", name, fault));
    };
    let at = |x: f64| own.iter().filter(|&&face| points(face).iter().all(|point| (point[0] - x).abs() < 1e-9)).map(|face| Subject::Face(face.number())).collect::<Vec<Subject>>();
    put("START", at(-1.0));
    put("END", at(1.0));
    let along: Vec<Id<geom_api::Face>> = own.iter().copied().filter(|&face| (model.on_face(face, [0.0; 2]).normal[0]).abs() < 0.5).collect();
    put("SIDE", vec![Subject::Face(along[0].number())]);
    let edges: Vec<Id<geom_api::Edge>> = own.iter().flat_map(|&face| &all.faces[face].loops).flat_map(|ring| &ring.edges).map(|step| step.edge).collect();
    let long = *edges.iter().find(|&&edge| of_edge(edge)[0][0] != of_edge(edge)[1][0]).expect("there is one");
    let short = *edges.iter().find(|&&edge| of_edge(edge).iter().all(|point| (point[0] - 1.0).abs() < 1e-9)).expect("there is one");
    put("ALONG", vec![Subject::Edge(long.number())]);
    put("ACROSS", vec![Subject::Edge(short.number())]);
    let corner = all.vertices.ids().find(|&vertex| all.vertices[vertex].point[0] == -1.0 && all.vertices[vertex].point[1].abs() < 0.1).expect("there is one");
    put("CORNER", vec![Subject::Vertex(corner.number())]);
    put("BODY", vec![Subject::Body(0)]);
    // The second rafter stays a solid.
    beams(&mut work, &[0, 2, 3], &Limits::default()).unwrap_or_else(|fault| panic!("{}", fault));
    let all = work.model().topology();
    let bodies: Vec<BodyKind> = all.bodies.ids().map(|body| all.bodies[body].kind).collect();
    assert_eq!(bodies, [BodyKind::Solid, BodyKind::Wire, BodyKind::Wire, BodyKind::Wire]);
    let members = |name: &str| work.groups().iter().find(|group| group.name == name).expect("it is kept").members.clone();
    let vertex = |x: f64| all.vertices.ids().find(|&vertex| distance(all.vertices[vertex].point, [x, 0.0, 0.0]) < 1e-9).map(|vertex| Subject::Vertex(vertex.number())).expect("a point");
    for (name, x) in [("START", -1.0), ("END", 1.0), ("ACROSS", 1.0), ("CORNER", -1.0)] {
        assert_eq!(members(name), [vertex(x)], "{}", name);
    }
    let lines: Vec<Subject> = all.bodies[Id::new(1)].edges.iter().map(|edge| Subject::Edge(edge.number())).collect();
    assert_eq!(lines.len(), 2);
    assert_eq!((members("SIDE"), members("ALONG"), members("BODY")), (lines.clone(), lines, vec![Subject::Body(1)]));
}

fn main() {
    groups();
    let samples = frames();
    for sample in &samples {
        check(sample, &sample.model);
        check(sample, &turned_over(&sample.model));
    }
    let refused = other_solids();
    for (name, model, reason) in &refused {
        let bodies: Vec<usize> = (0..model.topology().bodies.len()).collect();
        let mut work = Work::new(Model::clone(model), Vec::new());
        match beams(&mut work, &bodies, &Limits::default()) {
            Ok(change) => panic!("{}: it became a frame: {}", name, change),
            Err(fault) => {
                assert_eq!(fault.reason.0, *reason, "{}: {}", name, fault);
                assert!(!matches!(fault.subject, Subject::Request), "{}: {}", name, fault);
                println!("  {}: {}", name, fault);
            }
        }
    }
    let members: usize = samples.iter().map(|sample| sample.members.len()).sum();
    println!("centrelines: ok, {} members of {} frames, and {} others", members, samples.len(), refused.len());
}
