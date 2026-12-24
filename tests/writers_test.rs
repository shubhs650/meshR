//! crates: exact fault geom_api geom_analytic size_field mesh_core survey pipeline samples io meshcheck
//! build: release
//! Writes Abaqus files, lets the checker compare them with the native file, and damages them.
use exact::Point;
use fault::NOT_SUPPORTED;
use geom_analytic::Place;
use geom_api::Geometry;
use geom_api::vector::distance;
use io::Solver;
use mesh_core::{Entity, Facet, Frame, Group, Mesh, Profile, Section, Shape};
use meshcheck::check_with_abaqus;
use pipeline::{Order, Request, mesh_solids};
use samples::{Grid, Random, any_place, shapes};
use survey::Wishes;

fn same(name: &str, mesh: &Mesh) -> usize {
    let (native, input) = (io::native(mesh), io::abaqus(mesh, Solver::Abaqus).unwrap_or_else(|fault| panic!("{}: {}", name, fault)));
    if let Err(found) = check_with_abaqus(native.as_bytes(), input.as_bytes()) {
        panic!("{}: {}", name, found.first[0]);
    }
    for line in input.lines() {
        assert!(line.len() <= 80, "{}: {}", name, line);
    }
    mesh.element_count()
}

/// Everything there is, in groups of one kind and in mixed ones
fn groups_of(model: &dyn Geometry) -> Vec<Group> {
    let all = model.topology();
    let bodies: Vec<Entity> = all.bodies.ids().map(|body| Entity::Body(body.number())).collect();
    let faces: Vec<Entity> = all.faces.ids().map(|face| Entity::Face(face.number())).collect();
    let edges: Vec<Entity> = all.edges.ids().map(|edge| Entity::Edge(edge.number())).collect();
    let vertices: Vec<Entity> = all.vertices.ids().map(|vertex| Entity::Vertex(vertex.number())).collect();
    let mixed: Vec<Entity> = [&bodies, &faces, &edges, &vertices].into_iter().flat_map(|all| all.last().copied()).collect();
    let groups = [("SOLID", bodies), ("Skin", faces), ("edges-1", edges), ("v_", vertices), ("mixed", mixed)];
    groups.into_iter().filter(|group| !group.1.is_empty()).map(|(name, members)| Group { name: String::from(name), members }).collect()
}

fn made(name: &str, place: Place, size: f64, order: Order) -> Mesh {
    let sample = shapes(place).into_iter().find(|sample| sample.name == name).unwrap();
    let request = Request { order, limit: 1_000_000, groups: groups_of(&sample.model), ..Request::new(size) };
    mesh_solids(&sample.model, &request).unwrap_or_else(|fault| panic!("{}: {}", name, fault)).mesh
}

/// What the checker says of a file in which `old` was replaced once
fn damaged(mesh: &Mesh, what: &str, old: &str, new: &str) -> &'static str {
    let input = io::abaqus(mesh, Solver::Abaqus).unwrap();
    assert!(input.contains(old), "{}: there is no `{}`", what, old);
    let input = input.replacen(old, new, 1);
    match check_with_abaqus(io::native(mesh).as_bytes(), input.as_bytes()) {
        Ok(_) => panic!("{} was accepted", what),
        Err(found) => found.first[0].reason,
    }
}

/// The line `skip` lines behind the first one that starts with `start`
fn line(input: &str, start: &str, skip: usize) -> String {
    let mut lines = input.lines().skip_while(|line| !line.starts_with(start)).skip(skip);
    format!("\n{}\n", lines.next().unwrap())
}

