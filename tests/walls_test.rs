//! crates: arena fault geom_api geom_shape geom_model prep partition mesh_core mesh_surface survey mesh_hex pipeline checked meshcheck model_samples step_samples
//! build: release
//! Solids whose sides have steps at different heights: which nets their sides make, how many elements that gives, how good these are, and what is refused.

use std::f64::consts::TAU;

use arena::Id;
use checked::{Checked, mesh_checked};
use geom_api::vector::{Vector, add, distance, dot, scale, sub};
use geom_api::{Body, BodyKind, Geometry};
use geom_model::Model;
use geom_shape::{Basic, Curve, Kind, Path, Place, Surface};
use mesh_core::Shape;
use mesh_hex::{NOT_SWEPT, Steps, Sweep, sweep};
use partition::{WORK, cut_corners};
use model_samples::{Maker, Step, boxed, changed, place, plane, reversed, volume};
use pipeline::{Filling, Order, Request};
use prep::Work;
use step_samples::Random;
use survey::Wishes;

/// A part of a side, by its corners as seen from outside: how far from the left, and from below
type Tile = Vec<[f64; 2]>;

fn tile([[left, right], [low, high]]: [[f64; 2]; 2]) -> Tile {
    vec![[left, low], [right, low], [right, high], [left, high]]
}

fn tiles(all: &[[[f64; 2]; 2]]) -> Vec<Tile> {
    all.iter().map(|&own| tile(own)).collect()
}

/// A box with its sides divided, those of the front first and then around it from the left to the right as seen from outside. A side without parts is one face.
#[derive(Clone, Default)]
struct Tiled {
    name: &'static str,
    size: Vector,
    sides: [Vec<Tile>; 4],
    /// How far the upper end is moved
    lean: [f64; 2],
    /// By how many times its height it is higher at the right side
    rise: f64,
    /// The radii of a hole through the middle, below and above
    hole: Option<[f64; 2]>,
    /// Whether the hole is part of a ball in the middle, which is as wide above as below
    is_ball: bool,
    /// The radius of a circle in the middle of the side behind
    disc: Option<f64>,
    /// A square hole through the middle, 1 wide, with its sides divided as seen from within
    inner: Option<[Vec<Tile>; 4]>,
    /// Whether the normals of all sides point into the solid
    is_turned: bool,
}

/// The points on the way from one to another that some corners are at
fn between(corners: &[Vector], from: Vector, to: Vector) -> Vec<Vector> {
    let way = sub(to, from);
    let long = dot(way, way);
    let mut on: Vec<(f64, Vector)> = corners.iter().filter_map(|&at| {
        let part = dot(sub(at, from), way) / long;
        let off = distance(at, add(from, scale(way, part)));
        (off < 1e-9 && part > 1e-9 && part < 1.0 - 1e-9).then_some((part, at))
    }).collect();
    on.sort_by(|a, b| a.0.total_cmp(&b.0));
    on.dedup_by(|a, b| (a.0 - b.0).abs() < 1e-9);
    on.into_iter().map(|on| on.1).collect()
}

/// A polygon with all corners of others that are on its sides
fn with_all(corners: &[Vector], polygon: &[Vector]) -> Vec<Vector> {
    (0..polygon.len()).flat_map(|k| std::iter::once(polygon[k]).chain(between(corners, polygon[k], polygon[(k + 1) % polygon.len()]))).collect()
}

impl Tiled {
    /// The corners where a side begins and ends, below
    fn ends(&self, side: usize) -> [[f64; 2]; 2] {
        let [a, b, _] = self.size;
        let around = [[0.0, 0.0], [a, 0.0], [a, b], [0.0, b]];
        [around[side], around[(side + 1) % 4]]
    }

    fn wide(&self, side: usize) -> f64 {
        self.size[side % 2]
    }

