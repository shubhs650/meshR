//! crates: fault geom_api geom_model prep assembly partition mesh_hex mesh_core survey pipeline checked meshcheck model_samples step_samples
//! build: release
//! Solids with round ends and round edges, filled with hexahedra by a layer all around them. Volumes are worked out by hand.

use std::f64::consts::PI;

use assembly::share;
use checked::{Checked, mesh_checked};
use geom_api::Geometry;
use geom_model::Model;
use mesh_core::Shape;
use mesh_hex::sweep;
use model_samples::{Bend, Maker, alone, bar, changed, rounded_box, together, volume, whole_ball};
use partition::{WORK, cut_corners};
use pipeline::{Filling, Order, Request, Steps};
use prep::Work;
use step_samples::Random;
use survey::Wishes;

const SIZE: f64 = 0.3;

/// A solid turned around z
fn turned(name: &str, profile: &[([f64; 2], Bend)]) -> Model {
    alone(name, &|maker: &mut Maker| {
        let inwards = maker.lathe(name, profile, false);
        maker.body(name, geom_api::BodyKind::Solid, &inwards);
    })
}

struct Case {
    name: &'static str,
    model: Model,
    volume: f64,
    /// How many edges part its round ends from the sides, and how many pieces it is cut into
    edges: usize,
    pieces: usize,
    /// The least scaled Jacobian that is asked for
    least: f64,
}

fn cases() -> Vec<Case> {
    use Bend::{Left, Straight};
    let case = |name, model, volume, edges, pieces, least| Case { name, model, volume, edges, pieces, least };
    // An edge with a radius r on a bar with radius R takes away what is between a square and a quarter of a circle, turned around.
    let rounded = |outer: f64, r: f64| 2.0 * PI * (r * r * (outer - r / 2.0) - (PI * r * r / 4.0 * (outer - r) + r * r * r / 3.0));
    vec![
        case("ball", whole_ball("ball", [0.3, 0.2, 0.1], 1.0), 4.0 / 3.0 * PI, 2, 1, 0.25),
        case("half ball", turned("half ball", &[([0.0, 0.0], Straight), ([1.0, 0.0], Left([0.0, 0.0])), ([0.0, 1.0], Straight)]), 2.0 / 3.0 * PI, 1, 1, 0.25),
        case(
            "capsule", turned("capsule", &[([0.0, -1.0], Left([0.0, 0.0])), ([1.0, 0.0], Straight), ([1.0, 2.0], Left([0.0, 2.0])), ([0.0, 3.0], Straight)]),
            4.0 / 3.0 * PI + 2.0 * PI, 0, 1, 0.25,
        ),
        case(
            "bar with a round edge", turned("bar", &[([0.0, 0.0], Straight), ([1.0, 0.0], Straight), ([1.0, 1.5], Left([0.6, 1.5])), ([0.6, 1.9], Straight), ([0.0, 1.9], Straight)]),
            PI * 1.9 - rounded(1.0, 0.4), 0, 1, 0.25,
        ),
        // Its flat faces with the roundings around them are the ends.
        case(
            "box with round edges", rounded_box([2.0, 1.6, 1.2], 0.3).finished("box"),
            2.0 * 1.6 * 1.2 - 4.0 * (1.4 + 1.0 + 0.6) * 0.09 * (1.0 - PI / 4.0) - 0.027 * (8.0 - 4.0 / 3.0 * PI), 0, 1, 0.2,
        ),
        case("cone", turned("cone", &[([0.0, 0.0], Straight), ([1.0, 0.0], Straight), ([0.0, 1.0], Straight)]), PI / 3.0, 1, 1, 0.2),
        case("double cone", turned("double cone", &[([0.0, -1.25], Straight), ([1.0, 0.0], Straight), ([0.0, 1.25], Straight)]), 2.5 * PI / 3.0, 1, 1, 0.25),
        case("sharp cone", turned("cone", &[([0.0, 0.0], Straight), ([1.0, 0.0], Straight), ([0.0, 2.0], Straight)]), 2.0 * PI / 3.0, 1, 1, 0.15),
    ]
}

/// Lets the search do what it has to, and gives the model with how many edges are new and how many solids there are.
fn prepared(name: &str, model: Model) -> (Model, usize, usize) {
    let edges = model.topology().edges.len();
    let mut work = Work::new(model, Vec::new());
    let bodies: Vec<usize> = (0..work.model().topology().bodies.len()).collect();
    let judge = |model: &Model, body| pipeline::strain(model, body, SIZE, Steps::Even);
    let done = cut_corners(&mut work, &bodies, &[&judge], &|model, body| pipeline::lacking(model, body), WORK, false);
    assert!(done.is_ok(), "{}: {}", name, done.unwrap_err());
    let model = work.model().clone();
    let (now, bodies) = (model.topology().edges.len(), model.topology().bodies.len());
    (model, now - edges, bodies)
}

fn mesh(name: &str, model: &Model, size: f64, order: Order) -> Checked {
    match mesh_checked(model, &Request { order, filling: Filling::Hexes, ..Request::with(Wishes::new(size)) }) {
        Ok(checked) => checked,
        Err(trouble) => panic!("{} in {:?} order: {}", name, order, trouble),
    }
}

