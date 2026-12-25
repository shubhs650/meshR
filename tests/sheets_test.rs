//! crates: arena exact fault geom_api geom_shape geom_model virtual_topo prep size_field mesh_core skin mesh_line mesh_surface survey mesh_tet optimise high_order fit pipeline io tet_rules meshcheck checked model_samples
//! build: release
//! Shells on sheets and beams on wires: the checker accepts them, and they have the joints, areas and lengths that the model was built with.

use arena::Id;
use checked::{Trouble, mesh_checked};
use io::Solver;
use fault::NOT_SUPPORTED;
use geom_api::vector::{cross, dot, sub};
use geom_api::{BodyKind, Geometry};
use mesh_core::{Entity, Section};
use model_samples::{Maker, SheetSample, sheets};
use pipeline::{Cells, NO_SECTION, Order, Request};
use survey::Wishes;

fn request(sample: &SheetSample, wishes: Wishes) -> Request {
    Request {
        faces: sample.faces.iter().enumerate().map(|(face, section)| (Id::new(face), section.clone(), 0)).collect(),
        edges: sample.edges.iter().map(|(edge, section)| (Id::new(*edge), section.clone(), 0)).collect(),
        ..Request::with(wishes)
    }
}

/// A bound below the normals of curved elements is one, and isn't far off: no sample is below it, and the least of many is near.
fn bounds() {
    let mut seed = 0x9E37_79B9_7F4A_7C15u64;
    let mut random = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 11) as f64 / (1u64 << 52) as f64 - 1.0
    };
    let mut folded = 0;
    for round in 0..4000 {
        let count = 3 + round % 2;
        let (corners, by) = (&[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]][..], 0.3 * (round % 7) as f64 / 6.0);
        let corners: Vec<[f64; 3]> = (0..count).map(|k| [corners[k][0] + by * random(), corners[k][1] + by * random(), by * random()]).collect();
        let middles: Vec<[f64; 3]> = (0..count).map(|k| {
            [0, 1, 2].map(|x| (corners[k][x] + corners[(k + 1) % count][x]) / 2.0 + by * random())
        }).collect();
        let bound = high_order::least_normal(&corners, &middles);
        // The same from the shape functions, with differences for derivatives
        let nodes: Vec<[f64; 3]> = corners.iter().chain(&middles).copied().collect();
        let at = |x: f64, y: f64| -> [f64; 3] {
            let weights: Vec<f64> = if count == 3 {
                let z = 1.0 - x - y;
                vec![z * (2.0 * z - 1.0), x * (2.0 * x - 1.0), y * (2.0 * y - 1.0), 4.0 * z * x, 4.0 * x * y, 4.0 * y * z]
            } else {
                let (r, s) = (2.0 * x - 1.0, 2.0 * y - 1.0);
                let corner = |a: f64, b: f64| (1.0 + a * r) * (1.0 + b * s) * (a * r + b * s - 1.0) / 4.0;
                vec![
                    corner(-1.0, -1.0), corner(1.0, -1.0), corner(1.0, 1.0), corner(-1.0, 1.0), (1.0 - r * r) * (1.0 - s) / 2.0,
                    (1.0 - s * s) * (1.0 + r) / 2.0, (1.0 - r * r) * (1.0 + s) / 2.0, (1.0 - s * s) * (1.0 - r) / 2.0,
                ]
            };
            [0, 1, 2].map(|k| nodes.iter().zip(&weights).map(|(node, weight)| weight * node[k]).sum())
        };
        let straight = if count == 3 {
            cross(sub(corners[1], corners[0]), sub(corners[2], corners[0]))
        } else {
            cross(sub(corners[2], corners[0]), sub(corners[3], corners[1])).map(|x| x / 2.0)
        };
        let mut least = f64::INFINITY;
        for i in 0..=8 {
            for j in 0..=if count == 3 { 8 - i } else { 8 } {
                let (x, y, h) = (i as f64 / 8.0, j as f64 / 8.0, 1e-5);
                let slope = |a: [f64; 3], b: [f64; 3]| [0, 1, 2].map(|k| (b[k] - a[k]) / (2.0 * h));
                let normal = cross(slope(at(x - h, y), at(x + h, y)), slope(at(x, y - h), at(x, y + h)));
                least = least.min(dot(normal, straight) / dot(straight, straight));
            }
        }
        assert!(bound <= least + 1e-6, "round {}: a normal has {} of the straight one, and the bound is {}", round, least, bound);
        assert!(bound >= least - 12.0 * by, "round {}: a bound of {} for {}", round, bound, least);
        if by == 0.0 {
            assert!((bound - 1.0).abs() < 1e-12, "round {}: a straight element has the bound {}", round, bound);
        }
        folded += if least < 0.0 { 1 } else { 0 };
    }
    assert!(folded > 200, "only {} were folded", folded);
}

