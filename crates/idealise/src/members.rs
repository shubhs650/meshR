//! Solids that are a straight member of a frame each

use std::collections::BTreeMap;

use fault::{Fault, NOT_SUPPORTED, Subject};
use geom_api::Geometry;
use geom_api::vector::{Vector, add, cross, dot, length, scale, sub, unit};
use geom_model::{Draft, Model};
use geom_shape::{Basic, Curve, Kind, Surface};
use section::Profile;
use virtual_topo::Region;

use crate::outline::{Outline, Side};
use crate::{Limits, NOT_A_MEMBER};

/// How far a direction may be from another one that is meant to be the same, as a sine
const PARALLEL: f64 = 1e-4;

/// Everything that isn't along the member is within this many widths of its ends.
const AT_ENDS: f64 = 2.0;

/// A face is at the end of a member if this is less than the cosine between its normal and the member.
const ACROSS: f64 = 0.2;

/// Where a line meets a surface close to `t`, and the cosine between it and the normal there, by steps to the plane at the nearest place
fn meets(surface: &Surface, start: Vector, way: Vector, mut t: f64) -> Option<(f64, f64)> {
    for _ in 0..50 {
        let at = add(start, scale(way, t));
        let on = surface.project(at);
        let normal = surface.at(on.uv).normal;
        let slope = dot(way, normal);
        if slope.abs() < ACROSS {
            return None;
        }
        let step = dot(sub(on.point, at), normal) / slope;
        t += step;
        if step.abs() <= 1e-12 * (t.abs() + length(at)) {
            return Some((t, slope));
        }
    }
    None
}

/// A straight member
#[derive(Clone, Debug)]
pub struct Member {
    pub body: usize,
    pub name: String,
    pub profile: Profile,
    /// A point on its line, which goes through the middle of the profile's area
    pub start: Vector,
    pub along: Vector,
    /// The profile's first axis. The second one is `along` times this.
    pub axis: Vector,
    /// How far its line goes from `start` each way
    pub range: [f64; 2],
    /// The solid's extent along the line
    pub extent: [f64; 2],
    /// Two corners of a rectangle around its section, along the two axes and from the line
    pub around: [[f64; 2]; 2],
    /// The outline's area with all its arcs
    pub area: f64,
    /// The faces around it. All others are at its ends.
    pub sides: Vec<usize>,
    /// The edges along it
    pub edges: Vec<usize>,
}

impl Member {
    pub fn at(&self, t: f64) -> Vector {
        add(self.start, scale(self.along, t))
    }

    pub fn axes(&self) -> [Vector; 2] {
        [self.axis, cross(self.along, self.axis)]
    }
}

/// Points of a face, to tell how far it goes along a direction
fn points_of(draft: &Draft, face: usize) -> Vec<Vector> {
    let shape = &draft.faces[face];
    let mut points: Vec<Vector> = Vec::new();
    for &(edge, _) in shape.loops.iter().flatten() {
        let path = &draft.edges[edge].path;
        points.extend(path.points().into_iter());
    }
    points
}

/// Directions in which straight edges and cylinders lead
fn directions(draft: &Draft, faces: &[(usize, bool)]) -> Vec<Vector> {
    let mut all: Vec<Vector> = Vec::new();
    let mut put = |way: Vector| {
        if let Some(way) = unit(way).filter(|&way| !all.iter().any(|&other| length(cross(way, other)) < PARALLEL)) {
            all.push(way);
        }
    };
    for &(face, _) in faces {
        if let Surface::Basic(Basic { place, kind: Kind::Cylinder { .. } }) = &draft.faces[face].surface {
            put(place.z);
        }
        for &(edge, _) in draft.faces[face].loops.iter().flatten() {
            if let Curve::Line { direction, .. } = draft.edges[edge].path.curve() {
                put(*direction);
            }
        }
    }
    all
}

/// The section of a solid at right angles to a direction, half way along it
struct Cut {
    outline: Outline,
    sides: Vec<usize>,
    edges: Vec<usize>,
    /// Along the direction, from the origin
    extent: [f64; 2],
}

