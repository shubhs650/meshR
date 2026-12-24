//! crates: exact fault geom_api geom_analytic size_field mesh_core survey pipeline samples io meshcheck
//! build: release
//! Writes Abaqus files, lets the checker compare them with the native file, and damages them.
use exact::Point;
use fault::NOT_SUPPORTED;
use geom_analytic::Place;
use geom_api::Geometry;
use geom_api::vector::distance;
use mesh_core::{Entity, Facet, Frame, Group, Mesh, Region, Section, Shape};
use meshcheck::check_with_abaqus;
use pipeline::{Order, Request, mesh_solids};
use samples::{Random, any_place, shapes};
use survey::Wishes;

fn same(name: &str, mesh: &Mesh) -> usize {
    let (native, input) = (io::native(mesh), io::abaqus(mesh).unwrap_or_else(|fault| panic!("{}: {}", name, fault)));
    if let Err(found) = check_with_abaqus(native.as_bytes(), input.as_bytes()) {
        panic!("{}: {}", name, found.first[0]);
    }
    for line in input.lines() {
        assert!(line.len() <= 80, "{}: {}", name, line);
    }
    mesh.element_count()
}

fn made(name: &str, place: Place, size: f64, order: Order) -> Mesh {
    let sample = shapes(place).into_iter().find(|sample| sample.name == name).unwrap();
    let request = Request { wishes: Wishes::new(size), order, limit: 1_000_000 };
    mesh_solids(&sample.model, &request).unwrap_or_else(|fault| panic!("{}: {}", name, fault)).mesh
}

/// What the checker says of a file in which `old` was replaced once
fn damaged(mesh: &Mesh, what: &str, old: &str, new: &str) -> &'static str {
    let input = io::abaqus(mesh).unwrap();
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
    let input = io::abaqus(&mesh).unwrap();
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
    let two = io::abaqus(&blocks).unwrap();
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
        ("a set lost", &mesh, String::from("*ELSET, ELSET=E_BODY_0\nE_REGION_0\n"), String::new(), "input-set-differs"),
        ("a set twice", &mesh, String::from("N_FACE_1\n"), String::from("N_FACE_0\n"), "input-not-understood"),
        ("a surface with another face", &mesh, side.clone(), other_side(&side), "input-surface-differs"),
        ("a surface with a face lost", &mesh, side.clone(), String::from("\n"), "input-surface-differs"),
        ("a surface with a face twice", &mesh, side.clone(), after(&side, side.trim()), "input-surface-differs"),
        ("another surface's face", &mesh, String::from("S_FACE_1, TYPE=ELEMENT\n"), format!("S_FACE_1, TYPE=ELEMENT{}", side), "input-surface-differs"),
        ("no face", &mesh, side.clone(), with(&side, 1, "S5"), "input-not-understood"),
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
    let found = check_with_abaqus(io::native(&mesh).as_bytes(), io::abaqus(&other).unwrap().as_bytes());
    let Err(found) = found else { panic!("faces from the wrong side were accepted") };
    assert_eq!(found.first[0].reason, "input-surface-differs");
    assert!(found.first[0].detail.contains("wrong side"), "{}", found.first[0]);
}

/// One digit changed anywhere outside of comments has to be noticed, and no change may stop the program.
fn random_changes() -> [usize; 3] {
    let mesh = made("cylinder", Place::HOME, 1.5, Order::Second);
    let (native, input) = (io::native(&mesh), io::abaqus(&mesh).unwrap());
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

/// Numbers that need more characters than a solver reads
fn long_numbers() {
    // A small body far from the origin, with coordinates near a power of two: 17 digits, a sign and a point
    for (shift, scale) in [(-1000.1, 0.01), (0.0, 1e-9), (-3e-7, 1e-9), (1e9, 1e9), (0.0, 1e30), (-12345.678, 10.0)] {
        let mut mesh = samples::block(2, [scale, 1.1 * scale, 0.9 * scale]);
        let near = [shift - 2.0 * scale, shift - scale, shift - scale];
        mesh.frame = Frame::around(near, near.map(|at| at + 3.0 * scale)).unwrap();
        let input = match io::abaqus(&mesh) {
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
    let types = ["C3D20", "C3D4", "C3D6", "C3D5", "C3D8", "C3D15", "C3D10"];
    let mesh = samples::one_of_each(&shapes);
    let input = io::abaqus(&mesh).unwrap();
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

fn refusals() {
    let mut mesh = samples::block(1, [1.0; 3]);
    mesh.groups.push(Group { name: String::from("SUPPORT"), members: vec![Entity::Face(0)] });
    assert_eq!(io::abaqus(&mesh).unwrap_err().reason, NOT_SUPPORTED);
    let mut shell = Mesh::new(Frame::around([0.0; 3], [1.0; 3]).unwrap());
    for (x, y) in [(0, 0), (1, 0), (0, 1)] {
        shell.add_node(Point::new(x, y, 0).unwrap());
    }
    let section = shell.add_section(Section::Shell { thickness: 0.1, offset: 0.0 });
    let region = shell.add_region(Region { body: 0, entity: Entity::Face(0), material: 0, section });
    shell.add_element(Shape::Tri3, &[0, 1, 2], region);
    assert_eq!(io::abaqus(&shell).unwrap_err().reason, NOT_SUPPORTED);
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
    let [digits, finer, others] = random_changes();
    long_numbers();
    each_shape();
    refusals();
    println!(
        "writers: ok, {} meshes with {} elements read back the same, {} kinds of damage refused, {} changed digits noticed and {} finer than the grid, {} other changes survived",
        meshes + 1, elements, kinds + 1, digits, finer, others
    );
}
