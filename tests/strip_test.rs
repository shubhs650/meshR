//! crates: arena fault geom_api geom_shape geom_model virtual_topo prep partition mesh_core mesh_surface survey pipeline checked meshcheck model_samples
//! build: release
//! Cuts between rows of edges: a tower on a plate with a hole through both, cut from its foot to the mouth of the hole below. Both are squares, circles, or have more vertices than
//! the other one. How many outlines are drawn by chance and a seed for them may be given.

use std::f64::consts::PI;

use arena::Id;
use checked::mesh_checked;
use geom_api::vector::{Vector, distance};
use geom_api::{BodyKind, Geometry};
use geom_model::Model;
use model_samples::{Maker, Step, Z, alone, counts, cylinder, fits, is_close, plane, reversed, volume};
use partition::{CUT_UNCLEAR, NOTHING_TO_CUT, cut_from, cut_through};
use pipeline::{Filling, Order, Request};
use prep::Work;
use survey::Wishes;

/// Half the width of the plate, and where its top and that of the tower are
const PLATE: f64 = 3.0;
const TOP: f64 = 1.0;
const TOWER: f64 = 2.5;

/// An outline around the origin
#[derive(Clone, Debug)]
enum Outline {
    Circle(f64),
    /// Half the width of a square, and where its front side has another vertex
    Square(f64, Option<f64>),
    /// Any corners, counterclockwise
    Corners(Vec<[f64; 2]>),
}

use Outline::{Circle, Corners, Square};

impl Outline {
    fn corners(&self) -> Vec<[f64; 2]> {
        match *self {
            Circle(_) => Vec::new(),
            Corners(ref corners) => corners.clone(),
            Square(half, more) => {
                let more = more.map(|x| [x, -half]);
                std::iter::once([-half, -half]).chain(more).chain([[half, -half], [half, half], [-half, half]]).collect()
            }
        }
    }

    /// Counterclockwise as seen from above
    fn ring(&self, maker: &mut Maker, height: f64) -> Vec<Step> {
        let corners = self.corners();
        match *self {
            Circle(radius) => vec![maker.circle([0.0, 0.0, height], Z, radius)],
            _ => (0..corners.len()).map(|k| {
                let [a, b] = [corners[k], corners[(k + 1) % corners.len()]].map(|[x, y]| [x, y, height]);
                maker.line(a, b)
            }).collect(),
        }
    }

    /// The faces between two heights. The material is within the outline or around it.
    fn walls(&self, maker: &mut Maker, name: &str, [low, high]: [f64; 2], is_within: bool) -> Vec<usize> {
        let corners = self.corners();
        let Circle(radius) = *self else {
            for k in 0..corners.len() {
                let ([x, y], [p, q]) = (corners[k], corners[(k + 1) % corners.len()]);
                let mut own = [[x, y, low], [p, q, low], [p, q, high], [x, y, high]];
                if !is_within {
                    own.reverse();
                }
                maker.flat(&format!("{} {}", name, k), &own, Vec::new());
            }
            return Vec::new();
        };
        let loops = vec![self.ring(maker, low), reversed(&self.ring(maker, high))];
        let wall = maker.face(name, cylinder([0.0; 3], Z, radius), loops);
        if is_within { Vec::new() } else { vec![wall] }
    }

    fn area(&self) -> f64 {
        match *self {
            Circle(radius) => PI * radius * radius,
            _ => {
                let corners = self.corners();
                (0..corners.len()).map(|k| (corners[k], corners[(k + 1) % corners.len()])).map(|([x, y], [p, q])| 0.5 * (x * q - y * p)).sum()
            }
        }
    }
}

/// A narrow hole in the plate
#[derive(Clone, Copy)]
enum Channel {
    /// From one side to the other in front of the hole in the middle, at a height
    Past(f64),
    /// From the front to an end that is 0.1 before the square hole, at half the plate's height and a place beside the middle
    Into(f64),
}

