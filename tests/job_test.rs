//! crates: arena fault geom_api geom_model prep pipeline io mesh_core survey meshcheck checked job step_samples
//! build: release
//! Job files: what they say, what they select, and that the mesh is the one that was asked for. The example in `docs/FORMAT.md` is read as well.

use std::f64::consts::PI;

use checked::Trouble;
use fault::{NOT_SUPPORTED, Subject};
use geom_api::Geometry;
use geom_api::vector::{Vector, distance};
use job::{BAD_JOB, Job, Kind, Kinds, Length, NOT_CLEAR, NOTHING_SELECTED, Prepared, Rule, Selection, Step, place_of, prepare, read, select};
use io::Solver;
use mesh_core::Entity;
use pipeline::Order;
use step_samples::{Step as Sample, plate};

/// A plate of 40 by 30 by 10 with holes of radius 3 and 5
const SIZE: Vector = [40.0, 30.0, 10.0];
const HOLES: [([f64; 2], f64); 2] = [([10.0, 10.0], 3.0), ([28.0, 15.0], 5.0)];

fn sample(seed: u64) -> (Sample, Vec<u8>) {
    let mut step = Sample::new(seed, seed > 0);
    let solid = plate(&mut step, SIZE, &HOLES);
    let context = step.metric();
    step.representation(&[solid], context);
    let text = step.text().into_bytes();
    (step, text)
}

fn job(lines: &str) -> Job {
    read(&format!("meshr-job 1\ngeometry plate.stp\n{}", lines)).unwrap_or_else(|fault| panic!("{}: {}", lines, fault))
}

fn prepared(lines: &str) -> Prepared {
    prepare(&job(lines), &sample(0).1).unwrap_or_else(|fault| panic!("{}: {}", lines, fault))
}

fn is_close(what: &str, found: f64, should: f64) {
    assert!((found - should).abs() <= 1e-9 * should.abs(), "{}: {} and not {}", what, found, should);
}