    fn at(&self, side: usize, [along, up]: [f64; 2]) -> Vector {
        let [[x, y], [p, q]] = self.ends(side);
        let (far, part) = (along / self.wide(side), up / self.size[2]);
        let x = x + (p - x) * far;
        [x + part * self.lean[0], y + (q - y) * far + part * self.lean[1], up * (1.0 + self.rise * x / self.size[0])]
    }

    fn model(&self) -> Model {
        let mut maker = Maker::default();
        let [a, b, c] = self.size;
        let mut polygons: Vec<(String, usize, Vec<Vector>)> = Vec::new();
        for (side, own) in self.sides.iter().enumerate() {
            let whole = [tile([[0.0, self.wide(side)], [0.0, c]])];
            for (k, corners) in if own.is_empty() { &whole[..] } else { &own[..] }.iter().enumerate() {
                polygons.push((format!("side {} part {}", side, k), side, corners.iter().map(|&at| self.at(side, at)).collect()));
            }
        }
        // As seen from within the hole, its sides go around it the other way.
        let around = [[-0.5, -0.5], [-0.5, 0.5], [0.5, 0.5], [0.5, -0.5]].map(|[x, y]| [a / 2.0 + x, b / 2.0 + y]);
        for (side, own) in self.inner.iter().flat_map(|inner| inner.iter().enumerate()) {
            let ([x, y], [p, q]) = (around[side], around[(side + 1) % 4]);
            let whole = [tile([[0.0, 1.0], [0.0, c]])];
            for (k, corners) in if own.is_empty() { &whole[..] } else { &own[..] }.iter().enumerate() {
                polygons.push((format!("inner side {} part {}", side, k), 4, corners.iter().map(|&[along, up]| [x + (p - x) * along, y + (q - y) * along, up]).collect()));
            }
        }
        let corners: Vec<Vector> = polygons.iter().flat_map(|polygon| polygon.2.iter().copied()).collect();
        let ends = [0.0, c].map(|up| [0, 1, 2, 3].map(|side| self.at(side, [0.0, up])));
        // A hole is an ellipse where the upper end slopes.
        let slope = c * self.rise / a;
        let rims = self.hole.map(|radii| [(0.0, 0.0, radii[0]), (c * (1.0 + self.rise / 2.0), slope, radii[1])].map(|(up, slope, radius)| {
            let start = [a / 2.0 + radius, b / 2.0, up + slope * radius];
            let ends = [maker.vertex(start); 2];
            let own = place([a / 2.0, b / 2.0, up], [-slope, 0.0, 1.0], [1.0, 0.0, slope]);
            maker.edge(ends, Path::new(Curve::Ellipse { place: own, radii: [radius * slope.hypot(1.0), radius] }, [0.0, TAU], true))
        }));
        let [below, above]: [Vec<Vec<Step>>; 2] = [0.0, c].map(|up| {
            let square = with_all(&corners, &around.map(|[x, y]| [x, y, up]));
            // It turns clockwise as seen from above.
            let ring: Vec<Step> = (0..square.len()).map(|k| maker.line(square[k], square[(k + 1) % square.len()])).collect();
            let own = if up == 0.0 { reversed(&ring) } else { ring };
            let round = rims.iter().map(|rims| if up == 0.0 { vec![rims[0]] } else { reversed(&[rims[1]]) });
            round.chain(self.inner.iter().map(|_| own.clone())).collect()
        });
        maker.flat("below", &with_all(&corners, &[ends[0][0], ends[0][3], ends[0][2], ends[0][1]]), below);
        maker.flat("above", &with_all(&corners, &ends[1]), above);
        let mut inwards = Vec::new();
        for (name, side, polygon) in &polygons {
            let disc = self.disc.filter(|_| *side == 2).map(|radius| maker.circle([a / 2.0, b, c / 2.0], [0.0, 1.0, 0.0], radius));
            let mut around = with_all(&corners, polygon);
            if self.is_turned {
                around.reverse();
            }
            let face = maker.flat(name, &around, disc.iter().map(|disc| reversed(&[*disc])).collect());
            inwards.extend(self.is_turned.then_some(face));
            if let Some(disc) = disc {
                maker.face("disc", plane([a / 2.0, b, c / 2.0], [0.0, 1.0, 0.0]), vec![vec![disc]]);
            }
        }
        if let (Some([low, high]), Some([below, above])) = (self.hole, rims) {
            let up = if self.is_ball { c / 2.0 } else { 0.0 };
            let kind = if self.is_ball { Kind::Sphere { radius: low.hypot(up) } } else if low == high { Kind::Cylinder { radius: low } } else { Kind::Cone { radius: low, slope: (high - low) / c } };
            inwards.push(maker.face("hole", Surface::Basic(Basic { place: Place::at([a / 2.0, b / 2.0, up]), kind }), vec![vec![below], reversed(&[above])]));
        }
        maker.body(self.name, BodyKind::Solid, &inwards);
        maker.finished(self.name)
    }
}

