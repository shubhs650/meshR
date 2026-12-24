//! crates: arena exact fault geom_api geom_analytic size_field mesh_core skin mesh_line mesh_surface survey mesh_tet optimise high_order fit pipeline samples io tet_rules meshcheck
//! build: release
//! Second-order meshes of all shapes: their middle nodes are on the true surface, and the checker accepts them.
use fault::NOT_SUPPORTED;
use fit::OFF_SURFACE;
use geom_analytic::Place;
use geom_api::Geometry;
use geom_api::vector::distance;
use high_order::{WOULD_FOLD, second_order};
use mesh_core::{Frame, Shape};
use mesh_tet::Options;
use pipeline::{Made, Order, Request, mesh_solids};
use samples::{any_place, shapes};
use skin::Skin;
use survey::Wishes;

fn request(size: f64, turn: f64, order: Order) -> Request {
    Request { wishes: Wishes { turn, ..Wishes::new(size) }, order, ..Request::new(size) }
}

/// The errors of the volume and of all areas, as parts of them, by the checker's own account
fn checked(name: &str, made: &Made) -> [f64; 2] {
    let text = io::native(&made.mesh);
    let accepted = meshcheck::check(text.as_bytes()).unwrap_or_else(|found| panic!("{}: {}", name, found.first[0]));
    let mut sums = [[0.0; 2]; 2];
    for measure in &accepted.measures {
        let sum = &mut sums[if measure.kind == meshcheck::Kind::Body { 0 } else { 1 }];
        sum[0] += (measure.of_mesh - measure.of_geometry).abs();
        sum[1] += measure.of_geometry;
    }
    sums.map(|[error, whole]| error / whole)
}

/// Every shape at the default turn, where it is and elsewhere
fn all_shapes() -> usize {
    let there = any_place(&mut samples::Random(0x7465_7431));
    let parts: Vec<_> = (0..4).map(|part| std::thread::spawn(move || some_shapes(there, part))).collect();
    parts.into_iter().map(|part| { let Ok(elements) = part.join() else { unreachable!() }; elements }).sum()
}

/// Every fourth of them
fn some_shapes(there: Place, first: usize) -> usize {
    let mut elements = 0;
    for place in [Place::HOME, there] {
        for sample in shapes(place).into_iter().skip(first).step_by(4) {
            let [low, high] = sample.model.bounds();
            for part in [1.0, 0.07] {
                let size = part * distance(low, high);
                let made = |order| {
                    mesh_solids(&sample.model, &request(size, 30.0, order)).unwrap_or_else(|fault| panic!("{}: {}", sample.name, fault))
                };
                let second = made(Order::Second);
                assert!(second.mesh.blocks().len() == 1 && second.mesh.blocks()[0].shape() == Shape::Tet10);
                assert!(second.curved.as_ref().unwrap().evenness > 0.2, "{}: {:?}", sample.name, second.curved);
                let errors = checked(sample.name, &second);
                assert!(errors[0].max(errors[1]) < 1e-3, "{} at {}: volume and areas are {:?} off", sample.name, size, errors);
                if part == 1.0 {
                    // Volumes inside and outside of a wall can cancel, and areas can't.
                    let flat = checked(sample.name, &made(Order::First));
                    let is_better = errors[1] < 0.05 * flat[1] || errors[1] < 1e-9;
                    assert!(is_better, "{}: areas are {} off, and {} with flat elements", sample.name, errors[1], flat[1]);
                }
                elements += second.mesh.element_count();
            }
        }
    }
    elements
}

/// Large turns are hard. They give a good mesh or a refusal with a name. Middle nodes on the surface may give way by that much.
fn coarse(give: f64) -> [usize; 2] {
    let mut counts = [0; 2];
    for turn in [45.0, 60.0] {
        for sample in shapes(Place::HOME) {
            match mesh_solids(&sample.model, &Request { give, ..request(10.0, turn, Order::Second) }) {
                Ok(made) => { checked(sample.name, &made); counts[0] += 1 }
                Err(fault) => { assert!(fault.reason == WOULD_FOLD && fault.place.is_some(), "{}: {}", sample.name, fault); counts[1] += 1 }
            }
        }
    }
    counts
}