/// Everything in the documentation's example, and each statement once
fn good_files() {
    let page = std::fs::read("docs/FORMAT.md").expect("the tests run in the repository");
    let page = std::str::from_utf8(&page).unwrap();
    let start = page.find("```\nmeshr-job 1\n").expect("the page has an example") + 4;
    let example = &page[start..start + page[start..].find("```").unwrap()];
    let found = read(example).unwrap_or_else(|fault| panic!("the example: {}", fault));
    let faces = |rule| Selection { kind: Kind::Face, rule };
    let z = [0.0, 0.0, 1.0];
    assert_eq!(found.geometry, "vessel.stp");
    assert_eq!(found.unit, Some((String::from("mm"), 1e-3)));
    let line = |start: &str| example.lines().position(|line| line.starts_with(start)).unwrap() as u32 + 1;
    let steps = [
        (line("group SUPPORT"), Step::Group { name: String::from("SUPPORT"), selection: faces(Rule::Plane { point: [0.0; 3], normal: z }) }),
        (line("group INSIDE"), Step::Group {
            name: String::from("INSIDE"), selection: faces(Rule::Cylinder { point: [0.0; 3], axis: z, radius: 490.0 }),
        }),
        (line("remove-fillets"), Step::RemoveFillets(3.0)),
        (line("remove-holes"), Step::RemoveHoles(6.0)),
    ];
    assert_eq!(found.steps, steps);
    assert_eq!(found.size, Some(Length::Own(25.0)));
    let inside = Selection { kind: Kind::Edge, rule: Rule::Group(String::from("INSIDE")) };
    assert_eq!(found.sizes, [(line("size 5"), 5.0, inside)]);
    assert_eq!((found.order, found.limit), (Order::Second, 5_000_000));
    assert_eq!(found.outputs, [(String::from("vessel.inp"), Kinds::Input(Solver::Abaqus)), (String::from("vessel.vtk"), Kinds::Vtk)]);

    // Each statement of the tables is there, and the tables have all that there is.
    let mut statements = 0;
    for row in page.lines().filter(|line| line.starts_with("| `")) {
        let word = row[3..].split(['`', ' ']).next().unwrap();
        if ["all", "3", "named", "at", "in", "on"].contains(&word) {
            continue;
        }
        let Err(fault) = read(&format!("meshr-job 1\n{}", word)) else { panic!("{} alone was enough", word) };
        assert!(fault.reason == BAD_JOB && !fault.detail.contains("is no statement"), "{}: {}", word, fault);
        statements += 1;
    }
    assert_eq!(statements, 23);

    let all = job(
        "# nothing\n\n  \"unit\"   in # inches\nsmallest 1/400\nsize 1/20 # of the diagonal\ngrowth 0.5\nturn 20\nthrough 0\nacross 2.5\nelements tet4\n\
         limit 1000\noutput \"a b.mesh\"\nsew 0.1\nremove-short-edges 1\nremove-slivers 2\nmerge-edges 3\nmerge-faces 4\nremove-bosses 5\n\
         remove-chamfers 6\nremove-feature face 1\nremove-strips faces 1 3-5\n",
    );
    assert_eq!(all.unit, Some((String::from("in"), 0.0254)));
    assert_eq!((all.size, all.smallest), (Some(Length::Part(0.05)), Some(Length::Part(0.0025))));
    assert_eq!((all.growth, all.turn, all.through, all.across), (Some(0.5), Some(20.0), Some(0.0), Some(2.5)));
    assert_eq!((all.order, all.limit), (Order::First, 1000));
    assert_eq!(all.outputs, [(String::from("a b.mesh"), Kinds::Native)]);
    // Within a word a `#` starts no comment, and a box has any two corners.
    let odd = job("output a#1.inp #x\ngroup A faces named \"#17 # 3\" #x\ngroup B vertices in box 3 0 5 1 2 4");
    assert_eq!(odd.outputs, [(String::from("a#1.inp"), Kinds::Input(Solver::Abaqus))]);
    let group = |name: &str, selection: Selection| Step::Group { name: String::from(name), selection };
    let steps: Vec<Step> = odd.steps.into_iter().map(|step| step.1).collect();
    assert_eq!(steps, [
        group("A", faces(Rule::Named(String::from("#17 # 3")))),
        group("B", Selection { kind: Kind::Vertex, rule: Rule::Box([[1.0, 0.0, 4.0], [3.0, 2.0, 5.0]]) }),
    ]);
    let steps: Vec<Step> = all.steps.into_iter().map(|step| step.1).collect();
    assert_eq!(steps, [
        Step::Sew(0.1), Step::RemoveShortEdges(1.0), Step::RemoveSlivers(2.0), Step::MergeEdges(3.0), Step::MergeFaces(4.0), Step::RemoveBosses(5.0),
        Step::RemoveChamfers(6.0), Step::RemoveFeature(faces(Rule::Numbers(vec![[1, 1]]))),
        Step::RemoveStrips(faces(Rule::Numbers(vec![[1, 1], [3, 5]]))),
    ]);
}

