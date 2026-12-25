//! Parts of pressure vessels of any dimensions, as one solid each: nozzles on shells and heads, flanges and skirts

use geom_api::BodyKind;
use geom_api::vector::{Vector, add, dot, scale, sub, unit};
use geom_model::Model;
use geom_shape::{Crossing, Curve, Path, Surface};
use std::f64::consts::TAU;

use crate::{Bend, Maker, Step, X, Y, Z, ball, cylinder, head, place, plane, reversed, scaled};

/// A pipe through the wall of a vessel. It ends at the inside of the wall, or goes on into the vessel.
#[derive(Clone, Copy, Debug)]
pub struct Neck {
    /// Its inner radius and its wall
    pub bore: f64,
    pub wall: f64,
    /// How far it reaches from the wall of the vessel, along its axis
    pub out: f64,
    /// How far its axis is from that of the vessel
    pub aside: f64,
    /// The angle between its axis and the shortest way out, in degrees
    pub tilt: f64,
    pub within: Option<f64>,
    /// How far a pad reaches from the pipe, and how thick it is
    pub pad: Option<[f64; 2]>,
}

/// Where a line leaves a surface of a vessel
pub(crate) fn exit(surface: &Surface, from: Vector, way: Vector) -> Vector {
    // Inside is behind the surface's normal, so bisection finds the last place.
    let is_inside = |t: f64| {
        let at = add(from, scale(way, t));
        let on = surface.project(at);
        on.distance == 0.0 || dot(sub(at, on.point), surface.at(on.uv).normal) < 0.0
    };
    let (mut low, mut high) = (0.0, 1.0);
    while is_inside(high) {
        high *= 2.0;
    }
    for _ in 0..200 {
        let middle = (low + high) / 2.0;
        if is_inside(middle) { low = middle } else { high = middle }
    }
    add(from, scale(way, low))
}

impl Maker {
    /// The curve in which a pipe leaves a surface, around the pipe's way by the right hand
    pub(crate) fn junction(&mut self, surface: &Surface, from: Vector, way: Vector, radius: f64) -> Step {
        let side = if way[1].abs() < 0.9 { Y } else { X };
        let guide = Curve::Ellipse { place: place(exit(surface, from, way), way, side), radii: [radius; 2] };
        let surfaces = [surface.clone(), cylinder(from, way, radius)];
        let path = Path::new(Curve::Crossing(Box::new(Crossing { surfaces, guide, range: [0.0, TAU] })), [0.0, TAU], true);
        let start = self.vertex(path.point(0.0));
        self.edge([start; 2], path)
    }

    /// Adds a neck between two surfaces of a vessel, outside and inside. `raised` is the outer one, farther out by a pad. Gives the holes in both, and
    /// the faces whose normals point into the material.
    fn neck(&mut self, neck: &Neck, [outside, inside]: [&Surface; 2], raised: Option<&Surface>, from: Vector, way: Vector) -> ([Step; 2], Vec<usize>) {
        let outer = neck.bore + neck.wall;
        let far = add(exit(outside, from, way), scale(way, neck.out));
        let mut inwards = Vec::new();
        let (hole, foot) = match (neck.pad, raised) {
            (Some([wide, _]), Some(raised)) => {
                let [low, high] = [outside, raised].map(|surface| self.junction(surface, from, way, outer + wide));
                let foot = self.junction(raised, from, way, outer);
                self.tube("pad side", from, way, outer + wide, [low, high], Vec::new());
                self.face("pad", raised.clone(), vec![vec![high], reversed(&[foot])]);
                (low, foot)
            }
            _ => {
                let foot = self.junction(outside, from, way, outer);
                (foot, foot)
            }
        };
        let ends = [outer, neck.bore].map(|radius| self.circle(far, way, radius));
        self.tube("neck", from, way, outer, [foot, ends[0]], Vec::new());
        self.face("neck end", plane(far, way), vec![vec![ends[0]], reversed(&[ends[1]])]);
        let (mouth, start) = match neck.within {
            Some(deep) => {
                let near = add(exit(inside, from, way), scale(way, -deep));
                let rings = [outer, neck.bore].map(|radius| self.circle(near, way, radius));
                let mouth = self.junction(inside, from, way, outer);
                self.tube("neck within", from, way, outer, [rings[0], mouth], Vec::new());
                self.face("neck end within", plane(near, scaled(way, -1.0)), vec![reversed(&[rings[0]]), vec![rings[1]]]);
                (mouth, rings[1])
            }
            None => {
                let mouth = self.junction(inside, from, way, neck.bore);
                (mouth, mouth)
            }
        };
        inwards.push(self.tube("bore", from, way, neck.bore, [start, ends[1]], Vec::new()));
        ([hole, mouth], inwards)
    }

