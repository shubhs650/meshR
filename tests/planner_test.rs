//! crates: arena assembly fault idealise geom_api geom_model geom_shape io mesh_core mesh_line meshcheck model_samples pipeline planner prep survey
//! build: release
//! What the planner chooses for each body, why, and what it does when that doesn't work out

use assembly::BODIES_OVERLAP;
use fault::Subject;
use geom_api::{BodyKind, Geometry};
use geom_api::vector::Vector;
use geom_model::Model;
use geom_shape::Place;
use mesh_core::{Entity, Frame, Mesh, Region, Section, Shape};
use model_samples::{Maker, Side, X, Z, alone, bar, boxed, changed, holed, together, touching};
use pipeline::{Filling, Order, Request};
use survey::Wishes;
use planner::{Action, Choice, Filled, Method, Planned, fill, fill_again, fill_otherwise, fill_poor, plan_bodies};
use prep::Work;

use Method::{Beam, Shell, Solid};

fn block(name: &str, from: Vector, size: Vector) -> Model {
    boxed(name, &[[from, [0, 1, 2].map(|k| from[k] + size[k])]])
}

/// A tube along z, or a cup if it has a flat bottom of the same thickness
fn round(name: &str, from: f64, height: f64, radius: f64, wall: f64, is_cup: bool) -> Model {
    let tube = alone(name, &|maker: &mut Maker| {
        let inner = radius - wall;
        let circle = |maker: &mut Maker, z: f64, radius: f64| maker.circle([0.0, 0.0, z], Z, radius);
        let [low, high, top] = [(0.0, radius), (height, radius), (height, inner)].map(|(z, radius)| circle(maker, z, radius));
        let floor = if is_cup { wall } else { 0.0 };
        let bottom = circle(maker, floor, inner);
        let back = model_samples::reversed;
        let down = |maker: &mut Maker, loops| maker.face("below", model_samples::plane([0.0; 3], [0.0, 0.0, -1.0]), loops);
        if is_cup {
            down(maker, vec![back(&[low])]);
            maker.face("floor", model_samples::plane([0.0, 0.0, wall], Z), vec![vec![bottom]]);
        } else {
            down(maker, vec![back(&[low]), vec![bottom]]);
        }
        maker.face("above", model_samples::plane([0.0, 0.0, height], Z), vec![vec![high], back(&[top])]);
        maker.face("outside", model_samples::cylinder([0.0; 3], Z, radius), vec![vec![low], back(&[high])]);
        let inside = maker.face("inside", model_samples::cylinder([0.0; 3], Z, inner), vec![vec![bottom], back(&[top])]);
        maker.body(name, geom_api::BodyKind::Solid, &[inside]);
    });
    changed(&tube, &Place::at([0.0, 0.0, from]), 1.0, 0)
}

fn all(work: &Work) -> Vec<usize> {
    (0..work.model().topology().bodies.len()).collect()
}

fn planned(models: &[Model]) -> Result<Planned, fault::Fault> {
    let work = Work::new(together(models), Vec::new());
    plan_bodies(&work, &all(&work), None, &[])
}

