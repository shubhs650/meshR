//! crates: mesh_core samples io meshcheck
//! Writes the meshes of published tests for shells and beams: `write_benchmark FOLDER` writes FOLDER/NAME.inp for CalculiX, after the checker
//! accepted it. `tests/outside/solve_thin.py` adds supports and loads, and compares. The geometry is that of R. H. MacNeal and R. L. Harder, A
//! proposed standard set of problems to test finite element accuracy, Finite Elements in Analysis and Design 1 (1985), pages 3 to 20.
use io::Solver;
use mesh_core::{Mesh, Profile, Section, Shape};
use samples::Sheets;

const FLAT: [(Shape, &str); 4] = [(Shape::Tri3, "s3"), (Shape::Quad4, "s4"), (Shape::Tri6, "s6"), (Shape::Quad8, "s8")];
const ALL: Edges = [Some((0, true)), Some((1, true)), Some((2, true)), Some((3, true))];

fn shell(thickness: f64) -> Section {
    Section::Shell { thickness, offset: 0.0 }
}

/// Five quadrilaterals of any shape that make a rectangle of 0.24 by 0.12
fn patch(shape: Shape) -> Mesh {
    let points = [[0.04, 0.02], [0.18, 0.03], [0.16, 0.08], [0.08, 0.08], [0.0, 0.0], [0.24, 0.0], [0.24, 0.12], [0.0, 0.12]];
    let mut sheets = Sheets::new([0.0; 3], [0.24, 0.12, 0.1]);
    let mut add = |corners: [usize; 4], edge: Option<u32>| {
        let [a, b, c, d] = corners.map(|k| points[k]);
        let place = move |[u, v]: [f64; 2]| {
            let at = |k: usize| (1.0 - v) * ((1.0 - u) * a[k] + u * b[k]) + v * ((1.0 - u) * d[k] + u * c[k]);
            [at(0), at(1), 0.0]
        };
        // Half the product of the diagonals
        let area = ((c[0] - a[0]) * (d[1] - b[1]) - (c[1] - a[1]) * (d[0] - b[0])) / 2.0;
        sheets.patch(0, &shell(0.001), shape, [1, 1], area, [edge.map(|edge| (edge, true)), None, None, None], &place);
    };
    add([4, 5, 1, 0], Some(0));
    add([5, 6, 2, 1], Some(1));
    add([6, 7, 3, 2], Some(2));
    add([7, 4, 0, 3], Some(3));
    add([0, 1, 2, 3], None);
    sheets.finish()
}

type Edges = [Option<(u32, bool)>; 4];

/// A part of a sphere or cylinder, or a flat strip
fn grid(shape: Shape, section: &Section, cells: [usize; 2], size: f64, edges: Edges, around: [[f64; 3]; 2], place: &dyn Fn([f64; 2]) -> [f64; 3]) -> Mesh {
    let mut sheets = Sheets::new(around[0], around[1]);
    // Coarse ones are flat where the sphere is curved.
    sheets.allowance = 0.03;
    sheets.patch(0, section, shape, cells, size, edges, place);
    sheets.finish()
}