/// Five rectangles around each other, so that no line leads through all of them
fn windmill([wide, high]: [f64; 2]) -> Vec<Tile> {
    let ([a, b], [c, d]) = ([wide / 3.0, 2.0 * wide / 3.0], [high / 3.0, 2.0 * high / 3.0]);
    tiles(&[[[0.0, b], [0.0, c]], [[b, wide], [0.0, d]], [[a, wide], [d, high]], [[0.0, a], [c, high]], [[a, b], [c, d]]])
}

/// Two rectangles above each other to the right of a third one. Swept from the left to the right, it would have other ends.
fn tee([wide, high]: [f64; 2], [from, at]: [f64; 2]) -> Vec<Tile> {
    tiles(&[[[0.0, from], [0.0, high]], [[from, wide], [0.0, at]], [[from, wide], [at, high]]])
}

/// Two rectangles above each other
fn step([wide, high]: [f64; 2], at: f64) -> Vec<Tile> {
    tiles(&[[[0.0, wide], [0.0, at]], [[0.0, wide], [at, high]]])
}

fn mesh(what: &str, model: &Model, size: f64, order: Order) -> Checked {
    let request = Request { order, filling: Filling::Hexes, ..Request::with(Wishes::new(size)) };
    mesh_checked(model, &request).unwrap_or_else(|trouble| panic!("{} with size {} and order {:?}: {}", what, size, order, trouble))
}

fn found(tiled: &Tiled, size: f64) -> Sweep {
    sweep(&tiled.model(), Id::new(0), size, Steps::Any).unwrap_or_else(|why| panic!("{}: {}", tiled.name, why))
}

/// Those that have a net with all nodes at whole numbers, and with it the number of elements of size 1
fn solids() -> Vec<(Tiled, usize)> {
    let window = tiles(&[[[0.0, 4.0], [0.0, 2.0]], [[0.0, 1.0], [2.0, 3.0]], [[1.0, 3.0], [2.0, 3.0]], [[3.0, 4.0], [2.0, 3.0]], [[0.0, 4.0], [3.0, 5.0]]]);
    vec![
        (Tiled { name: "tee", size: [3.0, 3.0, 3.0], sides: [tee([3.0, 3.0], [1.0, 1.0]), vec![], vec![], vec![]], ..Tiled::default() }, 27),
        // No edge leads all around, and each is at a height of its own.
        (Tiled { name: "stairs", size: [3.0, 3.0, 4.0], sides: [step([3.0, 4.0], 1.0), step([3.0, 4.0], 2.0), step([3.0, 4.0], 3.0), vec![]], ..Tiled::default() }, 36),
        (Tiled { name: "windmill", size: [3.0, 3.0, 3.0], sides: [windmill([3.0, 3.0]), vec![], vec![], vec![]], ..Tiled::default() }, 27),
        (Tiled { name: "two windmills", size: [6.0, 3.0, 3.0], sides: [windmill([6.0, 3.0]), windmill([3.0, 3.0]), vec![], vec![]], ..Tiled::default() }, 54),
        (Tiled { name: "windmill with turned normals", size: [3.0, 3.0, 3.0], sides: [windmill([3.0, 3.0]), vec![], vec![], vec![]], is_turned: true, ..Tiled::default() }, 27),
        (Tiled { name: "window", size: [4.0, 2.0, 5.0], sides: [vec![], vec![], window, vec![]], ..Tiled::default() }, 40),
    ]
}

