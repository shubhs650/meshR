//! crates: arena fault geom_api geom_analytic geom_model mesh_core size_field survey skin mesh_surface model_samples mesh_hex io meshcheck fit
//! build: release
//! Finds the ways to sweep a body, and says why there is none.

use geom_api::Geometry;
use mesh_core::Frame;
use mesh_hex::{NOT_SWEPT, Options, sweep, sweeps};
use mesh_surface::outline;

fn the_way_is_found() -> usize {
    let samples = model_samples::sweeps();
    for sample in &samples {
        for body in sample.model.topology().bodies.ids() {
            let found = match sweep(&sample.model, body) {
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
    for (name, model, word) in &samples {
        let body = model.topology().bodies.ids().next().expect("a body");
        match sweep(model, body) {
            Ok(_) => panic!("{} can be swept", name),
            Err(fault) => {
                assert!(fault.reason == NOT_SWEPT && fault.detail.contains(word), "{}: {}", name, fault);
            }
        }
    }
    samples.len()
}

fn meshes_pass() -> usize {
    let mut count = 0;
    for sample in model_samples::sweeps() {
        let model = &sample.model;
        let ways = sweeps(model).expect("there is a way");
        for (is_second_order, has_wedges) in [(false, false), (true, false), (false, true), (true, true)] {
            let wishes = survey::Wishes { through: 0.0, layered: mesh_hex::layered(&ways), ..survey::Wishes::new(0.2) };
            let sizes = survey::survey(model, &wishes).expect("sizes");
            let [low, high] = model.bounds();
            let frame = if is_second_order { Frame::for_curves(low, high) } else { Frame::around(low, high) }.expect("a frame");
            let what = format!("{}, order {}{}", sample.name, if is_second_order { 2 } else { 1 }, if has_wedges { ", with wedges" } else { "" });
            let options = Options { through: 1, has_wedges, is_second_order };
            let made = match mesh_hex::mesh(model, &sizes, frame, &ways, options) {
                Ok(made) => made.mesh,
                Err(fault) => {
                    println!("{}: {}", what, fault);
                    continue;
                }
            };
            match meshcheck::check(io::native(&made).as_bytes()) {
                Ok(found) => {
                    let off = found.measures[0].of_mesh / found.measures[0].of_geometry - 1.0;
                    println!("{}: {} elements, volume off by {:.1e}, {:?}", what, found.elements, off, made.blocks().iter().map(|block| (block.shape(), block.len())).collect::<Vec<_>>());
                    count += 1;
                }
                Err(refusal) => println!("{}: REFUSED {}", what, refusal.first[0]),
            }
        }
    }
    count
}

fn main() {
    println!("{} meshes pass", meshes_pass());
    let count = the_way_is_found();
    let refused = what_is_in_the_way_is_named();
    println!("{} bodies can be swept, and {} can't for the right reason", count, refused);
}