/// Each with the line and the reason
fn bad_files() -> usize {
    let start = "meshr-job 1\ngeometry a.stp\n";
    let cases = [
        ("", 0, "bad-job"),
        ("# only this\n", 0, "bad-job"),
        ("meshr-job 1\n", 0, "bad-job"),
        ("geometry a.stp\n", 1, "bad-job"),
        ("meshr-job 2\ngeometry a.stp\n", 1, "bad-job"),
        ("meshr-job 1 2\ngeometry a.stp\n", 1, "bad-job"),
    ];
    let lines = [
        ("geometry b.stp", "bad-job"), ("unit furlong", "bad-job"), ("unit mm\nunit mm", "bad-job"), ("size", "bad-job"), ("size 0", "bad-job"),
        ("size -1", "bad-job"), ("size nan", "bad-job"), ("size inf", "bad-job"), ("size 1/0", "bad-job"), ("size 1/0.5", "bad-job"),
        ("size x", "bad-job"), ("size 1\nsize 2", "bad-job"), ("size 1/20 faces all", "bad-job"), ("size 1 bodies all", "bad-job"),
        ("size 1 faces", "bad-job"), ("size 1 2", "bad-job"), ("growth 0", "bad-job"), ("turn", "bad-job"), ("elements tet5", "bad-job"),
        ("elements hex8", "not-supported"), ("elements tri3", "not-supported"), ("limit 0", "bad-job"), ("limit 1.5", "bad-job"),
        ("limit 1e10", "bad-job"), ("output a.txt", "not-supported"), ("output a.inp\noutput a.inp", "bad-job"), ("output a.inp b.inp", "bad-job"),
        ("output \"a.inp", "bad-job"), ("group", "bad-job"), ("group A", "bad-job"), ("group A faces", "bad-job"), ("group A tables all", "bad-job"),
        ("group 1st faces all", "bad-name"), ("group \"a b\" faces all", "bad-name"), ("group S_FACE_1 faces all", "bad-name"),
        ("group A faces all 3", "bad-job"), ("group A faces 5-3", "bad-job"), ("group A faces -3", "bad-job"), ("group A faces 3 x", "bad-job"),
        ("group A faces named", "bad-job"), ("group A faces at 0 0", "bad-job"), ("group A faces at 0 0 0 0", "bad-job"),
        ("group A faces in 0 0 0", "bad-job"), ("group A faces in box 0 0 0 1 1", "bad-job"), ("group A faces in group", "bad-job"),
        ("group A faces on cone 0 0 0", "bad-job"), ("group A faces on plane 0 0 0 0 0 0", "bad-job"),
        ("group A faces on cylinder 0 0 0 0 0 1", "bad-job"), ("group A faces on cylinder 0 0 0 0 0 1 0", "bad-job"),
        ("group A faces on sphere 0 0 0 -1", "bad-job"), ("sew", "bad-job"), ("sew 0", "bad-job"), ("merge-edges 61", "bad-job"),
        ("remove-feature edges 1", "bad-job"), ("remove-strips vertices 1", "bad-job"), ("remove-holes 5 faces all", "bad-job"),
        ("remove-hole 5", "bad-job"), ("Size 5", "bad-job"),
    ];
    let count = cases.len() + lines.len() + 1;
    let all = cases.map(|(text, line, reason)| (String::from(text), line, reason)).into_iter().chain(lines.map(|(line, reason)| {
        (format!("{}{}\n", start, line), 2 + line.lines().count() as u32, reason)
    }));
    for (text, line, reason) in all {
        let Err(fault) = read(&text) else { panic!("this was accepted: {}", text) };
        let subject = if line == 0 { Subject::Request } else { Subject::Line(line) };
        assert!(fault.reason.0 == reason && fault.subject == subject, "{}{}", text, fault);
    }
    let two = read(&format!("{}group Load faces 1\ngroup load faces 2\ngroup Load faces 3", start)).unwrap_err();
    assert_eq!(two.reason.0, "bad-name");
    count
}