fn tower(foot: &Outline, hole: &Outline, channel: Option<Channel>) -> Model {
    alone("tower", &|maker| {
        let around = [[-PLATE, -PLATE], [PLATE, -PLATE], [PLATE, PLATE], [-PLATE, PLATE]];
        let mouth = hole.ring(maker, 0.0);
        maker.flat("below", &[0, 3, 2, 1].map(|k: usize| [around[k][0], around[k][1], 0.0]), vec![mouth]);
        // The edges of a square foot run the other way around than those of the hole.
        let corners: Vec<Vector> = foot.corners().into_iter().map(|[x, y]| [x, y, TOP]).collect();
        for k in 0..corners.len() {
            maker.line(corners[(k + 1) % corners.len()], corners[k]);
        }
        let on_top = reversed(&foot.ring(maker, TOP));
        maker.flat("above", &around.map(|[x, y]| [x, y, TOP]), vec![on_top]);
        let mut inwards = Vec::new();
        // Its circles where it begins and ends, with the side of the plate that the first one is on
        let bore = channel.map(|channel| match channel {
            Channel::Past(height) => (3, [-PLATE, PLATE].map(|x| [x, -0.8, height]), [1.0, 0.0, 0.0], 0.05),
            Channel::Into(x) => (0, [-PLATE, hole.corners()[0][1] - 0.1].map(|y| [x, y, 0.5 * TOP]), [0.0, 1.0, 0.0], 0.02),
        });
        for k in 0..4 {
            let mut rims = Vec::new();
            if let Some((on, places, way, radius)) = bore {
                if k == on {
                    rims.push(vec![maker.circle(places[0], way, radius)]);
                } else if let (1, Some(Channel::Past(_))) = (k, channel) {
                    rims.push(reversed(&[maker.circle(places[1], way, radius)]));
                }
            }
            let ([x, y], [p, q]) = (around[k], around[(k + 1) % 4]);
            maker.flat(&format!("side {}", k), &[[x, y, 0.0], [p, q, 0.0], [p, q, TOP], [x, y, TOP]], rims);
        }
        if let Some((_, places, way, radius)) = bore {
            let [first, last] = places.map(|place| maker.circle(place, way, radius));
            inwards.push(maker.face("channel", cylinder(places[0], way, radius), vec![vec![first], reversed(&[last])]));
            if let Some(Channel::Into(_)) = channel {
                maker.face("bottom", plane(places[1], way.map(|x| -x)), vec![reversed(&[last])]);
            }
        }
        foot.walls(maker, "wall", [TOP, TOWER], true);
        inwards.extend(hole.walls(maker, "hole", [0.0, TOWER], false));
        let outline = foot.ring(maker, TOWER);
        let hollow = reversed(&hole.ring(maker, TOWER));
        maker.face("end", plane([0.0, 0.0, TOWER], Z), vec![outline, hollow]);
        maker.body("tower", BodyKind::Solid, &inwards);
    })
}

/// The edges of an outline at a height, or those of any there if it has no size. An edge in the plane between two halves isn't one.
fn edges_at(model: &Model, half: f64, height: f64) -> Vec<usize> {
    let topology = model.topology();
    let is_there = |edge: Id<geom_api::Edge>| {
        let range = model.edge_range(edge);
        [0.0, 0.3, 0.7, 1.0].iter().all(|part| {
            let [x, y, z] = model.on_edge(edge, range.low + part * (range.high - range.low)).point;
            let is_own = if half > 0.0 { x.abs().max(y.abs()) < half + 1e-6 && x.hypot(y) > half - 1e-6 } else { x.abs().max(y.abs()) < PLATE - 1e-6 };
            (z - height).abs() < 1e-9 && is_own
        })
    };
    let is_between = |edge: Id<geom_api::Edge>| {
        let range = model.edge_range(edge);
        [0.0, 0.5, 1.0].iter().all(|part| (model.on_edge(edge, range.low + part * (range.high - range.low)).point[0] - 0.07).abs() < 1e-9)
    };
    topology.edges.ids().filter(|&edge| is_there(edge) && !is_between(edge)).map(|edge| edge.index()).collect()
}

struct Case {
    foot: Outline,
    hole: Outline,
    /// How many faces, edges and vertices there are more after the cut
    more: [usize; 3],
    /// Vertices that have to come of it
    places: Vec<Vector>,
    /// The volume of the tower's piece, if it is easy to say
    tower: Option<f64>,
}