fn look(sample: &SheetSample, cells: Cells, order: Order, size: f64, turn: f64) -> Seen {
    let what = format!("{}, {:?}, {:?}, size {}, turn {}", sample.name, cells, order, size, turn);
    let request = Request { order, cells, ..request(sample, Wishes { turn, ..Wishes::new(size) }) };
    let found = mesh_checked(&sample.model, &request).unwrap_or_else(|trouble| panic!("{}: {}", what, trouble));
    let (thin, accepted) = (found.accepted.thin.expect("it is thin"), &found.accepted);
    assert_eq!([thin.free_edges, thin.junctions, thin.free_ends, accepted.parts], sample.counts, "{}", what);
    assert_eq!(accepted.is_second_order, order == Order::Second);
    for solver in [Solver::Abaqus, Solver::CalculiX] {
        match found.abaqus(solver) {
            Ok(_) => {}
            // No solver has words for every beam: Abaqus for a bar beside its line, and CalculiX for a pipe of first order.
            Err(Trouble::Fault(fault)) if !sample.edges.is_empty() => assert_eq!(fault.reason, NOT_SUPPORTED, "{}", fault),
            Err(trouble) => panic!("{}, for {:?}: {}", what, solver, trouble),
        }
    }
    // Middle nodes give way only where they have to, and as far as the report says.
    let given = found.made.curved.as_ref().map_or(0, |curved| curved.given.len());
    assert_eq!(given > 0, sample.name == "blade" && order == Order::Second, "{}: {} nodes gave way", what, given);
    for given in found.made.curved.iter().flat_map(|curved| &curved.given) {
        assert!(given.distance > 0.0 && given.distance < 0.1 * size, "{}: {:?}", what, given);
        assert_eq!(given.at, found.made.mesh.position(given.node), "{}", what);
    }

    // Each area and length is near the geometry's, which is near the formula's.
    let topology = sample.model.topology();
    assert_eq!(accepted.measures.len(), topology.faces.len() + sample.edges.len(), "{}", what);
    let sum = |faces: bool| accepted.measures[if faces { 0..topology.faces.len() } else { topology.faces.len()..accepted.measures.len() }]
        .iter().fold([0.0; 2], |sum, one| [sum[0] + one.of_mesh - one.difference, sum[1] + one.of_geometry]);
    let ([area, by_faces], [length, by_edges]) = (sum(true), sum(false));
    for (what_of, value, truth, geometry) in [("area", area, sample.area.unwrap_or(by_faces), by_faces), ("length", length, sample.length, by_edges)] {
        assert!((geometry - truth).abs() <= 1e-9 * truth, "{}: the {} is {} by the geometry, and {} by formula", what, what_of, geometry, truth);
        assert!((value - truth).abs() <= 0.01 * truth, "{}: the {} is {} in the mesh, and {} by formula", what, what_of, value, truth);
    }

    // Shells look where their body says, and 2D elements up.
    let mesh = &found.made.mesh;
    let shells = topology.bodies.ids().filter(|&body| topology.bodies[body].kind == BodyKind::Sheet).flat_map(|body| &topology.bodies[body].shells);
    let sides: Vec<_> = shells.flat_map(|&shell| &topology.shells[shell].faces).copied().collect();
    for block in mesh.blocks() {
        for element in 0..block.len() {
            let region = mesh.regions[block.region(element) as usize];
            let Entity::Face(face) = region.entity else { continue };
            assert_eq!(mesh.sections[region.section as usize], sample.faces[face as usize], "{}", what);
            let at: Vec<_> = block.nodes(element)[..3].iter().map(|&node| mesh.position(node)).collect();
            let normal = cross(sub(at[1], at[0]), sub(at[2], at[0]));
            let middle = [0, 1, 2].map(|k| (at[0][k] + at[1][k] + at[2][k]) / 3.0);
            let face = Id::new(face as usize);
            let truth = sample.model.on_face(face, sample.model.project_to_face(face, middle).uv).normal;
            let is_plane = !matches!(sample.faces[face.index()], Section::Shell { .. });
            let is_outward = is_plane || sides.iter().find(|side| side.face == face).unwrap().is_outward;
            let truth = if is_plane { [0.0, 0.0, 1.0] } else { truth };
            assert!((dot(normal, truth) > 0.0) == is_outward, "{}: element {} looks the wrong way", what, element);
        }
    }
    match cells {
        Cells::Triangles => assert_eq!(thin.quadrilaterals, 0, "{}", what),
        Cells::MostlyQuads => {}
        Cells::Quads => assert_eq!(thin.triangles, 0, "{}", what),
    }
    Seen { elements: accepted.elements, ratio: accepted.elements as f64 / found.made.estimate, triangles: thin.triangles, quads: thin.quadrilaterals, figures: thin.figures }
}

