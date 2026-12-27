//! Why the skins of two bodies cross. `docs/algorithms/touching.md` describes it.
//!
//! Tetrahedra can't fill between skins that cross, and what crosses is a node and a triangle. That may be the user's fault or ours: the bodies are
//! drawn into each other, or their triangles are too large beside a gap. If one body is wholly within another, nothing crosses, and it isn't clear whose
//! the space is. This only finds a better name for a refusal, so rounding may decide.

use std::collections::BTreeMap;

use arena::Id;
use fault::{BODIES_OVERLAP, Fault, Reason, Subject};
use geom_api::vector::{Vector, add, cross, distance, dot, length, scale, sub};
use geom_api::{Body, BodyKind, Geometry};
use skin::Skin;

/// Two bodies touch and have no common face there, or are so close that the elements beside the gap can't be as small.
pub const TOO_CLOSE: Reason = Reason("too-close");

/// Nodes that are asked whether they are in the other body, at the most
const NODES: usize = 400;

/// A triangle of a skin with the face behind it, turned so that its normal points out of the body
struct Side<'a> {
    geometry: &'a dyn Geometry,
    corners: Vec<([Vector; 3], Id<geom_api::Face>)>,
}

impl Side<'_> {
    /// How much of all that can be seen from a point is this skin, 1 if the point is inside: A. Jacobson, L. Kavan and O. Sorkine-Hornung, "Robust
    /// inside-outside segmentation using generalized winding numbers", 2013. The solid angle of a triangle is by A. Van Oosterom and J. Strackee, 1983.
    fn winding(&self, at: Vector) -> f64 {
        let angle = |corners: &[Vector; 3]| {
            let [a, b, c] = corners.map(|corner| sub(corner, at));
            let [x, y, z] = [a, b, c].map(length);
            2.0 * dot(a, cross(b, c)).atan2(x * y * z + dot(a, b) * z + dot(b, c) * x + dot(c, a) * y)
        };
        self.corners.iter().map(|(corners, _)| angle(corners)).sum::<f64>() / (4.0 * std::f64::consts::PI)
    }

    /// How far a point is from the skin, and how far the skin is from the true surface there
    fn nearest(&self, at: Vector) -> (f64, f64) {
        let far = |corners: &[Vector; 3]| distance(nearest_on(*corners, at), at);
        let nearest = self.corners.iter().map(|(corners, face)| (far(corners), corners, face)).min_by(|a, b| a.0.total_cmp(&b.0));
        nearest.map_or((f64::INFINITY, 0.0), |(far, corners, face)| (far, self.geometry.project_to_face(*face, nearest_on(*corners, at)).distance))
    }
}

/// The point of a triangle that is nearest to another one
fn nearest_on([a, b, c]: [Vector; 3], at: Vector) -> Vector {
    let normal = cross(sub(b, a), sub(c, a));
    let size = dot(normal, normal);
    let mut best = a;
    if size > 0.0 {
        let foot = sub(at, scale(normal, dot(sub(at, a), normal) / size));
        let is_left = |p: Vector, q: Vector| dot(cross(sub(q, p), sub(foot, p)), normal) >= 0.0;
        if is_left(a, b) && is_left(b, c) && is_left(c, a) {
            return foot;
        }
    }
    for [p, q] in [[a, b], [b, c], [c, a]] {
        let way = sub(q, p);
        let size = dot(way, way);
        let t = if size > 0.0 { (dot(sub(at, p), way) / size).max(0.0).min(1.0) } else { 0.0 };
        let on = add(p, scale(way, t));
        if distance(on, at) < distance(best, at) {
            best = on;
        }
    }
    best
}

/// The skin of one body, turned outwards
fn skin_of<'a>(geometry: &'a dyn Geometry, sides: &[[Option<Id<Body>>; 2]], all: &[([Vector; 3], Id<geom_api::Face>)], body: Id<Body>) -> Side<'a> {
    let own = all.iter().filter_map(|&([a, b, c], face)| match sides[face.index()] {
        [Some(behind), _] if behind == body => Some(([a, b, c], face)),
        [_, Some(front)] if front == body => Some(([a, c, b], face)),
        _ => None,
    });
    Side { geometry, corners: own.collect() }
}