fn rows() {
    // Lines from corner to corner make a pyramid without its tip.
    let pyramid = |foot: f64, hole: f64| 4.0 * (foot.powi(3) - hole.powi(3)) / (3.0 * (foot - hole)) * TOP - 4.0 * hole * hole * TOP + 4.0 * (foot * foot - hole * hole) * (TOWER - TOP);
    let around = |by: f64, height: f64| [[by, by], [-by, by], [-by, -by], [by, -by]].map(|[x, y]| [x, y, height]).to_vec();
    let cases = [
        Case { foot: Square(1.0, None), hole: Square(0.6, None), more: [4, 4, 0], places: Vec::new(), tower: Some(pyramid(1.0, 0.6)) },
        // The other one has no corners, and gets vertices halfway around.
        Case { foot: Square(1.0, None), hole: Circle(0.6), more: [4, 7, 4], places: around(0.6 * 0.5f64.sqrt(), 0.0), tower: None },
        Case { foot: Circle(1.0), hole: Square(0.4, None), more: [4, 7, 4], places: around(0.5f64.sqrt(), TOP), tower: None },
        // One face all around, without any line
        Case { foot: Circle(1.0), hole: Circle(0.6), more: [1, 0, 0], places: Vec::new(), tower: Some(PI * (1.0 + 0.6 + 0.36) / 3.0 * TOP - PI * 0.36 * TOP + PI * (1.0 - 0.36) * (TOWER - TOP)) },
        // A vertex on a straight side has a line of its own, at the same part of the side across from there.
        Case { foot: Square(1.0, Some(0.25)), hole: Square(0.6, None), more: [5, 6, 1], places: vec![[0.15, -0.6, 0.0]], tower: Some(pyramid(1.0, 0.6)) },
        Case { foot: Square(1.0, None), hole: Square(0.6, Some(-0.3)), more: [5, 6, 1], places: vec![[-0.5, -1.0, TOP]], tower: Some(pyramid(1.0, 0.6)) },
        // Two that are nearly across from each other share one, and those that aren't have two.
        Case { foot: Square(1.0, Some(0.5)), hole: Square(0.6, Some(0.25)), more: [5, 5, 0], places: Vec::new(), tower: None },
        Case { foot: Square(1.0, Some(0.5)), hole: Square(0.6, Some(-0.3)), more: [6, 8, 2], places: vec![[0.3, -0.6, 0.0], [-0.5, -1.0, TOP]], tower: Some(pyramid(1.0, 0.6)) },
        // Near a corner, where the hole has nothing right across from it
        Case { foot: Square(1.0, Some(0.9)), hole: Square(0.6, None), more: [5, 6, 1], places: vec![[0.54, -0.6, 0.0]], tower: Some(pyramid(1.0, 0.6)) },
    ];
    for Case { foot, hole, more, places, tower: piece } in &cases {
        let what = format!("{:?} over {:?}", foot, hole);
        let model = tower(foot, hole, None);
        let truth = 4.0 * PLATE * PLATE * TOP + foot.area() * (TOWER - TOP) - hole.area() * TOWER;
        is_close(&what, volume(&model), truth);
        let half = |outline: &Outline| match *outline { Circle(half) | Square(half, _) => half, Corners(_) => panic!("none here") };
        let mut from = edges_at(&model, half(foot), TOP);
        let to = edges_at(&model, half(hole), 0.0);
        assert!(from.len() == foot.corners().len().max(1) && to.len() == hole.corners().len().max(1), "{}: {:?} to {:?}", what, from, to);
        // Whoever asks may name them in any order.
        from.rotate_left(1);
        from.reverse();
        let mut work = Work::new(model.clone(), Vec::new());
        cut_from(&mut work, &from, &to).unwrap_or_else(|fault| panic!("{}: {}", what, fault));
        let now = work.model();
        fits(&what, now);
        assert!((volume(now) - truth).abs() < 1e-8 * truth, "{}: {} in place of {}", what, volume(now), truth);
        let own = counts(&model);
        assert_eq!(counts(now), [0, 1, 2].map(|k| own[k] + more[k]), "{}: faces, edges and vertices", what);
        let all = now.topology();
        assert!(all.bodies.len() == 2 && all.faults().is_empty(), "{}: {:?}", what, all.faults());
        for &place in places {
            let away = all.vertices.ids().map(|vertex| distance(all.vertices[vertex].point, place)).fold(f64::INFINITY, f64::min);
            assert!(away < 1e-6, "{}: the nearest vertex to {:?} is {:e} away", what, place, away);
        }
        let least = all.bodies.ids().map(|body| now.volume(body).value).fold(f64::INFINITY, f64::min);
        if let Some(piece) = piece {
            assert!((least - piece).abs() < 1e-6 * piece, "{}: the tower's piece has {} in place of {}", what, least, piece);
        }
        // Any mesh shows that the pieces are whole and fit each other. Only a round wall is a stack of layers.
        let fillings: &[Filling] = if matches!((foot, hole), (Circle(_), Circle(_))) { &[Filling::Tets, Filling::Hexes] } else { &[Filling::Tets] };
        for &filling in fillings {
            let request = Request { order: Order::Second, filling, ..Request::with(Wishes::new(0.7)) };
            mesh_checked(now, &request).unwrap_or_else(|trouble| panic!("{}: {}", what, trouble));
        }
    }
}