/// What a test wants to know of an accepted mesh
struct Seen {
    elements: usize,
    ratio: f64,
    triangles: usize,
    quads: usize,
    figures: Option<meshcheck::Figures>,
}

/// Faces with four sides or two rings have rows of quadrilaterals, with as many segments on both ends, whichever size either asks for.
fn mapped(samples: &[SheetSample]) {
    let of = |name: &str| samples.iter().find(|sample| sample.name == name).unwrap();
    let cells = |sample: &SheetSample, wishes: Wishes| {
        let made = pipeline::mesh(&sample.model, &request(sample, wishes)).unwrap_or_else(|fault| panic!("{}: {}", sample.name, fault));
        let count = sample.faces.len();
        let mut found = vec![[0; 2]; count];
        for block in made.mesh.blocks() {
            for element in 0..block.len() {
                if let Entity::Face(face) = made.mesh.regions[block.region(element) as usize].entity {
                    found[face as usize][if block.shape().corners() == 4 { 1 } else { 0 }] += 1;
                }
            }
        }
        (found, made.mesh)
    };
    // The box is 1 by 0.8 by 0.6, cut at 0.4.
    let chest = of("chest");
    let (found, mesh) = cells(chest, Wishes::new(0.1));
    assert_eq!(found, [[0, 32], [0, 24], [0, 32], [0, 24], [0, 48], [0, 36], [0, 48], [0, 36], [0, 48], [0, 48], [0, 48]]);
    let again = cells(chest, Wishes::new(0.1)).1;
    assert_eq!(io::native(&mesh), io::native(&again));
    // One edge with smaller segments takes the opposite ones along, over three faces and more. Sizes that grow away from it need more rows.
    let edge = |mesh: &mesh_core::Mesh, edge: u32| mesh.segments.iter().filter(|segment| segment.edge == edge).count();
    let topology = chest.model.topology();
    let (first, long) = topology.edges.ids().map(|edge| (edge, chest.model.length(edge).value)).find(|edge| (edge.1 - 0.8).abs() < 1e-9).unwrap();
    let wishes = Wishes { edges: vec![(first, long / 11.0)], ..Wishes::new(0.1) };
    let (found, mesh) = cells(chest, wishes);
    let along: Vec<u32> = topology.edges.ids().filter(|&edge| (chest.model.length(edge).value - 0.8).abs() < 1e-9).map(|edge| edge.number()).collect();
    assert_eq!(along.len(), 6, "edges along y");
    assert!(along.iter().all(|&own| edge(&mesh, own) == 11) && found.iter().all(|found| found[0] == 0), "{:?}", found);
    // With segments that are so small that the others would get too many, it stays alone, and triangles go between.
    let wishes = Wishes { edges: vec![(first, long / 60.0)], ..Wishes::new(0.1) };
    let (found, mesh) = cells(chest, wishes);
    let counts: Vec<usize> = along.iter().map(|&own| edge(&mesh, own)).collect();
    assert!(edge(&mesh, first.number()) == 60 && counts.iter().filter(|&&count| count <= 30).count() >= 3, "{:?}", counts);
    assert!(found.iter().any(|found| found[0] > 0) && found.iter().any(|found| found[0] == 0), "{:?}", found);
    // The nozzle's rings belong together, and the shell's rims don't, since the hole is between them.
    let nozzle = of("nozzle");
    let (found, mesh) = cells(nozzle, Wishes::new(0.1));
    assert!(found[1][0] == 0 && found[0][0] > 0, "{:?}", found);
    let rings: Vec<usize> = nozzle.model.topology().faces[Id::new(1)].loops.iter().map(|ring| edge(&mesh, ring.edges[0].edge.number())).collect();
    assert!(rings[0] == rings[1] && found[1][1] % rings[0] == 0, "{:?} on rings, {:?}", rings, found);
    // As many segments on both rims only if they are nearly as long
    let rings = of("rings");
    let (found, mesh) = cells(rings, Wishes::new(0.1));
    assert!(found[0][0] == 0 && found[1][0] == 0 && found[2][0] > 0, "{:?}", found);
    // Whatever the shift between the rims' nodes is, and so which of them are on both sides of the angle 0
    for size in [0.07, 0.08, 0.09, 0.11, 0.12, 0.13, 0.14] {
        let (_, mesh) = cells(rings, Wishes::new(size));
        let nodes = (0..mesh.nodes().len() as u32).map(|node| mesh.position(node)).filter(|at| at[0].hypot(at[1]) > 0.999);
        let mut heights: Vec<i64> = nodes.map(|at| (at[2] * 1e6).round() as i64).collect();
        heights.sort_unstable();
        heights.dedup();
        assert!(heights.len() as f64 <= 1.0 / size + 2.0, "{}: {} heights", size, heights.len());
    }
    // The tube's rows go straight up. The rims start 0.2 radians apart, and a side is 0.1 long.
    let nodes: Vec<[f64; 3]> = (0..mesh.nodes().len() as u32).map(|node| mesh.position(node)).filter(|at| at[0].hypot(at[1]) > 0.999).collect();
    let lean = nodes.iter().filter(|at| at[2] < 0.5).map(|at| {
        let turn = |to: &[f64; 3]| (at[0] * to[1] - at[1] * to[0]).abs();
        nodes.iter().filter(|to| to[2] > 0.5 && at[0] * to[0] + at[1] * to[1] > 0.0).map(turn).fold(f64::INFINITY, f64::min)
    }).fold(0.0, f64::max);
    assert!(lean < 0.06, "{}", lean);
    // One side of two edges has 2 + 4 segments, and the other 7.
    let panels = of("panels");
    let (found, _) = cells(panels, Wishes::new(0.15));
    assert!(found[0][0] == 0 && found[1][0] == 0 && found[2][0] > 0, "{:?}", found);
    // With one small side, nodes are where straight lines between opposite sides cross.
    let first = chest.model.topology().vertices.ids().next().unwrap();
    let (_, mesh) = cells(chest, Wishes { vertices: vec![(first, 0.03)], ..Wishes::new(0.15) });
    let place = |edge: u32| {
        let own = mesh.segments.iter().filter(move |segment| segment.edge == edge);
        let mut nodes: Vec<u32> = own.flat_map(|segment| segment.nodes).collect();
        nodes.dedup();
        nodes.into_iter().map(|node| mesh.position(node)).collect::<Vec<[f64; 3]>>()
    };
    // The first face has the corners (0, 0), (0, 0.8), (0.4, 0.8) and (0.4, 0) at z = 0.
    let loops = &chest.model.topology().faces[Id::new(0)].loops[0].edges;
    let mut sides = [0, 1, 2, 3].map(|k| place(loops[k].edge.number()));
    for (k, side) in sides.iter_mut().enumerate() {
        let along = if k % 2 == 0 { 1 } else { 0 };
        side.sort_by(|a, b| a[along].total_cmp(&b[along]));
    }
    let [west, north, east, south] = &sides;
    let mut most = 0.0f64;
    for i in 1..south.len() - 1 {
        for j in 1..west.len() - 1 {
            let (a, b, c, d) = (south[i][0], north[i][0] - south[i][0], west[j][1], east[j][1] - west[j][1]);
            // x = a + b y / 0.8 and y = c + d x / 0.4
            let y = (c + d * a / 0.4) / (1.0 - d * b / 0.32);
            let x = a + b * y / 0.8;
            let near = |node: u32| { let at = mesh.position(node); (at[0] - x).hypot(at[1] - y).hypot(at[2]) };
            most = most.max((0..mesh.nodes().len() as u32).map(near).fold(f64::INFINITY, f64::min));
        }
    }
    assert!(most < 1e-9 && (south[1][0] - north[1][0]).abs() > 0.01, "{} beside the crossing", most);

    // A small size close to the middle of a face that could be mapped has its way.
    let mut maker = Maker::default();
    maker.flat("plate", &[[0.0; 3], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]], Vec::new());
    maker.body("plate", BodyKind::Sheet, &[]);
    let post = maker.line([0.5, 0.5, 0.02], [0.5, 0.5, 0.5]);
    maker.wire("post", &[post]);
    let model = maker.draft.clone().finish().unwrap().model;
    let foot = model.topology().vertices.ids().find(|&vertex| (model.topology().vertices[vertex].point[2] - 0.02).abs() < 1e-9).unwrap();
    let plate = SheetSample { name: "plate", model, faces: vec![chest.faces[0].clone()], edges: vec![(4, of("table").edges[0].1.clone())], area: None, length: 0.0, counts: [0; 4] };
    assert_eq!(cells(&plate, Wishes::new(0.1)).0, [[0, 100]]);
    let (found, _) = cells(&plate, Wishes { vertices: vec![(foot, 0.01)], ..Wishes::new(0.1) });
    assert!(found[0][1] > 150, "{:?}", found);
}

