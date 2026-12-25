//! crates: arena exact fault crew geom_api geom_analytic size_field mesh_core skin mesh_line mesh_surface survey mesh_tet optimise high_order fit pipeline samples io tet_rules meshcheck
//! build: release
//! Models go in, and meshes come out that the checker accepts, or a refusal with a name.
use crew::{Limits, watched};
use fault::{BAD_REQUEST, NOT_SUPPORTED};
use geom_analytic::{Bolts, Model, Place};
use geom_api::{BodyKind, Geometry};
use mesh_tet::TOO_MANY;
use pipeline::{Made, Request, mesh_solids};
use samples::{Turned, any_place, shapes};
use survey::Wishes;

/// Meshes a model and has the file checked.
fn made(name: &str, model: &dyn Geometry, request: &Request) -> (Made, meshcheck::Accepted) {
    let made = mesh_solids(model, request).unwrap_or_else(|fault| panic!("{}: {}", name, fault));
    let text = io::native(&made.mesh);
    let accepted = meshcheck::check(text.as_bytes()).unwrap_or_else(|found| panic!("{}: {}", name, found.first[0]));
    (made, accepted)
}

/// Every shape, coarse and fine, where it is and turned: the file passes, and the estimate was about right.
fn all_shapes() -> (usize, [f64; 2]) {
    let mut random = samples::Random(0x7069_7065);
    let mut worst = [1.0f64, 1.0];
    let mut elements = 0;
    for turned in [false, true] {
        let place = if turned { any_place(&mut random) } else { Place::HOME };
        for sample in shapes(place) {
            for turn in [30.0, 50.0] {
                let [low, high] = sample.model.bounds();
                let size = 0.3 * geom_api::vector::distance(low, high);
                let request = Request { wishes: Wishes { turn, ..Wishes::new(size) }, ..Request::new(size) };
                let (made, accepted) = made(sample.name, &sample.model, &request);
                assert_eq!(accepted.bodies, 1);
                let ratio = accepted.elements as f64 / made.estimate;
                worst = [worst[0].min(ratio), worst[1].max(ratio)];
                elements += accepted.elements;
            }
        }
    }
    (elements, worst)
}

/// Two bodies that share a face share its nodes.
fn touching() {
    let (_, model) = samples::two_blocks_model(1);
    let (made, accepted) = made("two blocks", &model, &Request::new(0.3));
    assert_eq!(accepted.bodies, 2);
    let between = made.mesh.facets.iter().filter(|facet| facet.front.is_some() && facet.back.is_some()).count();
    assert!(between > 2, "{} facets between the blocks", between);
}

/// A cone as sharp as a needle, whose tip has long thin triangles. Nodes too close over them made thousands of flat elements.
fn needle() -> f64 {
    let mut model = Model::new();
    let cone = model.cone("needle", Place::HOME, [1.0, 0.0], 57.0).unwrap();
    model.add_body("needle", cone);
    let (_, accepted) = made("needle", &model, &Request::new(5.0));
    let angle = accepted.solid.unwrap().quality.smallest_angle.value;
    assert!(angle > 10.0, "a needle has an angle of {} degrees", angle);
    angle
}

/// Bolt holes with a thousandth of their width between them: the fine elements stay between them, and the estimate knows.
fn close_holes() -> f64 {
    let (count, radius) = (6, 0.25);
    let circle = (radius + 0.00025) / (std::f64::consts::PI / count as f64).sin();
    let mut model = Model::new();
    let flange = model.flange("flange", Place::HOME, 0.1, 1.0, 0.2, Bolts { count, circle, radius, first: 0.1 }).unwrap();
    model.add_body("flange", flange);
    let (made, accepted) = made("close holes", &model, &Request::new(0.3));
    let ratio = accepted.elements as f64 / made.estimate;
    assert!(accepted.elements < 1_000_000 && 0.2 < ratio && ratio < 5.0, "{} elements, {} of the estimate", accepted.elements, ratio);
    ratio
}

fn same_again() {
    let sample = shapes(Place::HOME).into_iter().find(|sample| sample.name == "nozzle").unwrap();
    let [one, two] = [0, 1].map(|_| io::native(&mesh_solids(&sample.model, &Request::new(1.0)).unwrap().mesh));
    assert!(one == two, "the same request gave two different meshes");
}

fn refusals() {
    // A wall of a thousandth: refused at once, with the wall's place
    let mut model = Model::new();
    let shell = model.tube("shell", Place::HOME, 1.0, 1.001, 3.0).unwrap();
    model.add_body("shell", shell);
    let Err(fault) = mesh_solids(&model, &Request { limit: 1_000_000, ..Request::new(0.1) }) else { panic!("no refusal") };
    assert_eq!(fault.reason, TOO_MANY);
    let at = fault.place.unwrap();
    assert!(((at[0] * at[0] + at[1] * at[1]).sqrt() - 1.0).abs() < 0.002);
    // Before meshing, since the count is an estimate
    assert!(fault.detail.starts_with("about "), "{}", fault);

    // A size that nobody can mean: refused without counting through the solid in steps of that size
    let hopeless = watched(Limits { seconds: Some(5.0), ..Limits::default() }, || {
        let block = shapes(Place::HOME).into_iter().next().unwrap().model;
        mesh_solids(&block, &Request::new(1e-9)).err().map(|fault| fault.reason)
    });
    assert_eq!(hopeless, Ok(Some(TOO_MANY)));

    let Err(fault) = mesh_solids(&Model::new(), &Request::new(0.1)) else { panic!("no refusal") };
    assert_eq!(fault.reason, BAD_REQUEST);

    let block = shapes(Place::HOME).into_iter().next().unwrap().model;
    let mut sheet = Turned::new(Box::new(block), Place::HOME);
    let body = sheet.topology.bodies.ids().next().unwrap();
    sheet.topology.bodies[body].kind = BodyKind::Sheet;
    let Err(fault) = mesh_solids(&sheet, &Request::new(0.1)) else { panic!("no refusal") };
    assert_eq!(fault.reason, NOT_SUPPORTED);
}

fn main() {
    touching();
    same_again();
    refusals();
    let (angle, ratio) = (needle(), close_holes());
    let (elements, worst) = all_shapes();
    println!("pipeline: ok, {} elements, {:.2} to {:.2} of the estimate, and {:.2} between close holes; a needle has {:.1} degrees", elements, worst[0], worst[1], ratio, angle);
}
