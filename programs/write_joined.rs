//! crates: mesh_core samples io meshcheck
//! Writes meshes of several shapes, and parts that ties and links hold together: `write_joined FOLDER` writes FOLDER/NAME.inp for CalculiX, after
//! the checker accepted both files. `tests/outside/solve_joined.py` adds supports and loads, and compares.
use io::Solver;
use mesh_core::{Hold, Mesh, Profile, Section, Shape, Tie};
use samples::joined::{Continued, block, both, faces_where, loaded, near, stack};
use samples::{Fill, Mixture, pipe};

type Vector = [f64; 3];

/// Steps in a unit of length
const SIZE: f64 = 1073741824.0;

/// A block of hexahedra and pyramids on them, with tetrahedra between
fn mixture(cells: [usize; 3], fill: &dyn Fn([usize; 3]) -> Fill) -> Mesh {
    let crooked = |[x, y, z]: Vector| [x + 0.1 * (y + z).sin(), y + 0.1 * (z + 2.0 * x).sin(), z + 0.1 * (x - y).sin()].map(|x| x * SIZE);
    Mixture { cells, fill: &|cell| Some((fill(cell), 0)), is_second_order: false, place: &crooked }.draft().mesh(1.0 / SIZE)
}

/// A pipe of radii 1 and 2 as two pipes, where the inner one's outside is tied to the other one. A quarter of it, 0.5 high.
fn tied_pipe(is_second_order: bool, fills: [Fill; 2], finer: usize, is_inner_first: bool) -> Mesh {
    let round = |at: Vector| {
        let (radius, angle) = (at[0], at[1] * std::f64::consts::FRAC_PI_2);
        [radius * angle.cos(), radius * angle.sin(), at[2]]
    };
    let inner = block(fills[0], is_second_order, [2 * finer, 5 * finer, finer], [1.0, 0.0, 0.0], [1.4, 1.0, 0.5], &round);
    let outer = block(fills[1], is_second_order, [2 * finer, 3 * finer, finer], [1.4, 0.0, 0.0], [2.0, 1.0, 0.5], &round);
    // The faces are known before the pipes are round.
    let same = |at: Vector| at;
    let at_middle = |cells: [usize; 3], fill: Fill, low: f64, high: f64| {
        faces_where(&block(fill, is_second_order, cells, [low, 0.0, 0.0], [high, 1.0, 0.5], &same), &|at| near(at[0], 1.4))
    };
    let inside: Vec<u32> = at_middle([2 * finer, 5 * finer, finer], fills[0], 1.0, 1.4);
    let outside: Vec<u32> = at_middle([2 * finer, 3 * finer, finer], fills[1], 1.4, 2.0).into_iter().map(|face| face + samples::joined::NEXT).collect();
    let mut all = both(&inner, &outer);
    let (first, second) = if is_inner_first { (inside, outside) } else { (outside, inside) };
    all.ties.push(Tie { first, second, tolerance: if is_second_order { 1e-3 } else { 0.05 / finer as f64 } });
    all.parts = Some(1);
    all
}

/// A bar of 10 by 2 by 2, half of one shape and half of the other
fn bar(finer: usize, fills: [Fill; 2]) -> Mesh {
    let place = |at: Vector| at.map(|x| x * SIZE / finer as f64);
    Mixture { cells: [10, 2, 2].map(|n| n * finer), fill: &|[i, _, _]| Some((fills[i / (5 * finer)], 0)), is_second_order: false, place: &place }.draft().mesh(1.0 / SIZE)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let [_, folder] = &args[..] else { panic!("usage: write_joined FOLDER") };
    let write = |name: String, mesh: &Mesh| {
        let input = io::abaqus(mesh, Solver::CalculiX).unwrap_or_else(|fault| panic!("{}: {}", name, fault));
        if let Err(found) = meshcheck::check_with_abaqus(io::native(mesh).as_bytes(), input.as_bytes()) {
            panic!("{}: {}", name, found.first[0]);
        }
        let other = io::abaqus(mesh, Solver::Abaqus).unwrap_or_else(|fault| panic!("{}: {}", name, fault));
        if let Err(found) = meshcheck::check_with_abaqus(io::native(mesh).as_bytes(), other.as_bytes()) {
            panic!("{} for Abaqus: {}", name, found.first[0]);
        }
        std::fs::write(format!("{}/{}.inp", folder, name), input).expect("the folder can be written");
    };
    write("patch_pyramids".to_string(), &mixture([2, 2, 2], &|_| Fill::Pyramids));
    write("patch_mixed".to_string(), &mixture([3, 2, 2], &|[i, _, _]| if i == 0 { Fill::Hex } else { Fill::Between }));

    for finer in [1, 2] {
        for (kind, fills) in [("hex", [Fill::Hex; 2]), ("mixed", [Fill::Hex, Fill::Between]), ("tet", [Fill::Tets; 2])] {
            write(format!("bar_{}_{}", kind, finer), &bar(finer, fills));
        }
        for (is_second_order, order) in [(false, 1), (true, 2)] {
            // One block on another one that is as wide
            for (kind, fills) in [("hex_on_hex", [Fill::Hex; 2]), ("tet_on_hex", [Fill::Hex, Fill::Tets]), ("hex_on_tet", [Fill::Tets, Fill::Hex])] {
                let cells = [[4, 4, 2], [6, 6, 2]].map(|cells| cells.map(|n| n * finer));
                write(format!("stack_{}_{}_{}", kind, order, finer), &stack(fills, is_second_order, cells, 1.0, 0.0, &|at| at));
            }
            for (kind, fills, is_inner_first) in [("hex", [Fill::Hex; 2], true), ("back", [Fill::Hex; 2], false), ("tet", [Fill::Tets, Fill::Hex], true)] {
                write(format!("pipe_{}_{}_{}", kind, order, finer), &tied_pipe(is_second_order, fills, finer, is_inner_first));
            }
        }
    }
    let flat = Section::Beam { profile: Profile::Rectangle { width: 1.0, height: 0.2 }, direction: [0.0, 1.0, 0.0], offset: [0.0; 2] };
    for (start, name) in [(0.0, "at"), (0.1, "before")] {
        let continued = |flat: Option<Shape>, line: Option<(Shape, Section)>| Continued { flat, line, is_second_order: true, start, long: 5.0, cells: [10, 4, 2] }.mesh();
        write(format!("beam_{}", name), &continued(None, Some((Shape::Line3, flat.clone()))));
        write(format!("shell_{}", name), &continued(Some(Shape::Quad8), None));
        write(format!("pipe_beam_{}", name), &continued(None, Some((Shape::Line3, pipe([0.0, 1.0, 0.0])))));
    }
    write("node_rigid".to_string(), &loaded(Hold::Rigid));
}
