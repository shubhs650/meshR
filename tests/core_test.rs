//! crates: arena fault geom_api geom_shape geom_model prep partition mesh_core mesh_hex survey pipeline checked meshcheck model_samples step_samples
//! build: release
//! Solids that turn around an axis on which they have material, and pits that do, cut around a core: what the pieces are, how good the elements get, and how many there are.

use std::collections::BTreeSet;
use std::f64::consts::{PI, TAU};

use arena::Id;
use checked::{Checked, mesh_checked};
use fault::Fault;
use geom_api::vector::{Vector, distance};
use geom_api::{Body, BodyKind, Edge, Geometry};
use geom_model::Model;
use geom_shape::{Basic, Curve, Kind, Place, Surface};
use mesh_hex::Steps;
use model_samples::{Bend, Maker, Step, X, Z, ball, changed, cylinder, plane, reversed, volume};
use partition::{NO_CUTS, WORK, cut_corners};
use pipeline::{Filling, Order, Request};
use prep::Work;
use step_samples::Random;
use survey::Wishes;

use Bend::{Left, Right, Straight};

/// The end of a shaft: how far its middle stands out, and how it goes on from there. Below 0 it is a pit.
#[derive(Clone, Copy, Debug)]
enum End {
    Flat,
    /// Up to the rim, with the radius of the ball
    Dome(f64),
    /// The same with more than half of the ball
    Ball(f64),
    /// As deep at the axis as at its edge if the slope of its bottom is 0
    Bore { radius: f64, deep: f64, slope: f64 },
    /// What a centre drill leaves: a bore that gets wider towards the end, from half of its depth on
    Centred { radius: f64, deep: f64, slope: f64, wide: f64 },
    /// A conical hole
    Sunk { radius: f64, slope: f64 },
    /// Half of a ball
    Round(f64),
    /// By how much it rises for each step inwards
    Tip(f64),
}

use End::{Ball, Bore, Centred, Dome, Flat, Round, Sunk, Tip};

const CENTRED: End = Centred { radius: 0.5, deep: 1.0, slope: 0.6, wide: 0.9 };

impl End {
    /// How far it stands out at a distance from the axis, where it is close to that
    fn height(&self, rim: f64, at: f64) -> f64 {
        match *self {
            Flat => 0.0,
            Dome(radius) => (radius * radius - at * at).sqrt() - (radius * radius - rim * rim).sqrt(),
            Ball(radius) => (radius * radius - at * at).sqrt() + (radius * radius - rim * rim).sqrt(),
            Bore { radius, deep, slope } | Centred { radius, deep, slope, .. } => -deep - slope * (radius - at),
            Sunk { radius, slope } => -slope * (radius - at),
            Round(radius) => -(radius * radius - at * at).sqrt(),
            Tip(slope) => slope * (rim - at),
        }
    }

    /// The smallest radius that an edge has here
    fn least(&self, rim: f64) -> f64 {
        match *self {
            Bore { radius, .. } | Centred { radius, .. } | Sunk { radius, .. } | Round(radius) => radius,
            _ => rim,
        }
    }

    /// The corners from the axis to the rim of a lower end, which is at the height 0
    fn corners(&self, rim: f64) -> Vec<([f64; 2], Bend)> {
        let middle = -self.height(rim, 0.0);
        match *self {
            Flat | Tip(_) => vec![([0.0, middle], Straight)],
            Dome(radius) | Ball(radius) => vec![([0.0, middle], Left([0.0, middle + radius]))],
            Bore { radius, deep, slope } => {
                let bottom = vec![([radius, deep], Straight), ([radius, 0.0], Straight)];
                [vec![([0.0, middle], Straight)], if slope == 0.0 && deep == 0.0 { Vec::new() } else { bottom }].concat()
            }
            Centred { radius, deep, wide, .. } => {
                vec![([0.0, middle], Straight), ([radius, deep], Straight), ([radius, 0.5 * deep], Straight), ([wide, 0.0], Straight)]
            }
            Sunk { radius, .. } => vec![([0.0, middle], Straight), ([radius, 0.0], Straight)],
            Round(radius) => vec![([0.0, middle], Right([0.0, 0.0])), ([radius, 0.0], Straight)],
        }
    }
}