/// The number of elements, all of which have to be cubes
fn numbers() -> usize {
    let mut count = 0;
    for (tiled, elements) in solids() {
        let model = tiled.model();
        assert!((volume(&model) - elements as f64).abs() < 1e-9, "{} isn't the solid that it should be", tiled.name);
        assert!(sweep(&model, Id::new(0), 1.0, Steps::Even).is_err(), "{} needs no walls", tiled.name);
        let found = found(&tiled, 1.0);
        assert!(found.rims.is_empty() && found.walls.len() == if tiled.inner.is_some() { 2 } else { 1 } && found.strain < 1e-6, "{} has a strain of {}", tiled.name, found.strain);
        for order in [Order::First, Order::Second] {
            let checked = mesh(tiled.name, &model, 1.0, order);
            let own = &checked.made.mesh;
            assert!(own.blocks().iter().all(|block| block.shape() == if order == Order::First { Shape::Hex8 } else { Shape::Hex20 }));
            assert_eq!(own.element_count(), elements, "elements of {}", tiled.name);
            let quality = &checked.accepted.solid.as_ref().expect("it has solid elements").quality;
            assert!(quality.scaled_jacobian.value > 1.0 - 1e-6 && quality.aspect.value < 1.0 + 1e-6, "{} has elements that aren't cubes", tiled.name);
            let expected = checked.made.estimate / elements as f64;
            assert!((0.99..1.01).contains(&expected), "{} was expected to have {} times as many", tiled.name, expected);
            count += 1;
        }
    }
    count
}

/// Where a step isn't at a multiple of the size, all edges across from it follow, so no layer leans. Other sizes work too, and give about as many elements as expected.
fn sizes() -> usize {
    let uneven = Tiled { name: "uneven tee", size: [3.0, 3.0, 3.0], sides: [tee([3.0, 3.0], [1.2, 1.3]), vec![], vec![], vec![]], ..Tiled::default() };
    let mut count = 0;
    for (tiled, elements) in solids().into_iter().chain([(uneven, 27)]) {
        for size in [1.0, 0.8, 0.45, 0.31] {
            let found = found(&tiled, size);
            assert!(found.strain < 1e-6, "{} has a strain of {} with elements of {}", tiled.name, found.strain, size);
            let checked = mesh(tiled.name, &tiled.model(), size, Order::First);
            let quality = &checked.accepted.solid.as_ref().expect("it has solid elements").quality;
            assert!(quality.scaled_jacobian.value > 1.0 - 1e-6 && quality.aspect.value < 2.5, "{} has elements that lean with a size of {}", tiled.name, size);
            let (own, volume) = (checked.made.mesh.element_count() as f64, elements as f64);
            assert!((0.75..2.2).contains(&(own * size.powi(3) / volume)) && (0.95..1.05).contains(&(own / checked.made.estimate)), "{} elements of {} in {}", own, size, tiled.name);
            count += 1;
        }
    }
    count
}

