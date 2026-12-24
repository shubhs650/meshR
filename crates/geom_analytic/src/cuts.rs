//! Changes to a part that is there already: round holes through it, and nozzles on its side.
//!
//! Both check, before they change anything, that the new surfaces reach none of the old ones except where they should.
//! The check halves patches of the old faces until each is known to be clear, so it is as good as its bounds, and
//! refuses what is closer than it can tell.

use std::f64::consts::{PI, TAU};

use arena::Id;
use fault::{BAD_REQUEST, Fault, Reason, Subject};
use geom_api::vector::{Vector, add, dot, scale, sub};
use geom_api::{Edge, Extent, Face, FaceUse};

use crate::curve::Curve;
use crate::model::{EdgeShape, FORMULA, FaceShape, Model, NOT_WITHIN, Part, combined, formula};
use geom_shape::Place;
use crate::shapes::{check, flat_range, outward, ring};
use crate::solid::Solid;
use geom_shape::{Basic as Surface, Kind, full_turn};

/// A nozzle, with its distance from the shell's axis, that takes up more than `WIDEST` of the shell's inner radius.
/// The curve where the two meet would have a crease or almost one.
pub const NOZZLE_TOO_WIDE: Reason = Reason("nozzle-too-wide");

const WIDEST: f64 = 0.95;

/// A nozzle on a cylindrical shell, set in, and flush with the shell's inside.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Nozzle {
    /// Where it points to, as an angle around the shell's axis
    pub angle: f64,
    /// Of its axis, along the shell's
    pub height: f64,
    /// How far its axis passes by the shell's, towards larger angles. It is 0 for a radial nozzle.
    pub offset: f64,
    pub inner: f64,
    pub outer: f64,
    /// Of its end from the shell's axis
    pub length: f64,
}

/// Holes at equal distances on a circle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bolts {
    pub count: u32,
    /// The radius of the circle on which their centres lie
    pub circle: f64,
    /// Of each hole
    pub radius: f64,
    /// The angle of the first one
    pub first: f64,
}

/// The integral of a smooth function over a full turn. Equal steps converge faster than any power of their number.
fn around(f: impl Fn(f64) -> f64) -> Extent {
    let mut count = 32usize;
    let (mut sum, mut size) = (0.0, 0.0);
    for k in 0..count {
        let value = f(TAU * k as f64 / count as f64);
        sum += value;
        size += value.abs();
    }
    let mut result = TAU * sum / count as f64;
    loop {
        for k in 0..count {
            let value = f(TAU * (k as f64 + 0.5) / count as f64);
            sum += value;
            size += value.abs();
        }
        count *= 2;
        let finer = TAU * sum / count as f64;
        // The coarser one's error, which is about the square root of the finer one's
        let change = (finer - result).abs();
        let rounding = FORMULA * TAU * size / count as f64;
        result = finer;
        if change <= rounding || count >= 1 << 14 {
            return Extent { value: result, error: change + rounding };
        }
    }
}

/// The height of a saddle above the plane through the shell's axis, at an angle around the nozzle
fn height_at(shell: f64, nozzle: f64, offset: f64, t: f64) -> f64 {
    let away = offset + nozzle * t.cos();
    ((shell - away) * (shell + away)).sqrt()
}

fn too_close(name: &str, what: &str, place: Vector) -> Fault {
    Fault::new(NOT_WITHIN, Subject::Request, format!("{} reaches {}, or almost", name, what)).at(place)
}

/// The shell that has both faces. If they are in two, as the outside and a cavity are, the new opening makes them one.
fn joined(shells: &mut Vec<Vec<FaceUse>>, faces: [Id<Face>; 2]) -> &mut Vec<FaceUse> {
    let place = |shells: &Vec<Vec<FaceUse>>, face: Id<Face>| {
        shells.iter().position(|shell| shell.iter().any(|face_use| face_use.face == face)).expect("the part has the face")
    };
    if place(shells, faces[0]) != place(shells, faces[1]) {
        let mut other = shells.remove(place(shells, faces[1]));
        let first = place(shells, faces[0]);
        shells[first].append(&mut other);
    }
    let first = place(shells, faces[0]);
    &mut shells[first]
}

impl Model {
    fn face_use(&self, name: &str, part: &Part, face: Id<Face>) -> Result<FaceUse, Fault> {
        part.shells.iter().flatten().find(|face_use| face_use.face == face).copied().ok_or_else(|| {
            let detail = format!("{} is meant for a face that its part doesn't have", name);
            Fault::new(BAD_REQUEST, Subject::Face(face.number()), detail)
        })
    }