fn beam(section: &Section, shape: Shape, cells: usize, size: f64, place: &dyn Fn(f64) -> [f64; 3]) -> Mesh {
    let mut sheets = Sheets::new([-0.1, -0.1, -0.1], [12.0; 3]);
    sheets.allowance = 0.05;
    sheets.bar(0, section, shape, cells, size, place);
    sheets.finish()
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let [_, folder] = &args[..] else { panic!("usage: write_benchmark FOLDER") };
    let write = |name: String, mesh: &Mesh| {
        let input = io::abaqus(mesh, Solver::CalculiX).unwrap_or_else(|fault| panic!("{}: {}", name, fault));
        if let Err(found) = meshcheck::check_with_abaqus(io::native(mesh).as_bytes(), input.as_bytes()) {
            panic!("{}: {}", name, found.first[0]);
        }
        std::fs::write(format!("{}/{}.inp", folder, name), input).expect("the folder can be written");
    };
    let pi = std::f64::consts::PI;
    for (shape, name) in FLAT {
        write(format!("patch_{}", name), &patch(shape));
        // A strip of 10 by 1 by 0.1, whose right half has its nodes on its upper side
        let mut strip = Sheets::new([0.0; 3], [10.0, 1.0, 1.0]);
        for (face, offset, edges) in [(0, 0.0, [0, 1, 2, 3].map(|edge| Some((edge, true)))), (1, 0.5, [Some((4, true)), Some((5, true)), Some((6, true)), Some((1, false))])] {
            let place = move |[u, v]: [f64; 2]| [5.0 * (face as f64 + u), v, 0.0];
            strip.patch(face, &Section::Shell { thickness: 0.1, offset }, shape, [10, 2], 5.0, edges, &place);
        }
        write(format!("strip_{}", name), &strip.finish());
        // A ring between the radii 1 and 2, and the same rectangle as a plate and as a slice of something long
        for (kind, section) in [("ring", Section::Axisymmetric), ("plate", Section::PlaneStress { thickness: 0.1 }), ("slice", Section::PlaneStrain { thickness: 0.1 })] {
            write(format!("{}_{}", kind, name), &grid(shape, &section, [16, 4], 0.5, ALL, [[0.0; 3], [2.0; 3]], &|[u, v]| [1.0 + u, 0.5 * v, 0.0]));
        }
        for n in [8, 16, 32] {
            // A roof of radius 25 and length 50 that spans 80 degrees
            let turn = 80f64.to_radians();
            let roof = |[u, v]: [f64; 2]| [25.0 * (turn * (0.5 - u)).sin(), 50.0 * v, 25.0 * (turn * (0.5 - u)).cos()];
            write(format!("roof_{}_{}", name, n), &grid(shape, &shell(0.25), [n, n], 1250.0 * turn, ALL, [[-25.0, 0.0, 0.0], [25.0, 50.0, 25.0]], &roof));
            // Half a sphere of radius 10 with a hole of 18 degrees, all around
            let high = 72f64.to_radians();
            let ball = |[u, v]: [f64; 2]| {
                let (around, up) = (if u == 1.0 { 0.0 } else { 2.0 * pi * u }, high * v);
                [10.0 * around.cos() * up.cos(), 10.0 * around.sin() * up.cos(), 10.0 * up.sin()]
            };
            let rims = [Some((0, true)), None, Some((1, true)), None];
            write(format!("ball_{}_{}", name, n), &grid(shape, &shell(0.04), [2 * n, n / 2], 200.0 * pi * high.sin(), rims, [[-10.0; 3], [10.0; 3]], &ball));
        }
    }
    for (shape, name) in [(Shape::Line2, "b31"), (Shape::Line3, "b32")] {
        let section = |profile: Profile, direction: [f64; 3]| Section::Beam { profile, direction, offset: [0.0; 2] };
        // 6 long and 0.2 by 0.1, with the larger side along y
        for (kind, profile, direction) in [
            ("along", Profile::Rectangle { width: 0.2, height: 0.1 }, [0.0, 1.0, 0.0]),
            ("across", Profile::Rectangle { width: 0.1, height: 0.2 }, [0.0, 0.0, 1.0]),
            ("box", Profile::Box { width: 0.2, height: 0.1, wall: 0.01 }, [0.0, 1.0, 0.0]),
            ("pipe", Profile::Pipe { radius: 0.1, wall: 0.01 }, [0.0, 1.0, 0.0]),
            ("circle", Profile::Circle { radius: 0.1 }, [0.0, 1.0, 0.0]),
        ] {
            // CalculiX has these with quadratic elements only.
            if shape == Shape::Line3 || !["box", "pipe", "circle"].contains(&kind) {
                write(format!("straight_{}_{}", kind, name), &beam(&section(profile, direction), shape, 6, 6.0, &|t| [6.0 * t, 0.0, 0.0]));
            }
        }
        // The middle of the right half is 0.05 above the line of its elements.
        let mut step = Sheets::new([0.0; 3], [10.0; 3]);
        for (edge, offset) in [(0, 0.0), (1, 0.05)] {
            let section = Section::Beam { profile: Profile::Rectangle { width: 0.3, height: 0.1 }, direction: [0.0, 1.0, 0.0], offset: [0.0, offset] };
            step.bar(edge, &section, shape, 10, 5.0, &move |t| [5.0 * (edge as f64 + t), 0.0, 0.0]);
        }
        write(format!("step_{}", name), &step.finish());
        // A quarter of a circle between the radii 4.12 and 4.32, 0.1 thick
        let quarter = section(Profile::Rectangle { width: 0.1, height: 0.2 }, [0.0, 0.0, 1.0]);
        let arc = |t: f64| [4.22 * (pi / 2.0 * t).sin(), 4.22 * (pi / 2.0 * t).cos(), 0.0];
        write(format!("curved_{}", name), &beam(&quarter, shape, 12, 4.22 * pi / 2.0, &arc));
        // 12 long, 1.1 by 0.32, and turned by 90 degrees from end to end, with a section of its own for each element
        let mut sheets = Sheets::new([0.0; 3], [12.0; 3]);
        for k in 0..24 {
            let turn = pi / 2.0 * (k as f64 + 0.5) / 24.0;
            let each = section(Profile::Rectangle { width: 1.1, height: 0.32 }, [0.0, turn.cos(), turn.sin()]);
            sheets.bar(k, &each, shape, 1, 0.5, &move |t| [(k as f64 + t) / 2.0, 0.0, 0.0]);
        }
        write(format!("twisted_{}", name), &sheets.finish());
    }
    // Two columns, a beam over them with an arch, and a brace, all of pipes
    let mut portal = samples::portal(Shape::Line3, 4);
    portal.sections = vec![samples::pipe([0.0, 1.0, 0.0]); portal.sections.len()];
    write("portal".to_string(), &portal);
}