/// Halves have rows with two ends each, and the lines there are on the face between both halves, which has them once.
fn halves() {
    for (foot, hole, more) in [(Square(1.0, None), Square(0.6, None), [8, 6, 0]), (Circle(1.0), Square(0.4, None), [8, 10, 4])] {
        let what = format!("halves of {:?} over {:?}", foot, hole);
        let whole = tower(&foot, &hole, None);
        let mut work = Work::new(whole.clone(), Vec::new());
        // Not through the middle, where a circle's edge may start
        cut_through(&mut work, &[0], &plane([0.07, 0.0, 0.0], [1.0, 0.0, 0.0]), "in halves").unwrap_or_else(|fault| panic!("{}: {}", what, fault));
        let before = counts(work.model());
        let Square(inner, _) = hole else { panic!("the holes are squares") };
        let [from, to] = [(1.0, TOP), (inner, 0.0)].map(|(half, height)| edges_at(work.model(), half, height));
        cut_from(&mut work, &from, &to).unwrap_or_else(|fault| panic!("{}: {}", what, fault));
        let now = work.model();
        fits(&what, now);
        assert!((volume(now) - volume(&whole)).abs() < 1e-8 * volume(&whole), "{}: another volume", what);
        assert!(now.topology().bodies.len() == 4 && now.topology().faults().is_empty(), "{}: {} bodies", what, now.topology().bodies.len());
        assert_eq!(counts(now), [0, 1, 2].map(|k| before[k] + more[k]), "{}: faces, edges and vertices", what);
    }
}

/// Numbers by chance, as xorshift64 gives them
struct Chance(u64);

impl Chance {
    fn next(&mut self, low: f64, high: f64) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        low + (high - low) * (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }

    /// Corners all around the origin
    fn corners(&mut self, least: usize, near: f64, far: f64) -> Vec<[f64; 2]> {
        let count = least + self.next(0.0, 5.0) as usize;
        let angles: Vec<f64> = (0..count).map(|k| (k as f64 + self.next(0.3, 0.7)) * 2.0 * PI / count as f64).collect();
        angles.into_iter().map(|angle| {
            let radius = self.next(near, far);
            [radius * angle.cos(), radius * angle.sin()]
        }).collect()
    }

    /// The same smaller, and each corner turned and moved a little
    fn like(&mut self, corners: &[[f64; 2]], part: f64) -> Vec<[f64; 2]> {
        corners.iter().map(|&[x, y]| {
            let (turn, by) = (self.next(-0.15, 0.15), part * self.next(0.85, 1.0));
            [by * (x * turn.cos() - y * turn.sin()), by * (x * turn.sin() + y * turn.cos())]
        }).collect()
    }

    /// Some sides get a vertex.
    fn outline(&mut self, corners: Vec<[f64; 2]>) -> Outline {
        let count = corners.len();
        Corners((0..count).flat_map(|k| {
            let ([x, y], [p, q], part) = (corners[k], corners[(k + 1) % count], self.next(-1.0, 1.0));
            if part > 0.05 && part < 0.95 { vec![[x, y], [x + part * (p - x), y + part * (q - y)]] } else { vec![[x, y]] }
        }).collect())
    }
}

