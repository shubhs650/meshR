//! The shapes that a model can be made of.

use std::f64::consts::{FRAC_PI_2, PI, TAU};

use arena::Id;
use fault::{BAD_REQUEST, Fault, Subject};
use geom_api::vector::{Vector, distance, scale, sub};
use geom_api::{Edge, EdgeUse, Face, FaceUse, Loop, Range, Vertex};

use crate::curve::Curve;
use crate::model::{EdgeShape, FaceShape, Model, Part, combined, formula};
use geom_shape::Place;
use crate::solid::Solid;
use geom_shape::{Basic as Surface, Kind, full_turn};

pub(crate) fn check(name: &str, sizes: &[f64]) -> Result<(), Fault> {
    for &size in sizes {
        if !(size > 0.0 && size.is_finite()) {
            let detail = format!("{} can't have a size of {}", name, size);
            return Err(Fault::new(BAD_REQUEST, Subject::Request, detail));
        }
    }
    Ok(())
}

pub(crate) fn flat_range(low: f64, high: f64) -> Range {
    Range { low, high, period: None }
}

pub(crate) fn ring(edge: Id<Edge>, is_forward: bool) -> Loop {
    Loop { edges: vec![EdgeUse { edge, is_forward }] }
}

pub(crate) fn outward(face: Id<Face>) -> FaceUse {
    FaceUse { face, is_outward: true }
}

impl Model {
    fn add_vertex(&mut self, name: String, point: Vector) -> Id<Vertex> {
        self.topology.vertices.push(Vertex { name, point })
    }

    pub(crate) fn add_edge(&mut self, name: String, ends: Option<[Id<Vertex>; 2]>, shape: EdgeShape) -> Id<Edge> {
        self.edges.push(shape);
        self.topology.edges.push(Edge { name, ends })
    }

    pub(crate) fn add_circle(&mut self, name: String, place: Place, radius: f64) -> Id<Edge> {
        let shape = EdgeShape { curve: Curve::Circle { place, radius }, length: formula(TAU * radius) };
        self.add_edge(name, None, shape)
    }

    pub(crate) fn add_face(&mut self, name: String, loops: Vec<Loop>, points: Vec<Id<Vertex>>, shape: FaceShape) -> Id<Face> {
        self.faces.push(shape);
        self.topology.faces.push(Face { name, loops, points })
    }

    /// A box from the place's origin along its axes.
    pub fn block(&mut self, name: &str, place: Place, size: Vector) -> Result<Part, Fault> {
        check(name, &size)?;
        // Corner k has the bits of k as its coordinates.
        let mut corners = Vec::new();
        for k in 0..8usize {
            let local = [0, 1, 2].map(|axis| if k >> axis & 1 == 1 { size[axis] } else { 0.0 });
            corners.push(self.add_vertex(format!("{}.corner{}", name, k), place.point(local)));
        }
        // An edge runs from the corner with less bits.
        let mut edges: Vec<([usize; 2], Id<Edge>)> = Vec::new();
        for axis in 0..3usize {
            for k in 0..8usize {
                if k >> axis & 1 == 1 {
                    continue;
                }
                let ends = [k, k | 1 << axis];
                let (start, end) = (self.topology.vertices[corners[k]].point, self.topology.vertices[corners[ends[1]]].point);
                let length = distance(start, end);
                let curve = Curve::Segment { start, direction: scale(sub(end, start), 1.0 / length), length: size[axis] };
                let title = format!("{}.edge{}{}", name, ["x", "y", "z"][axis], edges.len() % 4);
                let id = self.add_edge(title, Some([corners[ends[0]], corners[ends[1]]]), EdgeShape { curve, length: formula(size[axis]) });
                edges.push((ends, id));
            }
        }
        let mut faces = Vec::new();
        for axis in 0..3usize {
            for is_high in [false, true] {
                // The two other axes, in the order that makes the normal point out
                let (a, b) = if is_high { ((axis + 1) % 3, (axis + 2) % 3) } else { ((axis + 2) % 3, (axis + 1) % 3) };
                let first = if is_high { 1usize << axis } else { 0 };
                let around = [first, first | 1 << a, first | 1 << a | 1 << b, first | 1 << b];
                let mut steps = Vec::new();
                for k in 0..4 {
                    let (from, to) = (around[k], around[(k + 1) % 4]);
                    let ends = [from.min(to), from.max(to)];
                    let found = edges.iter().find(|entry| entry.0 == ends).unwrap();
                    steps.push(EdgeUse { edge: found.1, is_forward: from < to });
                }
                let axes = [place.x, place.y, place.z];
                let normal = if is_high { axes[axis] } else { scale(axes[axis], -1.0) };
                let origin = self.topology.vertices[corners[first]].point;
                let surface = Surface { place: Place { origin, x: axes[a], y: axes[b], z: normal }, kind: Kind::Plane };
                let range = [flat_range(0.0, size[a]), flat_range(0.0, size[b])];
                let title = format!("{}.{}{}", name, ["x", "y", "z"][axis], if is_high { "+" } else { "-" });
                let shape = FaceShape { surface, range, area: formula(size[a] * size[b]) };
                faces.push(outward(self.add_face(title, vec![Loop { edges: steps }], Vec::new(), shape)));
            }
        }
        let volume = formula(size[0] * size[1] * size[2]);
        Ok(Part { shells: vec![faces], solid: Solid::Block { place, size }, volume })
    }