#[derive(Clone, Debug)]
struct Shaft {
    name: &'static str,
    ends: [End; 2],
    /// The distance from the axis and the height of each corner from the lower rim to the upper one, and how it goes on from there
    side: Vec<([f64; 2], Bend)>,
    /// What the scaled Jacobian of its elements is at least
    least: f64,
}

impl Shaft {
    fn rims(&self) -> [[f64; 2]; 2] {
        [self.side[0].0, self.side[self.side.len() - 1].0]
    }

    fn add(&self, maker: &mut Maker) {
        let [low, high] = self.rims();
        let up = |[r, z]: [f64; 2]| [r, low[1] + z];
        let down = |[r, z]: [f64; 2]| [r, high[1] - z];
        let mut profile: Vec<([f64; 2], Bend)> = self.ends[0].corners(low[0]).into_iter().map(|(at, bend)| (up(at), match bend {
            Left(centre) => Left(up(centre)),
            Right(centre) => Right(up(centre)),
            Straight => Straight,
        })).collect();
        profile.extend(self.side.iter().copied());
        // The upper end is one upside down, and is gone through from the rim to the axis. How a line goes on is said at its other corner then.
        let end = self.ends[1].corners(high[0]);
        let flipped = |bend: Bend| match bend {
            Left(centre) => Left(down(centre)),
            Right(centre) => Right(down(centre)),
            Straight => Straight,
        };
        let last = profile.len() - 1;
        profile[last].1 = flipped(end[end.len() - 1].1);
        for k in (0..end.len()).rev() {
            profile.push((down(end[k].0), if k > 0 { flipped(end[k - 1].1) } else { Straight }));
        }
        let inwards = maker.lathe("shaft", &profile, false);
        maker.body(self.name, BodyKind::Solid, &inwards);
    }

    fn model(&self) -> Model {
        let mut maker = Maker::default();
        self.add(&mut maker);
        maker.finished(self.name)
    }

    /// Half of the smallest radius that anything has around the axis. A face is looked at in some places, so the bottom of a groove may be missed by a little.
    fn core(&self) -> f64 {
        let [low, high] = self.rims();
        let side = self.side.iter().map(|corner| corner.0[0]).fold(f64::INFINITY, f64::min);
        // A groove whose middle is between its corners is the deepest there.
        let bends = self.side.iter().filter_map(|corner| match corner.1 {
            Right([r, z]) => Some(r - distance([corner.0[0], corner.0[1], 0.0], [r, z, 0.0])),
            _ => None,
        }).fold(f64::INFINITY, f64::min);
        0.5 * side.min(bends).min(self.ends[0].least(low[0])).min(self.ends[1].least(high[0]))
    }

    /// How much is within a distance from the axis, by rings of its middle
    fn within(&self, radius: f64) -> f64 {
        const RINGS: usize = 2000;
        let [low, high] = self.rims();
        let step = radius / RINGS as f64;
        (0..RINGS).map(|k| {
            let at = (k as f64 + 0.5) * step;
            TAU * at * step * (high[1] - low[1] + self.ends[0].height(low[0], at) + self.ends[1].height(high[0], at))
        }).sum()
    }
}

fn shaft(name: &'static str, ends: [End; 2], side: &[([f64; 2], Bend)], least: f64) -> Shaft {
    Shaft { name, ends, side: side.to_vec(), least }
}

fn shafts() -> Vec<Shaft> {
    let plain = |r: f64, z: f64| ([r, z], Straight);
    vec![
        shaft("a round pit", [Flat, Round(1.5)], &[plain(3.0, 0.0), plain(3.0, 8.0)], 0.35),
        shaft("two round pits", [Round(2.0), Round(1.5)], &[plain(3.0, 0.0), plain(3.0, 8.0)], 0.35),
        shaft("a drilled bar", [Flat, Bore { radius: 1.0, deep: 5.0, slope: 0.6 }], &[plain(3.0, 0.0), plain(3.0, 8.0)], 0.35),
        shaft("a groove", [Flat, Flat], &[plain(3.0, 0.0), ([3.0, 3.5], Right([3.0, 4.0])), plain(3.0, 4.5), plain(3.0, 8.0)], 0.35),
        shaft("a pin with round ends", [Dome(4.0), Dome(2.5)], &[plain(2.0, 0.0), plain(2.0, 3.0), plain(1.6, 3.0), plain(1.6, 4.0), plain(2.4, 4.0), plain(2.4, 9.0)], 0.35),
        shaft("a stepped shaft with a tip", [Tip(0.3), Flat], &[plain(2.0, 0.0), plain(2.0, 4.0), plain(3.0, 5.0), plain(3.0, 7.0), plain(1.5, 7.0), plain(1.5, 10.0)], 0.35),
        shaft("a ball on a neck", [Flat, Ball(2.5)], &[plain(3.0, 0.0), ([3.0, 0.7], Right([3.0, 1.0])), plain(3.0, 1.3), plain(3.0, 2.0), plain(1.3, 3.0), plain(1.3, 4.0)], 0.3),
        shaft("a thermowell", [Dome(1.8), Bore { radius: 0.7, deep: 13.0, slope: 0.6 }], &[plain(1.5, 0.0), plain(2.0, 12.0), plain(4.0, 12.0), plain(4.0, 14.0)], 0.35),
    ]
}