fn damage() -> usize {
    let mesh = made("block", Place::HOME, 0.7, Order::Second);
    let blocks = samples::two_blocks(2);
    let input = io::abaqus(&mesh, Solver::Abaqus).unwrap();
    let node = line(&input, "*NODE", 3);
    let element = line(&input, "*ELEMENT", 1);
    let rest = line(&input, "*ELEMENT", 2);
    let set = line(&input, "*NSET", 1);
    let side = line(&input, "*SURFACE", 1);
    let after = |line: &str, more: &str| format!("{}{}\n", line, more);
    let numbers = |line: &str| -> Vec<String> { line.trim().trim_end_matches(',').split(',').map(String::from).collect() };
    let swapped = |line: &str, a: usize, b: usize| {
        let mut items = numbers(line);
        items.swap(a, b);
        format!("\n{}{}\n", items.join(","), if line.trim().ends_with(',') { "," } else { "" })
    };
    let with = |line: &str, place: usize, new: &str| {
        let mut items = numbers(line);
        items[place] = new.to_string();
        format!("\n{}{}\n", items.join(","), if line.trim().ends_with(',') { "," } else { "" })
    };
    let last_node = mesh.nodes().len().to_string();
    let other_side = |side: &str| {
        let item = numbers(side)[1].clone();
        with(side, 1, ["S1", "S2", "S3", "S4"].into_iter().find(|other| *other != item).unwrap())
    };
    let two = io::abaqus(&blocks, Solver::Abaqus).unwrap();
    let block = |name: &str| -> String {
        let from = two.find(name).unwrap();
        let end = two[from + 1..].find('*').map_or(two.len(), |end| from + 1 + end);
        two[from..end].to_string()
    };
    let cases: Vec<(&str, &Mesh, String, String, &str)> = vec![
        ("a node moved", &mesh, node.clone(), with(&node, 1, "0.123"), "input-node-differs"),
        ("a node lost", &mesh, node.clone(), String::from("\n"), "input-node-differs"),
        ("a node twice", &mesh, node.clone(), after(&node, node.trim()), "input-node-differs"),
        ("a coordinate too many", &mesh, node.clone(), format!("{},0.0\n", node.trim_end()), "input-not-understood"),
        ("a number with 21 characters", &mesh, node.clone(), with(&node, 1, "0.0000000000000000001"), "input-too-long"),
        ("no number", &mesh, node.clone(), with(&node, 2, "x"), "input-not-understood"),
        ("not finite", &mesh, node.clone(), with(&node, 2, "nan"), "input-not-understood"),
        ("corners swapped", &mesh, element.clone(), swapped(&element, 1, 2), "input-element-differs"),
        ("middles swapped", &mesh, rest.clone(), swapped(&rest, 0, 2), "input-element-differs"),
        ("an unknown node", &mesh, element.clone(), with(&element, 3, "999999"), "input-not-understood"),
        ("node 0", &mesh, element.clone(), with(&element, 3, "0"), "input-not-understood"),
        ("an element lost", &mesh, format!("{}{}", element, &rest[1..]), String::from("\n"), "input-element-differs"),
        ("an element cut short", &mesh, rest.clone(), String::from("\n"), "input-not-understood"),
        ("a comma lost", &mesh, element.clone(), element.replace(",\n", "\n"), "input-not-understood"),
        ("a middle node missing", &mesh, rest.clone(), format!("\n{}\n", numbers(&rest)[..2].join(",")), "input-not-understood"),
        ("another type", &mesh, String::from("C3D10"), String::from("C3D4"), "input-not-understood"),
        ("an unknown type", &mesh, String::from("C3D10"), String::from("C3D10M"), "input-not-understood"),
        ("an unknown keyword", &mesh, String::from("*ELSET"), String::from("*TIE"), "input-not-understood"),
        ("an unknown parameter", &mesh, String::from("*NODE"), String::from("*NODE, SYSTEM=C"), "input-not-understood"),
        ("generated numbers", &mesh, String::from("NSET=N_FACE_0"), String::from("NSET=N_FACE_0, GENERATE"), "input-not-understood"),
        ("a line too long", &mesh, node.clone(), format!("{}{}\n", node.trim_end(), " ".repeat(80)), "input-too-long"),
        ("a set without a node", &mesh, set.clone(), with(&set, 0, &numbers(&set)[1]), "input-set-differs"),
        ("a set with another node", &mesh, set.clone(), after(&set, &last_node), "input-set-differs"),
        ("another set", &mesh, String::from("*SURFACE"), String::from("*NSET, NSET=MORE\n1\n*SURFACE"), "input-set-differs"),
        ("a set lost", &blocks, String::from("*ELSET, ELSET=E_BODY_0\nE_REGION_0\n"), String::new(), "input-set-differs"),
        ("a set twice", &mesh, String::from("N_FACE_1\n"), String::from("N_FACE_0\n"), "input-not-understood"),
        ("a surface with another face", &mesh, side.clone(), other_side(&side), "input-surface-differs"),
        ("a surface with a face lost", &mesh, side.clone(), String::from("\n"), "input-surface-differs"),
        ("a surface with a face twice", &mesh, side.clone(), after(&side, side.trim()), "input-surface-differs"),
        ("another surface's face", &mesh, String::from("S_FACE_1, TYPE=ELEMENT\n"), format!("S_FACE_1, TYPE=ELEMENT{}", side), "input-surface-differs"),
        ("no face", &mesh, side.clone(), with(&side, 1, "S7"), "input-not-understood"),
        ("a face that a tetrahedron doesn't have", &mesh, side.clone(), with(&side, 1, "S5"), "input-surface-differs"),
        ("regions exchanged", &blocks, String::from("C3D4, ELSET=E_REGION_0"), String::from("C3D4, ELSET=E_REGION_9"), "input-not-understood"),
        ("bodies exchanged", &blocks, String::from("E_BODY_0\nE_REGION_0"), String::from("E_BODY_0\nE_REGION_1"), "input-set-differs"),
        ("an element in the other region", &blocks, block("*ELEMENT"), {
            let first = block("*ELEMENT");
            let cut = first[..first.len() - 1].rfind('\n').unwrap() + 1;
            format!("{}*ELEMENT, TYPE=C3D4, ELSET=E_REGION_7\n{}", &first[..cut], &first[cut..])
        }, "input-set-differs"),
        ("nothing", &mesh, input.clone(), String::new(), "input-node-differs"),
    ];
    for (what, mesh, old, new, reason) in &cases {
        let found = damaged(mesh, what, old, new);
        assert_eq!(found, *reason, "{}", what);
    }
    cases.len()
}