    /// The tool leaves every face of the part alone, but for the two that it cuts. The loops of those are clear of it as
    /// well, since each of their edges belongs to another face too.
    fn check_clear(&self, name: &str, part: &Part, tool: &Solid, cut: [Id<Face>; 2]) -> Result<(), Fault> {
        for face_use in part.shells.iter().flatten() {
            if !cut.contains(&face_use.face) {
                let [u, v] = self.faces[face_use.face.index()].range;
                self.check_patch(name, part, tool, face_use.face, [[u.low, u.high], [v.low, v.high]], 0)?;
            }
        }
        Ok(())
    }

    /// Halves the patch until each piece is away from the tool, or isn't on the part's boundary.
    fn check_patch(
        &self, name: &str, part: &Part, tool: &Solid, face: Id<Face>, patch: [[f64; 2]; 2], depth: u32,
    ) -> Result<(), Fault> {
        let surface = &self.faces[face.index()].surface;
        let middle = surface.at([(patch[0][0] + patch[0][1]) / 2.0, (patch[1][0] + patch[1][1]) / 2.0]).point;
        let stretch = surface.stretch(patch[1]);
        let reach = [stretch[0] * (patch[0][1] - patch[0][0]) / 2.0, stretch[1] * (patch[1][1] - patch[1][0]) / 2.0];
        let radius = reach[0] + reach[1];
        if tool.excess(middle) > radius || part.solid.excess(middle).abs() > radius {
            return Ok(());
        }
        if depth == 48 {
            return Err(too_close(name, &self.topology.faces[face].name, middle));
        }
        let long = if reach[0] > reach[1] { 0 } else { 1 };
        let half = (patch[long][0] + patch[long][1]) / 2.0;
        let (mut low, mut high) = (patch, patch);
        low[long][1] = half;
        high[long][0] = half;
        self.check_patch(name, part, tool, face, low, depth + 1)?;
        self.check_patch(name, part, tool, face, high, depth + 1)
    }

    /// Adds a loop that cuts a piece of the given area out of a face.
    fn cut_out(&mut self, face: Id<Face>, edge: Id<Edge>, is_forward: bool, area: Extent) {
        self.topology.faces[face].loops.push(ring(edge, is_forward));
        let shape = &mut self.faces[face.index()];
        shape.area = combined(shape.area, -1.0, area);
    }

    /// A round hole of the given radius from one flat face straight through to another, which has to be parallel. Its
    /// axis passes through `at`. Nothing else may be nearer to its axis than the radius, also for a radius beyond each
    /// of the two faces.
    pub fn drill(&mut self, part: Part, name: &str, faces: [Id<Face>; 2], at: Vector, radius: f64) -> Result<Part, Fault> {
        check(name, &[radius])?;
        let mut flat = [Place::HOME; 2];
        for k in 0..2 {
            let face_use = self.face_use(name, &part, faces[k])?;
            let surface = self.faces[faces[k].index()].surface;
            if !matches!(surface.kind, Kind::Plane) {
                let detail = format!("{} needs a flat face to start or end at", name);
                return Err(Fault::new(BAD_REQUEST, Subject::Face(faces[k].number()), detail));
            }
            // With the normal out of the material
            flat[k] = surface.place;
            if !face_use.is_outward {
                flat[k].z = scale(flat[k].z, -1.0);
            }
        }
        let axis = scale(flat[0].z, -1.0);
        let start = add(at, scale(axis, dot(sub(flat[0].origin, at), axis)));
        let depth = dot(sub(flat[1].origin, start), axis);
        if dot(axis, flat[1].z) < 1.0 - 1e-12 || !(depth > 0.0) {
            let detail = format!("{} needs two parallel faces with material between them", name);
            return Err(Fault::new(BAD_REQUEST, Subject::Face(faces[1].number()), detail));
        }
        let place = Place::along(start, axis, flat[0].x).expect("a plane's axes are at right angles");
        let tool = Solid::Cone { place: place.moved([0.0, 0.0, -radius]), radius, slope: 0.0, height: depth + 2.0 * radius };
        let circles = [place, place.moved([0.0, 0.0, depth])];
        self.check_clear(name, &part, &tool, faces)?;
        // Nothing crosses the hole's side, so one point of it tells of all.
        let beside = place.point([radius, 0.0, depth / 2.0]);
        if part.solid.excess(beside) >= 0.0 {
            return Err(too_close(name, "a place without material", beside));
        }

        let rims = [0, 1].map(|k| self.add_circle(format!("{}.rim{}", name, k), circles[k], radius));
        for k in 0..2 {
            // The hole's edge turns clockwise about the face's own normal.
            let is_forward = dot(self.faces[faces[k].index()].surface.place.z, axis) < 0.0;
            self.cut_out(faces[k], rims[k], is_forward, formula(PI * radius * radius));
        }
        let shape = FaceShape {
            surface: Surface { place, kind: Kind::Cylinder { radius } },
            range: [full_turn(), flat_range(0.0, depth)],
            area: formula(TAU * radius * depth),
        };
        let side = self.add_face(format!("{}.side", name), vec![ring(rims[0], true), ring(rims[1], false)], Vec::new(), shape);
        let mut shells = part.shells;
        joined(&mut shells, faces).push(FaceUse { face: side, is_outward: false });
        Ok(Part {
            shells,
            solid: Solid::Without(Box::new(part.solid), Box::new(tool)),
            volume: combined(part.volume, -1.0, formula(PI * radius * radius * depth)),
        })
    }