/// Cuts a solid half way along `z`, with x and y as the axes in the section. An answer that is a text says why it can't be a member that way.
fn cut(draft: &Draft, faces: &[(usize, bool)], [x, y, z]: [Vector; 3]) -> Result<Cut, (usize, String)> {
    let spans: Vec<[f64; 2]> = faces.iter().map(|&(face, _)| {
        points_of(draft, face).into_iter().map(|point| dot(point, z)).fold([f64::INFINITY, f64::NEG_INFINITY], |[low, high], t| [low.min(t), high.max(t)])
    }).collect();
    let extent = spans.iter().fold([f64::INFINITY, f64::NEG_INFINITY], |all, span| [all[0].min(span[0]), all[1].max(span[1])]);
    let middle = (extent[0] + extent[1]) / 2.0;
    let flat = |point: Vector| [dot(point, x), dot(point, y)];
    let mut outline = Outline { loops: Vec::new(), circles: Vec::new() };
    let (mut sides, mut edges) = (Vec::new(), Vec::new());
    // Each side of the section starts at an edge along the member and ends at another one.
    let mut from: BTreeMap<usize, (usize, Side)> = BTreeMap::new();
    for (&(face, is_outward), span) in faces.iter().zip(&spans) {
        if !(span[0] < middle && middle < span[1]) {
            continue;
        }
        let shape = &draft.faces[face];
        let no = |detail: &str| Err((face, format!("{} {}", shape.name, detail)));
        let round = match &shape.surface {
            // Its edges tell whether it is parallel.
            Surface::Basic(Basic { kind: Kind::Plane, .. }) => None,
            Surface::Basic(Basic { place, kind: Kind::Cylinder { radius } }) if length(cross(place.z, z)) < PARALLEL => Some((flat(place.origin), *radius)),
            Surface::Basic(Basic { kind: Kind::Cylinder { .. }, .. }) => return no("crosses the middle and isn't parallel to the member"),
            _ => return no("is neither flat nor round"),
        };
        sides.push(face);
        let mut crossed: Vec<usize> = Vec::new();
        for &(edge, _) in shape.loops.iter().flatten() {
            let path = &draft.edges[edge].path;
            let heights: Vec<f64> = path.parameters().into_iter().map(|t| dot(path.point(t), z)).collect();
            if heights.windows(2).any(|pair| (pair[0] - middle) * (pair[1] - middle) <= 0.0) {
                if !matches!(path.curve(), Curve::Line { direction, .. } if length(cross(*direction, z)) < PARALLEL * length(*direction)) {
                    return no("has an edge that crosses the middle and isn't parallel to the member");
                }
                crossed.push(edge);
            }
        }
        match (&crossed[..], round) {
            // The normal of a cylinder points away from its axis.
            ([], Some((centre, radius))) => outline.circles.push((centre, radius, is_outward)),
            (&[a, b], round) => {
                let [p, q] = [a, b].map(|edge| {
                    let path = &draft.edges[edge].path;
                    flat(path.point(path.range().low))
                });
                // Counterclockwise around the material, which is to the left of z times the normal
                let is_first = match round {
                    None => {
                        let normal = shape.surface.at([0.0; 2]).normal;
                        let way = scale(cross(z, normal), if is_outward { 1.0 } else { -1.0 });
                        dot(way, add(scale(x, q[0] - p[0]), scale(y, q[1] - p[1]))) > 0.0
                    }
                    Some((centre, radius)) => {
                        // A place of the face tells which of the two arcs it is.
                        let region = Region::new(draft, &shape.surface, &shape.loops);
                        let Some(&(_, inside)) = region.circles().iter().max_by(|a, b| a.0.total_cmp(&b.0)) else { return no("is too narrow") };
                        let at = flat(inside);
                        let turn = |to: [f64; 2]| {
                            let (a, b) = ([p[0] - centre[0], p[1] - centre[1]], [to[0] - centre[0], to[1] - centre[1]]);
                            (a[0] * b[1] - a[1] * b[0]).atan2(a[0] * b[0] + a[1] * b[1]).rem_euclid(std::f64::consts::TAU)
                        };
                        let is_from_first = turn(at) < turn(q);
                        // The arc from p to q by the left hand, or the other way around if the material is outside of it
                        is_from_first == is_outward
                    }
                };
                let (ends, edge, next) = if is_first { ([p, q], a, b) } else { ([q, p], b, a) };
                let arc = round.map(|(centre, radius)| (centre, radius, is_outward));
                if from.insert(edge, (next, Side { ends, arc })).is_some() {
                    return no("begins where another one does");
                }
                edges.extend([a, b]);
            }
            _ => return no("has a hole or a notch half way along the member"),
        }
    }
    while let Some((&start, _)) = from.iter().next() {
        let mut ring = Vec::new();
        let mut edge = start;
        while let Some((next, side)) = from.remove(&edge) {
            ring.push(side);
            edge = next;
        }
        if edge != start {
            return Err((faces[0].0, String::from("its section half way isn't closed")));
        }
        outline.loops.push(ring);
    }
    edges.sort_unstable();
    edges.dedup();
    Ok(Cut { outline, sides, edges, extent })
}