    /// A flat face around `place`'s origin, between two circles about its normal, or within one. For each circle, an
    /// edge and whether its parameter turns counterclockwise about the normal.
    pub(crate) fn disc(&mut self, name: String, place: Place, outer: (Id<Edge>, f64, bool), inner: Option<(Id<Edge>, f64, bool)>) -> Id<Face> {
        let (edge, radius, turns_left) = outer;
        let mut loops = vec![ring(edge, turns_left)];
        let mut area = formula(PI * radius * radius);
        if let Some((edge, radius, turns_left)) = inner {
            loops.push(ring(edge, !turns_left));
            area = combined(area, -1.0, formula(PI * radius * radius));
        }
        let range = [flat_range(-radius, radius), flat_range(-radius, radius)];
        self.add_face(name, loops, Vec::new(), FaceShape { surface: Surface { place, kind: Kind::Plane }, range, area })
    }

    /// Around the place's z axis, from its origin up.
    pub fn cylinder(&mut self, name: &str, place: Place, radius: f64, height: f64) -> Result<Part, Fault> {
        self.cone(name, place, [radius, radius], height)
    }

    /// With a radius at the bottom and one at the top, of which one may be 0.
    pub fn cone(&mut self, name: &str, place: Place, radii: [f64; 2], height: f64) -> Result<Part, Fault> {
        let [low, high] = radii;
        check(name, &[height, low.max(high)])?;
        if low != 0.0 || high != 0.0 {
            for radius in radii {
                if radius != 0.0 {
                    check(name, &[radius])?;
                }
            }
        }
        let slope = (high - low) / height;
        let top = place.moved([0.0, 0.0, height]);
        let under = Place { origin: place.origin, x: place.y, y: place.x, z: scale(place.z, -1.0) };

        let (mut loops, mut points, mut faces) = (Vec::new(), Vec::new(), Vec::new());
        if low > 0.0 {
            let circle = self.add_circle(format!("{}.bottom.rim", name), place, low);
            loops.push(ring(circle, true));
            faces.push(outward(self.disc(format!("{}.bottom", name), under, (circle, low, false), None)));
        } else {
            points.push(self.add_vertex(format!("{}.tip", name), place.origin));
        }
        if high > 0.0 {
            let circle = self.add_circle(format!("{}.top.rim", name), top, high);
            loops.push(ring(circle, false));
            faces.push(outward(self.disc(format!("{}.top", name), top, (circle, high, true), None)));
        } else {
            points.push(self.add_vertex(format!("{}.tip", name), top.origin));
        }
        let kind = if slope == 0.0 { Kind::Cylinder { radius: low } } else { Kind::Cone { radius: low, slope } };
        let area = formula(PI * (low + high) * (height * height + (high - low) * (high - low)).sqrt());
        let shape = FaceShape { surface: Surface { place, kind }, range: [full_turn(), flat_range(0.0, height)], area };
        faces.push(outward(self.add_face(format!("{}.side", name), loops, points, shape)));
        Ok(Part {
            shells: vec![faces],
            solid: Solid::Cone { place, radius: low, slope, height },
            volume: formula(PI / 3.0 * height * (low * low + low * high + high * high)),
        })
    }

