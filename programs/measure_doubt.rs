//! crates: arena fault geom_api geom_analytic size_field mesh_core skin mesh_line mesh_surface survey mesh_tet samples io meshcheck
//! build: release
//! How good the expected differences of volumes and areas are, on all sample shapes: `measure_doubt TURN...` in degrees.
//! Prints the error as a part of the difference summed without signs, over the square of the turn.
use geom_analytic::Place;
use geom_api::Geometry;
use mesh_core::Frame;
use samples::shapes;
use skin::Skin;
use survey::{Wishes, survey};

fn main() {
    for turn in std::env::args().skip(1) {
        let turn: f64 = turn.parse().unwrap();
        for sample in shapes(Place::HOME) {
            let model = &sample.model;
            let sizes = survey(model, &Wishes { turn, through: 0.0, across: 0.0, ..Wishes::new(1.0) }).unwrap();
            let [low, high] = model.bounds();
            let mut skin = Skin::new(Frame::around(low, high).unwrap());
            mesh_line::mesh_edges(model, &sizes, &mut skin).unwrap();
            let filled = mesh_surface::mesh_faces(model, &sizes, &mut skin).and_then(|_| mesh_tet::fill_skin(model, skin));
            let volume = match filled { Ok(volume) => volume, Err(fault) => { println!("{} at {}: {}", sample.name, turn, fault); continue } };
            let mesh = volume.into_mesh(model).unwrap();
            let checked = meshcheck::check(io::native(&mesh).as_bytes());
            let all = match &checked { Ok(accepted) => &accepted.measures, Err(found) => { println!("{} at {}: {}", sample.name, turn, found.first[0]); continue } };
            let mut worst = [0.0f64; 2];
            let mut used = [0.0f64; 2];
            for one in all {
                let k = if one.kind == meshcheck::Kind::Body { 0 } else { 1 };
                let error = (one.of_mesh - one.of_geometry - one.difference).abs();
                if one.difference.abs() > 1e-6 * one.of_geometry {
                    worst[k] = worst[k].max(error / one.difference.abs());
                    used[k] = used[k].max(error / one.allowance);
                }
            }
            let body = &all[0];
            println!(
                "{} at {}: volume {:+.4}% off, expected {:+.4}% give or take {:.4}%; worst error over difference {:.4} {:.4}, over allowance {:.3} {:.3}",
                sample.name, turn, 100.0 * (body.of_mesh / body.of_geometry - 1.0), 100.0 * body.difference / body.of_geometry,
                100.0 * body.allowance / body.of_geometry, worst[0], worst[1], used[0], used[1]
            );
        }
    }
}
