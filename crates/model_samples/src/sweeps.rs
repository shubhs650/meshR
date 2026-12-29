//! Solids that are stacks of layers, and some that aren't

use std::f64::consts::PI;

use geom_api::BodyKind;
use geom_api::vector::{Vector, add, distance};
use geom_model::{DraftBody, Model};
use geom_shape::{Basic, Kind, Place, Surface};

use crate::{Maker, Side, Step, X, Y, Z, ball, cylinder, plane, reversed, scaled};

/// What a sweep of a solid should be like
pub struct SweepSample {
    pub name: &'static str,
    pub model: Model,
    /// How many faces its source has
    pub caps: usize,
    /// The number of bands around the source and each of its holes, and of steps on the way
    pub rims: Vec<[usize; 2]>,
    /// Whether the source maps to rectangles and rings
    pub is_mapped: bool,
}

/// How a profile goes on from a corner
#[derive(Clone, Copy, Debug)]
pub enum Bend {
    Straight,
    /// Around a centre, by its distance from the axis and its height, to the left or to the right
    Left([f64; 2]),
    Right([f64; 2]),
}

impl Maker {
    /// Faces that turn around z. The profile has the distance from the axis and the height of each corner, and goes around the material
    /// counterclockwise with the distance to the right. It may begin and end on the axis. Gives the faces whose normals point into the material.
    pub fn lathe(&mut self, name: &str, profile: &[([f64; 2], Bend)], is_closed: bool) -> Vec<usize> {
        let at = |z: f64| [0.0, 0.0, z];
        let mut inwards = Vec::new();
        let count = profile.len();
        for k in 0..if is_closed { count } else { count - 1 } {
            let (([a, y], bend), ([b, z], _)) = (profile[k], profile[(k + 1) % count]);
            let mut ring = |radius: f64, height: f64| (radius > 0.0).then(|| self.circle(at(height), Z, radius));
            let (from, to) = (ring(a, y), ring(b, z));
            // As seen with the normal to the right of the way: the material is on the left, so this looks out of it.
            let mut loops: Vec<Vec<Step>> = Vec::new();
            loops.extend(from.map(|step| vec![step]));
            loops.extend(to.map(|step| reversed(&[step])));
            let (surface, is_out) = match bend {
                Bend::Straight if y == z => (plane(at(y), if b > a { scaled(Z, -1.0) } else { Z }), true),
                Bend::Straight if a == b => (cylinder(at(y), Z, a), z > y),
                Bend::Straight => (Surface::Basic(Basic { place: Place::at(at(y)), kind: Kind::Cone { radius: a, slope: (b - a) / (z - y) } }), z > y),
                Bend::Left([r, h]) | Bend::Right([r, h]) => {
                    let minor = distance([a, y, 0.0], [r, h, 0.0]);
                    let kind = if r == 0.0 { Kind::Sphere { radius: minor } } else { Kind::Torus { major: r, minor } };
                    (Surface::Basic(Basic { place: Place::at(at(h)), kind }), matches!(bend, Bend::Left(_)))
                }
            };
            if !is_out {
                inwards.push(self.draft.faces.len());
                loops = loops.iter().map(|ring| reversed(ring)).collect();
            }
            self.face(&format!("{} {}", name, k), surface, loops);
        }
        inwards
    }

    /// A bend of a pipe around z, or of a bar if its inner radius is 0
    pub fn elbow(&mut self, name: &str, [inner, outer]: [f64; 2], major: f64, angle: f64) {
        let (s, c) = angle.sin_cos();
        let ends: [(Vector, Vector, Vector); 2] = [([major, 0.0, 0.0], [0.0, 1.0, 0.0], X), ([major * c, major * s, 0.0], [-s, c, 0.0], [c, s, 0.0])];
        let mut inwards = Vec::new();
        for radius in [outer, inner].into_iter().filter(|&radius| radius > 0.0) {
            let [from, to] = ends.map(|(centre, way, side)| self.circle_from(centre, way, side, radius));
            let loops = vec![vec![from], reversed(&[to])];
            if radius == inner {
                inwards.push(self.draft.faces.len());
            }
            let surface = Surface::Basic(Basic { place: Place::at([0.0; 3]), kind: Kind::Torus { major, minor: radius } });
            self.face(if radius == inner { "inside" } else { "outside" }, surface, loops);
        }
        for (k, (centre, way, side)) in ends.into_iter().enumerate() {
            let rings: Vec<Step> = [outer, inner].into_iter().filter(|&radius| radius > 0.0).map(|radius| self.circle_from(centre, way, side, radius)).collect();
            let mut loops = vec![vec![rings[0]]];
            loops.extend(rings.get(1).map(|&step| reversed(&[step])));
            if k == 0 {
                loops = loops.iter().map(|ring| reversed(ring)).collect();
            }
            self.face("end", plane(centre, if k == 0 { scaled(way, -1.0) } else { way }), loops);
        }
        self.body(name, BodyKind::Solid, &inwards);
    }