fn judge(model: &Model, body: Id<Body>) -> Result<f64, Fault> {
    pipeline::strain(model, body, 0.5, Steps::Any)
}

fn lacking(model: &Model, body: Id<Body>) -> Vec<partition::Lack> {
    pipeline::lacking(model, body).into_iter().map(|lack| match lack {
        pipeline::Lack::Vertices(list) => partition::Lack::Vertices(list.into_iter().map(|own| (own.edge, own.at)).collect()),
        pipeline::Lack::Lines(list) => partition::Lack::Lines(list.into_iter().map(|own| partition::Line { edge: own.edge, faces: own.faces, places: own.places }).collect()),
    }).collect()
}

fn cut(name: &str, model: &Model) -> Result<Model, Fault> {
    let mut work = Work::new(model.clone(), Vec::new());
    cut_corners(&mut work, &[0], &[&judge], &lacking, WORK, false)?;
    let after = work.model().clone();
    assert!((volume(&after) - volume(model)).abs() < 1e-6 * volume(model), "{} has another volume after the cuts", name);
    Ok(after)
}

fn mesh(what: &str, model: &Model, size: f64, order: Order) -> Checked {
    let request = Request { order, filling: Filling::Hexes, ..Request::with(Wishes::new(size)) };
    mesh_checked(model, &request).unwrap_or_else(|trouble| panic!("{} with size {} and order {:?}: {}", what, size, order, trouble))
}

/// The volumes of the bodies, the smallest first
fn volumes(model: &Model) -> Vec<f64> {
    let mut volumes: Vec<f64> = model.topology().bodies.ids().map(|body| model.volume(body).value).collect();
    volumes.sort_by(f64::total_cmp);
    volumes
}

fn jacobian(checked: &Checked) -> f64 {
    checked.accepted.solid.as_ref().expect("it has solid elements").quality.scaled_jacobian.value
}

/// Each shaft is a core and two halves around it, whose volumes are known.
fn parted() -> usize {
    let mut count = 0;
    for own in shafts() {
        let model = own.model();
        assert!(!judge(&model, Id::new(0)).is_ok_and(|strain| strain <= 1.0), "{} can be swept as it is without a doubt", own.name);
        let after = cut(own.name, &model).unwrap_or_else(|why| panic!("{}: {}", own.name, why));
        let core = own.within(own.core());
        let off = if own.side.iter().any(|corner| matches!(corner.1, Right(_))) { 0.02 } else { 1e-5 };
        let half = 0.5 * (volume(&model) - core);
        let mut expected = [core, half, half];
        expected.sort_by(f64::total_cmp);
        let found = volumes(&after);
        assert!(found.len() == 3 && found.iter().zip(expected).all(|(own, other)| (own - other).abs() < off * other), "{} has pieces of {:?}, not {:?}", own.name, found, expected);
        for (size, order) in [(0.7, Order::First), (0.7, Order::Second), (0.4, Order::First), (1.5, Order::First)] {
            let checked = mesh(own.name, &after, size, order);
            assert!(jacobian(&checked) > own.least, "{} with size {} and order {:?} has a scaled Jacobian of {}", own.name, size, order, jacobian(&checked));
            count += 1;
        }
    }
    count
}

