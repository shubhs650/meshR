//! Hexahedra and wedges in solids

use arena::Id;
use fault::{Fault, NOT_SUPPORTED, Subject};
use geom_api::{Body, BodyKind, Geometry, located};
use mesh_hex::{Options, Sweep};
use mesh_tet::TOO_MANY;
use survey::{Survey, Wishes};

use crate::{Clock, Filling, Made, Order, Request, SURELY, closeness, frame, look, too_many};

/// What a plan says of one body
pub struct Way {
    pub body: Id<Body>,
    /// How it will be meshed, or why it can't be
    pub what: Result<String, Fault>,
}

/// How each solid would be swept into elements of about some size, or what is in the way
pub fn ways(geometry: &dyn Geometry, size: f64) -> Vec<Way> {
    let all = geometry.topology();
    all.bodies.ids().filter(|&body| all.bodies[body].kind == BodyKind::Solid).map(|body| {
        let what = mesh_hex::sweep(geometry, body, size).map(|sweep| {
            let [from, to] = sweep.caps[0];
            let more = if sweep.caps.len() > 1 { format!(" and {} more", sweep.caps.len() - 1) } else { String::new() };
            format!(
                "{} is swept from face {} {}{} to face {} {}{}", all.bodies[body].name, from.number(), all.faces[from].name, more, to.number(), all.faces[to].name, more
            )
        });
        Way { body, what }
    }).collect()
}

/// Why a solid can't be swept, or how badly its elements would be shaped, if they have about some size: up to 1 is good enough
pub fn strain(geometry: &dyn Geometry, body: Id<Body>, size: f64) -> Result<f64, Fault> {
    mesh_hex::sweep(geometry, body, size).map(|sweep| sweep.strain).map_err(|fault| located(geometry, fault))
}

fn options(request: &Request) -> Options {
    Options {
        through: request.wishes.through.ceil().max(1.0) as usize, has_wedges: request.filling == Filling::HexesAndWedges,
        is_second_order: request.order == Order::Second,
    }
}

/// The sweeps, the sizes and about how many elements there will be
pub(crate) fn sized<'a>(geometry: &'a dyn Geometry, request: &Request) -> Result<(Vec<Sweep>, Survey<'a>, f64), Fault> {
    let bodies = &geometry.topology().bodies;
    if let Some(body) = bodies.ids().find(|&body| bodies[body].kind != BodyKind::Solid) {
        let detail = String::from("only solids can be meshed with hexahedra, and this body is a sheet or a wire");
        return Err(Fault::new(NOT_SUPPORTED, Subject::Body(body.number()), detail));
    }
    let sweeps = mesh_hex::sweeps(geometry, request.wishes.size)?;
    // Layers have their own number, so walls don't make elements smaller.
    let wishes = Wishes { through: 0.0, layered: mesh_hex::layered(geometry, &sweeps), ..request.wishes.clone() };
    let sizes = look(geometry, &Request { wishes, limit: usize::MAX, ..request.clone() })?;
    let estimate = mesh_hex::estimate(geometry, &sizes, &sweeps, options(request), &sizes.on_faces)?;
    if estimate > SURELY * request.limit as f64 {
        return Err(too_many(estimate, None, request.limit));
    }
    Ok((sweeps, sizes, estimate))
}

/// Sweeps every body of the model. The same model and request give the same mesh.
pub fn mesh_bricks(geometry: &dyn Geometry, request: &Request) -> Result<Made, Fault> {
    let mut clock = Clock::new();
    let (sweeps, sizes, estimate) = sized(geometry, request)?;
    clock.done("sizes");
    let mut mesh = mesh_hex::mesh(geometry, &sizes, frame(geometry, request.order)?, &sweeps, options(request), &sizes.on_faces)?.mesh;
    if mesh.element_count() > request.limit {
        let detail = format!("the mesh has {} elements, and the limit is {}", mesh.element_count(), request.limit);
        return Err(Fault::new(TOO_MANY, Subject::Request, detail));
    }
    clock.done("sweeps");
    request.give_to(&mut mesh);
    let furthest = fit::check(geometry, &mesh, closeness(geometry, &mesh), &[])?;
    clock.done("elements");
    Ok(Made { mesh, estimate, thinnest: sizes.thinnest, curved: None, furthest, filled: None, steps: clock.steps })
}