/// Rows follow the boundary: most of the angles of all quadrilaterals are nearly right ones.
fn square(samples: &[SheetSample]) {
    for (name, least) in [("nozzle", 0.75), ("skirt", 0.85), ("ball", 0.68), ("hat", 0.8), ("sail", 0.55), ("table", 0.78)] {
        let sample = samples.iter().find(|sample| sample.name == name).unwrap();
        let mesh = pipeline::mesh(&sample.model, &request(sample, Wishes { turn: 20.0, ..Wishes::new(0.07) })).unwrap().mesh;
        let (mut right, mut all) = (0, 0);
        for block in mesh.blocks().iter().filter(|block| block.shape().corners() == 4) {
            for element in 0..block.len() {
                let at: Vec<[f64; 3]> = block.nodes(element).iter().map(|&node| mesh.position(node)).collect();
                for k in 0..4 {
                    let (u, v) = (sub(at[(k + 1) % 4], at[k]), sub(at[(k + 3) % 4], at[k]));
                    let cosine = dot(u, v) / (dot(u, u) * dot(v, v)).sqrt();
                    right += if cosine.abs() < 0.174 { 1 } else { 0 };
                    all += 1;
                }
            }
        }
        let part = right as f64 / all as f64;
        assert!(part > least, "{}: {} of the angles are within 10 degrees of right ones", name, part);
    }
}