/// Layers have room to turn on the way through a long shaft, and so holes with walls of 60 degrees are no trouble there. In a short one they lean by more than the 50 that nobody doubts.
fn sunk() -> usize {
    let hole = Sunk { radius: 1.0, slope: 3f64.sqrt() };
    for (what, high, expected) in [("a long shaft with conical holes", 20.0, 0.0..1.0), ("a short shaft with conical holes", 4.5, 1.19..1.21)] {
        let model = shaft(what, [hole, hole], &[([3.0, 0.0], Straight), ([3.0, high], Straight)], 0.35).model();
        let strain = judge(&model, Id::new(0)).unwrap_or_else(|why| panic!("{}: {}", what, why));
        assert!(expected.contains(&strain), "{} leans {} times as far as it may", what, strain);
    }
    2
}

/// A long shaft drilled at its centres could be swept as it is, but the walls of the bores are a part of the ends then, and stand the way the elements go. So that is doubted, and what is between
/// the two bores comes out along their walls.
fn centred() -> usize {
    let own = shaft("a long shaft drilled at its centres", [CENTRED, CENTRED], &[([3.0, 0.0], Straight), ([3.0, 12.0], Straight)], 0.35);
    let model = own.model();
    let strain = judge(&model, Id::new(0)).unwrap_or_else(|why| panic!("{}: {}", own.name, why));
    assert!((strain - 90.0 / 50.0).abs() < 1e-6, "{} leans {} times as far as it may", own.name, strain);
    let after = cut(own.name, &model).unwrap_or_else(|why| panic!("{}: {}", own.name, why));
    // A cylinder with a radius of 0.5 from one bore to the other, and a cone that is 0.3 high at each end of it
    let between = PI * 0.25 * (12.0 - 2.0 * 1.0) - 2.0 * PI * 0.25 * 0.3 / 3.0;
    let found = volumes(&after);
    assert!(found.len() == 2 && (found[0] - between).abs() < 1e-5 * between, "{} has pieces of {:?}, and {} is between the bores", own.name, found, between);
    let sizes = [(0.7, Order::First), (0.7, Order::Second), (0.4, Order::First), (1.5, Order::First)];
    for (size, order) in sizes {
        let checked = mesh(own.name, &after, size, order);
        assert!(jacobian(&checked) > own.least, "{} with size {} and order {:?} has a scaled Jacobian of {}", own.name, size, order, jacobian(&checked));
    }
    sizes.len()
}

/// The importer turns the poles of a ball away from its edges. Both are within the face of one on a neck then, which hides that the face goes all around the axis through them.
fn aside() -> usize {
    let own = shafts().into_iter().find(|own| own.name == "a ball on a neck").expect("it is one of them");
    let mut maker = Maker::default();
    own.add(&mut maker);
    let mut turned = 0;
    for face in &mut maker.draft.faces {
        if let Surface::Basic(Basic { place, kind: Kind::Sphere { radius } }) = &face.surface {
            face.surface = ball(place.origin, X, *radius);
            turned += 1;
        }
    }
    assert_eq!(turned, 1, "balls on the neck");
    let model = maker.finished("a ball with its poles aside");
    let after = cut("a ball with its poles aside", &model).unwrap_or_else(|why| panic!("a ball with its poles aside: {}", why));
    let straight = volumes(&cut(own.name, &own.model()).expect("it was cut before"));
    let found = volumes(&after);
    assert!(found.len() == 3 && found.iter().zip(&straight).all(|(own, other)| (own - other).abs() < 1e-5 * other), "a ball with its poles aside has pieces of {:?}, not {:?}", found, straight);
    for size in [0.7, 0.4] {
        let checked = mesh("a ball with its poles aside", &after, size, Order::Second);
        assert!(jacobian(&checked) > own.least, "a ball with its poles aside and size {} has a scaled Jacobian of {}", size, jacobian(&checked));
    }
    2
}

/// A plate from 0 to its size with pits that are halves of balls, by the places of their axes and their radii
fn plate(size: Vector, pits: &[([f64; 2], f64)]) -> Model {
    let mut maker = Maker::default();
    let rims: Vec<Step> = pits.iter().map(|&([x, y], radius)| maker.circle([x, y, size[2]], Z, radius)).collect();
    maker.block(size, [Vec::new(), rims.iter().map(|&rim| reversed(&[rim])).collect()]);
    let first = maker.draft.faces.len();
    for (&([x, y], radius), &rim) in pits.iter().zip(&rims) {
        // The lower half of the ball keeps its rim on the left as seen from inside, so the other way around from outside.
        maker.face("pit", ball([x, y, size[2]], Z, radius), vec![reversed(&[rim])]);
    }
    maker.body("plate", BodyKind::Solid, &(first..first + pits.len()).collect::<Vec<usize>>());
    maker.finished("plate")
}

