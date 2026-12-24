//! The same model elsewhere, in another size, and with everything in another order

use geom_api::vector::{Vector, scale};
use geom_model::{Draft, Model};
use geom_shape::{Basic, Curve, Kind, Path, Place, Surface};

/// How far a spline may be from the crossing of two surfaces
const NEAR: f64 = 1e-7;

/// 0 to `count - 1` in some order
fn mixed(count: usize, seed: &mut u64) -> Vec<usize> {
    let mut order: Vec<usize> = (0..count).collect();
    for k in (1..count).rev() {
        *seed = seed.wrapping_mul(0x5851_F42D_4C95_7F2D).wrapping_add(0x1405_7B7E_F767_814F);
        order.swap(k, (*seed >> 33) as usize % (k + 1));
    }
    order
}

/// Puts what is at `order[k]` at k, and gives the new place of each.
fn reorder<T: Clone>(all: &mut Vec<T>, order: &[usize]) -> Vec<usize> {
    *all = order.iter().map(|&k| all[k].clone()).collect();
    let mut places = vec![0; order.len()];
    order.iter().enumerate().for_each(|(new, &old)| places[old] = new);
    places
}

/// Everything `size` times as large, and then moved to `place`. All entities have another number, and loops start elsewhere. Works for models whose
/// surfaces are planes, cylinders, cones, balls and tori.
pub fn changed(model: &Model, place: &Place, size: f64, seed: u64) -> Model {
    let mut draft: Draft = model.draft();
    let point = |at: Vector| place.point(scale(at, size));
    let axes = |own: &Place| Place { origin: point(own.origin), x: place.direction(own.x), y: place.direction(own.y), z: place.direction(own.z) };
    for vertex in &mut draft.vertices {
        vertex.point = point(vertex.point);
        vertex.from.clear();
    }
    for edge in &mut draft.edges {
        // A curve where two surfaces cross can't be moved, but a spline near it can.
        let path = match edge.path.curve() {
            Curve::Crossing(_) => edge.path.spline(NEAR).expect("a spline near a crossing"),
            _ => edge.path.clone(),
        };
        edge.path = path;
        let range = edge.path.range();
        edge.path = Path::new(edge.path.curve().moved(place, size), [range.low, range.high], range.period.is_some());
        edge.off *= size;
        edge.from.clear();
        edge.length = None;
    }
    for face in &mut draft.faces {
        let Surface::Basic(own) = &face.surface else { panic!("{} has another surface", face.name) };
        let kind = match own.kind {
            Kind::Plane => Kind::Plane,
            Kind::Cylinder { radius } => Kind::Cylinder { radius: size * radius },
            Kind::Cone { radius, slope } => Kind::Cone { radius: size * radius, slope },
            Kind::Sphere { radius } => Kind::Sphere { radius: size * radius },
            Kind::Torus { major, minor } => Kind::Torus { major: size * major, minor: size * minor },
        };
        face.surface = Surface::Basic(Basic { place: axes(&own.place), kind });
        face.from.clear();
        face.known = None;
    }
    draft.centre = None;
    draft.uncertainty *= size;
    draft.tolerance *= size;

    let mut seed = seed;
    let vertices = { let order = mixed(draft.vertices.len(), &mut seed); reorder(&mut draft.vertices, &order) };
    let edges = { let order = mixed(draft.edges.len(), &mut seed); reorder(&mut draft.edges, &order) };
    let faces = { let order = mixed(draft.faces.len(), &mut seed); reorder(&mut draft.faces, &order) };
    let bodies = mixed(draft.bodies.len(), &mut seed);
    reorder(&mut draft.bodies, &bodies);
    for edge in &mut draft.edges {
        edge.ends = edge.ends.map(|vertex| vertices[vertex]);
    }
    for face in &mut draft.faces {
        for ring in &mut face.loops {
            ring.iter_mut().for_each(|step| step.0 = edges[step.0]);
            let start = mixed(ring.len(), &mut seed)[0];
            ring.rotate_left(start);
        }
        let loops = mixed(face.loops.len(), &mut seed);
        reorder(&mut face.loops, &loops);
        face.inner.iter_mut().for_each(|vertex| *vertex = vertices[*vertex]);
    }
    for body in &mut draft.bodies {
        body.from.clear();
        body.edges.iter_mut().for_each(|edge| *edge = edges[*edge]);
        for shell in &mut body.shells {
            shell.iter_mut().for_each(|side| side.0 = faces[side.0]);
            let order = mixed(shell.len(), &mut seed);
            reorder(shell, &order);
        }
    }
    let finished = draft.finish().unwrap_or_else(|fault| panic!("the changed model can't be finished: {}", fault));
    assert!(finished.open.is_empty(), "the changed model is open: {}", finished.open[0]);
    finished.model
}