    /// A part of a rim around z that is flat inside and on both sides, and round outside: the radius to where the round part begins, the width up to there, and the
    /// radius of the round part
    pub fn rim(&mut self, name: &str, [major, width, minor]: [f64; 3], angle: f64) {
        let profile = [[major - width, -minor], [major, -minor], [major, minor], [major - width, minor]];
        let at = |[r, z]: [f64; 2], turn: f64| [r * turn.cos(), r * turn.sin(), z];
        let along = profile.map(|corner| self.arc([0.0, 0.0, corner[1]], Z, at(corner, 0.0), at(corner, angle)));
        let ends = [0.0, angle].map(|turn| {
            let [a, b, c, d] = profile.map(|corner| at(corner, turn));
            [self.line(a, b), self.arc(at([major, 0.0], turn), [turn.sin(), -turn.cos(), 0.0], b, c), self.line(c, d), self.line(d, a)]
        });
        let mut inwards = Vec::new();
        for k in 0..4 {
            let mut ring = vec![along[k], ends[1][k]];
            ring.extend(reversed(&[ends[0][k], along[(k + 1) % 4]]));
            let surface = match k {
                0 => plane(at(profile[0], 0.0), scaled(Z, -1.0)),
                1 => Surface::Basic(Basic { place: Place::at([0.0; 3]), kind: Kind::Torus { major, minor } }),
                2 => plane(at(profile[2], 0.0), Z),
                _ => cylinder([0.0; 3], Z, major - width),
            };
            if k == 3 {
                // Its normal looks away from the axis, and so into the rim.
                inwards.push(self.draft.faces.len());
                ring = reversed(&ring);
            }
            self.face("side", surface, vec![ring]);
        }
        self.face("start", plane(at(profile[0], 0.0), [0.0, -1.0, 0.0]), vec![ends[0].to_vec()]);
        self.face("end", plane(at(profile[0], angle), [-angle.sin(), angle.cos(), 0.0]), vec![reversed(&ends[1])]);
        self.body(name, BodyKind::Solid, &inwards);
    }

    /// A cylindrical wall around z with a round hole towards x, all of whose sides are between the two surfaces
    pub fn window(&mut self, name: &str, [inner, outer]: [f64; 2], height: f64, hole: f64) {
        let start = self.draft.faces.len();
        let middle = height / 2.0;
        let mouths = [outer, inner].map(|radius| self.mouth([radius, hole], middle));
        for (radius, mouth) in [(outer, mouths[0]), (inner, mouths[1])] {
            let rims = [0.0, height].map(|z| self.circle([0.0, 0.0, z], Z, radius));
            self.tube(if radius == inner { "inside" } else { "outside" }, [0.0; 3], Z, radius, rims, vec![reversed(&[mouth])]);
        }
        for (z, normal) in [(0.0, scaled(Z, -1.0)), (height, Z)] {
            let [a, b] = [outer, inner].map(|radius| self.circle([0.0, 0.0, z], Z, radius));
            let loops = if z > 0.0 { vec![vec![a], reversed(&[b])] } else { vec![reversed(&[a]), vec![b]] };
            self.face("rim", plane([0.0, 0.0, z], normal), loops);
        }
        self.tube("hole", [0.0, 0.0, middle], X, hole, [mouths[1], mouths[0]], Vec::new());
        self.body(name, BodyKind::Solid, &[start + 1, start + 4]);
    }