/// Finds the member that a solid is.
pub fn member(model: &Model, draft: &Draft, body: usize, limits: &Limits) -> Result<Member, Fault> {
    let solid = &draft.bodies[body];
    let fault = |reason, detail: String| Fault::new(reason, Subject::Body(body as u32), format!("{}: {}", solid.name, detail));
    let faces: Vec<(usize, bool)> = solid.shells.iter().flatten().copied().collect();
    // The way along which it is longest, compared with its section
    let mut best: Option<(f64, [Vector; 3], Cut)> = None;
    let mut why: Option<(f64, usize, String)> = None;
    for z in directions(draft, &faces) {
        let Some(x) = unit(cross(z, if z[0].abs() < 0.8 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] })) else { continue };
        let frame = [x, cross(z, x), z];
        match cut(draft, &faces, frame) {
            Ok(cut) => {
                let [low, high] = cut.outline.around([1.0, 0.0]);
                let slender = (cut.extent[1] - cut.extent[0]) / (high[0] - low[0]).max(high[1] - low[1]);
                if best.as_ref().is_none_or(|best| slender > best.0) {
                    best = Some((slender, frame, cut));
                }
            }
            Err((face, detail)) => {
                let all: Vec<f64> = faces.iter().flat_map(|&(face, _)| points_of(draft, face)).map(|point| dot(point, z)).collect();
                let long = all.iter().fold(f64::NEG_INFINITY, |a, &b| a.max(b)) - all.iter().fold(f64::INFINITY, |a, &b| a.min(b));
                if why.as_ref().is_none_or(|why| long > why.0) {
                    why = Some((long, face, detail));
                }
            }
        }
    }
    let slender = best.as_ref().map(|best| best.0);
    let Some((_, [x, y, z], cut)) = best.filter(|best| best.0 >= limits.slender) else {
        return Err(match (why, slender) {
            (Some((_, face, detail)), _) => Fault::new(NOT_A_MEMBER, Subject::Face(face as u32), format!("{} is no straight member: {}", solid.name, detail)),
            (None, Some(slender)) => fault(NOT_A_MEMBER, format!("it is {:.2} times as long as wide, and a member is at least {} times", slender, limits.slender)),
            (None, None) => fault(NOT_A_MEMBER, String::from("it has no straight edge and no cylinder, and so it is no straight member")),
        });
    };
    let found = cut.outline.profile().map_err(|detail| fault(NOT_SUPPORTED, format!("its section has {}", detail)))?;
    let area = cut.outline.area();
    let of_profile = found.profile.stiffness()[0];
    if (of_profile - area).abs() > limits.volume * area {
        return Err(fault(NOT_SUPPORTED, format!("the profile `{}` has the area {:.6e}, and the solid's section {:.6e}", found.profile.name(), of_profile, area)));
    }
    let start = add(add(scale(x, found.middle[0]), scale(y, found.middle[1])), scale(z, cut.extent[0]));
    let axis = add(scale(x, found.axis[0]), scale(y, found.axis[1]));
    let around = cut.outline.around(found.axis).map(|corner| {
        let turned = [found.middle[0] * found.axis[0] + found.middle[1] * found.axis[1], found.middle[1] * found.axis[0] - found.middle[0] * found.axis[1]];
        [corner[0] - turned[0], corner[1] - turned[1]]
    });
    let long = cut.extent[1] - cut.extent[0];

    // Everything else has to be close to one of the ends.
    let wide = (around[1][0] - around[0][0]).max(around[1][1] - around[0][1]);
    for &(face, _) in faces.iter().filter(|(face, _)| !cut.sides.contains(face)) {
        let heights: Vec<f64> = points_of(draft, face).into_iter().map(|point| dot(sub(point, start), z)).collect();
        let is_near = heights.iter().all(|&t| t <= AT_ENDS * wide) || heights.iter().all(|&t| t >= long - AT_ENDS * wide);
        if !is_near {
            let detail = format!("{} is no straight member: {} is neither along it nor at one of its ends", solid.name, draft.faces[face].name);
            return Err(Fault::new(NOT_A_MEMBER, Subject::Face(face as u32), detail));
        }
    }

    // The line ends where it meets the surface of the largest face of each end, or else at the outermost point.
    let ends = [(-1.0, 0.0), (1.0, long)].map(|(sign, outermost)| {
        let mut best: Option<(f64, f64)> = None;
        for &(face, is_outward) in faces.iter().filter(|(face, _)| !cut.sides.contains(face)) {
            let area = model.area(arena::Id::new(face)).value;
            if best.is_some_and(|best| area <= best.0) {
                continue;
            }
            let met = meets(&draft.faces[face].surface, start, z, outermost).filter(|&(t, slope)| {
                (if is_outward { sign } else { -sign }) * slope >= ACROSS && (t - outermost).abs() <= AT_ENDS * wide
            });
            best = met.map(|(t, _)| (area, t)).or(best);
        }
        best.map_or(outermost, |best| best.1)
    });
    let volume = model.volume(arena::Id::new(body)).value;
    let own = area * (ends[1] - ends[0]);
    if (own - volume).abs() > limits.volume * volume {
        return Err(fault(NOT_A_MEMBER, format!("the section along its line has the volume {:.6e}, and the solid {:.6e}", own, volume)));
    }
    Ok(Member {
        body, name: solid.name.clone(), profile: found.profile, start, along: z, axis, range: ends, extent: [0.0, long], around, area, sides: cut.sides, edges: cut.edges,
    })
}
