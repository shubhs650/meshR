//! What fills each solid

use std::collections::BTreeMap;
use std::fmt;

use arena::Id;
use fault::{Fault, Subject};
use geom_api::vector::{cross, dot, length, sub};
use geom_api::{Body, BodyKind, Geometry};
use mesh_core::{Entity, Mesh, Shape};
use mesh_tet::TOO_MANY;
use pipeline::{Filling, Order, Plan, Request, plan, ways};

/// Where we chose hexahedra in rows, they may be made of so many times the tetrahedra that were expected. Rows that begin at narrow faces stay narrow far into the solid, and then the mesh
/// has several times the elements that tetrahedra alone would have.
const MORE: f64 = 1.5;
/// So many of them do no harm, and in a small mesh the skin alone may ask for more than was expected. Nor do so many hexahedra of a sweep, even if tetrahedra would be fewer.
const FEW: f64 = 5e4;

/// Hexahedra and wedges of our own choice in a sweep that leans a lot stay if no corner of them has a smaller scaled Jacobian than this.
const POOR: f64 = 0.2;

/// What fills one solid
#[derive(Clone, Debug, PartialEq)]
pub struct Filled {
    pub body: Id<Body>,
    pub name: String,
    pub filling: Filling,
    pub why: String,
    /// Its sweep leans so much that the elements have to be measured
    is_doubtful: bool,
    /// It has tetrahedra only because a solid beside it has them
    is_follower: bool,
    /// What it gets if nothing better works. After that comes the refusal.
    last: Filling,
}

impl Filled {
    /// Whether it has tetrahedra only because a solid beside it has them, which says why
    pub fn is_follower(&self) -> bool {
        self.is_follower
    }

    /// Whether it was swept at first, but its elements lean too much for that
    pub fn is_poor(&self) -> bool {
        self.is_doubtful && self.filling != Filling::HexesAndWedges && !self.is_follower
    }

    /// What to try after the present filling, if there is anything left
    fn next(&self, order: Order) -> Option<Filling> {
        match self.filling {
            filling if filling == self.last => None,
            Filling::Hexes | Filling::HexesAndWedges if order == Order::First => Some(Filling::Mostly),
            _ => Some(self.last),
        }
    }
}