    /// Makes one solid of all faces that belong to none, as `body` does.
    fn solid(self, name: &str, inwards: &[usize]) -> Model {
        let mut maker = self;
        maker.body(name, BodyKind::Solid, inwards);
        maker.finished(name)
    }
}

/// A cylindrical shell around z of an inner radius, a wall and a length, with a neck towards x at its middle
pub fn shell_with_neck([radius, wall, length]: [f64; 3], neck: &Neck) -> Model {
    let mut maker = Maker::default();
    let [inside, outside] = [radius, radius + wall].map(|radius| cylinder([0.0; 3], Z, radius));
    let raised = neck.pad.map(|[_, thick]| cylinder([0.0; 3], Z, radius + wall + thick));
    let (s, c) = neck.tilt.to_radians().sin_cos();
    let way = [c, 0.0, s];
    // So that the axis goes through the middle of the wall at the height 0
    let deep = ((radius + wall / 2.0).powi(2) - neck.aside * neck.aside).sqrt();
    let from = [0.0, neck.aside, -deep * s / c];
    let (holes, mut inwards) = maker.neck(neck, [&outside, &inside], raised.as_ref(), from, way);
    let ends = [-length / 2.0, length / 2.0];
    for (radius, hole) in [(radius + wall, holes[0]), (radius, holes[1])] {
        let rims = ends.map(|z| maker.circle([0.0, 0.0, z], Z, radius));
        let face = maker.tube(if hole == holes[0] { "outside" } else { "inside" }, [0.0; 3], Z, radius, rims, vec![reversed(&[hole])]);
        if hole == holes[1] {
            inwards.push(face);
        }
    }
    for (z, normal) in [(ends[0], scaled(Z, -1.0)), (ends[1], Z)] {
        let [a, b] = [radius + wall, radius].map(|radius| maker.circle([0.0, 0.0, z], Z, radius));
        let loops = if z > 0.0 { vec![vec![a], reversed(&[b])] } else { vec![reversed(&[a]), vec![b]] };
        maker.face("rim", plane([0.0, 0.0, z], normal), loops);
    }
    maker.solid("shell with neck", &inwards)
}

/// A head like `head_solid`, with a neck through its crown. It goes along z, or straight away from the crown's centre if `is_radial`.
pub fn head_with_neck([inner, wall, crown, knuckle, skirt]: [f64; 5], neck: &Neck, is_radial: bool) -> Model {
    let mut maker = Maker::default();
    let profile = head(inner, wall, crown, knuckle, skirt);
    let centre = [0.0, 0.0, profile[3].0[1] - crown - wall];
    let [inside, outside] = [crown, crown + wall].map(|radius| ball(centre, Z, radius));
    let raised = neck.pad.map(|[_, thick]| ball(centre, Z, crown + wall + thick));
    let top = [neck.aside, 0.0, centre[2] + (crown * crown - neck.aside * neck.aside).sqrt()];
    let (from, way) = if is_radial { (centre, unit(sub(top, centre)).expect("they differ")) } else { ([neck.aside, 0.0, centre[2]], Z) };
    let (holes, mut inwards) = maker.neck(neck, [&outside, &inside], raised.as_ref(), from, way);
    inwards.extend(maker.lathe("outside", &profile[..4], false));
    let last = maker.draft.faces.len() - 1;
    maker.draft.faces[last].loops.extend([reversed(&[holes[0]])]);
    let mut second = profile[4..].to_vec();
    second.push(profile[0]);
    inwards.extend(maker.lathe("inside", &second, false));
    maker.draft.faces[last + 1].loops.extend([reversed(&[holes[1]])]);
    maker.solid("head with neck", &inwards)
}

