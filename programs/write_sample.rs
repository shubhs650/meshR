//! crates: geom_api geom_shape mesh_core samples step_samples io
//! Writes a sample mesh in every format: `write_sample NAME N OUTPUT` writes OUTPUT.mesh, OUTPUT.inp and OUTPUT.vtk. For the name `plate` it
//! writes a STEP file, OUTPUT.stp: a plate of 40 by 30 by 10 mm with two holes, of radius 3 at (10, 10) and of radius 5 at (28, 15).
use io::Solver;
use mesh_core::Shape;
use step_samples::{Step, plate};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let [_, name, n, output] = &args[..] else { panic!("usage: write_sample NAME N OUTPUT") };
    let n: usize = n.parse().expect("N is a number");
    if name == "plate" {
        let mut step = Step::new(0, false);
        let solid = plate(&mut step, [40.0, 30.0, 10.0], &[([10.0, 10.0], 3.0), ([28.0, 15.0], 5.0)]);
        let context = step.metric();
        step.representation(&[solid], context);
        std::fs::write(format!("{}.stp", output), step.text()).expect("OUTPUT can be written");
        return;
    }
    let mesh = match name.as_str() {
        "block" => samples::block(n, [1.0, 2.0, 3.0]),
        "hollow_block" => samples::hollow_block(n),
        "cylinder" => samples::cylinder(n),
        "ball" => samples::ball(n),
        "hollow_ball" => samples::hollow_ball(n, 0.9, 2),
        "tube" => samples::tube([8 * n, 1, n], 0.99, 3.0),
        "ring" => samples::ring(n),
        "two_blocks" => samples::two_blocks(n),
        // The solid shapes that CalculiX has, and the one that it doesn't
        // Hexahedra alone, with wedges, in a pipe with a thick wall and in one with a thin wall
        "bricks_1" => samples::bricks([n, n, n], None, 0.0, true, false),
        "bricks_2" => samples::bricks([n, n, n], None, 0.0, true, true),
        "hexes_1" => samples::bricks([n, n, n], None, 0.0, false, false),
        "hexes_2" => samples::bricks([n, n, n], None, 0.0, false, true),
        "brick_pipe_1" => samples::bricks([n, 12 * n, 2], Some(0.5), 0.2, true, false),
        "brick_pipe_2" => samples::bricks([n, 12 * n, 2], Some(0.5), 0.2, true, true),
        "brick_tube_1" => samples::bricks([1, 16 * n, 2 * n], Some(10.0 / 11.0), 0.5, false, false),
        "brick_tube_2" => samples::bricks([1, 16 * n, 2 * n], Some(10.0 / 11.0), 0.5, false, true),
        "each" => samples::one_of_each(&[Shape::Tet4, Shape::Wedge6, Shape::Hex8, Shape::Tet10, Shape::Wedge15, Shape::Hex20]),
        "pyramid" => samples::one_of_each(&[Shape::Pyramid5]),
        name => panic!("no sample {}", name),
    };
    let solver = if name == "pyramid" { Solver::Abaqus } else { Solver::CalculiX };
    let input = io::abaqus(&mesh, solver).expect("all samples can be written");
    for (kind, text) in [("mesh", io::native(&mesh)), ("inp", input), ("vtk", io::vtk(&mesh))] {
        std::fs::write(format!("{}.{}", output, kind), text).expect("OUTPUT can be written");
    }
}