/// What is chosen for models whose shape says it, with the steps
fn shapes() -> usize {
    let long = |name: &str, length: f64| block(name, [0.0; 3], [length, 1.0, 1.0]);
    let wall = |thickness: f64| round("tube", 0.0, 4.0, 1.0, thickness, false);
    let floor = |at: f64| block("floor", [-5.0, -5.0, at - 0.5], [10.0, 10.0, 0.5]);
    let stepped = |far: f64| boxed("stepped", &[[[0.0; 3], [10.0, 10.0, 0.9]], [[10.0, 0.0, 0.0], [10.0 + far, 10.0, 2.4]]]);
    let square = |name: &str, from: f64, to: f64, is_cup: bool| {
        let wall = |low: [f64; 2], high: [f64; 2]| [[low[0], low[1], from], [high[0], high[1], to]];
        let mut blocks = vec![wall([0.0, 0.0], [2.0, 0.05]), wall([0.0, 1.95], [2.0, 2.0]), wall([0.0, 0.05], [0.05, 1.95]), wall([1.95, 0.05], [2.0, 1.95])];
        if is_cup {
            blocks.push([[0.05, 0.05, from], [1.95, 1.95, from + 0.05]]);
        }
        boxed(name, &blocks)
    };
    let cases: Vec<(&str, Vec<Model>, Vec<Method>, Vec<Action>, bool)> = vec![
        ("a bar that is long enough", vec![long("bar", 10.05)], vec![Beam], vec![Action::Beams(vec![0])], false),
        ("a bar that isn't", vec![long("bar", 9.95)], vec![Solid], vec![], false),
        ("a plate that is thin enough", vec![block("plate", [0.0; 3], [10.0, 12.0, 0.99])], vec![Shell], vec![Action::Shells(vec![0])], false),
        ("a plate that isn't", vec![block("plate", [0.0; 3], [10.0, 12.0, 1.01])], vec![Solid], vec![], false),
        // The thin part has a volume of 90, and the thick one 24 for each unit that it is long.
        ("a plate with a thick end that is short enough", vec![stepped(3.65)], vec![Shell], vec![Action::Shells(vec![0])], false),
        ("a plate with a thick end that isn't", vec![stepped(3.85)], vec![Solid], vec![], false),
        // The middle of the wall bends with a radius of 1 less half of its thickness.
        ("a tube that is thin enough", vec![wall(0.095)], vec![Shell], vec![Action::Shells(vec![0])], false),
        ("a tube that isn't", vec![wall(0.0953)], vec![Solid], vec![], false),
        ("a long tube", vec![round("tube", 0.0, 20.1, 1.0, 0.05, false)], vec![Beam], vec![Action::Beams(vec![0])], false),
        ("a long tube that goes on into a cup", vec![changed(&round("cup", 0.0, 2.0, 1.0, 0.05, true), &Place::along([0.0, 0.0, 22.1], [0.0, 0.0, -1.0], X).unwrap(), 1.0, 0), round("tube", 0.0, 20.1, 1.0, 0.05, false)],
            vec![Shell, Shell], vec![Action::Unite(vec![0, 1]), Action::Shells(vec![0])], false),
        ("two long tubes in a row", vec![round("far", 0.0, 20.1, 1.0, 0.05, false), round("near", 20.1, 20.1, 1.0, 0.05, false)], vec![Beam, Beam], vec![Action::Beams(vec![0, 1])], false),
        ("a long square tube that goes on into a square cup", vec![square("cup", -2.0, 0.0, true), square("tube", 0.0, 20.1, false)], vec![Shell, Shell], vec![Action::Unite(vec![0, 1]), Action::Shells(vec![0])], false),
        ("two long tubes that go on into a cup", vec![changed(&round("cup", 0.0, 2.0, 1.0, 0.05, true), &Place::along([0.0, 0.0, 42.2], [0.0, 0.0, -1.0], X).unwrap(), 1.0, 0), round("far", 0.0, 20.1, 1.0, 0.05, false), round("near", 20.1, 20.1, 1.0, 0.05, false)],
            vec![Shell; 3], vec![Action::Unite(vec![0, 1, 2]), Action::Shells(vec![0])], false),
        ("a tube with a lid", vec![wall(0.05), bar("lid", [0.0, 0.0, 4.0], 1.0, 0.05)], vec![Shell, Shell], vec![Action::Unite(vec![0, 1]), Action::MergeFaces(0.0), Action::Shells(vec![0])], false),
        ("a long tube on a thin floor", vec![floor(0.0), round("tube", 0.0, 20.1, 1.0, 0.05, false)], vec![Shell, Beam], vec![Action::Shells(vec![0]), Action::Beams(vec![0])], true),
        ("a short bar on a long one", vec![block("long", [0.0; 3], [1.0, 1.0, 12.0]), block("short", [1.0, 0.0, 0.0], [5.1, 1.0, 1.0])], vec![Beam, Beam], vec![Action::Beams(vec![0, 1])], false),
        ("a short tube on a long bar", vec![block("long", [-6.0, -0.5, -1.0], [12.0, 1.0, 1.0]), round("tube", 0.0, 5.1, 0.4, 0.03, false)], vec![Beam, Beam], vec![Action::Beams(vec![0, 1])], false),
        ("a short bar on a thin floor", vec![floor(0.0), block("short", [0.0; 3], [0.5, 0.5, 3.0])], vec![Solid, Solid], vec![Action::Share(vec![0, 1])], false),
        ("a bar on a long one that is too short", vec![block("long", [0.0; 3], [1.0, 1.0, 12.0]), block("short", [1.0, 0.0, 0.0], [4.9, 1.0, 1.0])], vec![Solid, Solid], vec![Action::Share(vec![0, 1])], false),
        ("a bar that lies on a thin floor", vec![floor(0.0), block("bar", [-4.0, 0.0, 0.0], [8.0, 0.5, 0.5])], vec![Solid, Solid], vec![Action::Share(vec![0, 1])], false),
        // As a beam nothing would join it to the floor, and as a wall it is one shell with it. The floor stays what it is.
        ("a long rib on a thin floor", vec![block("floor", [-7.0, -7.0, -0.5], [14.0, 14.0, 0.5]), block("rib", [-6.0, 0.0, 0.0], [12.0, 0.1, 1.1])], vec![Shell, Shell], vec![Action::Unite(vec![0, 1]), Action::Shells(vec![0])], false),
        ("a short rib on a thin floor", vec![floor(0.0), block("rib", [0.0; 3], [2.0, 0.19, 1.0])], vec![Shell, Shell], vec![Action::Unite(vec![0, 1]), Action::Shells(vec![0])], false),
        ("a rib that is too stout", vec![floor(0.0), block("rib", [0.0; 3], [2.0, 0.21, 1.0])], vec![Solid, Solid], vec![Action::Share(vec![0, 1])], false),
        ("a short rib on a block", vec![block("foot", [-5.0; 3], [10.0, 10.0, 5.0]), block("rib", [0.0; 3], [2.0, 0.19, 1.0])], vec![Solid, Solid], vec![Action::Share(vec![0, 1])], false),
        ("a wall and a post on a block", vec![block("foot", [-5.0; 3], [10.0, 10.0, 5.0]), block("wall", [-4.0, 0.0, 0.0], [8.0, 0.2, 4.0]), block("post", [2.0, 3.0, 0.0], [0.2, 0.2, 4.0])],
            vec![Solid, Shell, Beam], vec![Action::Shells(vec![1]), Action::Beams(vec![1])], true),
        ("blocks apart", vec![block("one", [0.0; 3], [1.0; 3]), block("two", [2.0; 3], [1.0; 3])], vec![Solid, Solid], vec![], false),
        ("a block between two bars that touch it", vec![block("one", [0.0; 3], [2.0; 3]), block("two", [2.0, 0.0, 0.0], [2.0; 3])], vec![Solid, Solid], vec![Action::Share(vec![0, 1])], false),
    ];
    let count = cases.len();
    for (what, models, methods, actions, has_ends) in cases {
        let plan = planned(&models).unwrap_or_else(|fault| panic!("{}: {}", what, fault));
        let found: Vec<Method> = plan.choices.iter().map(|choice| choice.method).collect();
        assert_eq!(found, methods, "{}: {:?}", what, plan.choices);
        // How far faces may be apart that are merged depends on the model's size.
        let steps: Vec<Action> = plan.actions.iter().map(|step| if let Action::MergeFaces(_) = step { Action::MergeFaces(0.0) } else { step.clone() }).collect();
        assert_eq!((steps, plan.has_ends), (actions, has_ends), "{}", what);
        assert!(plan.choices.iter().all(|choice| !choice.why.is_empty() && !choice.name.is_empty()) && plan.notes.is_empty(), "{}: {:?}", what, plan);
    }
    count
}