/// What is around each pit becomes a core and two halves, and the rest of the plate is swept past it.
fn pitted() -> usize {
    let size = [12.0, 8.0, 3.0];
    let all = [([3.0, 4.0], 1.0), ([8.0, 3.5], 1.6)];
    let mut count = 0;
    for pits in [&all[..1], &all[1..], &all[..]] {
        let model = plate(size, pits);
        let balls: f64 = pits.iter().map(|&(_, radius)| 2.0 / 3.0 * PI * radius.powi(3)).sum();
        assert!((volume(&model) - (size[0] * size[1] * size[2] - balls)).abs() < 1e-6, "the volume of a plate with pits");
        let after = cut("a plate with pits", &model).unwrap_or_else(|why| panic!("a plate with {} pits: {}", pits.len(), why));
        // Within half of its radius a pit is this deep on the whole.
        let core = |radius: f64| PI * 0.25 * radius * radius * size[2] - TAU / 3.0 * radius.powi(3) * (1.0 - 0.75f64.powf(1.5));
        // Half as wide again as the pit, as nothing else is near
        let around = |radius: f64| PI * 2.25 * radius * radius * size[2] - TAU / 3.0 * radius.powi(3);
        let mut expected: Vec<f64> = pits.iter().flat_map(|&(_, radius)| {
            let half = 0.5 * (around(radius) - core(radius));
            [core(radius), half, half]
        }).collect();
        expected.push(volume(&model) - expected.iter().sum::<f64>());
        expected.sort_by(f64::total_cmp);
        let found = volumes(&after);
        assert!(found.len() == expected.len() && found.iter().zip(&expected).all(|(own, other)| (own - other).abs() < 1e-5 * other), "pieces of {:?}, not {:?}", found, expected);
        for (size, order) in [(0.8, Order::First), (0.8, Order::Second), (2.0, Order::First)] {
            let checked = mesh("a plate with pits", &after, size, order);
            assert!(jacobian(&checked) > 0.35, "{} pits with size {} have a scaled Jacobian of {}", pits.len(), size, jacobian(&checked));
            count += 1;
        }
    }
    count
}

/// What other cuts do with fewer pieces gets no core: a pin on a plate is cut off, and a pot with thin walls is swept through them. So is a short pin in the middle of a wide disc: halves of the disc
/// would have layers that are 20 times as thick at the rim as at the core.
fn left_alone() -> usize {
    let size = [12.0, 8.0, 1.0];
    let (radius, [x, y]) = (0.6, [2.0, 2.0]);
    let mut maker = Maker::default();
    let [foot, top] = [size[2], 3.0].map(|z| maker.circle([x, y, z], Z, radius));
    maker.block(size, [Vec::new(), vec![reversed(&[foot])]]);
    maker.face("pin", cylinder([x, y, 0.0], Z, radius), vec![vec![foot], reversed(&[top])]);
    maker.face("end", plane([x, y, 3.0], Z), vec![vec![top]]);
    maker.body("plate with a pin", BodyKind::Solid, &[]);
    let plate = maker.finished("a plate with a pin");
    let mut maker = Maker::default();
    let inwards = maker.lathe("pot", &[
        ([0.0, 0.0], Straight), ([5.0, 0.0], Straight), ([5.0, 4.0], Straight), ([4.95, 4.0], Straight), ([4.95, 0.05], Straight), ([0.0, 0.05], Straight),
    ], false);
    maker.body("pot", BodyKind::Solid, &inwards);
    let pot = maker.finished("a pot");
    let disc = shaft("a wide disc with a pin", [Flat, Flat], &[([6.0, 0.0], Straight), ([6.0, 3.0], Straight), ([0.6, 3.0], Straight), ([0.6, 5.0], Straight)], 0.35).model();
    // The bottom of the pot is what is within its wall.
    for (name, model, least) in [("a plate with a pin", plate, PI * radius * radius * 2.0), ("a pot with thin walls", pot, PI * 4.95 * 4.95 * 0.05), ("a wide disc with a pin", disc, PI * 0.6 * 0.6 * 2.0)] {
        let after = cut(name, &model).unwrap_or_else(|why| panic!("{}: {}", name, why));
        let found = volumes(&after);
        assert!(found.len() == 2 && (found[0] - least).abs() < 1e-6 * least, "{} has pieces of {:?}, not 2 with {} at least", name, found, least);
    }
    3
}