/// Two walls at once, which need the same number of layers at the same heights. Around the hole there is no net at the ends.
fn holes() -> usize {
    let size = [3.0; 3];
    let hole = |own: [Vec<Tile>; 4]| Some(own);
    let all = [
        Tiled { name: "stepped hole", size, inner: hole([step([1.0, 3.0], 1.0), vec![], step([1.0, 3.0], 2.0), vec![]]), ..Tiled::default() },
        Tiled { name: "steps on both", size, sides: [step([3.0, 3.0], 1.5), vec![], vec![], vec![]], inner: hole([vec![], step([1.0, 3.0], 1.0), vec![], vec![]]), ..Tiled::default() },
        Tiled { name: "round hole", size, sides: [step([3.0, 3.0], 1.3), vec![], vec![], vec![]], hole: Some([0.7, 0.7]), ..Tiled::default() },
    ];
    let mut count = 0;
    for tiled in all.into_iter().flat_map(|tiled| [false, true].map(|is_turned| Tiled { is_turned, ..tiled.clone() })) {
        let model = tiled.model();
        assert!(sweep(&model, Id::new(0), 0.5, Steps::Even).is_err(), "{} needs no walls", tiled.name);
        for (size, order) in [(0.5, Order::First), (0.36, Order::First), (0.54, Order::First), (0.8, Order::First), (0.5, Order::Second)] {
            let found = found(&tiled, size);
            // Layers can't always be at the same height on both sides. With 4 of them, a step at 1 is above the first and one at 2 above the third, so nodes at 1
            // are across from others at 2/3. With 5 of them, those at 1.5 are across from others at 1. That is over a way of 1, and 0.36 are a strain of 1.
            let most = if size == 0.5 || tiled.inner.is_none() { 0.0 } else { 0.5 / 0.36 };
            assert!(found.walls.len() == 2 && found.strain < most + 1e-6, "{} has {} walls and a strain of {}", tiled.name, found.walls.len(), found.strain);
            let measures = mesh(tiled.name, &model, size, order).accepted.measures;
            let off = measures[0].of_mesh / measures[0].of_geometry - 1.0;
            assert!(off.abs() < if tiled.hole.is_some() && order == Order::First { 0.02 } else { 1e-3 }, "{}: the volume is off by {}", tiled.name, off);
            count += 1;
        }
    }
    count
}

/// Four faces around a fifth one, whose edges lead out from it askew. Seen alone, the corner at the top right belongs to the face beside it, but then the
/// others don't fit. Only the choice that is best for all four together makes a net.
fn askew() -> usize {
    let [a, b, c, d] = [[1.5, 2.0], [4.5, 2.0], [4.5, 3.0], [1.5, 3.0]];
    let [left, below, right, above] = [[0.0, 1.2], [5.5, 0.0], [6.0, 6.9], [0.5, 7.0]];
    let front = vec![
        vec![a, left, [0.0, 0.0], below, b],
        vec![b, below, [6.0, 0.0], right, c],
        vec![c, right, [6.0, 7.0], above, d],
        vec![d, above, [0.0, 7.0], left, a],
        vec![a, b, c, d],
    ];
    let tiled = Tiled { name: "askew", size: [6.0, 3.0, 7.0], sides: [front, vec![], vec![], vec![]], ..Tiled::default() };
    let found = found(&tiled, 1.0);
    assert!(found.walls.len() == 1 && found.walls[0].bands.len() == 8, "{} walls", found.walls.len());
    mesh(tiled.name, &tiled.model(), 1.0, Order::First);
    1
}