/// Why something isn't what its shape allows
fn reasons() {
    let why = |models: &[Model], body: usize| planned(models).unwrap_or_else(|fault| panic!("{}", fault)).choices[body].to_string();
    let has = |text: String, parts: &[&str]| parts.iter().for_each(|part| assert!(text.contains(part), "`{}` isn't in `{}`", part, text));
    let floor = block("floor", [-5.0, -5.0, -0.5], [10.0, 10.0, 0.5]);
    has(why(&[floor.clone(), block("bar", [-4.0, 0.0, 0.0], [8.0, 0.5, 0.5])], 1), &["body 1 bar: solid elements, since beams wouldn't do: touching-bodies", "nothing would join floor and bar"]);
    has(why(&[floor, block("bar", [-4.0, 0.0, 0.0], [8.0, 0.5, 0.5])], 0), &["body 0 floor: solid elements, since shells wouldn't do: touching-bodies"]);
    has(why(&[block("bar", [0.0; 3], [12.0, 1.0, 1.0])], 0), &["body 0 bar: beams, since it is a straight member with the profile `rectangle`, 12.0 times as long as wide"]);
    has(why(&[block("bar", [0.0; 3], [7.0, 1.0, 1.0])], 0), &["solid elements, since it isn't all walls", "only 7.0 times as long as wide"]);
    let cup = round("cup", 0.0, 2.0, 1.0, 0.05, true);
    let cup = changed(&cup, &Place::along([0.0, 0.0, 22.1], [0.0, 0.0, -1.0], X).unwrap(), 1.0, 0);
    has(why(&[cup, round("tube", 0.0, 20.1, 1.0, 0.05, false)], 1), &["body 1 tube: shells, since its end goes on into a wall of cup"]);
    // A strip that goes on from a plate's edge, and a bar there, which can't be a wall
    let plate = block("plate", [0.0; 3], [10.0, 10.0, 0.3]);
    has(why(&[plate.clone(), block("strip", [10.0, 0.0, 0.0], [40.0, 3.5, 0.3])], 1), &["body 1 strip: shells, since its end goes on into a wall of plate"]);
    has(why(&[plate, block("bar", [10.0, 0.0, 0.0], [4.0, 0.3, 0.3])], 1), &["body 1 bar: beams, since it is a straight member"]);
    // Twelve bars that lie on a floor are given up at once, and then the floor. Each has its own reason.
    let mut models = vec![block("floor", [-5.0, -5.0, -0.5], [10.0, 10.0, 0.5])];
    let names = ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l"];
    models.extend(names.iter().enumerate().map(|(k, name)| block(name, [-4.0, 0.7 * k as f64 - 4.5, 0.0], [8.0, 0.5, 0.5])));
    let plan = planned(&models).unwrap_or_else(|fault| panic!("{}", fault));
    assert!(plan.tries == 3 && plan.choices.iter().all(|choice| choice.method == Solid), "{} tries: {:?}", plan.tries, plan.choices);
    for (choice, name) in plan.choices[1..].iter().zip(&names) {
        has(choice.to_string(), &["since beams wouldn't do", &format!("nothing would join floor and {},", name)]);
    }
    // What two solids can't both be, nothing joins.
    let fault = planned(&[block("one", [0.0; 3], [2.0; 3]), block("two", [0.5, 0.5, 1.0], [1.0; 3])]).unwrap_err();
    assert_eq!(fault.reason, BODIES_OVERLAP, "{}", fault);
}