/// A bar with a hollow ball on its axis, which parts its core in two
fn hollow() -> usize {
    let own = shaft("a bar with a hollow", [Flat, Flat], &[([3.0, 0.0], Straight), ([3.0, 8.0], Straight)], 0.35);
    let mut maker = Maker::default();
    maker.lathe("shaft", &[([0.0, 0.0], Straight), ([3.0, 0.0], Straight), ([3.0, 8.0], Straight), ([0.0, 8.0], Straight)], false);
    let hollow = maker.face("hollow", ball([0.0, 0.0, 4.5], Z, 1.2), Vec::new());
    maker.shells(own.name, &[3, 1], &[hollow]);
    let model = maker.finished(own.name);
    let after = cut(own.name, &model).unwrap_or_else(|why| panic!("{}: {}", own.name, why));
    let cap = TAU / 3.0 * 1.2f64.powi(3) * (1.0 - 0.75f64.powf(1.5));
    let [low, high] = [4.5, 3.5].map(|long| PI * 0.36 * long - cap);
    let half = 0.5 * (volume(&model) - low - high);
    let found = volumes(&after);
    assert!(found.len() == 4 && found.iter().zip([high, low, half, half]).all(|(own, other)| (own - other).abs() < 1e-5 * other), "a bar with a hollow has pieces of {:?}", found);
    for (size, order) in [(0.7, Order::First), (0.7, Order::Second)] {
        let checked = mesh(own.name, &after, size, order);
        assert!(jacobian(&checked) > own.least, "a bar with a hollow has a scaled Jacobian of {}", jacobian(&checked));
    }
    2
}

/// The segments of all edges with a radius around z
fn around(model: &Model, checked: &Checked, radius: f64) -> f64 {
    let edges: BTreeSet<u32> = model.topology().edges.ids().filter(|&edge| {
        let range = model.edge_range(edge);
        [0.0, 0.3, 0.7].iter().all(|part| {
            let [x, y, _] = model.on_edge(edge, range.low + part * (range.high - range.low)).point;
            (x.hypot(y) - radius).abs() < 1e-9
        }) && model.length(edge).value > radius
    }).map(|edge| edge.number()).collect();
    let circles = model.topology().edges.ids().filter(|edge| edges.contains(&edge.number())).map(|edge| model.length(edge).value).sum::<f64>() / (TAU * radius);
    checked.made.mesh.segments.iter().filter(|segment| edges.contains(&segment.edge)).count() as f64 / circles
}

/// A ring with a round groove around its outside
fn grooved(groove: f64) -> Model {
    let mut maker = Maker::default();
    let corners = [
        ([4.0, 0.0], Straight), ([6.0, 0.0], Straight), ([6.0, 1.0 - groove], Right([6.0, 1.0])), ([6.0, 1.0 + groove], Straight), ([6.0, 2.0], Straight), ([4.0, 2.0], Straight),
    ];
    let inwards = maker.lathe("ring", &corners, true);
    maker.body("ring", BodyKind::Solid, &inwards);
    maker.finished("ring")
}

/// A small groove needs short elements across it. Around the axis they are four times as long, unless what is there itself asks for less.
fn longer() -> usize {
    let mut count = 0;
    for (groove, size, long) in [
        // A chord of the groove over 30 degrees is this long, and four of them are shorter than the size.
        (0.1, 0.5, 4.0 * 2.0 * 0.1 * (PI / 12.0).sin()),
        // Here they would be longer.
        (0.3, 0.5, 0.5),
    ] {
        let after = cut("a ring with a groove", &grooved(groove)).unwrap_or_else(|why| panic!("a ring with a groove: {}", why));
        assert_eq!(volumes(&after).len(), 2, "the ring is halved");
        let checked = mesh("a ring with a groove", &after, size, Order::First);
        let found = around(&after, &checked, 6.0);
        let expected = TAU * 6.0 / long;
        assert!((found - expected).abs() < 0.1 * expected, "a groove of {} has {} segments around it, and not {}", groove, found, expected);
        count += 1;
    }
    count
}