    /// Makes a body of the faces since the last one, in shells of some numbers of faces.
    pub fn shells(&mut self, name: &str, counts: &[usize], inwards: &[usize]) {
        let first = self.draft.bodies.iter().flat_map(|body| body.shells.iter().flatten()).map(|side| side.0 + 1).max().unwrap_or(0);
        let mut next = first;
        let shells = counts.iter().map(|count| {
            next += count;
            (next - count..next).map(|face| (face, !inwards.contains(&face))).collect()
        }).collect();
        self.draft.bodies.push(DraftBody { name: String::from(name), kind: BodyKind::Solid, shells, edges: Vec::new(), from: Vec::new() });
    }

    pub fn finished(self, name: &str) -> Model {
        let finished = self.draft.finish().unwrap_or_else(|fault| panic!("{} can't be finished: {}", name, fault));
        assert!(finished.open.is_empty(), "{} is open: {}", name, finished.open[0]);
        finished.model
    }
}

/// The profile of a head from its rim outside to the axis and back inside: a straight flange, a knuckle and a crown. `inner` is the radius of the
/// shell, and the crown and the knuckle are given inside.
pub fn head(inner: f64, wall: f64, crown: f64, knuckle: f64, skirt: f64) -> Vec<([f64; 2], Bend)> {
    // The centre of the crown is on the axis, and that of the knuckle is below the line between them.
    let side = inner - knuckle;
    let down = ((crown - knuckle) * (crown - knuckle) - side * side).sqrt();
    let centre = skirt - down;
    // Where knuckle and crown meet, on the line through both centres
    let at = |radius: f64| [side * radius / (crown - knuckle), centre + down * radius / (crown - knuckle)];
    vec![
        ([inner + wall, 0.0], Bend::Straight),
        ([inner + wall, skirt], Bend::Left([side, skirt])),
        (at(crown + wall), Bend::Left([0.0, centre])),
        ([0.0, centre + crown + wall], Bend::Straight),
        ([0.0, centre + crown], Bend::Right([0.0, centre])),
        (at(crown), Bend::Right([side, skirt])),
        ([inner, skirt], Bend::Straight),
        ([inner, 0.0], Bend::Straight),
    ]
}

/// A head with its rim below
pub fn head_solid(inner: f64, wall: f64, crown: f64, knuckle: f64, skirt: f64) -> Model {
    let mut maker = Maker::default();
    let profile = head(inner, wall, crown, knuckle, skirt);
    // The way along the axis has no face.
    let mut inwards = maker.lathe("outside", &profile[..4], false);
    let mut second = profile[4..].to_vec();
    second.push(profile[0]);
    inwards.extend(maker.lathe("inside", &second, false));
    maker.body("head", BodyKind::Solid, &inwards);
    maker.finished("head")
}