/// One shell for a skirt and the course that it laps over would lie where they touch. That is outside of the other courses, which are thinner and flush inside.
/// So the skirt and what it touches become solids. The course below, which is the first body, stays a shell, and so do those above, as one.
fn courses() {
    let course = |name: &str, from: f64, wall: f64| round(name, from, 4.0, 0.94 + wall, wall, false);
    let below = course("below", -4.0, 0.04);
    let models = [below, course("low", 0.0, 0.06), course("middle", 4.0, 0.04), course("high", 8.0, 0.04), round("skirt", -3.0, 4.0, 1.05, 0.05, false)];
    let plan = planned(&models).unwrap_or_else(|fault| panic!("{}", fault));
    let methods: Vec<Method> = plan.choices.iter().map(|choice| choice.method).collect();
    assert_eq!(methods, [Shell, Solid, Shell, Shell, Solid], "{:?}", plan.choices);
    assert!(plan.actions.contains(&Action::Unite(vec![2, 3])) && plan.has_ends, "{:?}", plan.actions);
    let touches = [1, 4].map(|body| plan.choices[body].why.contains("which touch side by side"));
    assert_eq!(touches, [true; 2], "{:?}", plan.choices);
}

/// Solids that have common faces already count as touching.
fn shared_before() {
    let cup = changed(&round("cup", 0.0, 2.0, 1.0, 0.05, true), &Place::along([0.0, 0.0, 22.1], [0.0, 0.0, -1.0], X).unwrap(), 1.0, 0);
    let mut work = Work::new(together(&[cup, round("tube", 0.0, 20.1, 1.0, 0.05, false)]), Vec::new());
    let tolerance = assembly::tolerance_of(work.model());
    assembly::share(&mut work, &[0, 1], tolerance).unwrap();
    let plan = plan_bodies(&work, &[0, 1], None, &[]).unwrap_or_else(|fault| panic!("{}", fault));
    assert_eq!(plan.actions, [Action::Unite(vec![0, 1]), Action::Shells(vec![0])], "{:?}", plan.choices);
    assert!(plan.choices[1].why.contains("goes on into a wall of cup"), "{}", plan.choices[1]);
    // The post stands on the foot and beside a block that is tied to it. So it hangs together with both.
    let models = [block("foot", [0.0; 3], [10.0, 10.0, 5.0]), block("beside", [10.0, 0.0, 0.0], [10.0, 10.0, 10.0]), block("post", [9.5, 5.0, 5.0], [0.5, 0.5, 5.5])];
    let mut work = Work::new(together(&models), Vec::new());
    let of = |body: usize| assembly::Side { bodies: vec![body], faces: Vec::new() };
    assembly::tie(&mut work, [&of(0), &of(1)], tolerance).unwrap_or_else(|fault| panic!("{}", fault));
    let plan = plan_bodies(&work, &[2], None, &[]).unwrap_or_else(|fault| panic!("{}", fault));
    assert!(plan.choices[0].method == Beam && plan.has_ends, "{}", plan.choices[0]);
    // The sheet comes last now. A tube that goes on from what is a shell already can't be one with it any more, and as solid elements it holds the shell's edge.
    let mut work = Work::new(together(&[round("can", 0.0, 4.0, 1.0, 0.05, false), round("tube", 4.0, 4.0, 1.0, 0.05, false)]), Vec::new());
    idealise::shells(&mut work, &[0], &idealise::Limits::default()).unwrap_or_else(|fault| panic!("{}", fault));
    let plan = plan_bodies(&work, &[0], None, &[]).unwrap_or_else(|fault| panic!("{}", fault));
    assert!(plan.choices[0].method == Solid && plan.has_ends && plan.choices[0].why.contains("goes on along another body"), "{}", plan.choices[0]);
    // Nothing is left to do for blocks.
    let mut work = Work::new(together(&[block("one", [0.0; 3], [1.0; 3]), block("two", [1.0, 0.0, 0.0], [1.0; 3])]), Vec::new());
    assembly::share(&mut work, &[0, 1], tolerance).unwrap();
    assert!(plan_bodies(&work, &[0, 1], None, &[]).unwrap_or_else(|fault| panic!("{}", fault)).actions.is_empty());
}

