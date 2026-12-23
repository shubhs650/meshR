//! crates: exact geom_api geom_analytic size_field mesh_core survey pipeline samples io fault
//! build: release
//! Meshes a sample shape and writes it for solvers: `mesh_shape NAME SIZE TURN ORDER OUTPUT`. ORDER is 1 or 2. It writes OUTPUT.mesh,
//! OUTPUT.inp and OUTPUT.vtk. NAME is one of the sample shapes, or a tube or ball with a wall of 1 around a radius of 1.
use std::process::ExitCode;

use geom_analytic::{Model, Place};
use pipeline::{Order, Request, mesh_solids};
use samples::shapes;
use survey::Wishes;

fn model(name: &str) -> Option<Model> {
    let mut model = Model::new();
    let part = match name {
        "thick tube" => model.tube("t", Place::HOME, 1.0, 2.0, 1.0),
        "thick ball" => {
            let (whole, hole) = (model.ball("b", Place::HOME, 2.0).ok()?, model.ball("h", Place::HOME, 1.0).ok()?);
            model.hollow(whole, hole)
        }
        _ => return shapes(Place::HOME).into_iter().find(|sample| sample.name == name).map(|sample| sample.model),
    };
    model.add_body(name, part.ok()?);
    Some(model)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    let [_, name, size, turn, order, output] = &args[..] else {
        eprintln!("usage: mesh_shape NAME SIZE TURN ORDER OUTPUT");
        return ExitCode::from(2);
    };
    let Some(model) = model(name) else {
        eprintln!("no shape {}", name);
        return ExitCode::from(2);
    };
    let mut wishes = Wishes::new(size.parse().expect("SIZE is a number"));
    wishes.turn = turn.parse::<f64>().expect("TURN is a number");
    let order = if order == "2" { Order::Second } else { Order::First };
    let made = mesh_solids(&model, &Request { wishes, order, limit: 5_000_000 });
    let result = made.and_then(|made| Ok((io::native(&made.mesh), io::abaqus(&made.mesh)?, io::vtk(&made.mesh))));
    match result {
        Ok((native, input, view)) => {
            for (kind, text) in [("mesh", native), ("inp", input), ("vtk", view)] {
                std::fs::write(format!("{}.{}", output, kind), text).expect("OUTPUT can be written");
            }
            ExitCode::SUCCESS
        }
        Err(fault) => {
            println!("refused: {}", fault);
            ExitCode::from(1)
        }
    }
}