/// What selections pick, by names and places that are known. The file is written in several ways, and its axes are elsewhere then.
fn selections() -> usize {
    let mut count = 0;
    for seed in 0..4 {
        let (sample, text) = sample(seed);
        let loaded = prepare(&job(""), &text).unwrap();
        let model = loaded.model();
        let all = model.topology();
        let faces = |rule: Rule| -> Vec<String> {
            let found = select(model, &[], &Selection { kind: Kind::Face, rule }).unwrap_or_else(|fault| panic!("{}", fault));
            let mut names: Vec<String> = found.iter().map(|&face| all.faces[arena::Id::new(face as usize)].name.clone()).collect();
            names.sort();
            names
        };
        let edges = |rule: Rule| select(model, &[], &Selection { kind: Kind::Edge, rule }).unwrap_or_else(|fault| panic!("{}", fault));
        let vertices = |rule: Rule| select(model, &[], &Selection { kind: Kind::Vertex, rule }).unwrap_or_else(|fault| panic!("{}", fault));
        let (at, way) = (|local: Vector| sample.place.point(local), |local: Vector| sample.place.direction(local));
        let z = way([0.0, 0.0, 3.0]);
        assert_eq!(faces(Rule::All).len(), 8);
        assert_eq!(faces(Rule::Named(String::from("side 2"))), ["side 2"]);
        assert_eq!(faces(Rule::Plane { point: at([7.0, 7.0, 10.0]), normal: z }), ["above"]);
        assert_eq!(faces(Rule::Plane { point: at([40.0, 0.0, 0.0]), normal: way([-1.0, 0.0, 0.0]) }), ["side 1"]);
        // The point on the axis may be anywhere, and the axis may lead either way.
        for (height, up) in [(-50.0, 1.0), (4.0, -1.0)] {
            let cylinder = |x: f64, y: f64, radius: f64| Rule::Cylinder { point: at([x, y, height]), axis: way([0.0, 0.0, up]), radius };
            assert_eq!(faces(cylinder(10.0, 10.0, 3.0)), ["hole 0"]);
            assert_eq!(faces(cylinder(28.0, 15.0, 5.0)), ["hole 1"]);
            assert_eq!(edges(cylinder(28.0, 15.0, 5.0)).len(), 2);
            let beside = select(model, &[], &Selection { kind: Kind::Face, rule: cylinder(28.0, 15.0, 5.01) });
            assert_eq!(beside.unwrap_err().reason, NOTHING_SELECTED);
        }
        // Both rims of a hole are on a sphere, and what is between them isn't.
        let ball = || Rule::Sphere { centre: at([28.0, 15.0, 5.0]), radius: 50.0f64.sqrt() };
        assert_eq!(edges(ball()).len(), 2);
        assert_eq!(select(model, &[], &Selection { kind: Kind::Face, rule: ball() }).unwrap_err().reason, NOTHING_SELECTED);
        // The corners of the plate are on a sphere around its middle.
        let far = distance([0.0; 3], [20.0, 15.0, 5.0]);
        assert_eq!(vertices(Rule::Sphere { centre: at([20.0, 15.0, 5.0]), radius: far }).len(), 8);
        for (name, near) in [("side 0", [12.0, 0.0, 6.0]), ("side 3", [0.0, 20.0, 1.0]), ("hole 0", [10.0, 7.0, 5.0]), ("below", [20.0, 28.0, 0.0])] {
            assert_eq!(faces(Rule::At(at(near))), [name], "at {:?}", near);
            // A bit off, and the face's surface goes on behind its edges.
            assert_eq!(faces(Rule::At(at(near.map(|x| x + 0.01)))), [name], "beside {:?}", near);
        }
        let refused = |rule: Rule| select(model, &[], &Selection { kind: Kind::Face, rule }).unwrap_err().reason;
        assert_eq!(refused(Rule::At(at([40.0, 10.0, 10.0]))), NOT_CLEAR);
        assert_eq!(refused(Rule::At(at([10.0, 10.0, 5.0]))), NOTHING_SELECTED);
        assert_eq!(refused(Rule::At(at([10.0, 10.0, 0.0]))), NOTHING_SELECTED);
        assert_eq!(refused(Rule::At(at([12.0, -0.2, 6.0]))), NOTHING_SELECTED);
        assert_eq!(refused(Rule::Numbers(vec![[2, 8]])), NOTHING_SELECTED);
        assert_eq!(refused(Rule::Named(String::from("side"))), NOTHING_SELECTED);
        assert_eq!(refused(Rule::Group(String::from("X"))), NOTHING_SELECTED);
        assert_eq!(edges(Rule::Numbers(vec![[3, 5], [0, 0], [4, 7]])), [0, 3, 4, 5, 6, 7]);
        if seed == 0 {
            let (low, high) = ([-1.0, -1.0, -1.0], [15.0, 15.0, 11.0]);
            assert_eq!(faces(Rule::Box([low, high])), ["hole 0"]);
            assert_eq!(edges(Rule::Box([low, high])).len(), 3, "two circles and a post");
            assert_eq!(faces(Rule::Box([[20.0, 5.0, -1.0], [45.0, 35.0, 11.0]])), ["hole 1"]);
            assert_eq!(faces(Rule::Box([[0.0; 3], [40.0, 30.0, 0.0]])), ["below"]);
        }

        // A place that is stated for a face is well within it.
        for number in 0..8 {
            let place = place_of(model, Kind::Face, number);
            let free = all.edges.ids().map(|edge| model.project_to_edge(edge, place).distance).fold(f64::INFINITY, f64::min);
            assert!(free > 3.5, "face {} is said to be at {:?}, {} from an edge", number, place, free);
        }

        // Each entity is found again by the place that is stated for it, unless it is a body.
        for (kind, many) in [(Kind::Face, all.faces.len()), (Kind::Edge, all.edges.len()), (Kind::Vertex, all.vertices.len())] {
            for number in 0..many as u32 {
                let rule = Rule::At(place_of(model, kind, number));
                assert_eq!(select(model, &[], &Selection { kind, rule }).unwrap(), [number], "{:?}", kind);
                count += 1;
            }
        }
    }
    count
}