/// The surface between two bodies has to come from the body behind it. Here the same face is taken from the one in front.
fn wrong_side() {
    let mesh = samples::two_blocks(1);
    let between = mesh.facets.iter().find(|facet| facet.front.is_some() && facet.back.is_some()).unwrap();
    let mut other = mesh.clone();
    // The same mesh with the interface turned over: its file has the interface's faces from the other side.
    for facet in other.facets.iter_mut().filter(|facet| facet.face == between.face) {
        let &[a, b, c] = facet.corners() else { panic!() };
        *facet = Facet::triangle([a, c, b], facet.face, facet.back, facet.front);
    }
    let found = check_with_abaqus(io::native(&mesh).as_bytes(), io::abaqus(&other, Solver::Abaqus).unwrap().as_bytes());
    let Err(found) = found else { panic!("faces from the wrong side were accepted") };
    assert_eq!(found.first[0].reason, "input-surface-differs");
    assert!(found.first[0].detail.contains("wrong side"), "{}", found.first[0]);
}

/// One digit changed anywhere outside of comments has to be noticed, and no change may stop the program.
fn random_changes(mesh: &Mesh) -> [usize; 3] {
    let (native, input) = (io::native(mesh), io::abaqus(mesh, Solver::Abaqus).unwrap());
    let file = input.as_bytes();
    let mut random = Random(5);
    let (mut digits, mut same, mut others) = (0, 0, 0);
    for round in 0..3000 {
        let place = random.below(file.len());
        let mut text = file.to_vec();
        let start = input[..place].rfind('\n').map_or(0, |end| end + 1);
        let is_comment = input[start..].starts_with("**") || input[start..].starts_with("meshR");
        if round % 2 == 0 && file[place].is_ascii_digit() && !is_comment {
            text[place] = b'0' + (file[place] - b'0' + 1 + random.below(9) as u8) % 10;
            // Digits of a coordinate that change it by less than the grid's steps say the same.
            let line = |text: &[u8]| String::from_utf8_lossy(&text[start..]).lines().next().unwrap().to_string();
            let (before, after) = (line(file), line(&text));
            let numbers = |line: &str| line.split(',').map(|part| part.trim().parse::<f64>().unwrap_or(f64::NAN)).collect::<Vec<f64>>();
            let (before, after) = (numbers(&before), numbers(&after));
            let is_node = input[start..].lines().next().unwrap().contains('.');
            if is_node && before[0] == after[0] && before.iter().zip(&after).all(|(a, b)| (a - b).abs() <= 0.25 * mesh.frame.step()) {
                assert!(check_with_abaqus(native.as_bytes(), &text).is_ok());
                same += 1;
                continue;
            }
            digits += 1;
            let found = check_with_abaqus(native.as_bytes(), &text);
            assert!(found.is_err(), "a digit in `{}` was changed at {}, and accepted", input[start..].lines().next().unwrap(), place - start);
        } else {
            text[place] = random.below(256) as u8;
            let _ = check_with_abaqus(native.as_bytes(), &text);
            text.truncate(place);
            // Only the last line's end can go.
            let is_whole = place + 1 == file.len();
            assert!(check_with_abaqus(native.as_bytes(), &text).is_ok() == is_whole, "a file of {} cut at {}", file.len(), place);
            others += 1;
        }
    }
    [digits, same, others]
}

/// Hexahedra and wedges of both orders, in two bodies with their faces in groups
fn bricks() -> Vec<Mesh> {
    let bent = |[x, y, z]: [f64; 3]| [x + 0.1 * (y + z).sin(), y + 0.1 * (z + 2.0 * x).sin(), z + 0.1 * (x - y).sin()].map(|x| x * (1u64 << 30) as f64);
    let made = |is_second_order: bool| {
        let grid = Grid {
            cells: [3, 2, 2], closed: [false; 3], body: &|[i, _, _]| Some(if i == 0 { 4 } else { 1 }), is_halved: &|[i, j, _]| i == j, is_second_order, place: &bent,
        };
        let mut mesh = grid.draft().mesh((1.0f64 / (1u64 << 30) as f64) * 25.4);
        let some = |of: &dyn Fn(u32) -> Entity, count: u32| (0..count).step_by(2).map(of).collect::<Vec<_>>();
        let faces = mesh.facets.iter().map(|facet| facet.face).max().unwrap() + 1;
        let edges = mesh.segments.iter().map(|segment| segment.edge).max().unwrap() + 1;
        mesh.groups = vec![
            Group { name: String::from("Skin"), members: some(&Entity::Face, faces) },
            Group { name: String::from("Rim"), members: some(&Entity::Edge, edges) },
            Group { name: String::from("mixed"), members: vec![Entity::Body(4), Entity::Vertex(2), Entity::Edge(1), Entity::Face(3)] },
        ];
        mesh
    };
    vec![made(false), made(true)]
}