/// Each has one thing that is bad about it, whose strain can be worked out by hand.
fn strains() -> usize {
    let tee = |size: Vector| [tee([size[0], size[2]], [1.0, 0.5 * size[2]]), vec![], vec![], vec![]];
    let of = |tiled: Tiled, size: f64, should: f64| {
        let strain = found(&tiled, size).strain;
        assert!((strain - should).abs() < 0.02 * should, "{}: a strain of {} and not {}", tiled.name, strain, should);
    };
    // It leans by 30 degrees, and 50 are a strain of 1.
    let size = [4.0, 4.0, 4.0];
    of(Tiled { name: "leans", size, sides: tee(size), lean: [4.0 * 30.0f64.to_radians().tan(), 0.0], ..Tiled::default() }, 0.5, 0.6);
    // Nine times as high at the right side, where five times is a strain of 1. The hole is there so that it can't be swept from the left to the right.
    let size = [4.0, 4.0, 0.5];
    of(Tiled { name: "roof", size, sides: tee(size), rise: 8.0, hole: Some([0.5, 0.5]), ..Tiled::default() }, 0.5, 2.0);
    // The hole is 1.5 away from the sides below and 0.5 above, and 2.2 times are a strain of 1.
    let size = [4.0, 4.0, 2.0];
    of(Tiled { name: "countersunk", size, sides: tee(size), hole: Some([0.5, 1.5]), ..Tiled::default() }, 0.5, 2.0 / 1.2);
    // With one segment on each edge, the only row between is at 1 in front and at 2 behind, 2 away. The hole is further away than that. A lean of 0.36 is a strain of 1.
    let size = [6.0, 2.0, 3.0];
    let sides = [step([6.0, 3.0], 1.0), vec![], step([6.0, 3.0], 2.0), vec![]];
    of(Tiled { name: "leaning rows", size, sides, hole: Some([0.3, 0.3]), ..Tiled::default() }, 6.0, 0.5 / 0.36);
    // The ball is as wide above as below, so that only its angle of 45 degrees with the ends is bad.
    let size = [6.0, 6.0, 2.0];
    of(Tiled { name: "ball", size, sides: tee(size), hole: Some([1.0, 1.0]), is_ball: true, ..Tiled::default() }, 0.5, 0.9);
    5
}

/// Steps on one side and a circle on another one, to which the net of that side is fitted
fn round_outline() -> usize {
    let tiled = Tiled { name: "a circle on a side", size: [3.0; 3], sides: [tee([3.0, 3.0], [1.0, 1.0]), vec![], vec![], vec![]], disc: Some(1.0), ..Tiled::default() };
    let model = tiled.model();
    let mut count = 0;
    for (size, order) in [(1.0, Order::First), (0.5, Order::Second), (0.31, Order::First)] {
        let found = found(&tiled, size);
        assert!(found.walls.len() == 1 && found.grafts.len() == 1, "{} walls and {} outlines", found.walls.len(), found.grafts.len());
        let checked = mesh(tiled.name, &model, size, order);
        let quality = &checked.accepted.solid.as_ref().expect("it has solid elements").quality;
        assert!(quality.scaled_jacobian.value > 0.3, "{} with a size of {} has a scaled Jacobian of {}", tiled.name, size, quality.scaled_jacobian.value);
        let measure = &checked.accepted.measures[0];
        assert!((measure.of_mesh - 27.0).abs() < 1e-6, "{} has a volume of {}", tiled.name, measure.of_mesh);
        count += 1;
    }
    count
}

/// What has no net, and why
fn refused() -> usize {
    let l_shaped = vec![vec![[0.0, 0.0], [3.0, 0.0], [3.0, 1.0], [1.0, 1.0], [1.0, 3.0], [0.0, 3.0]], tile([[1.0, 3.0], [1.0, 3.0]])];
    let halves = vec![vec![[0.0, 0.0], [3.0, 0.0], [3.0, 3.0]], vec![[0.0, 0.0], [3.0, 3.0], [0.0, 3.0]]];
    let size = [3.0, 3.0, 3.0];
    let all = [
        Tiled { name: "an edge across a side", size, sides: [halves, vec![], vec![], vec![]], ..Tiled::default() },
        // One of the sides would be a cap, so there are two of them.
        Tiled { name: "a side with an inner corner", size, sides: [l_shaped.clone(), l_shaped, vec![], vec![]], ..Tiled::default() },
    ];
    // Layers would have to turn by a right angle on the ledge around it, and again above it.
    let ledge = boxed("a ledge all around", &[[[0.0; 3], [4.0, 4.0, 1.0]], [[1.0, 1.0, 0.0], [3.0, 3.0, 3.0]]]);
    let models: Vec<(&str, Model)> = all.iter().map(|tiled| (tiled.name, tiled.model())).chain([("a ledge all around", ledge)]).collect();
    for (name, model) in &models {
        let fault = sweep(model, Id::new(0), 0.5, Steps::Any).map(|sweep| sweep.strain).expect_err(name);
        assert!(fault.reason == NOT_SWEPT, "{}: {}", name, fault);
    }
    models.len()
}