/// A block with all twelve edges and all eight corners rounded
pub fn rounded_box(size: Vector, radius: f64) -> Maker {
    let mut maker = Maker::default();
    let inner = |k: usize, up: bool| if up { size[k] - radius } else { radius };
    let axes = [X, Y, Z];
    let far = |k: usize, up: bool| if up { axes[k] } else { scaled(axes[k], -1.0) };
    let centre = |at: [bool; 3]| [inner(0, at[0]), inner(1, at[1]), inner(2, at[2])];
    // Where the ball around a corner's centre touches the side across an axis
    let touch = |at: [bool; 3], k: usize| add(centre(at), scaled(far(k, at[k]), radius));
    for k in 0..3 {
        let (i, j) = ((k + 1) % 3, (k + 2) % 3);
        for up in [false, true] {
            let corners: Vec<Vector> = [(false, false), (true, false), (true, true), (false, true)].map(|(a, b)| {
                let mut at = [up; 3];
                (at[i], at[j]) = (a, b);
                touch(at, k)
            }).to_vec();
            let corners: Vec<Vector> = if up { corners } else { corners.into_iter().rev().collect() };
            maker.flat(&format!("flat {} {}", k, up), &corners, Vec::new());
        }
        // The four edges along this axis
        for (a, b) in [(false, false), (true, false), (true, true), (false, true)] {
            let at = |up: bool| {
                let mut at = [up; 3];
                (at[i], at[j]) = (a, b);
                at
            };
            let [low, high] = [at(false), at(true)];
            // Around the axis by the right hand
            let (from, to) = if a == b { (i, j) } else { (j, i) };
            let arcs = [low, high].map(|at| maker.arc(centre(at), axes[k], touch(at, from), touch(at, to)));
            let sides = [from, to].map(|side| maker.line(touch(low, side), touch(high, side)));
            let ring = vec![arcs[0], sides[1], (arcs[1].0, !arcs[1].1), (sides[0].0, !sides[0].1)];
            maker.face(&format!("fillet {} {} {}", k, a, b), cylinder(centre(low), axes[k], radius), vec![ring]);
        }
    }
    for number in 0..8 {
        let at = [number & 1 == 1, number & 2 == 2, number & 4 == 4];
        // Counterclockwise as seen from outside, if an even number of ways goes down
        let is_even = at.iter().filter(|up| !**up).count() % 2 == 0;
        let ring: Vec<Step> = (0..3).map(|k| {
            let axis = (k + 2) % 3;
            let (from, to) = (touch(at, k), touch(at, (k + 1) % 3));
            let z = if is_even == at[axis] { axes[axis] } else { scaled(axes[axis], -1.0) };
            let z = if is_even { z } else { scaled(z, 1.0) };
            maker.arc(centre(at), z, from, to)
        }).collect();
        let ring = if is_even { ring } else { reversed(&ring) };
        let across = add(far(0, at[0]), far(1, !at[1]));
        maker.face(&format!("corner {}", number), ball(centre(at), scaled(across, 0.5f64.sqrt()), radius), vec![ring]);
    }
    maker.body("rounded", BodyKind::Solid, &[]);
    maker
}

fn sample(name: &'static str, maker: Maker, caps: usize, rims: &[[usize; 2]], is_mapped: bool) -> SweepSample {
    SweepSample { name, model: maker.finished(name), caps, rims: rims.to_vec(), is_mapped }
}