/// Numbers that need more characters than a solver reads
fn long_numbers() {
    // A small body far from the origin, with coordinates near a power of two: 17 digits, a sign and a point
    for (shift, scale) in [(-1000.1, 0.01), (0.0, 1e-9), (-3e-7, 1e-9), (1e9, 1e9), (0.0, 1e30), (-12345.678, 10.0)] {
        let mut mesh = samples::block(2, [scale, 1.1 * scale, 0.9 * scale]);
        let near = [shift - 2.0 * scale, shift - scale, shift - scale];
        mesh.frame = Frame::around(near, near.map(|at| at + 3.0 * scale)).unwrap();
        let input = match io::abaqus(&mesh, Solver::Abaqus) {
            Ok(input) => input,
            Err(fault) => panic!("{} {}: {}", shift, scale, fault),
        };
        let nodes = input.lines().skip_while(|line| *line != "*NODE").skip(1).take(mesh.nodes().len());
        for (node, line) in nodes.enumerate() {
            let items: Vec<&str> = line.split(',').collect();
            assert!(items.len() == 4 && items[1..].iter().all(|item| item.len() <= 20), "{}", line);
            for (item, at) in items[1..].iter().zip(mesh.position(node as u32)) {
                let read: f64 = item.parse().unwrap();
                assert!((read - at).abs() <= 0.25 * mesh.frame.step(), "{} for {:e}", item, at);
            }
        }
    }
}

/// Every solid shape in one file: types, numbers through all of them, and the sides that the manual names
fn each_shape() {
    let shapes = [Shape::Hex20, Shape::Tet4, Shape::Wedge6, Shape::Pyramid5, Shape::Hex8, Shape::Wedge15, Shape::Tet10];
    let types = ["C3D20R", "C3D4", "C3D6", "C3D5", "C3D8", "C3D15", "C3D10"];
    let mesh = samples::one_of_each(&shapes);
    let input = io::abaqus(&mesh, Solver::Abaqus).unwrap();
    let mut rest = input.as_str();
    let (mut node, mut face) = (1, 0);
    for (number, (shape, kind)) in shapes.into_iter().zip(types).enumerate() {
        let all: Vec<String> = (node..node + shape.nodes()).map(|node| node.to_string()).collect();
        let start = format!("*ELEMENT, TYPE={}, ELSET=E_REGION_{}\n{},{},", kind, number, number + 1, all[..7.min(all.len())].join(","));
        assert!(rest.contains(start.trim_end_matches(',')), "there is no {}", start);
        rest = &rest[rest.find(start.trim_end_matches(',')).unwrap()..];
        for side in 0..shape.faces().len() {
            let surface = format!("*SURFACE, NAME=S_FACE_{}, TYPE=ELEMENT\n{},S{}\n", face, number + 1, side + 1);
            assert!(input.contains(&surface), "there is no {}", surface);
            face += 1;
        }
        node += shape.nodes();
    }
}