    /// A tube with bolt holes along its axis, named `NAME.bolt0` and so on.
    pub fn flange(
        &mut self, name: &str, place: Place, inner: f64, outer: f64, height: f64, bolts: Bolts,
    ) -> Result<Part, Fault> {
        let mut part = self.tube(name, place, inner, outer, height)?;
        let faces = ["bottom", "top"].map(|end| self.last_face(&format!("{}.{}", name, end)));
        for k in 0..bolts.count {
            let angle = bolts.first + TAU * k as f64 / bolts.count as f64;
            let at = place.point([bolts.circle * angle.cos(), bolts.circle * angle.sin(), 0.0]);
            part = self.drill(part, &format!("{}.bolt{}", name, k), faces, at, bolts.radius)?;
        }
        Ok(part)
    }

    fn last_face(&self, name: &str) -> Id<Face> {
        self.topology.faces.ids().filter(|&face| self.topology.faces[face].name == name).last().expect("it was just added")
    }

    /// Sets a nozzle into a cylindrical wall, whose bore opens to the inside. `inside` and `outside` are the wall's
    /// faces, about one axis. The nozzle's height counts from the origin of the outer one.
    pub fn nozzle(&mut self, part: Part, name: &str, inside: Id<Face>, outside: Id<Face>, nozzle: Nozzle) -> Result<Part, Fault> {
        let Nozzle { angle, height, offset, inner, outer, length } = nozzle;
        check(name, &[inner, outer, length])?;
        if !(inner < outer && angle.is_finite() && height.is_finite() && offset.is_finite()) {
            let detail = format!("{} can't be made from {:?}", name, nozzle);
            return Err(Fault::new(BAD_REQUEST, Subject::Request, detail));
        }
        let mut radii = [0.0; 2];
        for (k, face) in [inside, outside].into_iter().enumerate() {
            let is_outward = self.face_use(name, &part, face)?.is_outward;
            match self.faces[face.index()].surface.kind {
                Kind::Cylinder { radius } if is_outward == (k == 1) => radii[k] = radius,
                _ => {
                    let detail = format!("{} needs the {} of a cylindrical wall", name, ["inside", "outside"][k]);
                    return Err(Fault::new(BAD_REQUEST, Subject::Face(face.number()), detail));
                }
            }
        }
        let [within, beyond] = radii;
        let (wall, bore) = (self.faces[outside.index()].surface.place, self.faces[inside.index()].surface.place);
        let [x, y, _] = wall.local(bore.origin);
        if !(within < beyond && x.abs().max(y.abs()) <= 1e-12 * beyond && dot(wall.z, bore.z).abs() >= 1.0 - 1e-12) {
            let detail = format!("{} needs the two faces of one cylindrical wall", name);
            return Err(Fault::new(BAD_REQUEST, Subject::Face(inside.number()), detail));
        }
        let reach = offset.abs() + outer;
        if reach > WIDEST * within {
            let detail = format!(
                "{} reaches {} from the shell's axis, and only {} of the shell's inner radius of {} can be used",
                name, reach, WIDEST, within
            );
            return Err(Fault::new(NOZZLE_TOO_WIDE, Subject::Face(inside.number()), detail));
        }
        // The wall bulges most where it is nearest to the plane through its axis.
        let nearest = (offset.abs() - outer).max(0.0);
        let bulge = ((beyond - nearest) * (beyond + nearest)).sqrt();
        if length <= bulge {
            let detail = format!("{} ends {} from the shell's axis, and the shell reaches {}", name, length, bulge);
            return Err(Fault::new(BAD_REQUEST, Subject::Face(outside.number()), detail));
        }

        let sideways = [-angle.sin(), angle.cos()];
        let place = Place {
            origin: wall.point([offset * sideways[0], offset * sideways[1], height]),
            x: wall.direction([sideways[0], sideways[1], 0.0]),
            y: wall.z,
            z: wall.direction([sideways[1], -sideways[0], 0.0]),
        };
        let pipe = Solid::Cone { place, radius: outer, slope: 0.0, height: length };
        let room = Solid::Cone { place, radius: outer, slope: 0.0, height: length + outer };
        let hole = Solid::Cone { place, radius: inner, slope: 0.0, height: length + inner };
        self.check_clear(name, &part, &room, [inside, outside])?;
        // Only the two faces of the wall cross the pipe's side, so one point of it in the wall and one beyond tell of all.
        let middle = (height_at(within, outer, offset, 0.0) + height_at(beyond, outer, offset, 0.0)) / 2.0;
        let beside = place.point([outer, 0.0, middle]);
        if part.solid.excess(beside) >= 0.0 {
            return Err(too_close(name, "a place without material", beside));
        }
        let outside_wall = place.point([outer, 0.0, length]);
        if part.solid.excess(outside_wall) <= 0.0 {
            return Err(too_close(name, "a place with material", outside_wall));
        }

        let end = place.moved([0.0, 0.0, length]);
        let mut shells = part.shells;
        let mut volume = part.volume;
        let mut rims = Vec::new();
        for (radius, shell, face, title, is_outward) in
            [(inner, within, inside, "inside", false), (outer, beyond, outside, "outside", true)]
        {
            let curve = Curve::Saddle { place, radius, offset, around: shell };
            let span = around(|t| {
                let first = curve.at(t).first;
                dot(first, first).sqrt()
            });
            let foot = self.add_edge(format!("{}.foot.{}", name, title), None, EdgeShape { curve, length: span });
            let rim = self.add_circle(format!("{}.rim.{}", name, title), end, radius);
            rims.push(rim);
            // Over the disc within the nozzle: strips across it have the width 2 * radius * sin t, and t runs over each
            // strip twice in a full turn.
            let strip = |t: f64| radius * radius * t.sin() * t.sin();
            let missing = around(|t| strip(t) * shell / height_at(shell, radius, offset, t));
            self.cut_out(face, foot, false, missing);
            let column = around(|t| strip(t) * (length - height_at(shell, radius, offset, t)));
            volume = combined(volume, if is_outward { 1.0 } else { -1.0 }, column);

            let near = (offset.abs() + radius).min(shell);
            let lowest = ((shell - near) * (shell + near)).sqrt();
            let shape = FaceShape {
                surface: Surface { place, kind: Kind::Cylinder { radius } },
                range: [full_turn(), flat_range(lowest, length)],
                area: around(|t| radius * (length - height_at(shell, radius, offset, t))),
            };
            let side = self.add_face(format!("{}.{}", name, title), vec![ring(foot, true), ring(rim, false)], Vec::new(), shape);
            joined(&mut shells, [outside, inside]).push(FaceUse { face: side, is_outward });
        }
        let cap = self.disc(format!("{}.end", name), end, (rims[1], outer, true), Some((rims[0], inner, true)));
        joined(&mut shells, [outside, inside]).push(outward(cap));

        // The pipe starts at the shell's axis, and what is within the wall's inside comes off again. Beyond the wall's
        // own height there is none of the pipe, so this cylinder only has to be as long as the pipe is wide.
        let inward = place.point([-offset, -2.0 * outer, 0.0]);
        let hollow = Solid::Cone {
            place: Place { origin: inward, ..wall }, radius: within, slope: 0.0, height: 4.0 * outer,
        };
        let pipe = Solid::Without(Box::new(pipe), Box::new(hollow));
        Ok(Part {
            shells,
            solid: Solid::Without(Box::new(Solid::With(Box::new(part.solid), Box::new(pipe))), Box::new(hole)),
            volume,
        })
    }
}
