//! crates: arena fault geom_api geom_shape geom_model prep partition mesh_hex mesh_core survey pipeline checked meshcheck model_samples
//! build: release
//! Finds cuts for solids with inner corners, and meshes the pieces.

use std::time::Instant;

use arena::Id;
use checked::mesh_checked;
use fault::Fault;
use geom_api::{Body, Geometry};
use geom_model::Model;
use model_samples::{Maker, volume};
use partition::decompose;
use pipeline::{Filling, Order, Request};
use prep::Work;
use survey::Wishes;

fn solid(name: &str, build: &dyn Fn(&mut Maker)) -> Model {
    let mut maker = Maker::default();
    build(&mut maker);
    maker.finished(name)
}

fn main() {
    let mut cases: Vec<(&str, Model, f64)> = Vec::new();
    cases.push(("collar", solid("collar", &|maker| {
        maker.hoop("tube", &[[0.9, 0.0], [1.0, 0.0], [1.0, 1.0], [1.2, 1.0], [1.2, 1.2], [1.0, 1.2], [1.0, 2.0], [0.9, 2.0]]);
    }), 0.1));
    cases.push(("lug", solid("lug", &|maker| maker.boxes("plate", &[[[0.0; 3], [2.0, 1.0, 0.1]], [[0.8, 0.4, 0.0], [1.2, 0.6, 0.4]]])), 0.1));
    for (name, model, _) in model_samples::no_sweeps() {
        cases.push((name, model, 0.1));
    }
    for (name, model, size) in &cases {
        let judge = |model: &Model, body: Id<Body>| -> Result<f64, Fault> { mesh_hex::sweep(model, body).map(|sweep| mesh_hex::strain(model, &sweep, *size)) };
        let start = Instant::now();
        let mut work = Work::new(model.clone(), Vec::new());
        match decompose(&mut work, &[0], &judge) {
            Ok(cuts) => println!("{}: {} pieces in {:.2} s: {:?}", name, work.model().topology().bodies.ids().count(), start.elapsed().as_secs_f64(), cuts),
            Err(fault) => {
                println!("{}: {:.2} s, {}", name, start.elapsed().as_secs_f64(), fault);
                continue;
            }
        }
        assert!((volume(work.model()) - volume(model)).abs() < 1e-7 * volume(model));
        for order in [Order::First, Order::Second] {
            let request = Request { order, filling: Filling::Hexes, ..Request::with(Wishes::new(*size)) };
            match mesh_checked(work.model(), &request) {
                Ok(checked) => println!("  {} elements, {}", checked.made.mesh.element_count(), format!("{}", checked.accepted).lines().find(|line| line.contains("scaled")).unwrap_or("")),
                Err(trouble) => println!("  REFUSED {}", trouble),
            }
        }
    }
}