/// A flange around z whose sealing face is at the bottom
#[derive(Clone, Copy, Debug)]
pub struct Flange {
    /// 0 for a blind one
    pub bore: f64,
    pub radius: f64,
    pub thick: f64,
    /// The radius and the height of a raised face
    pub face: Option<[f64; 2]>,
    /// The outer radius of a conical hub at its foot and at its end, and its height
    pub hub: Option<[f64; 3]>,
    /// How many bolts there are, on which radius, and the radius of their holes
    pub bolts: (usize, f64, f64),
}

pub fn flange(part: &Flange) -> Model {
    let mut maker = Maker::default();
    let mut profile = Vec::new();
    let start = part.face.map_or(0.0, |face| -face[1]);
    profile.push([part.bore, start]);
    if let Some([radius, _]) = part.face {
        profile.extend([[radius, start], [radius, 0.0]]);
    }
    let below = profile.len() - 1;
    profile.extend([[part.radius, 0.0], [part.radius, part.thick]]);
    let above = profile.len() - 1;
    let end = match part.hub {
        Some([foot, end, height]) => {
            profile.extend([[foot, part.thick], [end, part.thick + height]]);
            part.thick + height
        }
        None => part.thick,
    };
    profile.push([part.bore, end]);
    let profile: Vec<([f64; 2], Bend)> = profile.into_iter().map(|corner| (corner, Bend::Straight)).collect();
    let mut inwards = maker.lathe("flange", &profile, part.bore > 0.0);
    let (count, circle, radius) = part.bolts;
    for k in 0..count {
        let (s, c) = ((k as f64 + 0.5) * TAU / count as f64).sin_cos();
        let rings = [0.0, part.thick].map(|z| maker.circle([circle * c, circle * s, z], Z, radius));
        maker.draft.faces[below].loops.push(vec![rings[0]]);
        maker.draft.faces[above].loops.push(reversed(&[rings[1]]));
        inwards.push(maker.tube("bolt hole", [circle * c, circle * s, 0.0], Z, radius, rings, Vec::new()));
    }
    maker.solid("flange", &inwards)
}

/// A head like `head_solid` with a skirt around it, flush with the shell outside. `ring` is how far a base ring reaches to both sides, and its
/// height.
pub fn head_with_skirt([inner, wall, crown, knuckle, flange]: [f64; 5], [skirt, length]: [f64; 2], ring: Option<[f64; 2]>) -> Model {
    let mut maker = Maker::default();
    let profile = head(inner, wall, crown, knuckle, flange);
    let (outer, within) = (inner + wall, inner + wall - skirt);
    // Where the skirt leaves the knuckle, or the crown if it is thicker than the knuckle is wide
    let (crowns, knuckles) = (profile[3].0[1] - crown - wall, [inner - knuckle, flange]);
    let is_on_crown = within < profile[2].0[0];
    let (centre, radius) = if is_on_crown { ([0.0, crowns], crown + wall) } else { (knuckles, knuckle + wall) };
    let foot = [within, centre[1] + (radius.powi(2) - (within - centre[0]).powi(2)).sqrt()];
    let end = flange + length;
    let mut outside = vec![profile[0].0];
    match ring {
        Some([wide, high]) => outside.extend([
            [outer, end - high], [outer + wide, end - high], [outer + wide, end], [within - wide, end], [within - wide, end - high], [within, end - high],
        ]),
        None => outside.extend([[outer, end], [within, end]]),
    }
    let mut outside: Vec<([f64; 2], Bend)> = outside.into_iter().map(|corner| (corner, Bend::Straight)).collect();
    outside.push((foot, Bend::Left(centre)));
    outside.extend(&profile[if is_on_crown { 3 } else { 2 }..4]);
    let mut inwards = maker.lathe("outside", &outside, false);
    let mut second = profile[4..].to_vec();
    second.push(profile[0]);
    inwards.extend(maker.lathe("inside", &second, false));
    maker.solid("head with skirt", &inwards)
}