/// Where a groove makes the segments around the core far shorter than its elements have to be, these grow on the way inwards.
fn growing() -> usize {
    let mut count = 0;
    for groove in [0.04, 0.08, 0.15] {
        let side = [([3.0, 0.0], Straight), ([3.0, 2.0 - groove], Right([3.0, 2.0])), ([3.0, 2.0 + groove], Straight), ([3.0, 4.0], Straight)];
        let own = shaft("a fine groove", [Round(1.5), Flat], &side, 0.35);
        let after = cut(own.name, &own.model()).unwrap_or_else(|why| panic!("a groove of {}: {}", groove, why));
        let checked = mesh(own.name, &after, 1.0, Order::First);
        assert!(jacobian(&checked) > own.least, "a groove of {} has a scaled Jacobian of {}", groove, jacobian(&checked));
        let request = Request { filling: Filling::Hexes, ..Request::with(Wishes::new(1.0)) };
        let forecast = pipeline::plan(&after, &request).expect("a plan").estimate;
        let part = checked.made.mesh.element_count() as f64 / forecast;
        assert!(part > 0.5 && part < 1.6, "a groove of {} has {} times as many elements as were expected", groove, part);
        count += 1;
    }
    count
}

/// A thick ring with almost no hole and no edge in it. A disk on it and all the rest of its surface have outlines that match, and so have two disks and what is between them, but no sweep leads
/// from one to the other: it has to be halved.
fn fat() -> usize {
    let (major, minor) = (2.01, 2.0);
    let mut maker = Maker::default();
    maker.face("ring", Surface::Basic(Basic { place: Place::HOME, kind: Kind::Torus { major, minor } }), Vec::new());
    maker.body("ring", BodyKind::Solid, &[]);
    let after = cut("a fat ring", &maker.finished("a fat ring")).unwrap_or_else(|why| panic!("a fat ring: {}", why));
    let half = PI * minor * minor * PI * major;
    let found = volumes(&after);
    assert!(found.len() == 2 && found.iter().all(|own| (own - half).abs() < 1e-5 * half), "a fat ring has pieces of {:?}, not twice {}", found, half);
    for size in [0.5, 1.2] {
        let checked = mesh("a fat ring", &after, size, Order::First);
        assert!(jacobian(&checked) > 0.5, "a fat ring with size {} has a scaled Jacobian of {}", size, jacobian(&checked));
    }
    2
}

/// Halves of rings with elements that are longer than their bends. The corners of their sides are still right angles, though a straight way over half a circle goes on in the direction of the
/// edge that ends there.
fn bent() -> usize {
    let mut maker = Maker::default();
    maker.lathe("ring", &[([2.0, 0.0], Left([2.0, 1.0])), ([2.0, 2.0], Straight)], true);
    maker.body("ring", BodyKind::Solid, &[1]);
    let round = maker.finished("a ring with a round outside");
    // By Pappus: the section times the way of its middle
    let whole = 0.5 * PI * TAU * (2.0 + 4.0 / (3.0 * PI));
    assert!((volume(&round) - whole).abs() < 1e-6 * whole, "a ring with a round outside has a volume of {} and not {}", volume(&round), whole);
    let mut count = 0;
    for (name, model) in [("a ring with a round outside", round), ("a ring with a groove", grooved(0.3))] {
        let after = cut(name, &model).unwrap_or_else(|why| panic!("{}: {}", name, why));
        assert_eq!(volumes(&after).len(), 2, "{} is halved", name);
        for size in [0.5, 3.0, 40.0] {
            let strain = pipeline::strain(&after, Id::new(0), size, Steps::Any).unwrap_or_else(|why| panic!("half of {} with size {}: {}", name, size, why));
            assert!(strain < 1.0, "half of {} with size {} has a strain of {}", name, size, strain);
            mesh(name, &after, size, Order::Second);
            count += 1;
        }
    }
    count
}