fn round_solids() {
    let mut random = Random(11);
    for (k, case) in cases().into_iter().enumerate() {
        let off = (volume(&case.model) / case.volume - 1.0).abs();
        assert!(off < 1e-9, "{} has a volume of {}, and not {}", case.name, volume(&case.model), case.volume);
        let (model, edges, pieces) = prepared(case.name, case.model.clone());
        assert_eq!((edges, pieces), (case.edges, case.pieces), "{}", case.name);
        assert!((volume(&model) / case.volume - 1.0).abs() < 1e-9, "{} has another volume with its new edges", case.name);
        for order in [Order::First, Order::Second] {
            let checked = mesh(case.name, &model, SIZE, order);
            let made = &checked.made.mesh;
            let wanted = if order == Order::First { Shape::Hex8 } else { Shape::Hex20 };
            assert!(made.blocks().iter().all(|block| block.shape() == wanted), "{} has other elements", case.name);
            let off = (checked.accepted.measures[0].of_mesh / case.volume - 1.0).abs();
            assert!(off < if order == Order::First { 0.08 } else { 5e-3 }, "{} in {:?} order: the volume is off by {}", case.name, order, off);
            let part = made.element_count() as f64 / checked.made.estimate;
            let least = checked.accepted.solid.as_ref().expect("it has solid elements").quality.scaled_jacobian.value;
            println!("wrap: {} in {:?} order: {} elements, {:.2} of those expected, scaled Jacobian {:.3}, volume off by {:.1e}", case.name, order, made.element_count(), part, least, off);
            assert!((0.5..2.0).contains(&part), "{} has {:.2} of the elements that were expected", case.name, part);
            assert!(least > case.least, "{} in {:?} order has a scaled Jacobian of {}", case.name, order, least);
        }
        // Somewhere else, turned, in another size and in another order
        for size in [1.0, 250.0] {
            let other = changed(&case.model, &random.place(), size, k as u64 + 1);
            let mut work = Work::new(other, Vec::new());
            let judge = |model: &Model, body| pipeline::strain(model, body, SIZE * size, Steps::Even);
            cut_corners(&mut work, &[0], &[&judge], &|_, _| Vec::new(), WORK, false).unwrap_or_else(|why| panic!("{} moved: {}", case.name, why));
            mesh(case.name, work.model(), SIZE * size, if k % 2 == 0 { Order::First } else { Order::Second });
        }
    }
}

/// In coarse meshes too, the ring around a tip has a multiple of 8 segments, and enough rings go over a dome.
fn coarse() {
    for (name, sizes, jacobian, volume) in [("cone", [0.45, 0.36, 0.24], 0.22, 3e-3), ("capsule", [0.7, 0.6, 0.5], 0.3, 1.2e-3)] {
        let case = cases().into_iter().find(|case| case.name == name).expect("it is one of them");
        for size in sizes {
            let mut work = Work::new(case.model.clone(), Vec::new());
            let judge = |model: &Model, body| pipeline::strain(model, body, size, Steps::Even);
            cut_corners(&mut work, &[0], &[&judge], &|_, _| Vec::new(), WORK, false).unwrap_or_else(|why| panic!("{}: {}", name, why));
            let checked = mesh(name, work.model(), size, Order::Second);
            let least = checked.accepted.solid.as_ref().expect("it has solid elements").quality.scaled_jacobian.value;
            let off = (checked.accepted.measures[0].of_mesh / case.volume - 1.0).abs();
            println!("wrap: {} with sides of {}: {} elements, scaled Jacobian {:.3}, volume off by {:.1e}", name, size, checked.made.mesh.element_count(), least, off);
            assert!(least > jacobian && off < volume, "{} with sides of {}", name, size);
        }
    }
}

/// A tip that is too sharp is refused while cuts are looked for, and says why.
fn needles() {
    for across in [3.0f64, 40.0, 44.0] {
        let needle = turned("needle", &[([0.0, 0.0], Bend::Straight), ([1.0, 0.0], Bend::Straight), ([0.0, 1.0 / (across / 2.0).to_radians().tan()], Bend::Straight)]);
        let judge = |model: &Model, body| pipeline::strain(model, body, SIZE, Steps::Even);
        let why = cut_corners(&mut Work::new(needle, Vec::new()), &[0], &[&judge], &|_, _| Vec::new(), WORK, false).expect_err("it is too sharp");
        assert!(why.detail.contains(&format!("there are {:.0} degrees across a tip here", across)), "{}", why);
    }
}

/// Solids without round ends get no such layer.
fn others() -> usize {
    let samples = model_samples::sweeps();
    for sample in &samples {
        for body in sample.model.topology().bodies.ids() {
            let found = sweep(&sample.model, body, 0.2, Steps::Even).unwrap_or_else(|why| panic!("{}: {}", sample.name, why));
            assert!(!found.is_wrapped, "{} needs no layer around it", sample.name);
        }
    }
    samples.len()
}

/// What a solid shares with the one beside it stays as it is.
fn beside_another() {
    let half: Model = turned("half ball", &[([0.0, 0.0], Bend::Straight), ([1.0, 0.0], Bend::Left([0.0, 0.0])), ([0.0, 1.0], Bend::Straight)]);
    let both = together(&[bar("bar", [0.0, 0.0, -1.0], 1.0, 1.0), half]);
    let mut work = Work::new(both, Vec::new());
    share(&mut work, &[0, 1], 1e-6).expect("they touch");
    let (model, edges, pieces) = prepared("a bar with a round end", work.model().clone());
    assert_eq!((edges, pieces), (1, 2), "a bar with a round end");
    for order in [Order::First, Order::Second] {
        let checked = mesh("a bar with a round end", &model, SIZE, order);
        assert_eq!(checked.accepted.parts, 1, "the bar and its end share nodes");
    }
}

fn main() {
    round_solids();
    beside_another();
    coarse();
    needles();
    println!("wrap: {} round solids are filled in both orders, and {} others get no layer", cases().len(), others());
}