/// Steps in their order, groups that hold on, and faults that name their line
fn steps() {
    let full = 40.0 * 30.0 * 10.0;
    let (small, large) = (PI * 9.0 * 10.0, PI * 25.0 * 10.0);
    let volume = |prepared: &Prepared| prepared.model().volume(arena::Id::new(0)).value;
    is_close("as it is", volume(&prepared("")), full - small - large);

    let done = prepared("group TOP faces named above\nremove-holes 7\ngroup rims edges on plane 0 0 10 0 0 1\ngroup TOP face named below");
    is_close("without the small hole", volume(&done), full - large);
    let groups = done.work.groups();
    assert_eq!((groups[0].name.as_str(), groups[0].members.len()), ("TOP", 2));
    assert_eq!((groups[1].name.as_str(), groups[1].members.len()), ("rims", 5));
    let lines: Vec<u32> = done.done.iter().map(|done| done.line).collect();
    assert_eq!(lines, [3, 4, 5, 6]);
    assert!(done.done.iter().all(|done| done.left.is_empty()));
    assert!(done.done[1].what.contains("fill holes") && done.done[2].what == "group rims: 5 of the edges", "{:?}", done.done);

    // What holds a group stays, and the report says so.
    let held = prepared("group BOLT faces named \"hole 0\"\nremove-holes 11");
    is_close("with the bolt's hole", volume(&held), full - small);
    assert_eq!(held.done[1].left.len(), 1);
    assert_eq!(held.done[1].left[0].reason, prep::GROUP_LOST);

    // On purpose it goes, with its group.
    let gone = prepared("group BOLT faces named \"hole 0\"\ngroup ALL bodies all\nremove-feature faces in group bolt");
    is_close("without the bolt's hole", volume(&gone), full - large);
    assert_eq!(gone.work.groups().len(), 1);
    is_close("without both", volume(&prepared("remove-feature faces 6 7")), full);
    is_close("one after the other", volume(&prepared("remove-feature faces named \"hole 1\"\nremove-feature faces named \"hole 0\"")), full);

    let refused = |lines: &str| prepare(&job(lines), &sample(0).1).err().unwrap_or_else(|| panic!("{} was done", lines));
    let fault = refused("remove-holes 7\ngroup A faces named \"hole 0\"");
    assert!(fault.reason == NOTHING_SELECTED && fault.detail.starts_with("line 4 of the job: "), "{}", fault);
    let fault = refused("group B faces named \"hole 0\"\nremove-feature faces named \"hole 0\"");
    assert!(fault.reason == prep::GROUP_LOST && fault.detail.starts_with("line 4 of the job: "), "{}", fault);
    assert_eq!(refused("remove-feature faces named above").reason, prep::NOT_REMOVABLE);
    assert_eq!(refused("remove-strips faces named above").reason, prep::NOT_REMOVABLE);
    let fault = prepare(&job(""), b"no geometry").err().unwrap();
    assert_eq!(fault.subject, Subject::Line(1));
}

/// A solid without one of its faces is refused, whatever else is said about it, unless it is a face that sewing can do without.
fn open_solids() {
    let mut step = Sample::new(0, false);
    let solid = plate(&mut step, SIZE, &HOLES);
    // The shell is the entity before the solid.
    let shell = &mut step.entities[solid - 2];
    let last = shell.rfind(",#").unwrap();
    *shell = format!("{}))", &shell[..last]);
    let context = step.metric();
    step.representation(&[solid], context);
    let text = step.text().into_bytes();
    let loaded = prepare(&job("size 5"), &text).unwrap();
    let Err(Trouble::Fault(fault)) = job::mesh(&job("size 5"), &loaded) else { panic!("an open solid was meshed") };
    assert_eq!(fault.reason, geom_api::OPEN_SHELL);
    let fault = prepare(&job("sew 0.01"), &text).err().unwrap();
    assert!(fault.reason == prep::NOT_SEWN && fault.detail.starts_with("line 3 of the job: "), "{}", fault);
}