fn refused(what: &str, sample: &SheetSample, request: &Request, reason: fault::Reason) {
    match mesh_checked(&sample.model, request) {
        Err(Trouble::Fault(fault)) => assert_eq!(fault.reason, reason, "{}: {}", what, fault),
        Err(trouble) => panic!("{}: {}", what, trouble),
        Ok(_) => panic!("{}: it was meshed", what),
    }
}

fn main() {
    bounds();
    let samples = sheets();
    let (mut elements, mut worst, mut most) = (0, [f64::INFINITY, 0.0f64], 0.0f64);
    for sample in &samples {
        for cells in [Cells::Triangles, Cells::MostlyQuads, Cells::Quads] {
            for order in [Order::First, Order::Second] {
                for (size, turn) in [(1.0, 45.0), (0.3, 30.0), (0.1, 20.0)] {
                    let turn = if cells == Cells::Quads && turn > 30.0 { 30.0 } else { turn };
                    let seen = look(sample, cells, order, size, turn);
                    elements += seen.elements;
                    if let (Some(figures), Cells::MostlyQuads, true) = (seen.figures, cells, size < 0.2) {
                        let part = seen.triangles as f64 / (seen.triangles + seen.quads) as f64;
                        let (low, high) = (figures.smallest_angle.value, figures.largest_angle.value);
                        // The blade has an angle of 0 itself.
                        assert!(sample.name == "blade" || part < 0.2 && low > 29.0 && high < 151.0, "{}: {:.2} are triangles, {} to {} degrees", sample.name, part, low, high);
                        most = most.max(part);
                    }
                    if size < 0.2 {
                        worst = [worst[0].min(seen.ratio), worst[1].max(seen.ratio)];
                    }
                }
            }
        }
    }
    assert!(worst[0] > 0.6 && worst[1] < 1.6, "{:?} of the estimate", worst);

    mapped(&samples);
    square(&samples);
    let ball = samples.iter().find(|sample| sample.name == "ball").unwrap();
    let count = |cells: Cells| look(ball, cells, Order::First, 1.0, 12.0).elements as f64;
    let ratio = count(Cells::Quads) / count(Cells::MostlyQuads);
    assert!(ratio > 0.6 && ratio < 1.6, "quadrilaterals alone need {} times as many", ratio);
    let turn = Request { cells: Cells::Quads, ..request(ball, Wishes { turn: 31.0, ..Wishes::new(1.0) }) };
    refused("coarse sides that turn too far", ball, &turn, survey::BAD_WISH);
    assert!(matches!(pipeline::mesh(&ball.model, &turn), Err(fault) if fault.to_string().contains("30 degrees at most")));

    // A shell node beside its face is noticed when the mesh is made.
    let ball = samples.iter().find(|sample| sample.name == "ball").unwrap();
    let mut mesh = pipeline::mesh(&ball.model, &request(ball, Wishes::new(0.5))).unwrap().mesh;
    assert!(fit::check(&ball.model, &mesh, 1e-6, &[]).is_ok());
    let at = mesh.position(7).map(|x| 1.00001 * x);
    mesh.set_node(7, mesh.frame.snap(at).unwrap());
    assert_eq!(fit::check(&ball.model, &mesh, 1e-6, &[]).unwrap_err().reason, fit::OFF_SURFACE);

    let table = samples.iter().find(|sample| sample.name == "table").unwrap();
    let whole = request(table, Wishes::new(0.3));
    refused("a face without a thickness", table, &Request { faces: Vec::new(), ..whole.clone() }, NO_SECTION);
    refused("a beam without a section", table, &Request { edges: whole.edges[1..].to_vec(), ..whole.clone() }, NO_SECTION);
    let (face, _, _) = whole.faces[0];
    refused("a face with a beam's section", table, &Request { faces: vec![(face, whole.edges[0].1.clone(), 0)], ..whole.clone() }, NO_SECTION);
    let mut draft = table.model.draft();
    draft.bodies[0].kind = BodyKind::Solid;
    let mixed = SheetSample { model: draft.finish().unwrap().model, faces: Vec::new(), edges: Vec::new(), ..sheets().pop().unwrap() };
    refused("a solid whose face has a thickness", &mixed, &whole, fault::BAD_REQUEST);
    println!(
        "sheets: ok, {} models, {} elements, {:.2} to {:.2} of the estimate, up to {:.0}% triangles among quadrilaterals", samples.len(), elements, worst[0],
        worst[1], 100.0 * most
    );
}