/// Every model of bodies that touch has a plan, also elsewhere and in another order, and that has one line for each body.
fn samples() -> usize {
    let mut count = 0;
    for sample in touching() {
        for seed in 0..2 {
            let model = if seed == 0 { sample.model.clone() } else { changed(&sample.model, &Place::along([31.0, -7.0, 12.0], [0.3, 0.5, 0.8], [1.0, 0.2, 0.0]).unwrap(), 25.0, 7) };
            let work = Work::new(model, Vec::new());
            let bodies = all(&work);
            let plan = plan_bodies(&work, &bodies, None, &[]).unwrap_or_else(|fault| panic!("{}: {}", sample.name, fault));
            assert_eq!(plan.choices.iter().map(|choice: &Choice| choice.body).collect::<Vec<usize>>(), bodies, "{}", sample.name);
            count += 1;
        }
    }
    count
}

fn request(order: Order) -> Request {
    Request { order, ..Request::new(0.5) }
}

/// A sweep where a body has one. Otherwise rows of hexahedra in first order, and tetrahedra in second, also in those that share a face with them
fn fillings() {
    use Filling::{HexesAndWedges, Mostly, Tets};
    // The hole goes through the plate alone, so the plate can be swept and the block under it can't, once its top has the ring as a part.
    let models = [holed("plate", [2.0, 2.0, 0.5], [1.0, 1.0], 0.4), block("beside", [2.0, 0.5, 0.0], [1.0, 1.0, 0.5]), block("far", [5.0; 3], [1.0; 3])];
    let mut work = Work::new(together(&models), Vec::new());
    let tolerance = assembly::tolerance_of(work.model());
    assembly::share(&mut work, &[0, 1], tolerance).unwrap();
    let what = |filled: &[Filled]| filled.iter().map(|own| own.filling).collect::<Vec<Filling>>();
    let follows = |request: &Request, filled: &[Filled]| filled.iter().all(|own| request.filling_of(own.body) == own.filling);
    let start = |order: Order| {
        let mut request = request(order);
        let (filled, planned) = fill(work.model(), &mut request, true).unwrap_or_else(|fault| panic!("{}", fault));
        // The plan is that of the request with all choices in it.
        assert_eq!(planned.expect("it can be meshed").estimate, pipeline::plan(work.model(), &request).unwrap().estimate);
        assert_eq!(what(&filled), [HexesAndWedges; 3], "{:?}: {:?}", order, filled);
        assert!(follows(&request, &filled) && filled.iter().all(|own| own.why.contains("is swept from")), "{:?}", filled);
        (request, filled)
    };
    let mut lower = |request: &mut Request, filled: &mut Vec<Filled>, subject: Option<&Subject>, why: &str, expected: [Filling; 3]| {
        assert!(fill_otherwise(work.model(), request, filled, subject, why), "{}", why);
        assert_eq!(what(filled), expected, "{}: {:?}", why, filled);
        assert!(follows(request, filled), "{}", why);
    };
    let first = Some(&Subject::Body(0));
    // The first block is in the way, and in second order the one beside it has to follow.
    let (mut request, mut filled) = start(Order::Second);
    lower(&mut request, &mut filled, first, "a trial", [Tets, Tets, HexesAndWedges]);
    assert!(filled[0].why == "hexahedra wouldn't do: a trial" && filled[2].why.contains("is swept from"), "{:?}", filled);
    assert!(filled[1].why.contains("shares a face with plate"), "{:?}", filled);
    // What is about no body with hexahedra is about all.
    lower(&mut request, &mut filled, first, "another trial", [Tets; 3]);
    assert!(filled[0].why == "hexahedra wouldn't do: a trial" && filled[2].why == "hexahedra wouldn't do: another trial", "{:?}", filled);
    assert!(!fill_otherwise(work.model(), &mut request, &mut filled, None, "a third one"), "nothing is left to change");
    // In first order there is something between the two, and pyramids join all of them.
    let (mut request, mut filled) = start(Order::First);
    lower(&mut request, &mut filled, first, "a trial", [Mostly, HexesAndWedges, HexesAndWedges]);
    lower(&mut request, &mut filled, first, "another trial", [Tets, HexesAndWedges, HexesAndWedges]);
    assert!(filled[0].why == "hexahedra wouldn't do: another trial" && filled[1].why.contains("is swept from"), "{:?}", filled);
    lower(&mut request, &mut filled, first, "a third one", [Tets, Mostly, Mostly]);
    lower(&mut request, &mut filled, None, "a fourth one", [Tets; 3]);
    assert!(!fill_otherwise(work.model(), &mut request, &mut filled, None, "a fifth one"), "nothing is left to change");
    // What the request says itself stays, and the neighbours follow it.
    let first = work.model().topology().bodies.ids().next().unwrap();
    let wish = |filling: Filling, own: Filling, order: Order| Request { filling, fillings: vec![(first, own)], ..self::request(order) };
    let mut own = wish(Tets, Tets, Order::Second);
    let (filled, _) = fill(work.model(), &mut own, true).unwrap();
    assert_eq!(what(&filled), [Tets, HexesAndWedges], "{:?}", filled);
    assert_eq!(own.filling_of(first), Tets);
    // Where rows were asked for, bodies are swept if that goes, never have tetrahedra alone, and nobody chooses for the others.
    let mut own = wish(Tets, Mostly, Order::First);
    let (mut filled, _) = fill(work.model(), &mut own, false).unwrap();
    assert!(what(&filled) == [HexesAndWedges] && filled[0].body == first, "{:?}", filled);
    assert!(fill_otherwise(work.model(), &mut own, &mut filled, None, "a trial"));
    assert_eq!([what(&filled)[0], own.filling_of(first)], [Mostly; 2]);
    assert!(!fill_otherwise(work.model(), &mut own, &mut filled, None, "another trial"), "tetrahedra were not asked for");
    let mut own = wish(Mostly, Tets, Order::First);
    assert_eq!(what(&fill(work.model(), &mut own, false).unwrap().0), [HexesAndWedges; 2]);
    // A ball isn't a stack of layers.
    let ball = Work::new(model_samples::whole_ball("ball", [0.0; 3], 1.0), Vec::new());
    for (order, expected) in [(Order::First, Mostly), (Order::Second, Tets)] {
        let (filled, _) = fill(ball.model(), &mut self::request(order), true).unwrap();
        assert!(what(&filled) == [expected] && filled[0].why.contains("can't be swept: not-sweepable"), "{:?}", filled);
    }
    // Rows that turn out to need too many tetrahedra on the way give way to tetrahedra alone, and only they do.
    let mut own = self::request(Order::First);
    let (mut filled, _) = fill(ball.model(), &mut own, true).unwrap();
    own.on_the_way = 10;
    let Err(fault) = pipeline::mesh(ball.model(), &own) else { panic!("ten tetrahedra don't fill a ball") };
    assert!(fault.reason == fault::TOO_MANY && fill_again(ball.model(), &mut own, &mut filled, Some(&fault), &fault.to_string()), "{}", fault);
    assert!(what(&filled) == [Tets] && filled[0].why.starts_with("hexahedra in rows would take too much here: too-many-elements"), "{:?}", filled);
    pipeline::mesh(ball.model(), &own).expect("only rows have that limit");
    let (mut own, mut swept) = start(Order::First);
    assert!(!fill_again(work.model(), &mut own, &mut swept, Some(&fault), "too much") && what(&swept) == [HexesAndWedges; 3], "{:?}", swept);
    assert!(fill_again(work.model(), &mut own, &mut swept, None, "a trial") && what(&swept) == [Mostly; 3], "{:?}", swept);
    // A ring whose outside has its edge higher than its inside can be swept, but its elements lean by atan(0.8 / 0.2), and up to 50 degrees nothing is doubted. So they are measured. At a corner
    // in the middle the scaled Jacobian is the cosine of that, 1 / sqrt(17), which is enough. With edges further apart it is 1 / sqrt(37), which isn't, and nothing is left but tetrahedra.
    for (low, high, times, poor) in [(0.6, 1.4, "1.5", None), (0.4, 1.6, "1.6", Some("one has a scaled Jacobian of 0.16"))] {
        let ring = alone("ring", &|maker: &mut Maker| maker.hoop("ring", &[[1.0, 0.0], [1.2, 0.0], [1.2, high], [1.2, 2.0], [1.0, 2.0], [1.0, low]]));
        let mut own = self::request(Order::Second);
        let (mut filled, _) = fill(&ring, &mut own, true).unwrap();
        assert!(what(&filled) == [HexesAndWedges] && filled[0].why.contains(&format!("leans {} times as far", times)), "{:?}", filled);
        let meshed = pipeline::mesh(&ring, &own).unwrap();
        assert_eq!(fill_poor(&ring, &mut own, &mut filled, &meshed.mesh), poor.is_some(), "{:?}", filled);
        assert!(what(&filled) == [if poor.is_some() { Tets } else { HexesAndWedges }] && follows(&own, &filled), "{:?}", filled);
        assert!(poor.is_none_or(|why| filled[0].why.contains(why)), "{:?}", filled);
        assert!(!fill_poor(&ring, &mut own, &mut filled, &meshed.mesh), "what has tetrahedra isn't measured again");
    }
    // Nor is it the planner's choice if there are too many.
    let mut small = Request { limit: 10, ..self::request(Order::Second) };
    assert_eq!(fill(work.model(), &mut small, true).unwrap_err().reason.0, "too-many-elements");
}