/// Solids that can be swept
pub fn sweeps() -> Vec<SweepSample> {
    let mut all = Vec::new();
    let mut add_one = |name: &'static str, caps: usize, rims: &[[usize; 2]], is_mapped: bool, build: &dyn Fn(&mut Maker)| {
        let mut maker = Maker::default();
        build(&mut maker);
        all.push(sample(name, maker, caps, rims, is_mapped));
    };
    let plate = |maker: &mut Maker, size: Vector, holes: &[([f64; 2], f64)]| {
        let rings = |maker: &mut Maker, z: f64| holes.iter().map(|&([x, y], radius)| maker.circle([x, y, z], Z, radius)).collect::<Vec<Step>>();
        let (low, high) = (rings(maker, 0.0), rings(maker, size[2]));
        // The hole is on the left of its circle, so from above the plate is on the left of the other way round.
        maker.block(size, [low.iter().map(|&step| vec![step]).collect(), high.iter().map(|&step| reversed(&[step])).collect()]);
        let mut inwards = Vec::new();
        for (k, &([x, y], radius)) in holes.iter().enumerate() {
            inwards.push(maker.tube("hole", [x, y, 0.0], Z, radius, [low[k], high[k]], Vec::new()));
        }
        maker.body("plate", BodyKind::Solid, &inwards);
    };
    add_one("block", 1, &[[4, 1]], true, &|maker| maker.boxes("block", &[[[0.0; 3], [2.0, 1.0, 0.5]]]));
    add_one("angle", 1, &[[6, 1]], false, &|maker| maker.boxes("angle", &[[[0.0; 3], [2.0, 0.3, 0.5]], [[0.0; 3], [0.3, 1.0, 0.5]]]));
    add_one("plate with holes", 1, &[[4, 1], [1, 1], [1, 1], [1, 1]], false, &|maker| {
        plate(maker, [2.0, 1.0, 0.1], &[([0.4, 0.5], 0.2), ([1.0, 0.3], 0.1), ([1.5, 0.6], 0.25)]);
    });
    add_one("bar", 1, &[[1, 1]], false, &|maker| {
        maker.turned(&[(0.3, 0.0), (0.3, 2.0)]);
        maker.body("bar", BodyKind::Solid, &[]);
    });
    // The tip of a cone is a vertex on no edge.
    add_one("bar with a cup", 1, &[[1, 1]], false, &|maker| {
        let inwards = maker.lathe("bar", &[([0.0, 0.0], Bend::Straight), ([0.5, 0.0], Bend::Straight), ([0.5, 1.5], Bend::Straight), ([0.0, 1.2], Bend::Straight)], false);
        maker.body("bar", BodyKind::Solid, &inwards);
    });
    add_one("prism", 1, &[[3, 1]], false, &|maker| {
        maker.prism(&[Side::Straight([0.0; 3]), Side::Straight([1.0, 0.0, 0.0]), Side::Straight([0.3, 0.8, 0.0])], 0.6);
        maker.body("prism", BodyKind::Solid, &[]);
    });
    add_one("tube", 1, &[[1, 1], [1, 1]], true, &|maker| maker.hoop("tube", &[[0.9, 0.0], [1.0, 0.0], [1.0, 2.0], [0.9, 2.0]]));
    add_one("thin tube", 1, &[[1, 1], [1, 1]], true, &|maker| maker.hoop("tube", &[[0.998, 0.0], [1.0, 0.0], [1.0, 2.0], [0.998, 2.0]]));
    add_one("cone", 1, &[[1, 1], [1, 1]], true, &|maker| maker.hoop("cone", &[[0.95, 0.0], [1.0, 0.0], [0.5, 1.0], [0.45, 1.0]]));
    // A tube, a cone and a tube, whose walls all meet at circles across from each other
    add_one("reducer", 3, &[[1, 1], [1, 1]], true, &|maker| {
        maker.hoop("reducer", &[[0.95, 0.0], [1.0, 0.0], [1.0, 0.5], [0.6, 1.3], [0.6, 1.8], [0.55, 1.8], [0.55, 1.28], [0.95, 0.48]]);
    });
    add_one("ring with bevels", 1, &[[1, 3], [1, 3]], true, &|maker| {
        maker.hoop("ring", &[[1.0, 0.1], [1.1, 0.0], [1.5, 0.0], [1.6, 0.1], [1.6, 0.9], [1.5, 1.0], [1.1, 1.0], [1.0, 0.9]]);
    });
    add_one("window", 1, &[[1, 1], [1, 1], [1, 1]], false, &|maker| maker.window("window", [0.95, 1.0], 2.0, 0.3));
    add_one("thin window", 1, &[[1, 1], [1, 1], [1, 1]], false, &|maker| maker.window("window", [0.996, 1.0], 2.0, 0.5));
    add_one("elbow", 1, &[[1, 1], [1, 1]], true, &|maker| maker.elbow("elbow", [0.25, 0.3], 1.0, PI / 2.0));
    add_one("return bend", 1, &[[1, 1], [1, 1]], true, &|maker| maker.elbow("elbow", [0.25, 0.3], 1.0, PI));
    add_one("bent bar", 1, &[[1, 1]], false, &|maker| maker.elbow("bar", [0.0, 0.3], 1.0, 1.5 * PI));
    // Its round side bulges to the left at one end and to the right at the other one.
    add_one("half rim", 1, &[[4, 1]], false, &|maker| maker.rim("rim", [1.0, 0.15, 0.15], PI));
    add_one("closed box", 6, &[], true, &|maker| {
        maker.boxes("outer", &[[[0.0; 3], [2.0, 1.0, 1.0]]]);
        let outer = maker.draft.bodies.pop().expect("a body");
        maker.boxes("inner", &[[[0.1; 3], [1.9, 0.9, 0.9]]]);
        let inner = maker.draft.bodies.pop().expect("a body");
        let count = outer.shells[0].len();
        let inwards: Vec<usize> = inner.shells[0].iter().filter(|side| side.0 >= count).map(|side| side.0).collect();
        maker.shells("box", &[count, inwards.len()], &inwards);
    });
    add_one("closed vessel", 5, &[], false, &|maker| {
        // One head above and the other one below, by the same profile
        let profile = head(1.0, 0.05, 1.8, 0.3, 0.5);
        let mirror = |([r, z], bend): ([f64; 2], Bend)| ([r, -z], bend);
        let flip = |bend: Bend| match bend {
            Bend::Left([r, z]) => Bend::Left([r, -z]),
            Bend::Right([r, z]) => Bend::Right([r, -z]),
            other => other,
        };
        let side = |upper: &[([f64; 2], Bend)]| {
            // From the axis below to the axis above. A bend belongs to the corner before it.
            let count = upper.len();
            let mut whole: Vec<([f64; 2], Bend)> = (1..count).rev().map(|k| (mirror(upper[k]).0, flip(upper[k - 1].1))).collect();
            whole.pop();
            whole.push((mirror(upper[1]).0, Bend::Straight));
            whole.extend_from_slice(&upper[1..]);
            whole
        };
        maker.lathe("outside", &side(&profile[..4]), false);
        let outer = maker.draft.faces.len();
        let inside: Vec<([f64; 2], Bend)> = {
            // The inside as if it were an outside, and then seen from the other side
            let own: Vec<([f64; 2], Bend)> = head(1.0, 0.0, 1.8, 0.3, 0.5)[..4].to_vec();
            side(&own)
        };
        maker.lathe("inside", &inside, false);
        let inwards: Vec<usize> = (outer..maker.draft.faces.len()).collect();
        maker.shells("vessel", &[outer, inwards.len()], &inwards);
    });
    all.push(SweepSample { name: "head", model: head_solid(1.0, 0.05, 1.8, 0.3, 0.2), caps: 3, rims: vec![[1, 1]], is_mapped: false });
    all.push(SweepSample { name: "thin head", model: head_solid(1.0, 0.004, 2.0, 0.12, 0.1), caps: 3, rims: vec![[1, 1]], is_mapped: false });
    all
}