/// What a group has in the files, by formulas: a block with sides 1, 2 and 3 with cells of a quarter of each
fn groups() {
    let mut mesh = samples::block(4, [1.0, 2.0, 3.0]);
    let on = |mesh: &Mesh, test: &dyn Fn([f64; 3]) -> bool| -> Vec<u32> {
        (0..mesh.nodes().len() as u32).filter(|&node| test(mesh.position(node))).map(|node| node + 1).collect()
    };
    let at = |mesh: &Mesh, node: u32| mesh.position(node);
    let near = |a: f64, b: f64| (a - b).abs() < 1e-6;
    let low = mesh.position(mesh.facets[0].corners()[0]);
    let face = mesh.facets[0].face;
    let flat = (0..3).find(|&k| mesh.facets.iter().filter(|f| f.face == face).all(|f| f.corners().iter().all(|&n| near(at(&mesh, n)[k], low[k])))).unwrap();
    let edge = mesh.segments.iter().find(|segment| segment.nodes.iter().all(|&node| !near(at(&mesh, node)[flat], low[flat]))).unwrap().edge;
    let ends: Vec<[f64; 3]> = mesh.segments.iter().filter(|segment| segment.edge == edge).flat_map(|segment| segment.nodes).map(|node| at(&mesh, node)).collect();
    let along = (0..3).find(|&k| !ends.iter().all(|end| near(end[k], ends[0][k]))).unwrap();
    let corner = mesh.corners[3];
    let place = at(&mesh, corner.node);
    let group = |name: &str, members: &[Entity]| Group { name: String::from(name), members: members.to_vec() };
    mesh.groups = vec![
        group("Face", &[Entity::Face(face)]),
        group("EDGE", &[Entity::Edge(edge)]),
        group("Point", &[Entity::Vertex(corner.vertex)]),
        group("Three", &[Entity::Vertex(corner.vertex), Entity::Edge(edge), Entity::Face(face)]),
        group("All", &[Entity::Body(0)]),
    ];
    let is_on_face = |p: [f64; 3]| near(p[flat], low[flat]);
    let is_on_edge = |p: [f64; 3]| (0..3).all(|k| k == along || near(p[k], ends[0][k]));
    let is_corner = |p: [f64; 3]| (0..3).all(|k| near(p[k], place[k]));
    let input = io::abaqus(&mesh, Solver::Abaqus).unwrap();
    let numbers = |start: &str| -> Vec<u32> {
        let lines = input.lines().skip_while(|line| *line != start).skip(1).take_while(|line| !line.starts_with('*'));
        lines.flat_map(|line| line.split(',')).filter_map(|item| item.parse().ok()).collect()
    };
    assert_eq!(numbers("*NSET, NSET=Face"), on(&mesh, &is_on_face));
    assert_eq!(numbers("*NSET, NSET=Face").len(), 25);
    assert_eq!(numbers("*NSET, NSET=EDGE"), on(&mesh, &is_on_edge));
    assert_eq!(numbers("*NSET, NSET=EDGE").len(), 5);
    assert_eq!(numbers("*NSET, NSET=Point"), on(&mesh, &is_corner));
    assert_eq!(numbers("*NSET, NSET=Three"), on(&mesh, &|p| is_on_face(p) || is_on_edge(p) || is_corner(p)));
    let sides = |name: &str| {
        let start = format!("*SURFACE, NAME={}, TYPE=ELEMENT", name);
        input.lines().skip_while(|line| **line != start).skip(1).take_while(|line| !line.starts_with('*')).count()
    };
    assert_eq!((sides("Face"), sides("Three"), sides("EDGE"), sides("All")), (32, 32, 0, 0));
    assert!(input.contains("*ELSET, ELSET=All\nE_REGION_0\n") && !input.contains("NSET=All"));
    same("a block with groups", &mesh);
    let view = io::vtk(&mesh);
    for (name, count) in [("Face", 25), ("EDGE", 5), ("Point", 1), ("All", 125)] {
        let start = format!("SCALARS {} int 1", name);
        let values = view.lines().skip_while(|line| **line != start).skip(2).take(125);
        assert_eq!(values.filter(|line| *line == "1").count(), count, "{}", name);
    }

    let input = io::abaqus(&mesh, Solver::Abaqus).unwrap();
    let block = |start: &str| -> String {
        let from = input.find(start).unwrap();
        let end = input[from + 1..].find('*').map_or(input.len(), |end| from + 1 + end);
        input[from..end].to_string()
    };
    let shorter = |block: String| -> [String; 2] {
        let cut = block[..block.len() - 1].rfind(['\n', ',']).unwrap();
        [format!("{}\n", &block[..cut]), block].map(|block| block)
    };
    for (what, start, reason) in [
        ("a group's face without a node", "*NSET, NSET=Face", "input-set-differs"),
        ("a group's edge without a node", "*NSET, NSET=EDGE", "input-set-differs"),
        ("a group's surface without a face", "*SURFACE, NAME=Face", "input-surface-differs"),
    ] {
        let [new, old] = shorter(block(start));
        let new = if start.contains("SURFACE") { old[..old[..old.len() - 1].rfind('\n').unwrap() + 1].to_string() } else { new };
        assert_eq!(damaged(&mesh, what, &old, &new), reason, "{}", what);
    }
    for (what, start, reason) in [
        ("a group's nodes lost", "*NSET, NSET=Three", "input-set-differs"),
        ("a group's elements lost", "*ELSET, ELSET=All", "input-set-differs"),
        ("a group's surface lost", "*SURFACE, NAME=Three", "input-surface-differs"),
    ] {
        assert_eq!(damaged(&mesh, what, &block(start), ""), reason, "{}", what);
    }
    let surface = block("*SURFACE, NAME=Face");
    assert_eq!(damaged(&mesh, "one more surface", &surface, &format!("{}{}", surface, surface.replace("Face", "Other"))), "input-surface-differs");

    for name in ["", "1st", "_a", "two words", "a,b", "a*b", "Größe", "s_face_1", "N_FACE_", "e_body_0", "E_REGION_X", &"x".repeat(51)] {
        mesh.groups = vec![group(name, &[Entity::Face(0)])];
        assert_eq!(io::abaqus(&mesh, Solver::Abaqus).unwrap_err().reason, io::BAD_NAME, "{}", name);
    }
    mesh.groups = vec![group("load", &[Entity::Face(0)]), group("LOAD", &[Entity::Face(1)])];
    assert_eq!(io::abaqus(&mesh, Solver::Abaqus).unwrap_err().reason, io::BAD_NAME);
    mesh.groups = vec![group(&"x".repeat(50), &[Entity::Face(0), Entity::Edge(0)])];
    same("a long name", &mesh);
}

/// What the checker finds wrong with a file for shells, beams or 2D elements in which `old` was replaced once
fn damaged_thin(mesh: &Mesh, solver: Solver, old: &str, new: &str) -> &'static str {
    let input = io::abaqus(mesh, solver).unwrap();
    assert!(input.contains(old), "there is no `{}` in\n{}", old, input);
    match check_with_abaqus(io::native(mesh).as_bytes(), input.replacen(old, new, 1).as_bytes()) {
        Ok(_) => "accepted",
        Err(found) => found.first[0].reason,
    }
}