/// Beside the holes of a flange, some middle nodes inside have to give way to the bulge of the surface.
fn holes() {
    let model = shapes(Place::HOME).into_iter().find(|sample| sample.name == "flange").unwrap().model;
    for size in [0.8, 0.3] {
        let made = mesh_solids(&model, &request(size, 45.0, Order::Second)).unwrap_or_else(|fault| panic!("flange at {}: {}", size, fault));
        let curved = made.curved.as_ref().unwrap();
        assert!(curved.moves > 0 && curved.evenness > 0.3, "{:?}", curved);
        checked("flange", &made);
    }
}

/// Beside a tip, the surface inside a triangle isn't what its sides promise, and the measures have to allow for that.
fn tips() {
    let model = shapes(Place::HOME).into_iter().find(|sample| sample.name == "tip").unwrap().model;
    for size in [1.0, 0.45, 0.2] {
        let made = mesh_solids(&model, &request(size, 20.0, Order::Second)).unwrap_or_else(|fault| panic!("tip at {}: {}", size, fault));
        checked("tip", &made);
    }
}

fn refusals() {
    let model = shapes(Place::HOME).into_iter().find(|sample| sample.name == "cylinder").unwrap().model;
    let [low, high] = model.bounds();
    let sizes = survey::survey(&model, &Wishes::new(1.0)).unwrap();
    // A grid without room for the exact tests
    let mut skin = Skin::new(Frame::around(low, high).unwrap());
    mesh_line::mesh_edges(&model, &sizes, &mut skin).unwrap();
    mesh_surface::mesh_faces(&model, &sizes, &mut skin).unwrap();
    let volume = mesh_tet::fill(&model, skin, &sizes, Options::default()).unwrap();
    let Err(fault) = second_order(&model, &volume, 0.0, &[]) else { panic!("no refusal") };
    assert_eq!(fault.reason, NOT_SUPPORTED);

    // One node off the surface, a corner or a middle
    let mesh = mesh_solids(&model, &request(1.0, 30.0, Order::Second)).unwrap().mesh;
    let close = 1e-9 * distance(low, high);
    let furthest = fit::check(&model, &mesh, close, &[]).unwrap().unwrap();
    assert!(furthest.distance < 4.0 * mesh.frame.step());
    let corner = mesh.facets[0].corners()[0];
    let block = &mesh.blocks()[0];
    let middle = (0..block.len())
        .flat_map(|element| Shape::Tet10.edges().iter().enumerate().map(move |(k, &edge)| (block.nodes(element), k, edge)))
        .find_map(|(nodes, k, [a, b])| {
            let sides = mesh.facets.iter().any(|facet| facet.corners().contains(&nodes[a]) && facet.corners().contains(&nodes[b]));
            if sides { Some(nodes[4 + k]) } else { None }
        })
        .unwrap();
    for node in [corner, middle] {
        let mut moved = mesh.clone();
        moved.set_node(node, moved.frame.snap(mesh.position(node).map(|at| at + 0.01)).unwrap());
        let Err(fault) = fit::check(&model, &moved, close, &[]) else { panic!("no refusal") };
        assert_eq!(fault.reason, OFF_SURFACE);
    }
}

fn main() {
    refusals();
    let elements = all_shapes();
    let [good, refused] = coarse(0.0);
    assert!(good >= 23, "only {} coarse meshes are good", good);
    assert_eq!(coarse(0.21), [24, 0]);
    tips();
    holes();
    println!("high_order, fit: ok, {} elements in 48 meshes, and with coarse ones {} good and {} refused", elements, good, refused);
}