/// Single elements whose worst corner is known, at one end or at the other, in a body whose sweep is doubted and in one beside it that isn't
fn corners() {
    let ring = alone("ring", &|maker: &mut Maker| maker.hoop("ring", &[[1.0, 0.0], [1.2, 0.0], [1.2, 1.4], [1.2, 2.0], [1.0, 2.0], [1.0, 0.6]]));
    let model = together(&[ring, block("far", [5.0; 3], [1.0; 3])]);
    let mut request = request(Order::First);
    let (filled, _) = fill(&model, &mut request, true).unwrap();
    assert!(filled.iter().all(|own| own.filling == Filling::HexesAndWedges) && filled[0].why.contains("are measured") && !filled[1].why.contains("are measured"), "{:?}", filled);
    let half = 0.75f64.sqrt();
    let square = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
    let regular = [[0.0, 0.0], [1.0, 0.0], [0.5, half]];
    // A side of a rhombus with an angle of asin(0.28), so the first corner has 0.28. The third one is right above (1, 1), at (1.96, 0.28). Two sides of the rhombus meet there with 0.28 and the one to
    // the other end is sqrt(1 + 0.96^2 + 0.72^2) = sqrt(2.44) long: 0.18. In the triangle it is 0.08 / sqrt(0.2564) / sqrt(0.75) at the first corner, and more at the third.
    let rhombus = [[0.0, 0.0], [1.0, 0.0], [1.96, 0.28], [0.96, 0.28]];
    let flat = [[0.0, 0.0], [1.0, 0.0], [0.5, 0.08]];
    let ends: [(&[[f64; 2]], &[[f64; 2]], Option<&str>); 6] = [
        (&square, &square, None),
        (&square, &rhombus, Some("0.18")),
        (&rhombus, &square, Some("0.18")),
        (&regular, &regular, None),
        (&regular, &flat, Some("0.18")),
        (&flat, &regular, Some("0.18")),
    ];
    for (low, high, expected) in ends {
        for body in 0..2 {
            let frame = Frame::around([0.0; 3], [2.0; 3]).unwrap();
            let mut mesh = Mesh::new(frame);
            let section = mesh.add_section(Section::Solid);
            let region = mesh.add_region(Region { body, entity: Entity::Body(body), material: 0, section });
            let points = [(low, 0.0), (high, 1.0)].into_iter().flat_map(|(end, z)| end.iter().map(move |at| [at[0], at[1], z]));
            let points: Vec<Vector> = points.collect();
            let nodes: Vec<u32> = points.iter().map(|&at| mesh.add_node(frame.snap(at).unwrap())).collect();
            mesh.add_element(if low.len() == 4 { Shape::Hex8 } else { Shape::Wedge6 }, &nodes, region);
            let (mut request, mut own) = (request.clone(), filled.clone());
            let is_poor = fill_poor(&model, &mut request, &mut own, &mesh);
            let expected = expected.filter(|_| body == 0);
            assert_eq!(is_poor, expected.is_some(), "{:?} in body {}", points, body);
            match expected {
                None => assert_eq!(own, filled),
                Some(least) => assert!(own[0].why.contains(&format!("one has a scaled Jacobian of {},", least)) && own[0].filling != Filling::HexesAndWedges && own[1] == filled[1], "{:?}", own),
            }
        }
    }
}

