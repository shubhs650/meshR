//! crates: mesh_core samples io
//! Writes a sample mesh in every format: `write_sample NAME N OUTPUT` writes OUTPUT.mesh, OUTPUT.inp and OUTPUT.vtk.
use mesh_core::Shape;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let [_, name, n, output] = &args[..] else { panic!("usage: write_sample NAME N OUTPUT") };
    let n: usize = n.parse().expect("N is a number");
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
        "each" => samples::one_of_each(&[Shape::Tet4, Shape::Wedge6, Shape::Hex8, Shape::Tet10, Shape::Wedge15, Shape::Hex20]),
        "pyramid" => samples::one_of_each(&[Shape::Pyramid5]),
        name => panic!("no sample {}", name),
    };
    for (kind, text) in [("mesh", io::native(&mesh)), ("inp", io::abaqus(&mesh).expect("solids can be written")), ("vtk", io::vtk(&mesh))] {
        std::fs::write(format!("{}.{}", output, kind), text).expect("OUTPUT can be written");
    }
}