fn meshes() -> usize {
    let mut elements = 0;
    let base = "group FIX faces named \"side 3\"\ngroup HOLE faces named \"hole 1\"\ngroup CORNER vertices at 40 30 10\ngroup RIM edges in group HOLE\n\
                group PART bodies all\nsize 6\nsize 1 edges in group HOLE\nsize 0.5 vertices in group CORNER\n";
    for (unit, scale) in [("mm", 1.0), ("cm", 0.1), ("in", 1.0 / 25.4)] {
        for (shape, order) in [("tet4", Order::First), ("tet10", Order::Second)] {
            // The numbers in the job are in its own unit.
            let lines: Vec<String> = base.lines().map(|line| {
                let words = line.split(' ').map(|word| match word.parse::<f64>() {
                    Ok(number) => format!("{:?}", number * scale),
                    Err(_) => String::from(word),
                });
                words.collect::<Vec<String>>().join(" ")
            }).collect();
            let job = job(&format!("{}\nunit {}\nelements {}", lines.join("\n"), unit, shape));
            let ready = prepare(&job, &sample(0).1).unwrap_or_else(|fault| panic!("in {}: {}", unit, fault));
            is_close("how exact the file is", ready.uncertainty, 1e-6 * scale);
            let checked = job::mesh(&job, &ready).unwrap_or_else(|trouble| panic!("in {}: {}", unit, trouble));
            let mesh = &checked.made.mesh;
            assert_eq!(checked.accepted.is_second_order, order == Order::Second);
            let should = (12000.0 - PI * 34.0 * 10.0) * scale * scale * scale;
            assert!((checked.accepted.measures[0].of_geometry - should).abs() < 1e-9 * should, "in {}", unit);

            // The sizes of the hole's rims, by the lengths of the segments
            let hole = &mesh.groups.iter().find(|group| group.name == "RIM").unwrap().members;
            let long = |own: bool| {
                let segments = mesh.segments.iter().filter(|segment| hole.contains(&Entity::Edge(segment.edge)) == own);
                segments.map(|segment| distance(mesh.position(segment.nodes[0]), mesh.position(segment.nodes[1]))).fold(0.0, f64::max) / scale
            };
            // A whole number of pieces has to fit, so they may be a third longer.
            assert!(long(true) <= 1.34 && long(true) > 0.75, "in {}: {}", unit, long(true));
            assert!(long(false) <= 8.0 && long(false) > 2.0, "in {}: {}", unit, long(false));
            let corner = mesh.corners.iter().find(|corner| mesh.position(corner.node).iter().zip([40.0, 30.0, 10.0]).all(|(a, b)| (a - b * scale).abs() < 1e-6));
            let corner = corner.unwrap().node;
            let near = mesh.segments.iter().filter(|segment| segment.nodes.contains(&corner));
            for segment in near {
                let long = distance(mesh.position(segment.nodes[0]), mesh.position(segment.nodes[1])) / scale;
                assert!(long <= 1.0, "a side of {} at the corner with size 0.5", long);
            }
            let names: Vec<&str> = mesh.groups.iter().map(|group| group.name.as_str()).collect();
            assert_eq!(names, ["FIX", "HOLE", "CORNER", "RIM", "PART"]);
            let input = checked.abaqus(Solver::Abaqus).unwrap_or_else(|trouble| panic!("{}", trouble));
            for name in ["*NSET, NSET=FIX\n", "*SURFACE, NAME=FIX, ", "*NSET, NSET=RIM\n", "*NSET, NSET=CORNER\n", "*ELSET, ELSET=PART\n"] {
                assert!(input.contains(name), "there is no {}", name);
            }
            assert!(job::vtk(&checked).contains("SCALARS CORNER int 1"));
            elements += mesh.element_count();

            let again = job::mesh(&job, &prepare(&job, &sample(0).1).unwrap()).unwrap_or_else(|trouble| panic!("{}", trouble));
            assert_eq!(again.text, checked.text);
        }
    }

    let refused = |lines: &str| match job::mesh(&job(lines), &prepared(lines)) {
        Err(Trouble::Fault(fault)) => fault,
        _ => panic!("{} was meshed", lines),
    };
    assert_eq!(refused("elements tet4").reason, fault::BAD_REQUEST);
    assert_eq!(refused("size 3\nlimit 100").reason.0, "too-many-elements");
    assert_eq!(refused("size 3\nturn 90").reason, survey::BAD_WISH);
    assert_eq!(refused("size 3\nsmallest 4").reason, survey::BAD_WISH);
    let fault = refused("size 3\nsize 1 faces 99");
    assert!(fault.reason == NOTHING_SELECTED && fault.detail.starts_with("line 4 of the job: "), "{}", fault);
    // A part of the diagonal
    let ready = prepared("size 1/10");
    let [low, high] = ready.model().bounds();
    is_close("a tenth", job::request(&job("size 1/10"), &ready).unwrap().wishes.size, distance(low, high) / 10.0);
    // The last size for an entity counts.
    let last = job::request(&job("size 3\nsize 1 faces all\nsize 2 faces 0"), &ready).unwrap().wishes;
    assert_eq!(last.faces.len(), 8);
    assert!(last.faces.iter().all(|&(face, size)| size == if face.number() == 0 { 2.0 } else { 1.0 }));
    elements
}

fn main() {
    assert_eq!(NOT_SUPPORTED.0, "not-supported");
    good_files();
    let bad = bad_files();
    let found = selections();
    steps();
    open_solids();
    let elements = meshes();
    println!("job: ok, {} wrong files refused, {} entities found by their places, {} elements", bad, found, elements);
}