/// The bodies of which one is wholly within the other, if that is why nobody can say whose the space is. Any other fault stays as it is.
pub(crate) fn nested(geometry: &dyn Geometry, skin: &Skin, fault: Fault) -> Fault {
    let topology = geometry.topology();
    let sides = topology.all_sides();
    let all: Vec<([Vector; 3], Id<geom_api::Face>)> = skin.triangles.iter().map(|triangle| (triangle.nodes.map(|node| skin.position(node)), triangle.face)).collect();
    let skins: Vec<(Id<Body>, Side)> = topology.bodies.ids().filter(|&body| topology.bodies[body].kind == BodyKind::Solid).map(|body| (body, skin_of(geometry, &sides, &all, body))).collect();
    for (body, own) in &skins {
        // Skins that don't cross are inside of another one with all of their nodes or with none.
        let Some(at) = own.corners.first().map(|(corners, _)| corners[0]) else { continue };
        for (other, around) in skins.iter().filter(|other| other.0 != *body && !other.1.corners.is_empty()) {
            let (far, off) = around.nearest(at);
            if around.winding(at) > 0.5 && far > 2.0 * off && far > 0.0 {
                let [body_name, other_name] = [body, other].map(|&body| topology.bodies[body].name.clone());
                let detail = format!("{} is wholly within {}, so both bodies are there. `overlap cut` lets one of them lose that part, and `overlap keep` meshes each by itself", body_name, other_name);
                return Fault::new(BODIES_OVERLAP, Subject::Body(body.number()), detail).at(at);
            }
        }
    }
    fault
}

/// The bodies whose skins cross beside the place of a fault, and why: they overlap, or are too close. Any other fault stays as it is.
pub(crate) fn explain(geometry: &dyn Geometry, skin: &Skin, fault: Fault) -> Fault {
    let Some(at) = fault.place else { return fault };
    let topology = geometry.topology();
    let sides = topology.all_sides();
    let corners = |nodes: [u32; 3]| nodes.map(|node| skin.position(node));
    let far = |corners: [Vector; 3]| distance(nearest_on(corners, at), at);
    let longest = |[a, b, c]: [Vector; 3]| distance(a, b).max(distance(b, c)).max(distance(c, a));
    // The edge at the place passes through something, so that is no further away than the edge is long.
    let all: Vec<([Vector; 3], Id<geom_api::Face>)> = skin.triangles.iter().map(|triangle| (corners(triangle.nodes), triangle.face)).collect();
    let reach = all.iter().filter(|(corners, _)| corners.contains(&at)).map(|(corners, _)| longest(*corners)).fold(0.0, f64::max);
    let mut near: BTreeMap<Id<Body>, Vec<Vector>> = BTreeMap::new();
    for (corners, face) in all.iter().filter(|(corners, _)| far(*corners) <= reach) {
        for body in sides[face.index()].into_iter().flatten().filter(|body| topology.bodies[*body].kind == BodyKind::Solid) {
            near.entry(body).or_default().extend(corners);
        }
    }
    let side_of = |body: Id<Body>| skin_of(geometry, &sides, &all, body);
    let skins: BTreeMap<Id<Body>, Side> = near.keys().map(|&body| (body, side_of(body))).collect();
    let name = |body: Id<Body>| topology.bodies[body].name.clone();
    // The deepest node of one within another, and the closest one outside
    let mut deepest: Option<(f64, Vector, [Id<Body>; 2])> = None;
    let mut closest: Option<(f64, Vector, [Id<Body>; 2])> = None;
    for (&body, points) in &mut near {
        points.sort_by(|a, b| distance(*a, at).total_cmp(&distance(*b, at)).then_with(|| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal)));
        points.dedup();
        for (&other, side) in skins.iter().filter(|(other, _)| **other != body) {
            for &point in points.iter().take(NODES) {
                let (far, off) = side.nearest(point);
                let is_in = side.winding(point) > 0.5;
                if is_in && far > 2.0 * off && deepest.is_none_or(|deepest| far - off > deepest.0) {
                    deepest = Some((far - off, point, [body, other]));
                }
                if !is_in && closest.is_none_or(|closest| far < closest.0) {
                    closest = Some((far, point, [body, other]));
                }
            }
        }
    }
    let least = 1e-6 * reach;
    if let Some((deep, place, [body, other])) = deepest.filter(|deepest| deepest.0 > least) {
        let detail = format!("{} is {:.3e} deep within {} here, so both bodies are there. `overlap cut` lets one of them lose that part, and `overlap keep` meshes each by itself", name(body), deep, name(other));
        return Fault::new(BODIES_OVERLAP, Subject::Body(body.number()), detail).at(place);
    }
    if let Some((far, place, [body, other])) = closest {
        let detail = format!("{} and {} touch here, or nearly, and have no common face there: nodes of one are {:.3e} away from the other, and the elements beside them are {:.3e} long. `overlap keep` meshes each by itself", name(body), name(other), far, reach);
        return Fault::new(TOO_CLOSE, Subject::Body(body.number()), detail).at(place);
    }
    fault
}