impl fmt::Display for Filled {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let what = match self.filling {
            Filling::Tets => "tetrahedra",
            Filling::Mostly => "hexahedra in rows, and other elements where they don't fit",
            _ => "hexahedra, and wedges where they don't fit",
        };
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

/// Gives bodies that were to have hexahedra the next best, and in second order tetrahedra to all that would share a face with those then. `request` follows.
pub fn lower(geometry: &dyn Geometry, request: &mut Request, filled: &mut [Filled], bodies: &[Id<Body>], why: &str) {
    for own in filled.iter_mut().filter(|own| bodies.contains(&own.body)) {
        if let Some(next) = own.next(request.order) {
            (own.filling, own.why) = (next, String::from(why));
        }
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
        let more = sides.values().filter(|both| both.len() == 2).flat_map(|both| [[both[0], both[1]], [both[1], both[0]]]).find_map(|[one, other]| {
            let place = filled.iter().position(|own| own.body == one && own.filling != Filling::Tets)?;
            (request.filling_of(other) == Filling::Tets).then_some((place, other))
        });
        let Some((place, other)) = more else { return };
        let name = &all.bodies[other].name;
        filled[place].why = format!("it shares a face with {}, which has them, and no element with nodes on its sides joins them to hexahedra. `tie` would", name);
        filled[place].filling = Filling::Tets;
        filled[place].is_follower = true;
    }
}

/// Tells the request, in which the last word on a body counts
fn give(request: &mut Request, filled: &[Filled]) {
    request.fillings.extend(filled.iter().map(|own| (own.body, own.filling)));
}

/// Chooses what fills the solids that the request leaves to us, and puts it there: those to be filled mostly with hexahedra, which are swept if that goes, and with `is_auto` all
/// for which it has nothing of its own. The plan of the request as it is then comes back as well, if it has one, since a plan of a large model takes a minute.
pub fn fill(geometry: &dyn Geometry, request: &mut Request, is_auto: bool) -> Result<(Vec<Filled>, Option<Plan>), Fault> {
    let all = geometry.topology();
    let is_free = |body: Id<Body>| is_auto && !request.fillings.iter().any(|own| own.0 == body);
    let is_ours = |body: Id<Body>| is_free(body) || request.filling_of(body) == Filling::Mostly;
    let others = all.bodies.ids().filter(|&body| !is_ours(body)).map(|body| (body, Filling::Tets));
    let hopeful = Request { filling: Filling::HexesAndWedges, fillings: others.collect(), ..request.clone() };
    let rest = if request.order == Order::First { Filling::Mostly } else { Filling::Tets };
    let mut filled: Vec<Filled> = ways(geometry, &hopeful).into_iter().map(|way| {
        let is_doubtful = matches!(&way.what, Ok((_, strain)) if *strain > 1.0);
        let (filling, why) = match way.what {
            Ok((what, strain)) if is_doubtful => (Filling::HexesAndWedges, format!("{}. It leans {:.1} times as far as is good without a doubt, or has corners as narrow as that, so its elements are measured", what, strain)),
            Ok((what, _)) => (Filling::HexesAndWedges, what),
            Err(fault) => (rest, format!("it can't be swept: {}", fault)),
        };
        let last = if is_free(way.body) { Filling::Tets } else { Filling::Mostly };
        Filled { body: way.body, name: all.bodies[way.body].name.clone(), filling, why, is_doubtful, is_follower: false, last }
    }).collect();
    lower(geometry, request, &mut filled, &[], "");
    loop {
        match plan(geometry, request) {
            Ok(planned) => {
                let is_too_much = planned.on_the_way > request.limit as f64;
                let why = format!("hexahedra in rows would be made of about {:.1e} tetrahedra, and the limit is {}", planned.on_the_way, request.limit);
                if is_too_much && fill_without_rows(geometry, request, &mut filled, &why) {
                    continue;
                }
                let is_over = planned.estimate > request.limit as f64;
                let than = if is_over { format!("the limit is {}", request.limit) } else { String::from("tetrahedra would be fewer, though each fills a sixth of that") };
                let why = format!("hexahedra would take about {:.1e} elements, and {}", planned.estimate, than);
                if (is_over || planned.estimate > FEW) && fill_with_fewer(geometry, request, &mut filled, planned.estimate, &why) {
                    continue;
                }
                // Those that a user asked for may take all that there is.
                if filled.iter().all(|own| own.filling != Filling::Mostly || own.last == Filling::Tets) {
                    request.on_the_way = (MORE * planned.on_the_way).max(FEW) as usize;
                }
                return Ok((filled, Some(planned)));
            }
            Err(fault) if fault.reason == TOO_MANY => {
                let why = fault.to_string();
                if !fill_without_rows(geometry, request, &mut filled, &why) && !fill_with_fewer(geometry, request, &mut filled, f64::INFINITY, &why) {
                    return Err(fault);
                }
            }
            Err(fault) => {
                if !fill_otherwise(geometry, request, &mut filled, Some(&fault.subject), &fault.to_string()) {
                    return Ok((filled, None));
                }
            }
        }
    }
}

/// Gives tetrahedra to the bodies that got hexahedra in rows by our own choice, since these need many more tetrahedra on the way. Without such a body it returns false.
fn fill_without_rows(geometry: &dyn Geometry, request: &mut Request, filled: &mut [Filled], why: &str) -> bool {
    let bodies: Vec<Id<Body>> = filled.iter().filter(|own| own.filling == Filling::Mostly && own.last == Filling::Tets).map(|own| own.body).collect();
    lower(geometry, request, filled, &bodies, why);
    !bodies.is_empty()
}

/// Gives tetrahedra to the bodies that are swept by our own choice, if the mesh is expected to have fewer elements than `most` and to keep the limit then. Roundings that are tiny beside a
/// solid make the rows of a sweep narrow all the way through it, while tetrahedra grow. In thin walls it is the other way round, and nothing changes. Without such a body, or if that doesn't
/// help, it returns false.
fn fill_with_fewer(geometry: &dyn Geometry, request: &mut Request, filled: &mut Vec<Filled>, most: f64, why: &str) -> bool {
    let (mut other, mut fewer) = (request.clone(), filled.clone());
    for own in fewer.iter_mut().filter(|own| own.filling == Filling::HexesAndWedges && own.last == Filling::Tets) {
        (own.filling, own.why) = (Filling::Tets, String::from(why));
    }
    if fewer == *filled {
        return false;
    }
    lower(geometry, &mut other, &mut fewer, &[], "");
    let is_enough = plan(geometry, &other).is_ok_and(|planned| planned.estimate <= most.min(request.limit as f64));
    if is_enough {
        (*request, *filled) = (other, fewer);
    }
    is_enough
}

/// Gives something else to the bodies whose filling is in the way of a mesh, and returns false if there is nothing else for them. `fault` says what `trouble` was, if it has a name. Rows that take too
/// many tetrahedra give way to tetrahedra alone, and sweeps don't: these tell beforehand what they take.
pub fn fill_again(geometry: &dyn Geometry, request: &mut Request, filled: &mut Vec<Filled>, fault: Option<&Fault>, trouble: &str) -> bool {
    match fault {
        Some(fault) if fault.reason == TOO_MANY => fill_without_rows(geometry, request, filled, &format!("hexahedra in rows would take too much here: {}", trouble)),
        _ => fill_otherwise(geometry, request, filled, fault.map(|fault| &fault.subject), trouble),
    }
}

/// Gives something else to the bodies whose sweep leans a lot and that came out badly in a mesh, and returns false if there are none
pub fn fill_poor(geometry: &dyn Geometry, request: &mut Request, filled: &mut [Filled], mesh: &Mesh) -> bool {
    let mut worst: BTreeMap<u32, f64> = filled.iter().filter(|own| own.is_doubtful && own.filling == Filling::HexesAndWedges).map(|own| (own.body.number(), 1.0)).collect();
    if worst.is_empty() {
        return false;
    }
    for block in mesh.blocks().iter().filter(|block| matches!(block.shape(), Shape::Hex8 | Shape::Hex20 | Shape::Wedge6 | Shape::Wedge15)) {
        for element in 0..block.len() {
            let Entity::Body(body) = mesh.regions[block.region(element) as usize].entity else { continue };
            if let Some(least) = worst.get_mut(&body) {
                *least = least.min(least_corner(mesh, block.nodes(element)));
            }
        }
    }
    let poor: Vec<(Id<Body>, f64)> = filled.iter().filter_map(|own| Some((own.body, *worst.get(&own.body.number())?))).filter(|own| own.1 < POOR).collect();
    for &(body, least) in &poor {
        lower(geometry, request, filled, &[body], &format!("the hexahedra and wedges of a sweep lean too much or are too narrow: one has a scaled Jacobian of {:.2}, and {} is the least", least, POOR));
    }
    !poor.is_empty()
}

/// The smallest scaled Jacobian at a corner of a hexahedron or a wedge: the volume of the three sides that meet there, each made as long as 1. A wedge with equal sides has 1 as well.
fn least_corner(mesh: &Mesh, nodes: &[u32]) -> f64 {
    let count = if [8, 20].contains(&nodes.len()) { 4 } else { 3 };
    let most = if count == 4 { 1.0 } else { 0.75f64.sqrt() };
    let at = |k: usize| mesh.position(nodes[k]);
    let mut least = f64::INFINITY;
    for k in 0..count {
        for (low, high, way) in [(0, count, 1.0), (count, 0, -1.0)] {
            let own = at(low + k);
            let [a, b, c] = [low + (k + 1) % count, low + (k + count - 1) % count, high + k].map(|other| sub(at(other), own));
            least = least.min(way * dot(cross(a, b), c) / (length(a) * length(b) * length(c)).max(f64::MIN_POSITIVE) / most);
        }
    }
    least
}

/// Gives the next best to the bodies that `subject` is about, or to all if it is about none for which we have something else. If there is none, it returns false.
pub fn fill_otherwise(geometry: &dyn Geometry, request: &mut Request, filled: &mut Vec<Filled>, subject: Option<&Subject>, fault: &str) -> bool {
    let chosen: Vec<Id<Body>> = filled.iter().filter(|own| own.next(request.order).is_some()).map(|own| own.body).collect();
    if chosen.is_empty() {
        return false;
    }
    let named: Vec<Id<Body>> = subject.map_or(Vec::new(), |subject| owners(geometry, subject)).into_iter().filter(|body| chosen.contains(body)).collect();
    let bodies = if named.is_empty() { chosen } else { named };
    lower(geometry, request, filled, &bodies, &format!("hexahedra wouldn't do: {}", fault));
    true
}