/// Solids that can't be swept without a cut, with what the reason has to name
pub fn no_sweeps() -> Vec<(&'static str, Model, &'static str)> {
    let mut all = Vec::new();
    let mut add_one = |name: &'static str, word: &'static str, build: &dyn Fn(&mut Maker)| {
        let mut maker = Maker::default();
        build(&mut maker);
        all.push((name, maker.finished(name), word));
    };
    add_one("lug on a plate", "270 degrees", &|maker| maker.boxes("plate", &[[[0.0; 3], [2.0, 1.0, 0.1]], [[0.8, 0.4, 0.0], [1.2, 0.6, 0.4]]]));
    add_one("collar on a tube", "270 degrees", &|maker| {
        maker.hoop("tube", &[[0.9, 0.0], [1.0, 0.0], [1.0, 1.0], [1.2, 1.0], [1.2, 1.2], [1.0, 1.2], [1.0, 2.0], [0.9, 2.0]]);
    });
    add_one("tube with a groove", "270 degrees", &|maker| {
        maker.hoop("tube", &[[0.8, 0.0], [1.0, 0.0], [1.0, 1.0], [0.9, 1.0], [0.9, 1.2], [1.0, 1.2], [1.0, 2.0], [0.8, 2.0]]);
    });
    // No inner corner, but no way through either
    add_one("tapered plug", "isn't a stack", &|maker| {
        maker.lathe("plug", &[([0.0, 0.0], Bend::Straight), ([1.0, 0.0], Bend::Left([0.0, 0.0])), ([0.0, 1.0], Bend::Straight)], false);
        maker.body("dome", BodyKind::Solid, &[]);
    });
    // A half of a bar lies on its flat side, which is in three strips. From the one in the middle a way leads up to the round side, but the two others
    // are walls of it that go straight on from it. An element there would have an angle of 180 degrees. Along the bar, one end has an edge across it
    // and the other has none.
    add_one("half a bar on three strips", "180 degrees", &|maker| {
        let (along, down) = ([0.0, 1.0, 0.0], [0.0, 0.0, -1.0]);
        let (middle, top) = ([0.0; 3], [0.0, 0.0, 1.0]);
        let across = [-1.0, -0.4, 0.4, 1.0].map(|x| [x, 0.0, 0.0]);
        let far_off = |at: Vector| add(at, scaled(along, 2.0));
        let back = |step: Step| (step.0, !step.1);
        let rails = across.map(|at| maker.line(at, far_off(at)));
        let near = [[across[0], across[1]], [across[1], middle], [middle, across[2]], [across[2], across[3]]].map(|[a, b]| maker.line(a, b));
        let far = [0, 1, 2].map(|k| maker.line(far_off(across[k]), far_off(across[k + 1])));
        let post = maker.line(middle, top);
        let arcs = [maker.arc(middle, along, across[0], top), maker.arc(middle, along, top, across[3])];
        let bow = maker.arc(far_off(middle), along, far_off(across[0]), far_off(across[3]));
        maker.face("left strip", plane(middle, down), vec![vec![rails[0], far[0], back(rails[1]), back(near[0])]]);
        maker.face("strip", plane(middle, down), vec![vec![rails[1], far[1], back(rails[2]), back(near[2]), back(near[1])]]);
        maker.face("right strip", plane(middle, down), vec![vec![rails[2], far[2], back(rails[3]), back(near[3])]]);
        maker.face("near left", plane(middle, scaled(along, -1.0)), vec![vec![near[0], near[1], post, back(arcs[0])]]);
        maker.face("near right", plane(middle, scaled(along, -1.0)), vec![vec![near[2], near[3], back(arcs[1]), back(post)]]);
        maker.face("far", plane(far_off(middle), along), vec![vec![bow, back(far[2]), back(far[1]), back(far[0])]]);
        maker.face("round", cylinder(middle, along, 1.0), vec![vec![arcs[0], arcs[1], rails[3], back(bow), back(rails[0])]]);
        maker.body("half", BodyKind::Solid, &[]);
    });
    all
}