/// Shells, beams and 2D elements: types, order of nodes, sides, sections and names
fn thin() -> usize {
    let group = |name: &str, members: &[Entity]| Group { name: String::from(name), members: members.to_vec() };
    let has = |input: &str, all: &[&str]| all.iter().for_each(|part| assert!(input.contains(part), "there is no `{}` in\n{}", part, input));
    let mut count = 0;
    let mut check = |what: &str, mesh: &Mesh, solver: Solver| -> String {
        let input = io::abaqus(mesh, solver).unwrap_or_else(|fault| panic!("{}: {}", what, fault));
        if let Err(found) = check_with_abaqus(io::native(mesh).as_bytes(), input.as_bytes()) {
            panic!("{}: {}\n{}", what, found.first[0], input);
        }
        assert!(input.lines().all(|line| line.len() <= 80 || line.starts_with("*BEAM")), "{}", input);
        count += 1;
        input
    };
    let flat = [Shape::Tri3, Shape::Quad4, Shape::Tri6, Shape::Quad8];
    let kinds = [
        (samples::shell(0.01), ["S3", "S4", "STRI65", "S8R"]),
        (Section::PlaneStress { thickness: 0.1 }, ["CPS3", "CPS4", "CPS6", "CPS8"]),
        (Section::PlaneStrain { thickness: 0.1 }, ["CPE3", "CPE4", "CPE6", "CPE8"]),
        (Section::Axisymmetric, ["CAX3", "CAX4", "CAX6", "CAX8"]),
    ];
    for (section, names) in &kinds {
        for (shape, name) in flat.into_iter().zip(names) {
            let mut mesh = samples::plate(shape, section);
            mesh.groups = vec![group("Rim", &[Entity::Edge(1), Entity::Vertex(0)]), group("Front", &[Entity::Face(0)])];
            let input = check(name, &mesh, Solver::Abaqus);
            has(&input, &[&format!("*ELEMENT, TYPE={}, ELSET=E_REGION_0\n", name), "*ELSET, ELSET=E_FACE_0\nE_REGION_0\n", "*NSET, NSET=N_EDGE_1\n"]);
            let is_shell = matches!(section, Section::Shell { .. });
            assert!(input.contains("*SURFACE, NAME=S_FACE_0") == is_shell && input.contains("*SURFACE, NAME=S_EDGE_1") != is_shell);
            assert!(input.contains("*SURFACE, NAME=Front") == is_shell && input.contains("*SURFACE, NAME=Rim") != is_shell);
        }
    }
    let six = check("six nodes for CalculiX", &samples::plate(Shape::Tri6, &samples::shell(0.01)), Solver::CalculiX);
    has(&six, &["TYPE=S6,"]);
    let mut tee = samples::tee(Shape::Quad8);
    tee.sections[1] = Section::Shell { thickness: 0.0125, offset: -0.5 };
    tee.materials.push(String::from("P265GH"));
    tee.regions[1].material = 1;
    tee.groups = vec![group("Inside", &[Entity::Face(1), Entity::Back(0)]), group("foot", &[Entity::Edge(6)])];
    let input = check("two plates", &tee, Solver::Abaqus);
    has(&input, &[
        "** *MATERIAL, NAME=P265GH\n",
        "*SHELL SECTION, ELSET=E_REGION_0, MATERIAL=MATERIAL\n0.02\n",
        "*SHELL SECTION, ELSET=E_REGION_1, MATERIAL=P265GH, OFFSET=-0.5\n0.0125\n",
        "*SURFACE, NAME=S_BACK_0, TYPE=ELEMENT\n1,SNEG\n",
        // Face 0 has the first eight elements.
        "*SURFACE, NAME=Inside, TYPE=ELEMENT\n9,SPOS\n",
        "*ELSET, ELSET=Inside\nE_REGION_0\nE_REGION_1\n",
    ]);
    assert!(input.contains("8,SNEG\n") && !input.contains("ELSET=foot") && !input.contains("NAME=foot"));

    // Beams: their middle nodes come second, and each profile has its sizes in the solver's order.
    let mut portal = samples::portal(Shape::Line3, 1);
    portal.sections[1] = samples::pipe([0.0, 1.0, 0.0]);
    portal.groups = vec![group("Columns", &[Entity::Edge(0), Entity::Edge(1)])];
    let input = check("portal", &portal, Solver::Abaqus);
    let nodes = portal.blocks()[0].nodes(0).to_vec();
    has(&input, &[
        &format!("*ELEMENT, TYPE=B32, ELSET=E_REGION_0\n1,{},{},{}\n", nodes[0] + 1, nodes[2] + 1, nodes[1] + 1),
        "*ELEMENT, TYPE=T3D3, ELSET=E_REGION_4\n",
        "*BEAM SECTION, ELSET=E_REGION_0, MATERIAL=MATERIAL, SECTION=PIPE\n0.05,0.005\n0.0,1.0,0.0\n",
        "*SOLID SECTION, ELSET=E_REGION_4, MATERIAL=MATERIAL\n0.0001\n",
        "*ELSET, ELSET=Columns\nE_REGION_0\nE_REGION_1\n",
    ]);
    let direction = [0.0, 1.0, 0.0];
    let angle = Profile::Path { points: vec![[0.03, -0.01], [-0.01, -0.01], [-0.01, 0.03]], walls: vec![0.004, 0.005] };
    let i = Profile::I { height: 0.2, widths: [0.1, 0.08], flanges: [0.01, 0.008], web: 0.006 };
    let from_below = i.middle()[1];
    for (profile, offset, solver, line) in [
        (Profile::Circle { radius: 0.02 }, [0.0; 2], Solver::Abaqus, String::from("MATERIAL=MATERIAL, SECTION=CIRC\n0.02\n0.0,1.0,0.0\n")),
        (Profile::Circle { radius: 0.02 }, [0.0; 2], Solver::CalculiX, String::from("MATERIAL=MATERIAL, SECTION=CIRC\n0.04,0.04\n0.0,1.0,0.0\n")),
        (Profile::Rectangle { width: 0.05, height: 0.1 }, [0.0; 2], Solver::Abaqus, String::from("MATERIAL=MATERIAL, SECTION=RECT\n0.05,0.1\n")),
        (Profile::Rectangle { width: 0.05, height: 0.1 }, [0.0, 0.025], Solver::CalculiX, String::from("MATERIAL=MATERIAL, SECTION=RECT, OFFSET1=-0.0, OFFSET2=-0.25\n0.05,0.1\n")),
        (Profile::Box { width: 0.05, height: 0.1, wall: 0.004 }, [0.0; 2], Solver::CalculiX, String::from("MATERIAL=MATERIAL, SECTION=BOX\n0.05,0.1,0.004,0.004,0.004,0.004\n")),
        (i.clone(), [0.0; 2], Solver::Abaqus, format!("MATERIAL=MATERIAL, SECTION=I\n{:?},0.2,0.1,0.08,0.01,0.008,0.006\n", from_below)),
        (i.clone(), [0.0, 0.03], Solver::Abaqus, format!("MATERIAL=MATERIAL, SECTION=I\n{:?},0.2,", from_below - 0.03)),
        (angle.clone(), [0.0; 2], Solver::Abaqus, String::from("MATERIAL=MATERIAL, SECTION=ARBITRARY\n2,0.03,-0.01,-0.01,-0.01,0.004\n-0.01,0.03,0.005\n0.0,1.0,0.0\n")),
        (angle.clone(), [0.01, 0.0], Solver::Abaqus, String::from("MATERIAL=MATERIAL, SECTION=ARBITRARY\n2,0.04,-0.01,0.0,-0.01,0.004\n0.0,0.03,0.005\n")),
    ] {
        portal.sections[0] = Section::Beam { profile, direction, offset };
        let is_reduced = solver == Solver::CalculiX && line.contains("BOX");
        has(&check("a beam", &portal, solver), &[&line, if is_reduced { "TYPE=B32R, ELSET=E_REGION_0" } else { "TYPE=B32, ELSET=E_REGION_0" }]);
    }
    let mut refused = |profile: &Profile, offset: [f64; 2], solver: Solver| {
        portal.sections[0] = Section::Beam { profile: profile.clone(), direction, offset };
        assert_eq!(io::abaqus(&portal, solver).unwrap_err().reason, NOT_SUPPORTED, "{:?} {:?} {:?}", solver, profile, offset);
    };
    refused(&i, [0.0; 2], Solver::CalculiX);
    assert_eq!(io::abaqus(&samples::portal(Shape::Line2, 1), Solver::CalculiX).unwrap_err().reason, NOT_SUPPORTED, "a pipe as B31");
    refused(&angle, [0.0; 2], Solver::CalculiX);
    refused(&i, [0.01, 0.0], Solver::Abaqus);
    refused(&Profile::Circle { radius: 0.02 }, [0.01, 0.0], Solver::Abaqus);
    let mut both = samples::table(Shape::Quad4, Shape::Line2);
    both.groups = vec![group("Stiff", &[Entity::Edge(0), Entity::Vertex(2)])];
    let input = check("a plate with a stiffener", &both, Solver::Abaqus);
    has(&input, &["*ELSET, ELSET=Stiff\nE_REGION_1\n", "*ELSET, ELSET=E_EDGE_4\nE_REGION_2\n"]);

    // Damage
    portal.sections[0] = Section::Beam { profile: i, direction, offset: [0.0; 2] };
    let plane = samples::plate(Shape::Quad4, &Section::PlaneStress { thickness: 0.1 });
    // One has pipes as well, and the other no beams but round bars.
    let mut round = samples::portal(Shape::Line3, 1);
    round.sections = vec![samples::pipe(direction); 3];
    let mut bar = samples::portal(Shape::Line3, 1);
    bar.sections = vec![Section::Beam { profile: Profile::Circle { radius: 0.02 }, direction, offset: [0.0; 2] }; 3];
    let solver = Solver::Abaqus;
    for (what, mesh, old, new, reason) in [
        ("another thickness", &tee, "\n0.0125\n", "\n0.0126\n", "input-section-differs"),
        ("another offset", &tee, "OFFSET=-0.5", "OFFSET=0.5", "input-section-differs"),
        ("no offset", &tee, ", OFFSET=-0.5", "", "input-section-differs"),
        ("another material", &tee, "MATERIAL=P265GH, ", "MATERIAL=S235, ", "input-section-differs"),
        ("a section for another set", &tee, "ELSET=E_REGION_1, MATERIAL", "ELSET=E_REGION_7, MATERIAL", "input-section-differs"),
        ("a section twice", &tee, "ELSET=E_REGION_1, MATERIAL", "ELSET=E_REGION_0, MATERIAL", "input-not-understood"),
        ("the other side", &tee, "9,SPOS", "9,SNEG", "input-surface-differs"),
        ("a side twice", &tee, "9,SPOS", "9,SPOS\n9,SPOS", "input-surface-differs"),
        ("another type", &tee, "TYPE=S8R", "TYPE=CPS8", "input-element-differs"),
        ("a solid's section", &tee, "*SHELL SECTION", "*SOLID SECTION", "input-section-differs"),
        ("another profile", &portal, "SECTION=I", "SECTION=T", "input-section-differs"),
        ("a keyword that goes on", &portal, "MATERIAL=MATERIAL, SECTION=I", "MATERIAL=MATERIAL,\nSECTION=I", "input-not-understood"),
        ("another height", &portal, ",0.2,0.1,", ",0.21,0.1,", "input-section-differs"),
        ("another first axis", &portal, "0.0,1.0,0.0\n", "0.0,0.0,1.0\n", "input-section-differs"),
        ("no first axis", &portal, "0.0,1.0,0.0\n", "", "input-section-differs"),
        ("another solver", &round, "for Abaqus", "for CalculiX", "input-element-differs"),
        ("another solver's round bar", &bar, "for Abaqus", "for CalculiX", "input-section-differs"),
        ("another type of line", &portal, "TYPE=B32", "TYPE=B31", "input-not-understood"),
        ("a truss as a beam", &portal, "TYPE=T3D3", "TYPE=B32", "input-element-differs"),
        ("another side of a 2D element", &plane, "1,S1\n", "1,S2\n", "input-surface-differs"),
        ("a beam of a group lost", &portal, "ELSET=Columns\nE_REGION_0\n", "ELSET=Columns\n", "input-set-differs"),
    ] {
        assert_eq!(damaged_thin(mesh, solver, old, new), reason, "{}", what);
    }
    let straight = format!("1,{},{},{}\n", nodes[0] + 1, nodes[2] + 1, nodes[1] + 1);
    let ours = format!("1,{},{},{}\n", nodes[0] + 1, nodes[1] + 1, nodes[2] + 1);
    assert_eq!(damaged_thin(&portal, solver, &straight, &ours), "input-element-differs", "a middle node at the end");
    tee.materials[1] = String::from("material");
    assert_eq!(io::abaqus(&tee, solver).unwrap_err().reason, io::BAD_NAME);
    let mut mixed = samples::one_of_each(&[Shape::Pyramid5]);
    assert_eq!(io::abaqus(&mixed, Solver::CalculiX).unwrap_err().reason, NOT_SUPPORTED);
    mixed.sections[0] = samples::shell(0.1);
    assert_eq!(io::abaqus(&mixed, Solver::Abaqus).unwrap_err().reason, NOT_SUPPORTED);
    count
}