/// Five steps around a box. All vertices are nearly across from others, but if those belonged to each other, all steps would be at one height.
fn all_around() -> usize {
    let front = tiles(&[[[0.0, 6.0], [0.0, 3.0]], [[0.0, 6.0], [3.0, 4.0]], [[6.0, 12.0], [0.0, 1.0]], [[6.0, 12.0], [1.0, 4.0]]]);
    let sides = [front, step([6.0, 4.0], 2.0), step([12.0, 4.0], 3.0), step([6.0, 4.0], 1.0)];
    let tiled = Tiled { name: "five steps", size: [12.0, 6.0, 4.0], sides, ..Tiled::default() };
    let checked = mesh(tiled.name, &tiled.model(), 1.0, Order::Second);
    let quality = &checked.accepted.solid.as_ref().expect("it has solid elements").quality;
    assert!(checked.made.mesh.element_count() == 288 && quality.scaled_jacobian.value > 1.0 - 1e-6, "{} elements in place of cubes", checked.made.mesh.element_count());
    1
}

/// Where faces may be merged, a side in five parts becomes one face again before anything else is done, since its steps cost elements for nothing.
fn merged() -> usize {
    let judge = |steps: Steps| move |model: &Model, body: Id<Body>| pipeline::strain(model, body, 0.5, steps);
    let (even, any) = (judge(Steps::Even), judge(Steps::Any));
    let (tiled, _) = solids().remove(2);
    let mut work = Work::new(tiled.model(), Vec::new());
    assert!(any(work.model(), Id::new(0)).is_ok_and(|strain| strain <= 1.0));
    let cuts = cut_corners(&mut work, &[0], &[&even, &any], &|_, _| Vec::new(), WORK, false).unwrap_or_else(|why| panic!("{}: {}", tiled.name, why));
    assert!(cuts.is_empty() && work.model().topology().faces.len() == 6, "{} faces and {:?}", work.model().topology().faces.len(), cuts);
    1
}

/// Copies that are moved, turned, scaled and numbered in another way have as many elements, and as good ones.
fn copies() -> usize {
    let mut random = Random(11);
    let mut count = 0;
    for (k, (tiled, elements)) in solids().into_iter().enumerate() {
        for (seed, size) in [(1, 1.0), (2, 1000.0), (3, 0.02)] {
            let model = changed(&tiled.model(), &random.place(), size, seed + 10 * k as u64);
            let checked = mesh(tiled.name, &model, size, if seed % 2 == 0 { Order::First } else { Order::Second });
            assert_eq!(checked.made.mesh.element_count(), elements, "elements of a copy of {}", tiled.name);
            let quality = &checked.accepted.solid.as_ref().expect("it has solid elements").quality;
            assert!(quality.scaled_jacobian.value > 1.0 - 1e-4 && quality.aspect.value < 1.0 + 1e-4, "a copy of {} has elements that aren't cubes", tiled.name);
            count += 1;
        }
    }
    count
}

fn main() {
    println!("walls: ok, {} meshes with all elements as worked out by hand, {} of other sizes, {} with holes, {} askew, {} with steps all around, {} with a circle on another side, {} strains, {} refused, {} merged, {} copies", numbers(), sizes(), holes(), askew(), all_around(), round_outline(), strains(), refused(), merged(), copies());
}