/// A round bar along y with two flat sides, 2 apart. The round ones between them go on to `turn` from the top and from the bottom, and their axes are `apart`. An edge across one end and none
/// across the other keep it from being swept along itself.
pub fn flat_bar(turn: f64, apart: f64, long: f64) -> Model {
    let mut maker = Maker::default();
    let along = [0.0, 1.0, 0.0];
    let radius = 1.0 / turn.sin();
    let high = 0.5 * apart + radius * turn.cos();
    let axes = [0.5 * apart, -0.5 * apart].map(|z| [0.0, 0.0, z]);
    let far_off = |at: Vector| add(at, scaled(along, long));
    let back = |step: Step| (step.0, !step.1);
    // From below on the left around by the right hand
    let corners = [[-1.0, 0.0, -high], [-1.0, 0.0, high], [1.0, 0.0, high], [1.0, 0.0, -high]];
    let [low, top] = [-0.5 * apart - radius, 0.5 * apart + radius].map(|z| [0.0, 0.0, z]);
    let rails = corners.map(|at| maker.line(at, far_off(at)));
    let near = [
        maker.line(corners[0], corners[1]),
        maker.arc(axes[0], along, corners[1], top),
        maker.arc(axes[0], along, top, corners[2]),
        maker.line(corners[2], corners[3]),
        maker.arc(axes[1], along, corners[3], low),
        maker.arc(axes[1], along, low, corners[0]),
    ];
    let post = maker.line(low, top);
    let far = [
        maker.line(far_off(corners[0]), far_off(corners[1])),
        maker.arc(far_off(axes[0]), along, far_off(corners[1]), far_off(corners[2])),
        maker.line(far_off(corners[2]), far_off(corners[3])),
        maker.arc(far_off(axes[1]), along, far_off(corners[3]), far_off(corners[0])),
    ];
    let round = |axis: Vector| cylinder(axis, along, radius);
    let front = || plane([0.0; 3], scaled(along, -1.0));
    maker.face("left", plane(corners[0], [-1.0, 0.0, 0.0]), vec![vec![near[0], rails[1], back(far[0]), back(rails[0])]]);
    maker.face("above", round(axes[0]), vec![vec![near[1], near[2], rails[2], back(far[1]), back(rails[1])]]);
    maker.face("right", plane(corners[2], X), vec![vec![near[3], rails[3], back(far[2]), back(rails[2])]]);
    maker.face("below", round(axes[1]), vec![vec![near[4], near[5], rails[0], back(far[3]), back(rails[3])]]);
    maker.face("near left", front(), vec![vec![post, back(near[1]), back(near[0]), back(near[5])]]);
    maker.face("near right", front(), vec![vec![back(post), back(near[4]), back(near[3]), back(near[2])]]);
    maker.face("far", plane(far_off([0.0; 3]), along), vec![far.to_vec()]);
    maker.body("bar", BodyKind::Solid, &[]);
    maker.finished("a bar with flat sides")
}