    /// A cylinder with a hole along its whole axis.
    pub fn tube(&mut self, name: &str, place: Place, inner: f64, outer: f64, height: f64) -> Result<Part, Fault> {
        check(name, &[inner, outer, height])?;
        if inner >= outer {
            let detail = format!("{} has a hole of radius {} in a radius of {}", name, inner, outer);
            return Err(Fault::new(BAD_REQUEST, Subject::Request, detail));
        }
        let top = place.moved([0.0, 0.0, height]);
        let under = Place { origin: place.origin, x: place.y, y: place.x, z: scale(place.z, -1.0) };
        let low = [inner, outer].map(|r| self.add_circle(format!("{}.bottom.r{}", name, r), place, r));
        let high = [inner, outer].map(|r| self.add_circle(format!("{}.top.r{}", name, r), top, r));

        let mut faces = Vec::new();
        for (k, radius) in [inner, outer].into_iter().enumerate() {
            let surface = Surface { place, kind: Kind::Cylinder { radius } };
            let shape = FaceShape { surface, range: [full_turn(), flat_range(0.0, height)], area: formula(TAU * radius * height) };
            let title = format!("{}.{}", name, ["inside", "outside"][k]);
            let face = self.add_face(title, vec![ring(low[k], true), ring(high[k], false)], Vec::new(), shape);
            faces.push(FaceUse { face, is_outward: k == 1 });
        }
        let bottom = self.disc(format!("{}.bottom", name), under, (low[1], outer, false), Some((low[0], inner, false)));
        let lid = self.disc(format!("{}.top", name), top, (high[1], outer, true), Some((high[0], inner, true)));
        faces.push(outward(bottom));
        faces.push(outward(lid));
        // The hole is longer than the tube, so that the tube's ends stay flat.
        let hole = Solid::Cone {
            place: place.moved([0.0, 0.0, -height]), radius: inner, slope: 0.0, height: 3.0 * height,
        };
        Ok(Part {
            shells: vec![faces],
            solid: Solid::Without(Box::new(Solid::Cone { place, radius: outer, slope: 0.0, height }), Box::new(hole)),
            volume: formula(PI * (outer - inner) * (outer + inner) * height),
        })
    }

    pub fn ball(&mut self, name: &str, place: Place, radius: f64) -> Result<Part, Fault> {
        check(name, &[radius])?;
        let shape = FaceShape {
            surface: Surface { place, kind: Kind::Sphere { radius } },
            range: [full_turn(), flat_range(-FRAC_PI_2, FRAC_PI_2)],
            area: formula(2.0 * TAU * radius * radius),
        };
        let face = self.add_face(format!("{}.sphere", name), Vec::new(), Vec::new(), shape);
        Ok(Part {
            shells: vec![vec![outward(face)]],
            solid: Solid::Ball { centre: place.origin, radius },
            volume: formula(4.0 / 3.0 * PI * radius * radius * radius),
        })
    }

    /// A torus around the place's z axis. `major` is the radius of the centre line.
    pub fn ring(&mut self, name: &str, place: Place, major: f64, minor: f64) -> Result<Part, Fault> {
        check(name, &[major, minor])?;
        if minor >= major {
            let detail = format!("{} crosses itself, since its radii are {} and {}", name, major, minor);
            return Err(Fault::new(BAD_REQUEST, Subject::Request, detail));
        }
        let shape = FaceShape {
            surface: Surface { place, kind: Kind::Torus { major, minor } },
            range: [full_turn(), full_turn()],
            area: formula(TAU * major * TAU * minor),
        };
        let face = self.add_face(format!("{}.torus", name), Vec::new(), Vec::new(), shape);
        Ok(Part {
            shells: vec![vec![outward(face)]],
            solid: Solid::Ring { place, major, minor },
            volume: formula(TAU * major * PI * minor * minor),
        })
    }
}