/// Teeth along one side of a plate that are finer than the elements may be. Each of their edges is a segment all the same, and the forecast knows what those lead to. It returns the mesh in parts of
/// the forecast.
fn teeth() -> [f64; 2] {
    [Filling::Tets, Filling::Mostly].map(|filling| {
        let teeth = 100;
        let mut outline = vec![[0.0, 0.0], [1.0, 0.0]];
        outline.extend((0..teeth).flat_map(|k| [[1.0 - k as f64 / teeth as f64, 1.0], [1.0 - (k as f64 + 0.5) / teeth as f64, 1.02]]));
        outline.push([0.0, 1.0]);
        let model = alone("comb", &|maker| {
            maker.prism(&outline.iter().map(|&[x, y]| Side::Straight([x, y, 0.0])).collect::<Vec<Side>>(), 0.5);
            maker.body("comb", BodyKind::Solid, &[]);
        });
        let made = pipeline::mesh(&model, &Request { filling, ..Request::with(Wishes { smallest: 0.1, ..Wishes::new(0.2) }) }).expect("a comb can be meshed");
        let accepted = meshcheck::check(io::native(&made.mesh).as_bytes()).expect("the mesh is right");
        let ratio = accepted.elements as f64 / made.estimate;
        assert!(0.5 < ratio && ratio < 2.0, "{:?}: {} elements, {} of the forecast", filling, accepted.elements, ratio);
        ratio
    })
}