fn main() {
    let mut elements = 0;
    let mut meshes = 0;
    for order in [Order::First, Order::Second] {
        for (place, part) in [(Place::HOME, 0.1), (any_place(&mut Random(3)), 0.15)] {
            for sample in shapes(place) {
                let [low, high] = sample.model.bounds();
                elements += same(sample.name, &made(sample.name, place, part * distance(low, high), order));
                meshes += 1;
            }
        }
    }
    elements += same("two blocks", &samples::two_blocks(3));
    let kinds = damage();
    wrong_side();
    let bricks = bricks();
    let mut counts = random_changes(&made("cylinder", Place::HOME, 1.5, Order::Second));
    for mesh in &bricks {
        elements += same("hexahedra and wedges", mesh);
        let more = random_changes(mesh);
        counts = [0, 1, 2].map(|k: usize| counts[k] + more[k]);
        // Each face that is named in a surface in turn takes the name of the next one.
        let input = io::abaqus(mesh, Solver::Abaqus).unwrap();
        for side in 1..=6 {
            let (old, new) = (format!(",S{}\n", side), format!(",S{}\n", side % 6 + 1));
            let start = input.find("*SURFACE").unwrap();
            let changed = format!("{}{}", &input[..start], input[start..].replacen(&old, &new, 1));
            assert!(changed != input, "there is no side {}", side);
            let found = check_with_abaqus(io::native(mesh).as_bytes(), changed.as_bytes());
            assert_eq!(found.err().unwrap().first[0].reason, "input-surface-differs");
        }
    }
    let [digits, finer, others] = counts;
    long_numbers();
    each_shape();
    groups();
    let files = thin();
    println!(
        "writers: ok, {} meshes with {} elements read back the same, {} kinds of damage refused, {} changed digits noticed and {} finer than the grid, {} other changes survived; {} files of shells, beams and 2D elements",
        meshes + 1 + bricks.len(), elements, kinds + 1, digits, finer, others, files
    );
}