/// A block whose upper edges are chamfered all around, and a round bar like that, which are swept in one piece. With wide chamfers at both ends, the flat faces in their middle are too small to be
/// the ends of a sweep from which the others lead outwards: each has to be an end together with those around it.
fn chamfered() -> usize {
    let mut count = 0;
    for (chamfer, is_twice) in [(0.3, false), (0.8, false), (1.4, true)] {
        let mut maker = Maker::default();
        let [a, b, c] = [5.0, 4.0, 4.0];
        let ring = |z: f64, by: f64| [[by, by, z], [a - by, by, z], [a - by, b - by, z], [by, b - by, z]];
        let mut rings = vec![ring(0.0, 0.0), ring(c - chamfer, 0.0), ring(c, chamfer)];
        if is_twice {
            rings.splice(..1, [ring(0.0, chamfer), ring(chamfer, 0.0)]);
        }
        let (low, high) = (rings[0], rings[rings.len() - 1]);
        maker.flat("below", &[low[0], low[3], low[2], low[1]], Vec::new());
        maker.flat("above", &high, Vec::new());
        for pair in rings.windows(2) {
            for k in 0..4 {
                let next = (k + 1) % 4;
                maker.flat("side", &[pair[0][k], pair[0][next], pair[1][next], pair[1][k]], Vec::new());
            }
        }
        maker.body("block", BodyKind::Solid, &[]);
        let block = maker.finished("a chamfered block");
        let mut corners = vec![([0.0, 0.0], Straight), ([2.0, 0.0], Straight), ([2.0, c - chamfer], Straight), ([2.0 - chamfer, c], Straight), ([0.0, c], Straight)];
        if is_twice {
            corners.splice(1..2, [([2.0 - chamfer, 0.0], Straight), ([2.0, chamfer], Straight)]);
        }
        let mut maker = Maker::default();
        maker.lathe("bar", &corners, false);
        maker.body("bar", BodyKind::Solid, &[]);
        let bar = maker.finished("a chamfered bar");
        for (name, model) in [("a chamfered block", block), ("a chamfered bar", bar)] {
            let after = cut(name, &model).unwrap_or_else(|why| panic!("{}: {}", name, why));
            assert_eq!(volumes(&after).len(), 1, "{} is swept as it is", name);
            for (size, order) in [(0.8, Order::First), (0.4, Order::Second)] {
                let checked = mesh(name, &after, size, order);
                // At a corner of the block three edges meet, of which each two have 90 or 120 degrees between them.
                assert!(jacobian(&checked) > if is_twice { 0.4 } else { 0.57 }, "{} with chamfers of {} has a scaled Jacobian of {}", name, chamfer, jacobian(&checked));
                count += 1;
            }
        }
    }
    count
}

/// Copies that are moved, turned, scaled and numbered in another way are cut in the same way, and have about as many elements.
fn copies() -> usize {
    let mut random = Random(29);
    let mut count = 0;
    for (k, own) in shafts().into_iter().enumerate() {
        let model = own.model();
        let elements = mesh(own.name, &cut(own.name, &model).expect("it was cut before"), 0.6, Order::First).made.mesh.element_count();
        for (seed, size) in [(1, 1.0), (2, 1000.0), (3, 0.02)] {
            let copy = changed(&model, &random.place(), size, seed + 10 * k as u64);
            let mut work = Work::new(copy, Vec::new());
            let judge = |model: &Model, body| pipeline::strain(model, body, 0.5 * size, Steps::Any);
            cut_corners(&mut work, &[0], &[&judge], &lacking, WORK, false).unwrap_or_else(|why| panic!("a copy of {}: {}", own.name, why));
            assert_eq!(work.model().topology().bodies.len(), 3, "pieces of a copy of {}", own.name);
            let checked = mesh(own.name, work.model(), 0.6 * size, if seed % 2 == 0 { Order::First } else { Order::Second });
            let found = checked.made.mesh.element_count();
            assert!(found.abs_diff(elements) * 5 <= elements, "a copy of {} has {} elements in place of {}", own.name, found, elements);
            assert!(jacobian(&checked) > own.least, "a copy of {} has a scaled Jacobian of {}", own.name, jacobian(&checked));
            count += 1;
        }
    }
    count
}

fn main() {
    println!(
        "core: ok, {} meshes of shafts, {} of one drilled at its centres, {} looks at conical holes, {} of a ball with its poles aside, {} of plates with pits, {} left to other cuts, {} around a hollow, {} of rings with a groove, {} with fine rims, {} of a ring with almost no hole, {} of halved rings, {} with chamfers, {} copies",
        parted(), centred(), sunk(), aside(), pitted(), left_alone(), hollow(), longer(), growing(), fat(), bent(), chamfered(), copies()
    );
}