/// Outlines by chance, whole and in halves. Those that have nothing to do with each other are often refused, but whatever is cut keeps its volume and hangs together. Gives how many were cut.
fn by_chance(count: usize, seed: u64) -> usize {
    let mut chance = Chance(seed);
    let mut done = 0;
    for number in 0..count {
        let foot = chance.corners(5, 1.2, 2.4);
        let hole = if number % 4 == 0 { chance.corners(3, 0.3, 0.7) } else { chance.like(&foot, 0.5) };
        let (foot, hole) = (chance.outline(foot), chance.outline(hole));
        let what = format!("number {}: {:?} over {:?}", number, foot, hole);
        let whole = tower(&foot, &hole, None);
        let size = volume(&whole);
        for is_half in [false, true] {
            let mut work = Work::new(whole.clone(), Vec::new());
            if is_half {
                cut_through(&mut work, &[0], &plane([0.07, 0.0, 0.0], [1.0, 0.0, 0.0]), "in halves").unwrap_or_else(|fault| panic!("{}: {}", what, fault));
            }
            let [from, to] = [TOP, 0.0].map(|height| edges_at(work.model(), 0.0, height));
            let bodies = work.model().topology().bodies.len();
            match cut_from(&mut work, &from, &to) {
                Ok(()) => {
                    done += 1;
                    let now = work.model();
                    fits(&what, now);
                    let all = now.topology();
                    assert!((volume(now) - size).abs() < 1e-8 * size && all.bodies.len() == 2 * bodies && all.faults().is_empty(), "{}: {} pieces with {} in place of {}", what, all.bodies.len(), volume(now), size);
                }
                Err(fault) => assert!(fault.reason == CUT_UNCLEAR && fault.place.is_some(), "{}: {}", what, fault),
            }
        }
    }
    done
}

fn refusals() {
    let refused = |what: &str, model: &Model, from: &[usize], to: &[usize]| {
        let mut work = Work::new(model.clone(), Vec::new());
        let fault = cut_from(&mut work, from, to).err().unwrap_or_else(|| panic!("{} was cut", what));
        assert!(fault.place.is_some() && work.changes().is_empty() && volume(work.model()) == volume(model), "{}: {}", what, fault);
        fault.reason
    };
    let ends = |model: &Model, hole: f64| [edges_at(model, 1.0, TOP), edges_at(model, hole, 0.0)];
    let foot = Square(1.0, None);
    // A narrow channel runs through the plate right where the front one of the new faces would be. Farther down it is beside it.
    for (height, is_free) in [(0.5, false), (0.2, true)] {
        let model = tower(&foot, &Square(0.6, None), Some(Channel::Past(height)));
        let [from, to] = ends(&model, 0.6);
        if is_free {
            cut_from(&mut Work::new(model, Vec::new()), &from, &to).unwrap_or_else(|fault| panic!("the channel is beside the cut: {}", fault));
        } else {
            assert!(refused("a plate with a channel", &model, &from, &to) == CUT_UNCLEAR);
        }
    }
    // One that is between the places where the lines are looked at is cut through, and no mesh of the pieces is taken for right.
    let model = tower(&foot, &Square(0.6, None), Some(Channel::Into(0.243)));
    let [from, to] = ends(&model, 0.6);
    let mut work = Work::new(model, Vec::new());
    cut_from(&mut work, &from, &to).unwrap_or_else(|fault| panic!("nobody sees the channel: {}", fault));
    let trouble = mesh_checked(work.model(), &Request::with(Wishes::new(0.7))).err().expect("the new face goes through the channel");
    assert!(trouble.to_string().starts_with("bodies-overlap"), "{}", trouble);
    // The hole is so wide that lines to it would run along its walls: 3 degrees.
    let model = tower(&foot, &Square(0.95, None), None);
    let [from, to] = ends(&model, 0.95);
    assert!(refused("a tower with thin walls", &model, &from, &to) == CUT_UNCLEAR);
    let model = tower(&foot, &Square(0.6, None), None);
    let [from, to] = ends(&model, 0.6);
    // Only a part of a row has nothing that is across from it.
    assert!(refused("three sides of a foot", &model, &from[1..], &to) == CUT_UNCLEAR);
    assert!(refused("a foot without a mouth", &model, &from, &[]) == NOTHING_TO_CUT);
    assert!(refused("a foot to itself", &model, &from, &from) == NOTHING_TO_CUT);
}

fn main() {
    rows();
    halves();
    let given: Vec<u64> = std::env::args().skip(1).map(|word| word.parse().expect("a number")).collect();
    let count = given.first().map_or(100, |&count| count as usize);
    let cut = by_chance(count, given.get(1).copied().unwrap_or(1));
    assert!(cut as f64 >= 0.55 * (2 * count) as f64, "only {} of {} by chance were cut", cut, 2 * count);
    refusals();
    println!("strip: ok, {} of {} by chance were cut", cut, 2 * count);
}
