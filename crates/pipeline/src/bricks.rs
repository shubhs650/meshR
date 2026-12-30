//! Hexahedra and wedges in solids

use arena::Id;
use fault::{Fault, Subject};
use geom_api::{Body, BodyKind, Geometry, View, located};
use high_order::{Given, Outcome};
use mesh_core::{Frame, Mesh};
use mesh_hex::{Lack, Options, Steps, Sweep, Swept};
use mesh_tet::TOO_MANY;
use size_field::Sizes;
use skin::{Middles, Skin};

use crate::{Filling, Order, Request};

/// What a plan says of one body
pub struct Way {
    pub body: Id<Body>,
    /// How it will be meshed and how badly that shapes its elements, as `strain` says, or why it can't be
    pub what: Result<(String, f64), Fault>,
}

/// How each solid that is to have hexahedra would be swept, or what is in the way
pub fn ways(geometry: &dyn Geometry, request: &Request) -> Vec<Way> {
    let all = geometry.topology();
    let is_hexes = |body: Id<Body>| ![Filling::Tets, Filling::Mostly].contains(&request.filling_of(body));
    let bodies: Vec<Id<Body>> = all.bodies.ids().filter(|&body| all.bodies[body].kind == BodyKind::Solid && is_hexes(body)).collect();
    crew::map(bodies.len(), &|number| {
        let body = bodies[number];
        let what = mesh_hex::sweep(geometry, body, request.wishes.size, Steps::Any).map(|sweep| {
            let [from, to] = sweep.caps[0];
            let more = if sweep.caps.len() > 1 { format!(" and {} more", sweep.caps.len() - 1) } else { String::new() };
            let around = if sweep.is_wrapped { ", with a layer all around it" } else { "" };
            let steps = if sweep.walls.is_empty() { "" } else { ", past sides with steps at different heights" };
            let how = format!(
                "{} is swept from face {} {}{} to face {} {}{}{}{}", all.bodies[body].name, from.number(), all.faces[from].name, more, to.number(), all.faces[to].name, more, around, steps
            );
            (how, sweep.strain)
        });
        Way { body, what }
    })
}

/// Why a solid can't be swept, or how badly its elements would be shaped, if they have about some size: up to 1 is good enough
pub fn strain(geometry: &dyn Geometry, body: Id<Body>, size: f64, steps: Steps) -> Result<f64, Fault> {
    mesh_hex::sweep(geometry, body, size, steps).map(|sweep| sweep.strain).map_err(|fault| located(geometry, fault))
}

/// Whether all solids that can be swept can be meshed together: two of them may want the corners of the face between them at different vertices.
pub fn fits_together(geometry: &dyn Geometry, size: f64) -> bool {
    let topology = geometry.topology();
    let solids = topology.bodies.ids().filter(|&body| topology.bodies[body].kind == BodyKind::Solid);
    let sweeps: Vec<Sweep> = solids.filter_map(|body| mesh_hex::sweep(geometry, body, size, Steps::Any).ok()).collect();
    mesh_hex::fit_together(geometry, &sweeps).is_ok()
}

/// What a solid lacks that can't be swept without it: one for each way to sweep it that lacks nothing else as far as it is known, the most hopeful one first
pub fn lacking(geometry: &dyn Geometry, body: Id<Body>) -> Vec<Lack> {
    mesh_hex::missing(geometry, body)
}

pub(crate) fn options(request: &Request, has_wedges: bool) -> Options {
    Options { through: request.wishes.through.ceil().max(1.0) as usize, has_wedges, is_second_order: request.order == Order::Second }
}

/// Hexahedra and wedges in all bodies of a view
pub(crate) fn fill(view: &View, sizes: &dyn Sizes, frame: Frame, request: &Request, has_wedges: bool, sweeps: &[Sweep], triangles: &[f64]) -> Result<(Mesh, Option<Outcome>), Fault> {
    let bend = |skin: &Skin, truth: &Middles| high_order::thin_middles(skin, truth, request.give);
    let Swept { mesh, given, evenness, .. } = mesh_hex::mesh(view, sizes, frame, sweeps, options(request, has_wedges), triangles, &bend)?;
    if mesh.element_count() > request.limit {
        let detail = format!("the mesh has {} elements, and the limit is {}", mesh.element_count(), request.limit);
        return Err(Fault::new(TOO_MANY, Subject::Request, detail));
    }
    let given = given.into_iter().map(|(node, distance, at)| Given { node, distance, at }).collect();
    Ok((mesh, (request.order == Order::Second).then_some(Outcome { moves: 0, given, evenness })))
}
