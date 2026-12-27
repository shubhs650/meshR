//! crates: arena assembly fault geom_api geom_model io mesh_core meshcheck model_samples pipeline prep samples
//! build: release
//! Writes meshes of several shapes, and parts that ties and links hold together: `write_joined FOLDER` writes FOLDER/NAME.inp for CalculiX, after
//! the checker accepted both files. `tests/outside/solve_joined.py` adds supports and loads, and compares.
use assembly::{Sections, ends, share, tolerance_of};
use fault::Subject;
use geom_api::{BodyKind, Geometry};
use geom_model::Model;
use io::Solver;
use mesh_core::{Entity, Hold, Mesh, Profile, Section, Shape, Tie};
use model_samples::{bar as rod, boxed, flat as sheet, line, together, wall, whole_ball};
use pipeline::{Filling, Linked, Order, Request};
use prep::Work;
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

/// A block from -1 to 0 in z with something on it that is 1.5 high, as solids that share nodes. Its feet have elements of the last size.
fn whole(foot: &Model, thing: &Model, size: f64) -> Mesh {
    let mut work = Work::new(together(&[foot.clone(), thing.clone()]), Vec::new());
    let tolerance = tolerance_of(work.model());
    share(&mut work, &[0, 1], tolerance).expect("they touch");
    let model = work.model();
    let mut request = Request { order: Order::Second, ..Request::new(0.25) };
    let own = model.draft().bodies[1].shells.iter().flatten().map(|side| side.0).collect::<Vec<usize>>();
    request.wishes.faces = own.into_iter().map(|face| (arena::Id::new(face), size)).collect();
    pipeline::mesh(model, &request).expect("it can be meshed").mesh
}

/// The same with a sheet or a wire that is linked to the block, or to a sheet with a section
fn linked(foot: &Model, floor: Option<Section>, thing: &Model, section: Section) -> Mesh {
    let model = together(&[foot.clone(), thing.clone()]);
    let all = model.topology();
    let is_wire = all.bodies.items()[1].kind == BodyKind::Wire;
    let is_own = |face: usize| model.draft().sides(face).iter().any(|side| side.0 == 1);
    let of_face = |face: usize| if !is_own(face) { floor.clone() } else if is_wire { None } else { Some(section.clone()) };
    let of_edge = |_: usize| is_wire.then(|| section.clone());
    let found = ends(&model.draft(), &Sections { of_face: &of_face, of_edge: &of_edge }, tolerance_of(&model), None, &|_, _| true, &|_, _| true).expect("ends");
    let links = found.iter().map(|end| {
        let entity = match end.end { Subject::Edge(edge) => Entity::Edge(edge), Subject::Vertex(vertex) => Entity::Vertex(vertex), _ => panic!("this is no end") };
        Linked { end: entity, faces: end.faces.iter().map(|&face| face as u32).collect(), away: end.away, is_flush: end.is_flush }
    });
    let mut request = Request { order: Order::Second, links: links.collect(), ..Request::new(0.25) };
    if is_wire {
        request.edges = all.bodies.items()[1].edges.iter().map(|&edge| (edge, section.clone(), 0)).collect();
    }
    request.faces = all.faces.ids().filter_map(|face| Some((face, of_face(face.index())?, 0))).collect();
    pipeline::mesh(&model, &request).expect("it can be meshed").mesh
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
    // Rows of hexahedra from the skin inwards, and what is between them
    let rows = Request { filling: Filling::Mostly, ..Request::new(0.25) };
    write("patch_rows".to_string(), &pipeline::mesh(&whole_ball("ball", [0.1, 0.2, 0.3], 1.0), &rows).expect("it can be meshed").mesh);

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

    // Things on a block, once linked and once as solids to compare with
    let block = boxed("block", &[[[-1.0, -1.0, -1.0], [1.0, 1.0, 0.0]]]);
    let post = line("post", &[[0.0; 3], [0.0, 0.0, 1.5]]);
    let beam = |profile: Profile| Section::Beam { profile, direction: [1.0, 0.0, 0.0], offset: [0.0; 2] };
    write("made_round_linked".to_string(), &linked(&block, None, &post, beam(Profile::Circle { radius: 0.15 })));
    write("made_round_whole".to_string(), &whole(&block, &rod("post", [0.0; 3], 0.15, 1.5), 0.08));
    write("made_square_linked".to_string(), &linked(&block, None, &post, beam(Profile::Rectangle { width: 0.3, height: 0.2 })));
    write("made_square_whole".to_string(), &whole(&block, &boxed("post", &[[[-0.15, -0.1, 0.0], [0.15, 0.1, 1.5]]]), 0.07));
    let plate = sheet("plate", &[[0.0, -0.5, 0.0], [0.0, 0.5, 0.0], [0.0, 0.5, 1.5], [0.0, -0.5, 1.5]]);
    write("made_plate_linked".to_string(), &linked(&block, None, &plate, wall(0.1)));
    write("made_plate_whole".to_string(), &whole(&block, &boxed("plate", &[[[-0.05, -0.5, 0.0], [0.05, 0.5, 1.5]]]), 0.07));

    // The same on a floor that bends
    let floor = sheet("floor", &[[-1.0, -1.0, 0.0], [1.0, -1.0, 0.0], [1.0, 1.0, 0.0], [-1.0, 1.0, 0.0]]);
    let slab = boxed("floor", &[[[-1.0, -1.0, -0.05], [1.0, 1.0, 0.05]]]);
    let post = line("post", &[[0.0, 0.0, 0.05], [0.0, 0.0, 1.5]]);
    write("made_floor_round_linked".to_string(), &linked(&floor, Some(wall(0.1)), &post, beam(Profile::Circle { radius: 0.15 })));
    write("made_floor_round_whole".to_string(), &whole(&slab, &rod("post", [0.0, 0.0, 0.05], 0.15, 1.45), 0.08));
    let plate = sheet("plate", &[[0.0, -0.5, 0.05], [0.0, 0.5, 0.05], [0.0, 0.5, 1.5], [0.0, -0.5, 1.5]]);
    write("made_floor_plate_linked".to_string(), &linked(&floor, Some(wall(0.1)), &plate, wall(0.1)));
    write("made_floor_plate_whole".to_string(), &whole(&slab, &boxed("plate", &[[[-0.05, -0.5, 0.05], [0.05, 0.5, 1.5]]]), 0.07));
}