/// A block with a corner cut off that leaves edges of some length, and a narrow face between them. Too short ones are refused before meshing, with the edge
/// and its place, and all others make a mesh that the checker accepts. Without a smallest size, elements would follow the narrow face, and too
/// many of them are refused at once, too.
fn short_edges() {
    for (short, smallest, refused) in [
        (1e-9, 0.05, Some(mesh_line::SHORT_EDGE)), (5e-8, 0.05, Some(mesh_line::SHORT_EDGE)), (1.2e-7, 0.05, None), (1e-6, 0.05, None), (1e-3, 0.0, None),
        (3e-7, 0.0, Some(fault::TOO_MANY)), (1e-9, 0.0, Some(fault::TOO_MANY)),
    ] {
        let corners = [[0.0; 3], [1.0, 0.0, 0.0], [1.0, 1.0 - short, 0.0], [1.0 - short, 1.0, 0.0], [0.0, 1.0, 0.0]];
        let model = alone("cut", &|maker| {
            maker.prism(&corners.map(Side::Straight), 0.5);
            maker.body("cut", BodyKind::Solid, &[]);
        });
        for order in [Order::First, Order::Second] {
            let request = Request { order, limit: 5_000_000, ..Request::with(Wishes { smallest, ..Wishes::new(0.1) }) };
            match pipeline::mesh(&model, &request) {
                Ok(made) => {
                    assert!(refused.is_none(), "an edge of {}", short);
                    let accepted = meshcheck::check(io::native(&made.mesh).as_bytes());
                    assert!(accepted.is_ok(), "an edge of {}: {}", short, accepted.err().unwrap().first[0]);
                }
                Err(fault) => {
                    assert!(refused == Some(fault.reason), "an edge of {}: {}", short, fault);
                    let Subject::Edge(edge) = fault.subject else { panic!("not an edge: {}", fault) };
                    let truth = if fault.reason == fault::TOO_MANY { 0.5 } else { short * 2f64.sqrt() };
                    assert!((model.length(arena::Id::new(edge as usize)).value / truth - 1.0).abs() < 1e-6, "{}", fault);
                    let at = fault.place.unwrap();
                    assert!((at[0] - 1.0).abs() < 1e-6 && (at[1] - 1.0).abs() < 1e-6, "{}", fault);
                }
            }
        }
    }
}

fn main() {
    let shapes = shapes();
    short_edges();
    let forecast = teeth();
    reasons();
    shared_before();
    courses();
    let samples = samples();
    fillings();
    corners();
    println!("planner: ok, {} shapes, {} models of bodies that touch, a comb with {:.2} and {:.2} of the forecast", shapes, samples, forecast[0], forecast[1]);
}
