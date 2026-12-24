//! What fills each solid

use std::collections::BTreeMap;
use std::fmt;

use arena::Id;
use fault::{Fault, Subject};
use geom_api::{Body, BodyKind, Geometry};
use mesh_tet::TOO_MANY;
use pipeline::{Filling, Order, Request, plan, strain, ways};

/// What fills one solid
#[derive(Clone, Debug, PartialEq)]
pub struct Filled {
    pub body: Id<Body>,
    pub name: String,
    pub filling: Filling,
    pub why: String,
}

impl fmt::Display for Filled {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let what = if self.filling == Filling::Tets { "tetrahedra" } else { "hexahedra, and wedges where they don't fit" };
        write!(f, "body {} {}: {}, since {}", self.body.number(), self.name, what, self.why)
    }
}

/// The solids to which an entity belongs
fn owners(geometry: &dyn Geometry, subject: &Subject) -> Vec<Id<Body>> {
    let all = geometry.topology();
    let faces = |body: Id<Body>| all.bodies[body].shells.iter().flat_map(|&shell| &all.shells[shell].faces).map(|side| side.face);
    let edges = |body: Id<Body>| faces(body).flat_map(|face| &all.faces[face].loops).flat_map(|ring| &ring.edges).map(|step| step.edge);
    all.bodies.ids().filter(|&body| match *subject {
        Subject::Body(number) => body.number() == number,
        Subject::Face(number) => faces(body).any(|face| face.number() == number),
        Subject::Edge(number) => edges(body).any(|edge| edge.number() == number),
        Subject::Vertex(number) => edges(body).any(|edge| all.edges[edge].ends.iter().flatten().any(|vertex| vertex.number() == number)),
        _ => false,
    }).collect()
}

/// Gives tetrahedra to bodies that were to have hexahedra, and in second order to all that would share a face with those then. `request` follows.
fn lower(geometry: &dyn Geometry, request: &mut Request, filled: &mut [Filled], bodies: &[Id<Body>], why: &str) {
    for own in filled.iter_mut().filter(|own| bodies.contains(&own.body) && own.filling != Filling::Tets) {
        (own.filling, own.why) = (Filling::Tets, String::from(why));
    }
    let all = geometry.topology();
    let mut sides: BTreeMap<u32, Vec<Id<Body>>> = BTreeMap::new();
    for body in all.bodies.ids().filter(|&body| all.bodies[body].kind == BodyKind::Solid) {
        all.bodies[body].shells.iter().flat_map(|&shell| &all.shells[shell].faces).for_each(|side| sides.entry(side.face.number()).or_default().push(body));
    }
    loop {
        give(request, filled);
        if request.order == Order::First {
            return;
        }
        let more = sides.values().filter(|both| both.len() == 2 && both[0] != both[1]).flat_map(|both| [[both[0], both[1]], [both[1], both[0]]]).find_map(|[one, other]| {
            let place = filled.iter().position(|own| own.body == one && own.filling != Filling::Tets)?;
            (request.filling_of(other) == Filling::Tets).then_some((place, other))
        });
        let Some((place, other)) = more else { return };
        let name = &all.bodies[other].name;
        filled[place].why = format!("it shares a face with {}, which has them, and no element with nodes on its sides joins them to hexahedra. `tie` would", name);
        filled[place].filling = Filling::Tets;
    }
}

/// The request's own words on these bodies, in place of earlier ones
fn give(request: &mut Request, filled: &[Filled]) {
    request.fillings.retain(|own| !filled.iter().any(|other| other.body == own.0));
    request.fillings.extend(filled.iter().map(|own| (own.body, own.filling)));
}

/// Chooses what fills the solids for which the request has nothing of its own, and puts it there.
pub fn fill(geometry: &dyn Geometry, request: &mut Request) -> Result<Vec<Filled>, Fault> {
    let all = geometry.topology();
    let own: Vec<Id<Body>> = request.fillings.iter().map(|own| own.0).collect();
    let hopeful = Request { filling: Filling::HexesAndWedges, fillings: own.iter().map(|&body| (body, Filling::Tets)).collect(), ..request.clone() };
    let mut filled: Vec<Filled> = ways(geometry, &hopeful).into_iter().map(|way| {
        let (filling, why) = match way.what.and_then(|what| Ok((what, strain(geometry, way.body, request.wishes.size)?))) {
            Ok((what, strain)) if strain <= 1.0 => (Filling::HexesAndWedges, what),
            Ok((_, strain)) => (Filling::Tets, format!("the elements of a sweep would lean too much, {:.1} times as far as they may", strain)),
            Err(fault) => (Filling::Tets, format!("it can't be swept: {}", fault)),
        };
        Filled { body: way.body, name: all.bodies[way.body].name.clone(), filling, why }
    }).collect();
    lower(geometry, request, &mut filled, &[], "");
    while filled.iter().any(|own| own.filling != Filling::Tets) {
        match plan(geometry, request) {
            Ok(_) => break,
            Err(fault) if fault.reason == TOO_MANY => return Err(fault),
            Err(fault) => {
                fill_otherwise(geometry, request, &mut filled, Some(&fault.subject), &fault.to_string());
            }
        }
    }
    Ok(filled)
}

/// Gives tetrahedra to the bodies that `subject` is about, or to all if it is about none that has hexahedra by our choice. Without any left it returns false.
pub fn fill_otherwise(geometry: &dyn Geometry, request: &mut Request, filled: &mut Vec<Filled>, subject: Option<&Subject>, fault: &str) -> bool {
    let chosen: Vec<Id<Body>> = filled.iter().filter(|own| own.filling != Filling::Tets).map(|own| own.body).collect();
    if chosen.is_empty() {
        return false;
    }
    let named: Vec<Id<Body>> = subject.map_or(Vec::new(), |subject| owners(geometry, subject)).into_iter().filter(|body| chosen.contains(body)).collect();
    let bodies = if named.is_empty() { chosen } else { named };
    lower(geometry, request, filled, &bodies, &format!("hexahedra wouldn't do: {}", fault));
    true
}
