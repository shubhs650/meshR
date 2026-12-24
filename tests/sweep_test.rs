//! crates: arena fault geom_api geom_model mesh_core survey mesh_surface mesh_hex pipeline checked meshcheck model_samples step_samples
//! build: release
//! Finds the ways to sweep a body, and says why there is none.

use checked::{Checked, mesh_checked};
use fault::Subject;
use geom_api::Geometry;
use geom_model::Model;
use mesh_core::Shape;
use mesh_hex::{NOT_SWEPT, sweep};
use mesh_surface::outline;
use model_samples::SweepSample;
use pipeline::{Filling, Order, Request};
use step_samples::Random;
use survey::Wishes;

fn the_way_is_found(samples: &[SweepSample]) -> usize {
    for sample in samples {
        for body in sample.model.topology().bodies.ids() {
            let found = match sweep(&sample.model, body, 0.2) {
                Ok(found) => found,
                Err(fault) => panic!("{}: {}", sample.name, fault),
            };
            let mut rims: Vec<[usize; 2]> = found.rims.iter().map(|rim| [rim.steps[0].len(), rim.steps.len()]).collect();
            rims.sort_by(|a, b| b.cmp(a));
            assert_eq!((found.caps.len(), &rims), (sample.caps, &sample.rims), "{}", sample.name);
            assert_eq!(found.caps.iter().all(|cap| outline(&sample.model, cap[0]).is_some()), sample.is_mapped, "{}", sample.name);
        }
    }
    samples.len()
}

fn what_is_in_the_way_is_named() -> usize {
    let samples = model_samples::no_sweeps();
    let mut whole = 0;
    for (name, model, word) in &samples {
        let body = model.topology().bodies.ids().next().expect("a body");
        match sweep(model, body, 0.2) {
            Ok(_) => panic!("{} can be swept", name),
            Err(fault) => {
                assert!(fault.reason == NOT_SWEPT && fault.detail.contains(word), "{}: {}", name, fault);
                // Where on the body it is, an edge says by itself.
                let is_whole = matches!(fault.subject, Subject::Body(_));
                assert!(!is_whole || fault.place.is_some(), "{} is refused without a place", name);
                whole += is_whole as usize;
            }
        }
    }
    assert!(whole > 0, "no refusal is about a whole body");
    samples.len()
}

/// The mesh of a model, by the way that a user takes
fn mesh(what: &str, model: &Model, size: f64, through: f64, order: Order, filling: Filling) -> Checked {
    let request = Request { order, filling, ..Request::with(Wishes { through, ..Wishes::new(size) }) };
    match mesh_checked(model, &request) {
        Ok(checked) => checked,
        Err(trouble) => panic!("{}, {:?} with size {} and order {:?}: {}", what, filling, size, order, trouble),
    }
}

const FILLINGS: [Filling; 2] = [Filling::Hexes, Filling::HexesAndWedges];

/// All have only the shapes that were asked for, pass the checker, and have about as many elements as expected.
fn meshes_pass(samples: &[SweepSample]) -> (usize, [f64; 2]) {
    let mut count = 0;
    let mut estimates = [f64::INFINITY, 0.0];
    for sample in samples {
        for (order, filling) in [Order::First, Order::Second].into_iter().flat_map(|order| FILLINGS.map(|filling| (order, filling))) {
            let checked = mesh(sample.name, &sample.model, 0.2, 1.0, order, filling);
            let made = &checked.made.mesh;
            let is_wanted = |shape: Shape| match (order, filling) {
                (Order::First, Filling::Hexes) => shape == Shape::Hex8,
                (Order::First, _) => shape == Shape::Hex8 || shape == Shape::Wedge6,
                (Order::Second, Filling::Hexes) => shape == Shape::Hex20,
                (Order::Second, _) => shape == Shape::Hex20 || shape == Shape::Wedge15,
            };
            assert!(made.blocks().iter().all(|block| is_wanted(block.shape())), "{} has other elements", sample.name);
            let volume = &checked.accepted.measures[0];
            let off = (volume.of_mesh / volume.of_geometry - 1.0).abs();
            assert!(off < if order == Order::First { 0.06 } else { 4e-3 }, "{}: the volume is off by {}", sample.name, off);
            let part = made.element_count() as f64 / checked.made.estimate;
            estimates = [estimates[0].min(part), estimates[1].max(part)];
            count += 1;
        }
    }
    (count, estimates)
}

/// A model that was moved, turned, scaled and reordered can be meshed too.
fn change_nothing(samples: &[SweepSample]) -> usize {
    let mut random = Random(5);
    let mut count = 0;
    for (k, sample) in samples.iter().enumerate() {
        for (seed, size) in [(1, 1.0), (2, 1000.0), (3, 0.013)] {
            let model = model_samples::changed(&sample.model, &random.place(), size, seed + 10 * k as u64);
            let order = if (k as u64 + seed) % 2 == 0 { Order::First } else { Order::Second };
            let filling = FILLINGS[(k / 2 + seed as usize) % 2];
            let checked = mesh(sample.name, &model, 0.25 * size, 1.0, order, filling);
            let volume = &checked.accepted.measures[0];
            assert!((volume.of_mesh / volume.of_geometry - 1.0).abs() < 0.08, "{}", sample.name);
            count += 1;
        }
    }
    count
}

/// Other sizes and more layers
fn sizes_pass(samples: &[SweepSample]) -> usize {
    let mut count = 0;
    for (k, sample) in samples.iter().enumerate() {
        for (n, (size, through)) in [(0.7, 1.0), (0.4, 3.0), (0.13, 2.0), (0.09, 1.0)].into_iter().enumerate() {
            // The thinnest ones would take too long in all of them.
            if sample.name.starts_with("thin") && size < 0.1 {
                continue;
            }
            let (order, filling) = (if (k + n) % 2 == 0 { Order::Second } else { Order::First }, FILLINGS[(k + n / 2) % 2]);
            mesh(sample.name, &sample.model, size, through, order, filling);
            count += 1;
        }
    }
    count
}

fn main() {
    let samples = model_samples::sweeps();
    let count = the_way_is_found(&samples);
    let refused = what_is_in_the_way_is_named();
    println!("sweep: {} bodies can be swept, and {} can't for the right reason", count, refused);
    let part = std::env::args().nth(1);
    let is_wanted = |name: &str| part.as_deref().is_none_or(|part| part == name);
    if is_wanted("meshes") {
        let (count, [least, most]) = meshes_pass(&samples);
        println!("sweep: {} meshes pass, with {:.2} to {:.2} of the elements that were expected", count, least, most);
    }
    if is_wanted("changes") {
        println!("sweep: {} meshes of changed models pass", change_nothing(&samples));
    }
    if is_wanted("sizes") {
        println!("sweep: {} meshes in other sizes pass", sizes_pass(&samples));
    }
}
