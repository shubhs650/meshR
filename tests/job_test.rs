//! crates: section arena crew fault geom_api geom_model prep idealise partition assembly mesh_hex pipeline io mesh_core survey meshcheck checked job planner step_samples
//! build: release
//! Job files: what they say, what they select, and that the mesh is the one that was asked for. The example in `docs/FORMAT.md` is read as well.

use std::f64::consts::PI;

use checked::Trouble;
use crew::{Limits, watched};
use fault::{NOT_SUPPORTED, Subject};
use geom_api::Geometry;
use geom_api::vector::{Vector, distance};
use job::{BAD_JOB, Cutter, Job, Joint, Kind, Kinds, Length, NOT_CLEAR, NOTHING_SELECTED, Overlapping, Prepared, Role, Rule, Selection, Step, load, place_of, prepare, read, select, words};
use io::Solver;
use mesh_core::{Entity, Hold, Link, Mesh, Reach, Region, Shape};
use pipeline::{Cells, Filling, Order};
use section::{Profile, Section};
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
    // After them come the options of the command, which no job may have.
    let tables = &page[page.find("**Settings**").expect("the statements start there")..page.find("## Running it").expect("the options start there")];
    for row in tables.lines().filter(|line| line.starts_with("| `")) {
        let word = row[3..].split(['`', ' ']).next().unwrap();
        if ["all", "3", "named", "at", "in", "on"].contains(&word) {
            continue;
        }
        let Err(fault) = read(&format!("meshr-job 1\n{}", word)) else { panic!("{} alone was enough", word) };
        assert!(fault.reason == BAD_JOB && !fault.detail.contains("is no statement"), "{}: {}", word, fault);
        statements += 1;
    }
    assert_eq!(statements, 58);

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
    thin_statements();
    let joined = job(
        "share\nshare within 0.1 bodies 1-2\nunite\nunite within 0.2 bodies 3\ntie bodies 0 to body 1\ntie within 0.2 faces 3 4 to faces named \"to\"\nelements hex8 wedge6 body 1\n\
         elements tet4 tri3\nelements hex8 bodies in group A\n",
    );
    let some = |kind: Kind, from: u32, to: u32| Selection { kind, rule: Rule::Numbers(vec![[from, to]]) };
    let steps: Vec<Step> = joined.steps.into_iter().map(|step| step.1).collect();
    assert_eq!(steps, [
        Step::Share { within: None, selection: None }, Step::Share { within: Some(0.1), selection: Some(some(Kind::Body, 1, 2)) },
        Step::Unite { within: None, selection: None }, Step::Unite { within: Some(0.2), selection: Some(some(Kind::Body, 3, 3)) },
        Step::Tie { within: None, sides: [some(Kind::Body, 0, 0), some(Kind::Body, 1, 1)] },
        Step::Tie { within: Some(0.2), sides: [faces(Rule::Numbers(vec![[3, 3], [4, 4]])), faces(Rule::Named(String::from("to")))] },
    ]);
    assert_eq!((joined.order, joined.filling, joined.shaped), (Order::First, Filling::Tets, [true, true, false]));
    let in_group = Selection { kind: Kind::Body, rule: Rule::Group(String::from("A")) };
    assert_eq!(joined.fillings, [(9, Filling::HexesAndWedges, some(Kind::Body, 1, 1)), (11, Filling::Hexes, in_group)]);
    let overlaps = job("overlap cut\noverlap cut within 0.1 bodies 1-2 by body 3\noverlap unite bodies 1-2\noverlap keep\noverlap keep within 0.2 body 3\noverlap keep touching\noverlap keep touching within 0.2 body 3\n");
    let steps: Vec<Step> = overlaps.steps.into_iter().map(|step| step.1).collect();
    let overlap = |how, within, selection, kept| Step::Overlap { how, within, selection, kept };
    let (two, third) = (some(Kind::Body, 1, 2), some(Kind::Body, 3, 3));
    assert_eq!(steps, [
        overlap(Overlapping::Cut, None, None, None), overlap(Overlapping::Cut, Some(0.1), Some(two.clone()), Some(third.clone())), overlap(Overlapping::Unite, None, Some(two), None),
        overlap(Overlapping::Keep, None, None, None), overlap(Overlapping::Keep, Some(0.2), Some(third.clone()), None),
        overlap(Overlapping::KeepTouching, None, None, None), overlap(Overlapping::KeepTouching, Some(0.2), Some(third), None),
    ]);
    let chosen = job("auto\nauto within 0.1 bodies 1-2\nelements auto\nelements hex20 bodies 1\n");
    let steps: Vec<Step> = chosen.steps.into_iter().map(|step| step.1).collect();
    assert_eq!(steps, [Step::Auto { within: None, selection: None }, Step::Auto { within: Some(0.1), selection: Some(some(Kind::Body, 1, 2)) }]);
    assert_eq!((chosen.order, chosen.shaped, chosen.is_auto, chosen.fillings.len()), (Order::Second, [true; 3], true, 1));
    let chosen = job("elements auto first-order\nelements hex8 bodies 1\n");
    assert!(chosen.order == Order::First && chosen.is_auto);
    assert!(!joined.is_auto);
    let held = job(
        "link\nlink within 0.5 bodies 1-2 to faces 3\nlink edges 4 to body 0\npoint P 1 2 3\npoint Q 0 0 9\ncouple rigid P to faces 5\ncouple distributing Q to face 6\nmass 2.5 P\n\
         spring 1 0 2 P\nspring 3 3 3 P to Q\n",
    );
    let joint = |within: Option<f64>, sides: Option<[Selection; 2]>| Joint { within, sides };
    assert_eq!(held.joints, [
        (3, joint(None, None)), (4, joint(Some(0.5), Some([some(Kind::Body, 1, 2), some(Kind::Face, 3, 3)]))), (5, joint(None, Some([some(Kind::Edge, 4, 4), some(Kind::Body, 0, 0)]))),
    ]);
    let [p, q] = ["P", "Q"].map(String::from);
    assert_eq!(held.points, [(6, p.clone(), [1.0, 2.0, 3.0]), (7, q.clone(), [0.0, 0.0, 9.0])]);
    assert_eq!(held.roles, [
        (8, p.clone(), Role::Couple(Hold::Rigid, some(Kind::Face, 5, 5))), (9, q.clone(), Role::Couple(Hold::Distributing, some(Kind::Face, 6, 6))), (10, p.clone(), Role::Mass(2.5)),
        (11, p.clone(), Role::Spring([1.0, 0.0, 2.0], None)), (12, p, Role::Spring([3.0; 3], Some(q))),
    ]);
    let cuts = job(
        "cut plane 1 2 3 0 0 2\ncut plane 0 0 0 1 0 0 bodies 1-2\ncut cylinder 1 2 3 0 1 0 4\ncut cylinder 0 0 0 0 0 1 5 body 7\ncut along faces 3\ncut around faces 4\n\
         cut corners\ncut corners bodies 4\ncut corners partly\ncut corners partly bodies 4\ncut layers 0 1 2\ncut layers 1 0 0 bodies 5\n\
         cut from edge 3 to edges 5-6\n",
    );
    let bodies = |from: u32, to: u32| Some(Selection { kind: Kind::Body, rule: Rule::Numbers(vec![[from, to]]) });
    let plane = |point: Vector, normal: Vector, selection| Step::Cut { by: Cutter::Plane { point, normal }, selection };
    let cylinder = |point: Vector, axis: Vector, radius: f64, selection| Step::Cut { by: Cutter::Cylinder { point, axis, radius }, selection };
    let steps: Vec<Step> = cuts.steps.into_iter().map(|step| step.1).collect();
    assert_eq!(steps, [
        plane([1.0, 2.0, 3.0], [0.0, 0.0, 2.0], None), plane([0.0; 3], [1.0, 0.0, 0.0], bodies(1, 2)),
        cylinder([1.0, 2.0, 3.0], [0.0, 1.0, 0.0], 4.0, None), cylinder([0.0; 3], [0.0, 0.0, 1.0], 5.0, bodies(7, 7)),
        Step::CutAlong(faces(Rule::Numbers(vec![[3, 3]]))), Step::CutAround(faces(Rule::Numbers(vec![[4, 4]]))), Step::CutCorners { is_partly: false, selection: None }, Step::CutCorners { is_partly: false, selection: bodies(4, 4) },
        Step::CutCorners { is_partly: true, selection: None }, Step::CutCorners { is_partly: true, selection: bodies(4, 4) },
        Step::CutLayers { way: [0.0, 1.0, 2.0], selection: None }, Step::CutLayers { way: [1.0, 0.0, 0.0], selection: bodies(5, 5) },
        Step::CutFrom { sides: [[3, 3], [5, 6]].map(|numbers| Selection { kind: Kind::Edge, rule: Rule::Numbers(vec![numbers]) }) },
    ]);
}

/// What makes shells and beams, each as it is read
fn thin_statements() {
    let all = job(
        "idealise shells\nidealise shells taper 0.3 body 2\nidealise beams bodies 3-4\nidealise beams\nmaterial STEEL\nmaterial ALU faces 1\n\
         shell 5 faces 1\nshell 6 offset -0.5 bodies all\nplane-stress 2 faces 2\nplane-strain 3 faces 3\naxisymmetric faces 4\ntruss 7 edges 5\n\
         beam circle 1 along 0 0 2 edges 1\nbeam pipe 2 0.1 along 1 0 0 offset 3 -4 edges 2\nbeam rectangle 1 2 along 0 1 0 edges 3\n\
         beam box 3 4 0.5 along 0 1 0 edges 4\nbeam i 9 5 6 0.7 0.8 0.4 along 0 1 0 bodies 5\n",
    );
    let some = |kind: Kind, from: u32, to: u32| Selection { kind, rule: Rule::Numbers(vec![[from, to]]) };
    let steps: Vec<Step> = all.steps.into_iter().map(|step| step.1).collect();
    assert_eq!(steps, [
        Step::Shells { taper: None, selection: None }, Step::Shells { taper: Some(0.3), selection: Some(some(Kind::Body, 2, 2)) },
        Step::Beams { selection: Some(some(Kind::Body, 3, 4)) }, Step::Beams { selection: None },
    ]);
    assert_eq!((all.material.as_deref(), &all.materials[..]), (Some("STEEL"), &[(8, String::from("ALU"), some(Kind::Face, 1, 1))][..]));
    let beam = |profile: Profile, direction: Vector, offset: [f64; 2]| Section::Beam { profile, direction, offset };
    let (y, none) = ([0.0, 1.0, 0.0], [0.0; 2]);
    let sections: Vec<(Section, Selection)> = all.sections.into_iter().map(|section| (section.1, section.2)).collect();
    assert_eq!(sections, [
        (Section::Shell { thickness: 5.0, offset: 0.0 }, some(Kind::Face, 1, 1)),
        (Section::Shell { thickness: 6.0, offset: -0.5 }, Selection { kind: Kind::Body, rule: Rule::All }),
        (Section::PlaneStress { thickness: 2.0 }, some(Kind::Face, 2, 2)),
        (Section::PlaneStrain { thickness: 3.0 }, some(Kind::Face, 3, 3)),
        (Section::Axisymmetric, some(Kind::Face, 4, 4)),
        (Section::Truss { area: 7.0 }, some(Kind::Edge, 5, 5)),
        (beam(Profile::Circle { radius: 1.0 }, [0.0, 0.0, 2.0], none), some(Kind::Edge, 1, 1)),
        (beam(Profile::Pipe { radius: 2.0, wall: 0.1 }, [1.0, 0.0, 0.0], [3.0, -4.0]), some(Kind::Edge, 2, 2)),
        (beam(Profile::Rectangle { width: 1.0, height: 2.0 }, y, none), some(Kind::Edge, 3, 3)),
        (beam(Profile::Box { width: 3.0, height: 4.0, wall: 0.5 }, y, none), some(Kind::Edge, 4, 4)),
        (beam(Profile::I { height: 9.0, widths: [5.0, 6.0], flanges: [0.7, 0.8], web: 0.4 }, y, none), some(Kind::Body, 5, 5)),
    ]);
    // Each in the words that made it, up to the direction
    let texts = [
        "shell 5", "shell 6 offset -0.5", "plane-stress 2", "plane-strain 3", "axisymmetric", "truss 7", "beam circle 1", "beam pipe 2 0.1 offset 3 -4",
        "beam rectangle 1 2", "beam box 3 4 0.5", "beam i 9 5 6 0.7 0.8 0.4",
    ];
    assert_eq!(sections.iter().map(|own| words(&own.0)).collect::<Vec<String>>(), texts);
    let shapes = |text: &str| {
        let found = job(&format!("elements {}", text));
        (found.order, found.cells)
    };
    assert_eq!(shapes("tet4 tri3 line2"), (Order::First, Cells::Triangles));
    assert_eq!(shapes("line3 tri6"), (Order::Second, Cells::Triangles));
    assert_eq!(shapes("quad4"), (Order::First, Cells::MostlyQuads));
    assert_eq!(shapes("line2 quad4 only"), (Order::First, Cells::Quads));
    assert_eq!(shapes("quad8 only"), (Order::Second, Cells::Quads));
    assert_eq!(shapes("line3"), (Order::Second, Cells::MostlyQuads));
    let filling = |text: &str| {
        let found = job(&format!("elements {}", text));
        (found.order, found.filling)
    };
    assert_eq!(job("size 1").filling, Filling::Tets);
    assert_eq!(filling("tri6"), (Order::Second, Filling::Tets));
    assert_eq!(filling("hex8"), (Order::First, Filling::Hexes));
    assert_eq!(filling("quad8 hex20"), (Order::Second, Filling::Hexes));
    assert_eq!(filling("wedge15 hex20"), (Order::Second, Filling::HexesAndWedges));
    for text in ["hex8 tet4", "tet4 hex8", "tet4 quad4 hex8", "hex8 wedge6 tet4", "tet4 hex8 wedge6"] {
        assert_eq!(filling(text), (Order::First, Filling::Mostly), "{}", text);
    }
    // For solids, sheets and wires
    for (text, shaped) in [("quad8", [false, true, false]), ("line2 hex8 wedge6", [true, false, true]), ("tet10 tri6 line3", [true; 3])] {
        assert_eq!(job(&format!("elements {}", text)).shaped, shaped, "{}", text);
    }
    assert_eq!(job("size 1").shaped, [true; 3]);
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
        ("elements pyramid5", "not-supported"), ("elements tri3 pyramid5", "not-supported"), ("elements tri3 wedge6", "bad-job"),
        ("elements tet10 wedge15", "bad-job"), ("elements hex8 wedge15", "bad-job"), ("elements hex8 tet10", "bad-job"), ("elements tet4 hex20", "bad-job"),
        ("elements hex20 tet10", "not-supported"), ("elements tet10 hex20", "not-supported"), ("elements hex8 tet4 tet4", "bad-job"), ("elements hex20 only", "bad-job"),
        ("limit 0", "bad-job"), ("limit 1.5", "bad-job"),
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
        ("remove-hole 5", "bad-job"), ("Size 5", "bad-job"), ("overlap", "bad-job"), ("overlap bodies 1", "bad-job"), ("overlap cut faces 1", "bad-job"),
        ("overlap cut bodies 1 by faces 1", "bad-job"), ("overlap cut bodies 1 by", "bad-job"), ("overlap unite bodies 1 by body 2", "bad-job"),
        ("overlap keep bodies 1 by body 2", "bad-job"), ("overlap keep within", "bad-job"), ("merge-faces 1 by 2", "bad-job"), ("group A faces 1 by 2", "bad-job"),
        ("elements", "bad-job"), ("elements tri3 quad4", "bad-job"), ("elements tet10 tri3", "bad-job"), ("elements tri3 only", "bad-job"),
        ("elements quad4 only line2", "bad-job"), ("elements quad4\nelements tri3", "bad-job"),
        ("idealise", "bad-job"), ("idealise pipes", "bad-job"), ("idealise shells faces all", "bad-job"), ("idealise shells taper", "bad-job"),
        ("idealise shells taper 0", "bad-job"), ("idealise beams taper 0.1", "bad-job"), ("idealise beams edges 1", "bad-job"),
        ("shell 5", "bad-job"), ("shell faces all", "bad-job"), ("shell 0 faces all", "bad-job"), ("shell 5 edges all", "bad-job"),
        ("shell 5 offset faces all", "bad-job"), ("plane-stress faces 1", "bad-job"), ("plane-strain -1 faces 1", "bad-job"),
        ("axisymmetric 1 faces 1", "bad-job"), ("truss 5 faces 1", "bad-job"), ("truss edges 1", "bad-job"), ("beam", "bad-job"),
        ("beam tube 1 1 along 0 0 1 edges 1", "bad-job"), ("beam circle 1 edges 1", "bad-job"), ("beam circle 1 along 0 0 edges 1", "bad-job"),
        ("beam circle 1 along 0 0 0 edges 1", "bad-job"), ("beam circle 1 along 0 0 1 faces 1", "bad-job"),
        ("beam circle 1 along 0 0 1 offset 1 edges 1", "bad-job"), ("beam pipe 1 1.5 along 0 0 1 edges 1", "bad-job"),
        ("beam box 1 2 0.5 along 0 0 1 edges 1", "bad-job"), ("beam i 1 1 1 0.5 0.5 0.1 along 0 0 1 edges 1", "bad-job"),
        ("beam i 5 1 1 0.5 0.5 1.1 along 0 0 1 edges 1", "bad-job"), ("material", "bad-job"), ("material 1st", "bad-name"),
        ("cut", "bad-job"), ("cut cone 0 0 0 0 0 1 1", "bad-job"), ("cut plane 0 0 0", "bad-job"), ("cut plane 0 0 0 0 0 0", "bad-job"),
        ("cut plane 0 0 0 0 0 1 faces 1", "bad-job"), ("cut cylinder 0 0 0 0 0 1", "bad-job"), ("cut cylinder 0 0 0 0 0 1 0", "bad-job"),
        ("cut along", "bad-job"), ("cut along edges 1", "bad-job"), ("cut around", "bad-job"), ("cut around bodies 1", "bad-job"), ("cut corners faces 1", "bad-job"), ("cut corners 1", "bad-job"), ("cut layers", "bad-job"), ("cut layers 0 0", "bad-job"),
        ("cut layers 0 0 0", "bad-job"), ("cut layers 0 0 1 faces 1", "bad-job"),
        ("cut from", "bad-job"), ("cut from edges 1", "bad-job"), ("cut from edges 1 to", "bad-job"), ("cut from edges 1 to faces 2", "bad-job"), ("cut from faces 1 to edges 2", "bad-job"),
        ("share 0.1", "bad-job"), ("share faces 1", "bad-job"), ("share within bodies 1", "bad-job"), ("share within 0", "bad-job"),
        ("tie", "bad-job"), ("tie bodies 0", "bad-job"), ("tie bodies 0 bodies 1", "bad-job"), ("tie bodies 0 to", "bad-job"),
        ("tie edges 0 to faces 1", "bad-job"), ("tie faces 0 to vertices 1", "bad-job"), ("tie bodies 0 to bodies 1 2 x", "bad-job"),
        ("elements hex8 bodies", "bad-job"), ("elements quad4 bodies 1", "bad-job"), ("elements hex8 quad4 bodies 1", "bad-job"),
        ("elements tet4\nelements hex20 bodies 1", "bad-job"), ("elements hex8 bodies 1\nelements tet10", "bad-job"), ("elements hex8 faces 1", "bad-job"),
        ("auto within", "bad-job"), ("auto within 0", "bad-job"), ("auto faces 1", "bad-job"), ("auto shells", "bad-job"), ("elements auto bodies 1", "bad-job"),
        ("elements auto tet10", "bad-job"), ("elements auto second-order", "bad-job"), ("elements auto first-order\nelements hex20 bodies 1", "bad-job"),
        ("elements auto\nelements tet10", "bad-job"),
        ("unite within", "bad-job"), ("unite faces 1", "bad-job"), ("unite bodies 1 to bodies 2", "bad-job"),
        ("link within", "bad-job"), ("link within 0", "bad-job"), ("link bodies 1", "bad-job"), ("link bodies 1 bodies 2", "bad-job"),
        ("link faces 1 to bodies 2", "bad-job"), ("link edges 1 to edges 2", "bad-job"), ("link vertices 1 to vertices 2", "bad-job"), ("link 1", "bad-job"),
        ("point", "bad-job"), ("point 1st 0 0 0", "bad-name"), ("point A 0 0", "bad-job"), ("point A 0 0 0 0", "bad-job"), ("point A 0 0 0\npoint a 1 1 1", "bad-name"),
        ("couple", "bad-job"), ("couple A to faces 1", "bad-job"), ("couple rigid A faces 1", "bad-job"), ("couple rigid A to bodies 1", "bad-job"), ("couple stiff A to faces 1", "bad-job"),
        ("mass A", "bad-job"), ("mass 0 A", "bad-job"), ("mass 5", "bad-job"), ("mass 5 A to B", "bad-job"),
        ("spring 1 1 A", "bad-job"), ("spring 0 0 0 A", "bad-job"), ("spring 1 -1 0 A", "bad-job"), ("spring 1 1 1", "bad-job"), ("spring 1 1 1 A B", "bad-job"), ("spring 1 1 1 A to", "bad-job"),
        ("material A vertices 1", "bad-job"), ("material A\nmaterial B", "bad-job"), ("material A faces", "bad-job"),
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
    let two = read(&format!("{}group Load faces 1\npoint load 0 0 0", start)).unwrap_err();
    assert!(two.reason.0 == "bad-name" && two.subject == Subject::Line(4), "{}", two);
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

/// A vertex beside its edges is refused, until `sew` says that as much may pass. Then the report says how much it is.
fn loose_vertices() {
    let mut step = Sample::new(0, false);
    let solid = plate(&mut step, SIZE, &HOLES);
    let at = step.entities.iter().position(|text| text.starts_with("VERTEX_POINT")).unwrap();
    let point = step.point([0.03, -0.04, 0.0]);
    step.entities[at] = format!("VERTEX_POINT('',#{})", point);
    let context = step.metric();
    step.representation(&[solid], context);
    let text = step.text().into_bytes();
    for lines in ["size 5", "sew 0.02\nsize 5", "sew 0.02\nsew 0.01"] {
        let fault = prepare(&job(lines), &text).err().unwrap_or_else(|| panic!("{} lets a vertex pass that is 0.05 off its edge", lines));
        assert!(fault.reason.0 == "edge-off-curve" && fault.detail.contains("`sew`"), "{}: {}", lines, fault);
    }
    for lines in ["sew 0.06\nsize 5", "sew 0.01\nsew 0.06\nsize 5"] {
        let loaded = prepare(&job(lines), &text).unwrap_or_else(|fault| panic!("{}: {}", lines, fault));
        let said = job::summary(&loaded);
        assert!(said.contains("vertices are up to 5.0e-2 mm away from their edges"), "{}: {}", lines, said);
        assert!(job::mesh(&job(lines), &loaded).is_ok(), "{} gives no mesh", lines);
    }
    assert!(!job::summary(&prepared("size 5")).contains("away from their edges"));
}

/// Two flat faces that share the edge from (0, 0, 0) to (0, 30, 0): one leads along x, and the other one up. If `is_turned`, they don't agree on
/// which side is the front.
fn corner(is_turned: bool) -> Vec<u8> {
    let mut step = Sample::new(0, false);
    let points = [[0.0; 3], [0.0, 30.0, 0.0], [40.0, 30.0, 0.0], [40.0, 0.0, 0.0], [0.0, 30.0, 20.0], [0.0, 0.0, 20.0]];
    let ends = points.map(|point| step.vertex(point));
    let mut lines = Vec::new();
    for (a, b) in [(0, 1), (1, 2), (2, 3), (3, 0), (1, 4), (4, 5), (5, 0)] {
        lines.push(step.line([ends[a], ends[b]], [points[a], points[b]]));
    }
    // Clockwise from above, and so counterclockwise from below
    let flat = step.ring(&[0, 1, 2, 3].map(|line| (lines[line], true)));
    let one = step.flat(&[flat], [0.0; 3], [0.0, 0.0, -1.0], [1.0, 0.0, 0.0]);
    let along = [(lines[0], true), (lines[4], true), (lines[5], true), (lines[6], true)];
    let two = if is_turned {
        let ring = step.ring(&along);
        step.flat(&[ring], [0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0])
    } else {
        let ring = step.ring(&[3, 2, 1, 0].map(|k: usize| (along[k].0, false)));
        step.flat(&[ring], [0.0; 3], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0])
    };
    for (face, name) in [(one, "low"), (two, "upright")] {
        step.name(face, name);
    }
    let shell = step.shell(&[one, two], "OPEN_SHELL");
    let sheet = step.add(format!("SHELL_BASED_SURFACE_MODEL('',(#{}))", shell));
    let context = step.metric();
    step.representation(&[sheet], context);
    step.text().into_bytes()
}

/// Sheets and members from a job file, with sections that it gives and that it finds
fn thin_meshes() -> usize {
    let mut elements = 0;
    let mut made = |lines: &str, text: &[u8]| {
        let job = job(lines);
        let ready = prepare(&job, text).unwrap_or_else(|fault| panic!("{}: {}", lines, fault));
        let checked = job::mesh(&job, &ready).unwrap_or_else(|trouble| panic!("{}: {}", lines, trouble));
        elements += checked.made.mesh.element_count();
        checked.made.mesh
    };
    let refused = |lines: &str, text: &[u8]| match prepare(&job(lines), text) {
        Err(fault) => fault,
        Ok(ready) => match job::mesh(&job(lines), &ready) {
            Err(Trouble::Fault(fault)) => fault,
            Err(trouble) => panic!("{}: {}", lines, trouble),
            Ok(_) => panic!("{} was meshed", lines),
        },
    };
    let sections = |mesh: &Mesh| -> Vec<(Entity, Section, String)> {
        let own = |region: &Region| (region.entity, mesh.sections[region.section as usize].clone(), mesh.materials[region.material as usize].clone());
        mesh.regions.iter().map(own).collect()
    };
    let shell = |thickness: f64, offset: f64| Section::Shell { thickness, offset };

    // Sections from the job. The last one that names a face counts.
    let text = corner(false);
    let mesh = made("size 5\nshell 2 bodies all\nshell 3 offset 0.5 faces named upright\nmaterial STEEL\nmaterial ALU faces named low\nelements quad4 only", &text);
    let ready = prepare(&job(""), &text).unwrap();
    let face = |name: &str| ready.model().topology().faces.ids().find(|&face| ready.model().topology().faces[face].name == name).unwrap().number();
    let mut wanted = [
        (Entity::Face(face("low")), shell(2.0, 0.0), String::from("ALU")), (Entity::Face(face("upright")), shell(3.0, 0.5), String::from("STEEL")),
    ];
    wanted.sort_by_key(|own| if let Entity::Face(face) = own.0 { face } else { 0 });
    let mut found = sections(&mesh);
    found.sort_by_key(|own| if let Entity::Face(face) = own.0 { face } else { 0 });
    assert_eq!(found, wanted);
    assert!(mesh.blocks().iter().all(|block| block.shape() == Shape::Quad4));
    assert_eq!(refused("size 5\nshell 2 faces named low", &text).reason.0, "no-section");
    assert_eq!(refused("size 5", &text).reason.0, "no-section");
    assert_eq!(refused("size 5\nshell 2 bodies all\ntruss 1 bodies all", &text).reason, fault::BAD_REQUEST, "a sheet has no edges for bars");
    assert_eq!(refused("size 5\nshell 2 bodies all\ntruss 1 edges 0", &text).reason, fault::BAD_REQUEST);
    assert_eq!(refused("idealise shells", &text).reason, NOTHING_SELECTED, "there is no solid");

    // Faces that don't agree are refused until they are sewn, which turns one of them.
    let turned = corner(true);
    let fault = refused("size 5\nshell 2 bodies all", &turned);
    assert_eq!(fault.reason, geom_api::NORMALS_DISAGREE, "{}", fault);
    made("sew 0.001\nsize 5\nshell 2 bodies all", &turned);

    // A solid has no faces for shells.
    let solid = sample(0).1;
    assert_eq!(refused("size 5\nshell 2 faces 0", &solid).reason, fault::BAD_REQUEST);
    assert_eq!(refused("size 5\nshell 2 bodies all", &solid).reason, fault::BAD_REQUEST);
    assert_eq!(refused("size 5\nmaterial STEEL faces 0", &solid).reason, fault::BAD_REQUEST);
    assert_eq!(refused("size 5\nmaterial STEEL edges 0", &solid).reason, fault::BAD_REQUEST);

    // A plate of 400 by 300 by 10 becomes a sheet, and one of 400 by 10 by 20 a member.
    let plate_of = |size: Vector, holes: &[([f64; 2], f64)]| {
        let mut step = Sample::new(0, false);
        let solid = plate(&mut step, size, holes);
        let context = step.metric();
        step.representation(&[solid], context);
        step.text().into_bytes()
    };
    let thin = plate_of([400.0, 300.0, 10.0], &[([100.0, 100.0], 30.0)]);
    // The report names the sections that the mesh will have, whether a step found them or a line gave them.
    let shown = |lines: &str, text: &[u8]| job::sections(&job(lines), &prepare(&job(lines), text).unwrap()).unwrap();
    assert_eq!(shown("idealise shells", &thin), ["section shell 10: 1 faces, area 1.171726e5 mm^2, material MATERIAL"]);
    assert_eq!(shown("idealise shells\nshell 12 faces all\nmaterial STEEL", &thin), ["section shell 12: 1 faces, area 1.171726e5 mm^2, material STEEL"]);
    let mesh = made("group TOP faces named above\ngroup LOW faces named below\ngroup END faces named \"side 3\"\nidealise shells\nsize 25\nmaterial STEEL", &thin);
    let found = sections(&mesh);
    assert!(found.len() == 1 && found[0].2 == "STEEL" && matches!(found[0].1, Section::Shell { thickness, offset } if (thickness - 10.0).abs() < 1e-9 && offset.abs() < 1e-9), "{:?}", found);
    let group = |name: &str| mesh.groups.iter().find(|group| group.name == name).unwrap().members.clone();
    let mut sides = [group("TOP"), group("LOW")].concat();
    sides.sort_by_key(|side| matches!(side, Entity::Back(_)));
    assert_eq!(sides, [Entity::Face(0), Entity::Back(0)]);
    assert!(matches!(group("END")[..], [Entity::Edge(_)]), "{:?}", group("END"));
    let mesh = made("idealise shells\nshell 12 faces all\nsize 25\nelements tri3", &thin);
    assert_eq!(sections(&mesh)[0].1, shell(12.0, 0.0), "the job knows better");
    assert_eq!(refused("idealise shells\nidealise shells\nsize 25", &thin).reason, NOTHING_SELECTED);
    // A plan tells how to get by with fewer elements, but only what works.
    let hints = |lines: &str, text: &[u8]| {
        let (job, ready) = (job(lines), prepare(&job(lines), text).unwrap());
        job::hints(&job, &ready, &pipeline::plan(ready.model(), &job::request(&job, &ready).unwrap()).unwrap())
    };
    let hint = hints("size 25", &thin).pop().expect("a hint");
    let count: f64 = hint.split_whitespace().find_map(|word| word.parse().ok()).expect("a number");
    assert!(hint.contains("`idealise shells`") && count > 0.4 * mesh.element_count() as f64 && count < 2.5 * mesh.element_count() as f64, "{}", hint);
    let hint = hints("size 25", &plate_of([400.0, 10.0, 11.0], &[]));
    assert!(hint.iter().any(|hint| hint.contains("`idealise beams`, all solids would have about 16 ")), "{:?}", hint);
    let hint = hints("size 25", &plate_of([400.0, 10.0, 10.0], &[]));
    assert!(hint.len() == 1 && hint[0].contains("`idealise beams`"), "{:?}", hint);
    for size in [[100.0; 3], [100.0, 100.0, 12.0]] {
        assert!(hints("size 25", &plate_of(size, &[])).is_empty(), "{:?} is not thin", size);
    }
    assert!(hints("idealise shells\nsize 25\nelements quad4", &thin).is_empty());
    assert!(hints("idealise shells\nsize 25\nelements tri3", &thin)[0].contains("too stiff"));
    assert_eq!(refused("idealise shells\nremove-holes 70\nsize 25", &thin).reason, NOT_SUPPORTED);
    assert_eq!(refused("idealise beams\nsize 25", &thin).reason, idealise::NOT_A_MEMBER);

    let long = plate_of([400.0, 10.0, 20.0], &[]);
    let ready = prepare(&job("idealise beams"), &long).unwrap();
    assert_eq!(shown("idealise beams", &long), ["section beam rectangle 10 20: 1 edges, length 4.000000e2 mm, material MATERIAL"]);
    let shown = job::describe(&ready, Kind::Edge, 0);
    assert!(shown.contains("line, length 4.000000e2 mm, beam rectangle 10 20 along 0.000000 ") && shown.contains("1.000000 0.000000, at 200.0"), "{}", shown);
    // One end of a plate is thinner than the other one.
    let wedge = |low: f64| {
        let mut step = Sample::new(0, false);
        let corners = |x: f64, high: f64| [[x, 0.0, 0.0], [x, 200.0, 0.0], [x, 200.0, high], [x, 0.0, high]];
        let points = [corners(0.0, 10.0), corners(300.0, low)];
        let ends = points.map(|own| own.map(|at| step.vertex(at)));
        let rims = [0, 1].map(|k: usize| [0, 1, 2, 3].map(|i: usize| step.line([ends[k][i], ends[k][(i + 1) % 4]], [points[k][i], points[k][(i + 1) % 4]])));
        let posts = [0, 1, 2, 3].map(|i: usize| step.line([ends[0][i], ends[1][i]], [points[0][i], points[1][i]]));
        let rings = [step.ring(&[3, 2, 1, 0].map(|i: usize| (rims[0][i], false))), step.ring(&rims[1].map(|line| (line, true)))];
        let (along, across) = ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
        let mut faces = vec![step.flat(&rings[..1], points[0][0], [-1.0, 0.0, 0.0], across), step.flat(&rings[1..], points[1][0], along, across)];
        let normals = [[0.0, 0.0, -1.0], [0.0, 1.0, 0.0], [10.0 - low, 0.0, 300.0], [0.0, -1.0, 0.0]];
        for i in 0..4 {
            let j = (i + 1) % 4;
            let ring = step.ring(&[(rims[0][i], true), (posts[j], true), (rims[1][i], false), (posts[i], false)]);
            let way = geom_api::vector::sub(points[1][i], points[0][i]);
            faces.push(step.flat(&[ring], points[0][i], geom_api::vector::unit(normals[i]).unwrap(), way));
        }
        let solid = step.solid(&faces, "wedge");
        let context = step.metric();
        step.representation(&[solid], context);
        step.text().into_bytes()
    };
    assert_eq!(refused("idealise shells\nsize 25", &wedge(8.0)).reason, idealise::TAPERED);
    made("idealise shells taper 0.3\nsize 25", &wedge(8.0));
    assert_eq!(refused("idealise shells taper 0.01\nsize 25", &wedge(9.8)).reason, idealise::TAPERED);
    let mesh = made("group FOOT faces named \"side 3\"\nidealise beams\nsize 25\nelements line2", &long);
    let found = sections(&mesh);
    let Section::Beam { profile, direction, offset } = &found[0].1 else { panic!("{:?}", found) };
    let is_same = profile.name() == "rectangle" && profile.sizes().iter().zip([10.0, 20.0]).all(|(a, b)| (a - b).abs() < 1e-9);
    assert!(found.len() == 1 && is_same && (direction[1].abs() - 1.0).abs() < 1e-9 && *offset == [0.0; 2], "{:?}", found);
    let [Entity::Vertex(foot)] = mesh.groups[0].members[..] else { panic!("{:?}", mesh.groups[0].members) };
    let node = mesh.corners.iter().find(|corner| corner.vertex == foot).unwrap().node;
    assert!(distance(mesh.position(node), [0.0, 5.0, 10.0]) < 1e-6);
    let mesh = made("idealise beams\nbeam pipe 5 1 along 0 1 0 bodies all\nsize 25", &long);
    assert!(matches!(sections(&mesh)[0].1, Section::Beam { profile: Profile::Pipe { .. }, .. }));
    assert_eq!(refused("idealise shells\nsize 25", &plate_of([400.0, 10.0, 10.0], &[])).reason.0, "not-thin");

    // Elements around an axis and others can't be in one mesh.
    let both = "size 5\naxisymmetric faces named low\nplane-stress 1 faces named upright";
    let fault = refused(both, &text);
    assert!(fault.reason == pipeline::WRONG_SECTION && fault.place.is_some(), "{}", fault);
    elements
}

fn meshes() -> usize {
    let mut elements = 0;
    let base = "group FIX faces named \"side 3\"\ngroup HOLE faces named \"hole 1\"\ngroup CORNER vertices at 40 30 10\ngroup RIM edges in group HOLE\n\
                group PART bodies all\nsize 6\nsize 1 edges in group HOLE\nsize 0.5 vertices in group CORNER\n";
    for (unit, scale) in [("mm", 1.0), ("cm", 0.1), ("in", 1.0 / 25.4)] {
        for (shape, order) in [("tet4", Order::First), ("tet10", Order::Second), ("hex8 wedge6", Order::First), ("hex20", Order::Second)] {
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
            assert!(job::vtk(&checked.made.mesh).contains("SCALARS CORNER int 1"));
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

/// Cuts by each statement: the pieces keep the volume and the groups, share their new faces, and are swept. Then what is offered where they can't be.
fn cuts() -> usize {
    let mut elements = 0;
    let full = 40.0 * 30.0 * 10.0 - PI * 34.0 * 10.0;
    // The last but one does nothing, since a plate with holes can be swept as it is.
    let cases = [
        ("cut plane 20 0 0 1 0 0", 2), ("cut plane 0 0 5 0 0 1 bodies 0", 2), ("cut cylinder 28 15 0 0 0 1 8", 2), ("cut corners", 1),
        ("cut plane 20 0 0 1 0 0\ncut plane 0 0 5 0 0 1", 4),
    ];
    for (lines, pieces) in cases {
        for shape in ["hex8", "hex20", "hex8 wedge6"] {
            let text = format!("group FOOT faces named below\n{}\nsize 4\nelements {}", lines, shape);
            let ready = prepared(&text);
            let bodies = &ready.model().topology().bodies;
            let volume: f64 = bodies.ids().map(|body| ready.model().volume(body).value).sum();
            is_close(lines, volume, full);
            assert_eq!(bodies.len(), pieces, "{}", lines);
            let foot: f64 = ready.work.groups()[0].members.iter().map(|member| {
                let Subject::Face(face) = member else { panic!("a group of faces has {}", member) };
                ready.model().area(arena::Id::new(*face as usize)).value
            }).sum();
            is_close("the group's area", foot, full / 10.0);
            let checked = job::mesh(&job(&text), &ready).unwrap_or_else(|trouble| panic!("{}: {}", lines, trouble));
            assert!(checked.accepted.solid.unwrap().pieces == 1, "{}: the pieces hang together by their nodes", lines);
            elements += checked.made.mesh.element_count();
        }
    }
    let fault = |lines: &str| prepare(&job(lines), &sample(0).1).err().unwrap_or_else(|| panic!("{} was done", lines));
    let nothing = fault("cut plane 50 0 0 1 0 0");
    assert!(nothing.reason == partition::NOTHING_TO_CUT && nothing.detail.starts_with("line 3 of the job: "), "{}", nothing);
    // A plate with holes through it is one layer already.
    let one = fault("cut layers 0 0 1");
    assert!(one.reason == partition::NOTHING_TO_CUT && one.detail.contains("square to the direction"), "{}", one);

    // The pieces of a tee can be swept, and those of half a ball can't.
    let offered = |file: &str, lines: &str| {
        let text = std::fs::read(&format!("tests/corpus/parts/{}.step", file)).expect("the tests run in the repository");
        job::offers(&job(lines), &text)
    };
    let tee = offered("combined/tee_equal", "size 1/12\nelements hex20");
    assert!(tee.len() == 2 && tee[0].contains("`cut corners`") && tee[0].contains("2 pieces") && tee[1].contains("`elements tet10`"), "{:?}", tee);
    let half = offered("turned/ball_half", "size 1/10\ncut corners\nelements hex8");
    assert!(half.len() == 2 && half[0].contains("`elements hex8 tet4`") && half[1].contains("`elements tet4`"), "{:?}", half);
    // Rows need no cuts, and second order has none.
    let half = offered("turned/ball_half", "size 1/10\nelements hex8 tet4");
    assert!(half.len() == 1 && half[0].contains("`elements tet4`"), "{:?}", half);
    let half = offered("turned/ball_half", "size 1/10\ncut corners\nelements hex20");
    assert!(half.len() == 1 && half[0].contains("`elements tet10`"), "{:?}", half);
    assert!(offered("turned/ball_half", "size 1/10").is_empty(), "nothing is offered for tetrahedra");
    // What is offered works, and the checker says how much of it is what.
    for (file, is_swept) in [("turned/ball_half", false), ("combined/tee_equal", false), ("prisms/star", true)] {
        let text = std::fs::read(&format!("tests/corpus/parts/{}.step", file)).expect("the tests run in the repository");
        let job = job("size 1/12\nelements hex8 tet4");
        let checked = prepare(&job, &text).map_err(Trouble::Fault).and_then(|ready| job::mesh(&job, &ready)).unwrap_or_else(|trouble| panic!("{}: {}", file, trouble));
        let shapes = checked.accepted.solid.as_ref().unwrap().shapes;
        assert!(shapes[3].0 > 0 && (shapes[0].0 == 0) == is_swept, "{}: {:?}", file, shapes);
        let said = checked.accepted.to_string();
        assert!(said.contains(&format!("by volume: hexahedra {} (", shapes[3].0)), "{}", said);
        elements += checked.made.mesh.element_count();
    }
    elements
}

/// Bodies that touch, from the file to the mesh: without a word they are refused, and with one they are one part.
fn joints() -> usize {
    let text = |file: &str| std::fs::read(&format!("tests/corpus/parts/assemblies/{}.step", file)).expect("the tests run in the repository");
    let meshed = |file: &str, lines: &str| {
        let job = job(&format!("size 1/12\n{}", lines));
        prepare(&job, &text(file)).map_err(Trouble::Fault).and_then(|ready| job::mesh(&job, &ready))
    };
    let accepted = |file: &str, lines: &str| meshed(file, lines).unwrap_or_else(|trouble| panic!("{}, {}: {}", file, lines, trouble));
    let refused = |file: &str, lines: &str| match meshed(file, lines) {
        Err(Trouble::Fault(fault)) => fault,
        Err(trouble) => panic!("{}, {}: {}", file, lines, trouble),
        Ok(_) => panic!("{}, {} was meshed", file, lines),
    };
    let count = |mesh: &Mesh, shape: Shape| mesh.blocks().iter().filter(|block| block.shape() == shape).map(|block| block.len()).sum::<usize>();
    let mut elements = 0;
    // The volumes are those of the shapes that the corpus states. Where a small block stands on a larger one, one end of the larger has two faces and the other has one: the outline is
    // carried through it.
    for (file, volume) in [("pin_in_hole", 24000.0), ("touch_part_of_face", 9000.0)] {
        for lines in ["elements tet4", "elements hex8"] {
            let fault = refused(file, lines);
            assert!(fault.reason == assembly::TOUCHING_BODIES && fault.place.is_some(), "{}, {}: {}", file, lines, fault);
        }
        for (lines, ties) in [
            ("share\nelements tet10", 0), ("share bodies all\nelements hex20 wedge15", 0), ("share within 0.001\nelements hex8 wedge6 bodies 1\nelements tet4", 0),
            ("tie bodies 0 to bodies 1\nelements tet10", 1), ("tie bodies 1 to bodies 0\nelements hex20 wedge15 body 1\nelements tet10", 1),
        ] {
            let found = accepted(file, lines);
            let mesh = &found.made.mesh;
            assert!(mesh.ties.len() == ties && found.accepted.parts == 1, "{}, {}: {} ties, {} parts", file, lines, mesh.ties.len(), found.accepted.parts);
            let sum: f64 = found.accepted.measures.iter().take(2).map(|measure| measure.of_geometry).sum();
            is_close(lines, sum, volume);
            let is_mixed = lines.contains("bodies 1\nelements") || lines.contains("body 1\nelements");
            let solid = |shapes: [Shape; 3]| shapes.iter().map(|&shape| count(mesh, shape)).sum::<usize>();
            let (tets, swept) = (solid([Shape::Tet4, Shape::Tet10, Shape::Pyramid5]), solid([Shape::Hex8, Shape::Hex20, Shape::Wedge6]) + count(mesh, Shape::Wedge15));
            assert_eq!([tets > 0, swept > 0], [is_mixed || !lines.contains("hex"), lines.contains("hex")], "{}, {}", file, lines);
            // One made by a job is written as it is by all.
            for solver in [Solver::Abaqus, Solver::CalculiX] {
                let input = found.abaqus(solver).unwrap_or_else(|trouble| panic!("{}, {}: {}", file, lines, trouble));
                assert_eq!(input.matches("*TIE,").count(), ties);
            }
            elements += mesh.element_count();
        }
    }
    let fault = refused("touch_whole_face", "share\nelements tet10\nelements hex20 bodies 1");
    assert!(fault.reason == NOT_SUPPORTED && fault.detail.contains("`tie`"), "{}", fault);
    let fault = refused("touch_whole_face", "tie faces 0 to faces 1\nelements tet4");
    assert!(fault.reason == assembly::NOTHING_TOUCHES && fault.detail.starts_with("line 4 of the job: "), "{}", fault);
    let fault = refused("touch_whole_face", "share bodies 0\nelements tet4");
    assert!(fault.reason == assembly::NOTHING_TOUCHES && fault.detail.starts_with("line 4 of the job: "), "{}", fault);
    let fault = refused("two_boxes", "share\nelements tet4");
    assert!(fault.reason == assembly::NOTHING_TOUCHES, "{}", fault);
    let fault = refused("touch_whole_face", "share\nelements tet4\nelements hex8 bodies 5");
    assert!(fault.reason == NOTHING_SELECTED && fault.detail.starts_with("line 6 of the job: "), "{}", fault);
    elements
}

/// Bodies in the same place, from the file to the mesh. All volumes are by hand.
fn overlaps() -> usize {
    let text = |file: &str| std::fs::read(&format!("tests/corpus/parts/assemblies/{}.step", file)).expect("the tests run in the repository");
    let meshed = |file: &str, lines: &str| {
        let job = job(&format!("size 1/12\n{}", lines));
        prepare(&job, &text(file)).map_err(Trouble::Fault).and_then(|ready| job::mesh(&job, &ready))
    };
    let accepted = |file: &str, lines: &str| meshed(file, lines).unwrap_or_else(|trouble| panic!("{}, {}: {}", file, lines, trouble));
    let mut elements = 0;
    // Two balls of radius 10 whose centres are the root of 145 apart
    let apart = 145f64.sqrt();
    let lens = PI * (40.0 + apart) * (20.0 - apart) * (20.0 - apart) / 12.0;
    let ball = 4000.0 / 3.0 * PI;
    for (file, whole, common, close) in [("overlap", 16000.0, 2250.0, 0.01), ("overlap_little", 16000.0, 4.5, 0.01), ("inside", 8125.0, 125.0, 0.01), ("twice", 16000.0, 8000.0, 0.01), ("overlap_balls", 2.0 * ball, lens, 0.04)] {
        for shape in ["tet4", "tet10"] {
            let fault = match meshed(file, &format!("elements {}", shape)) {
                Err(Trouble::Fault(fault)) => fault,
                Err(trouble) => panic!("{}: {}", file, trouble),
                Ok(_) => panic!("{} was meshed without a word", file),
            };
            assert!(fault.reason == assembly::BODIES_OVERLAP && fault.detail.contains("`overlap keep`"), "{}: {}", file, fault);
            let kept = accepted(file, &format!("overlap keep\nelements {}", shape));
            assert!(kept.accepted.overlaps == 1 && kept.accepted.parts == 2 && kept.made.overlaps.len() == 1, "{}: {:?}", file, kept.made.overlaps);
            let sum: f64 = kept.accepted.measures.iter().filter(|measure| measure.kind == meshcheck::Kind::Body).map(|measure| measure.of_geometry).sum();
            is_close(file, sum, whole);
            let much = kept.made.overlaps[0].volume;
            assert!((much / common - 1.0).abs() < if shape == "tet4" { 3.0 * close } else { close }, "{}: {} and not {}", file, much, common);
            // Written and read again, the pair is still there.
            assert!(io::native(&kept.made.mesh).contains("\noverlaps 1\n0 1\n"), "{}", file);
            elements += kept.made.mesh.element_count();
        }
        // One of them loses the common part. Of two that are alike nothing is left of the later one, and a box within another leaves a hollow that is filled.
        for (how, parts) in [("cut", 1), ("unite", 1)] {
            if file == "overlap_little" {
                continue;
            }
            let cut = accepted(file, &format!("overlap {}\nelements tet10", how));
            let sum: f64 = cut.accepted.measures.iter().filter(|measure| measure.kind == meshcheck::Kind::Body).map(|measure| measure.of_geometry).sum();
            is_close(how, sum, whole - common);
            assert!(cut.accepted.overlaps == 0 && cut.accepted.parts == parts, "{} of {}: {} parts", how, file, cut.accepted.parts);
            elements += cut.made.mesh.element_count();
        }
    }
    // Bodies that touch need a word on that as ever, also beside others that overlap.
    let fault = meshed("touch_whole_face", "overlap keep\nelements tet4").err().expect("they touch");
    assert!(fault.to_string().contains("touching-bodies"), "{}", fault);
    let both = accepted("touch_whole_face", "overlap keep\nshare\nelements tet4");
    assert!(both.accepted.overlaps == 0 && both.accepted.parts == 1);
    for file in ["touch_whole_face", "touch_part_of_face", "touch_edge", "touch_corner", "touch_ball", "pin_in_hole", "touch_shifted"] {
        let apart = accepted(file, "overlap keep touching\nelements tet10");
        assert!(apart.accepted.overlaps == 1 && apart.accepted.parts == 2 && apart.made.overlaps[0].volume < 20.0, "{}: {:?}", file, apart.made.overlaps);
        elements += apart.made.mesh.element_count();
    }
    // Later steps know the pairs, also by the pieces of a body that is cut afterwards.
    let parted = accepted("../overlaps/flush", "overlap keep\ncut plane 15 0 0  1 0 0 body 1\nelements tet4");
    let pairs: Vec<[u32; 2]> = parted.made.overlaps.iter().map(|own| own.bodies).collect();
    assert!(pairs == [[0, 1], [0, 2]] && parted.accepted.parts == 2, "{:?} {}", pairs, parted.accepted.parts);
    elements += parted.made.mesh.element_count();
    let fault = meshed("two_boxes", "overlap cut\nelements tet4").err().expect("they are apart");
    assert!(fault.to_string().contains("nothing-overlaps"), "{}", fault);
    elements
}

/// A hole that touches the edge of its plate: smaller elements don't help, so the reason has to be another one than their number.
fn touching_edges() {
    let text = std::fs::read("tests/corpus/parts/broken/hole_touches_edge.step").expect("the tests run in the repository");
    let job = job("size 1/10\nelements tet4");
    let Err(Trouble::Fault(fault)) = prepare(&job, &text).map_err(Trouble::Fault).and_then(|ready| job::mesh(&job, &ready)) else { panic!("it was meshed") };
    assert_eq!(fault.reason.0, "loops-cross", "{}", fault);
    // The plate goes from x = 0 to 60, and the hole's middle is at (55, 20).
    let at = fault.place.expect("a place");
    assert!((at[0] - 60.0).abs() < 1e-3 && (at[1] - 20.0).abs() < 1e-2, "{:?}", at);
}

/// Shells, beams and points that hold something. The files are cases of the corpus, which says how large everything is.
fn links() -> usize {
    let text = |file: &str| std::fs::read(&format!("tests/corpus/parts/joined/{}.step", file)).expect("the tests run in the repository");
    let meshed = |file: &str, lines: &str| {
        let job = job(&format!("size 1/12\n{}", lines));
        prepare(&job, &text(file)).map_err(Trouble::Fault).and_then(|ready| job::mesh(&job, &ready).map(|made| (made, job::joints(&job, &ready).expect("the job is done"))))
    };
    let accepted = |file: &str, lines: &str| meshed(file, lines).unwrap_or_else(|trouble| panic!("{}, {}: {}", file, lines, trouble));
    let mut refuse = |file: &str, lines: &str, reason: &str, line: Option<u32>| {
        match meshed(file, lines) {
            Err(Trouble::Fault(fault)) => {
                assert!(fault.reason.0 == reason, "{}, {}: {}", file, lines, fault);
                assert!(line.is_none_or(|line| fault.subject == Subject::Line(line)), "{}, {}: {}", file, lines, fault);
            }
            Err(trouble) => panic!("{}, {}: {}", file, lines, trouble),
            Ok(_) => panic!("{}, {} was meshed", file, lines),
        }
    };
    let nodes = |link: &Link| match &link.reach { Reach::Nodes(nodes) => nodes.clone(), Reach::Faces(_) => Vec::new() };
    let mut elements = 0;

    // Two posts of 3 by 5 on the top of a block, at x = -13.5 and 13.5, y = -7.5
    let beams = "idealise beams bodies named thin";
    for ending in ["link", "link within 0.01", "link bodies named thin to bodies named foot", "link vertices all to faces on plane 0 0 0 0 0 1"] {
        let (made, said) = accepted("two_posts", &format!("{}\n{}", beams, ending));
        assert_eq!(said, ["line 5: links 0 edges of shells and 2 ends of beams to 1 faces, up to 0.000e0 mm away"], "{}", ending);
        let mesh = &made.made.mesh;
        assert_eq!((mesh.links.len(), mesh.parts, made.accepted.parts), (2, Some(1), 1), "{}", ending);
        for link in &mesh.links {
            let foot = mesh.position(link.node);
            assert!(foot[2].abs() < 1e-6 && (foot[1] + 7.5).abs() < 1e-6 && (foot[0].abs() - 13.5).abs() < 1e-6, "{}: a post stands at {:?}", ending, foot);
            let own: Vec<Vector> = nodes(link).into_iter().map(|node| mesh.position(node)).collect();
            assert!(own.len() > 3 && own.iter().all(|at| at[2].abs() < 1e-6 && distance(*at, foot) < 5.0), "{}: it holds {:?}", ending, own);
        }
        elements += mesh.element_count();
    }
    // Only one of both is named, so the other one is left.
    refuse("two_posts", &format!("{}\nlink vertices at -13.5 -7.5 0 to bodies named foot", beams), "touching-bodies", None);
    refuse("two_posts", &format!("{}\nlink vertices at -13.5 -7.5 40 to bodies named foot", beams), "nothing-touches", Some(5));
    refuse("two_posts", &format!("{}\nlink bodies named thin to faces on plane 0 0 -20 0 0 1", beams), "nothing-touches", Some(5));
    refuse("two_posts", &format!("{}\nlink bodies named none to bodies named foot", beams), "nothing-selected", None);

    // A tube on a ring, whose edges have a size of their own
    let (made, _) = accepted("can_on_ring", "idealise shells bodies named thin\nlink edges on plane 0 0 8 0 0 1 to bodies named foot");
    let mesh = &made.made.mesh;
    assert!(mesh.links.len() > 90 && made.accepted.parts == 1, "{} links for an edge of 188 with elements of 2", mesh.links.len());
    elements += mesh.element_count();
    // Under the wall the elements are small also where the job asks for large ones.
    elements += accepted("can_on_ring", "idealise shells bodies named thin\nsize 20 faces all\nlink").0.made.mesh.element_count();

    // Three ribs on a plate touch it. As shells they don't, unless they are linked or were one solid before.
    refuse("panel_of_plates", "idealise shells", "touching-bodies", None);
    // Courses go on into each other, and only one shell can do that.
    refuse("can_in_courses", "idealise shells\nlink", "not-supported", None);
    refuse("panel_of_plates", "idealise shells\nlink edges in box 0 0 0 30 60 20 to bodies 0", "touching-bodies", None);
    for (lines, area) in [("idealise shells\nlink", 80.0 * 60.0 + 3.0 * 60.0 * 15.0), ("unite\nidealise shells", 80.0 * 60.0 + 3.0 * 60.0 * 16.0)] {
        let (made, said) = accepted("panel_of_plates", lines);
        assert!(made.accepted.parts == 1 && said.len() == lines.contains("link") as usize, "{}: {:?}", lines, said);
        let sum: f64 = made.accepted.measures.iter().map(|one| one.of_mesh).sum();
        assert!((sum - area).abs() < 1e-6 * area, "{}: an area of {} and not {}", lines, sum, area);
    }

    // A block that is held at its top by a point, with a mass and springs
    let top = "faces on plane 0 0 25 0 0 1";
    let lines = format!("share\npoint TOP 20 15 40\npoint SIDE 60 15 40\ncouple rigid TOP to {}\nmass 2 TOP\nmass 3 TOP\nspring 1 2 3 TOP\nspring 4 0 0 SIDE to TOP\nspring 0 0 5 SIDE\nmass 1 SIDE", top);
    for hold in [Hold::Rigid, Hold::Distributing] {
        let lines = if hold == Hold::Rigid { lines.clone() } else { lines.replace("rigid", "distributing") };
        let (made, _) = accepted("stack", &lines);
        let mesh = &made.made.mesh;
        let node_of = |name: &str| {
            let group = mesh.groups.iter().find(|group| group.name == name).expect("a point is a group");
            let [Entity::Vertex(vertex)] = group.members[..] else { panic!("{} is {:?}", name, group.members) };
            mesh.corners.iter().find(|corner| corner.vertex == vertex).expect("the point has a node").node
        };
        let (one, other) = (node_of("TOP"), node_of("SIDE"));
        assert!(distance(mesh.position(one), [20.0, 15.0, 40.0]) < 1e-6 && distance(mesh.position(other), [60.0, 15.0, 40.0]) < 1e-6);
        assert!(mesh.links.len() == 1 && mesh.links[0].hold == hold && mesh.links[0].node == one && matches!(&mesh.links[0].reach, Reach::Faces(faces) if faces.len() == 1), "{:?}", mesh.links);
        assert_eq!(mesh.masses.iter().map(|mass| (mass.node, mass.mass)).collect::<Vec<(u32, f64)>>(), [(one, 5.0), (other, 1.0)]);
        assert_eq!(mesh.springs.iter().map(|spring| (spring.node, spring.other, spring.stiffness)).collect::<Vec<_>>(), [
            (one, None, [1.0, 2.0, 3.0]), (other, Some(one), [4.0, 0.0, 0.0]), (other, None, [0.0, 0.0, 5.0]),
        ]);
        for solver in [Solver::Abaqus, Solver::CalculiX] {
            match made.abaqus(solver) {
                Ok(_) => assert!(solver == Solver::Abaqus || hold == Hold::Rigid, "CalculiX would ignore the mass"),
                Err(Trouble::Fault(fault)) => assert!(solver == Solver::CalculiX && hold == Hold::Distributing && fault.reason == NOT_SUPPORTED, "{}", fault),
                Err(trouble) => panic!("{}", trouble),
            }
        }
        elements += mesh.element_count();
    }
    // A point with nothing but a mass would fly away.
    refuse("stack", "share\npoint TOP 20 15 40\nmass 1 TOP", "bad-request", Some(5));
    // Two blocks that nothing but springs between their points joins
    let far = "point A 20 15 40\npoint B 20 15 60\npoint C 20 15 70\ncouple rigid A to faces on plane 0 0 25 0 0 1\ncouple rigid C to faces on plane 0 0 0 0 0 1\nspring 1 1 1 A to B\nspring 1 1 1 B to C";
    let (made, _) = accepted("stack", &format!("share\n{}", far));
    assert!(made.made.mesh.parts == Some(1) && made.made.mesh.springs.len() == 2, "all hangs together");
    refuse("stack", "share\npoint TOP 20 15 40", "bad-request", Some(5));
    refuse("stack", "share\npoint TOP 20 15 40\nmass 1 TIP", "bad-request", Some(6));
    refuse("stack", "share\npoint TOP 20 15 40\nspring 1 1 1 TOP to TOP", "bad-request", Some(6));
    refuse("stack", "share\npoint TOP 20 15 40\nspring 1 1 1 TOP to TIP", "bad-request", Some(6));
    refuse("stack", &format!("share\npoint TOP 20 15 40\ncouple rigid TOP to {}\ncouple rigid TOP to faces on plane 0 0 0 0 0 1", top), "bad-request", Some(7));
    elements
}

/// Where a few edges of a face are divided far more finely than its size asks for, because of what is across from them, its elements stay as large as wanted. If they grew from those
/// edges everywhere, there would be twice or three times as many.
fn few_fine() -> usize {
    let mut elements = 0;
    for (file, most) in [("combined/ribs_on_shell_half", 350), ("combined/hand_hole", 1300)] {
        let text = std::fs::read(&format!("tests/corpus/parts/{}.step", file)).expect("the tests run in the repository");
        let job = job("size 1/10\ncut corners\nelements hex8");
        let made = prepare(&job, &text).map_err(Trouble::Fault).and_then(|ready| job::mesh(&job, &ready)).unwrap_or_else(|trouble| panic!("{}: {}", file, trouble));
        let count = made.made.mesh.element_count();
        assert!(count < most, "{} has {} elements, and less than {} are enough", file, count, most);
        elements += count;
    }
    elements
}

/// Where a sweep leans a lot, the planner takes hexahedra if they come out well, and else says what the worst one is like.
fn measured() -> usize {
    let made = |file: &str, lines: &str| {
        let text = std::fs::read(&format!("tests/corpus/parts/{}.step", file)).expect("the tests run in the repository");
        let job = job(&format!("{}\nauto\nelements auto", lines));
        prepare(&job, &text).map_err(Trouble::Fault).and_then(|ready| job::mesh_and_tell(&job, &ready)).unwrap_or_else(|trouble| panic!("{}: {}", file, trouble))
    };
    let mut elements = 0;
    // About how many hexahedra there are, and how bad the worst one is
    for (file, about, least) in [("combined/tee_half_leaning", 218, 0.35), ("combined/tee_one_bore_half", 672, 0.30), ("pierced/nozzle_0_9", 366, 0.51)] {
        let (checked, filled, changed) = made(file, "size 1/12");
        let count = checked.made.mesh.element_count();
        let worst = checked.accepted.solid.as_ref().expect("a solid").quality.scaled_jacobian.value;
        assert!(changed.is_empty() && filled.iter().all(|own| own.filling == Filling::HexesAndWedges), "{} gets something else: {:?} {:?}", file, filled, changed);
        assert!(filled.iter().any(|own| own.why.contains("as far as is good without a doubt")), "nobody doubts {}: {:?}", file, filled);
        assert!(count.abs_diff(about) * 10 < about && worst > 0.95 * least, "{} has {} elements, and the worst has a scaled Jacobian of {}", file, count, worst);
        elements += count;
    }
    let (checked, _, changed) = made("polyhedra/block_leaning", "size 1/10");
    let found = changed.iter().find_map(|own| own.why.split("one has a scaled Jacobian of ").nth(1)?.split(',').next()?.parse::<f64>().ok());
    assert!(found.is_some_and(|found| found < 0.2) && changed.iter().all(|own| own.filling == Filling::Tets), "a block that leans gets {:?}", changed);
    elements + checked.made.mesh.element_count()
}

/// A shaft drilled at its centres can be swept as it is, with 1,700 elements. The planner would cut it if that didn't lead to five times as many. If its elements turned out to lean too much, which no solid that we know still does after it was spared, the cuts would
/// only have to need less than tetrahedra. So that is said of it here, in the words for a block in which it is true. A line that says how to fill it leaves nothing to choose.
fn cut_after_all() -> usize {
    let text = std::fs::read("tests/corpus/parts/turned/center_drilled.step").expect("the tests run in the repository");
    let made = |job: &Job| {
        let ready = prepare(job, &text).unwrap_or_else(|fault| panic!("{}", fault));
        let meshed = job::mesh_and_tell(job, &ready).unwrap_or_else(|trouble| panic!("tetrahedra always do: {}", trouble));
        (ready, meshed)
    };
    let first = job("size 1/10\nelements auto");
    let (ready, meshed) = made(&first);
    let whole = &meshed.0;
    let [count, worst] = [whole.made.mesh.element_count() as f64, whole.accepted.solid.as_ref().expect("a solid").quality.scaled_jacobian.value];
    assert!(ready.cut.is_empty() && ready.spared == ["part"] && meshed.2.is_empty() && count < 1800.0 && worst > 0.5, "{} elements, and the worst has a scaled Jacobian of {}", count, worst);
    let meshed = Ok(meshed);
    assert!(job::another(&first, &ready, &meshed).is_none(), "nothing has to change");
    let block = std::fs::read("tests/corpus/parts/polyhedra/block_leaning.step").expect("the tests run in the repository");
    let block = job::mesh_and_tell(&first, &prepare(&first, &block).unwrap_or_else(|fault| panic!("{}", fault))).unwrap_or_else(|trouble| panic!("tetrahedra always do: {}", trouble));
    let mut poor = block.2.into_iter().find(|own| own.is_poor() && own.filling == Filling::Tets).expect("the sweep of the block leans too much");
    poor.name = String::from("part");
    let meshed = meshed.map(|(checked, filled, _)| (checked, filled, vec![poor])).unwrap_or_else(|trouble: Trouble| panic!("{}", trouble));
    let (second, what) = job::another(&first, &ready, &Ok(meshed)).expect("the cuts may be better");
    assert!(what.starts_with("another try with cuts through part") && second.poor == ["part"], "{}: {:?}", what, second.poor);
    let (ready, meshed) = made(&second);
    let (checked, filled, changed) = &meshed;
    assert!(ready.cut == ["part"] && changed.is_empty() && filled.len() == 2 && filled.iter().all(|own| own.filling == Filling::HexesAndWedges), "{:?} {:?}", filled, changed);
    let worst = checked.accepted.solid.as_ref().expect("a solid").quality.scaled_jacobian.value;
    assert!(worst > 0.4, "the worst element has a scaled Jacobian of {}", worst);
    let count = checked.made.mesh.element_count();
    assert!(job::another(&second, &ready, &Ok(meshed)).is_none(), "nothing is left to change");
    // If it had to stay whole, that would be known before anything is meshed, and it isn't tried a third time.
    let stays = Job { whole: vec![String::from("part")], ..second };
    let (ready, meshed) = made(&stays);
    let filled = &meshed.1;
    assert!(filled.len() == 1 && filled[0].filling == Filling::Tets && filled[0].why.contains("measured in an earlier try"), "{:?}", filled);
    assert!(job::another(&stays, &ready, &Ok(meshed)).is_none(), "nothing is left to change");
    count
}

/// Cuts are there for sweeps. If no piece keeps one, although most of them get hexahedra in rows and not tetrahedra, the solid is better off whole. No solid that we know still ends so, and it is said here of the pieces
/// of a block with a boss, which keep all of theirs. With one that keeps it the cuts were of use.
fn no_sweep_left() -> usize {
    let text = std::fs::read("tests/corpus/parts/combined/boss_near_edge.step").expect("the tests run in the repository");
    let job = job("size 1/12\nelements auto first-order");
    let ready = prepare(&job, &text).unwrap_or_else(|fault| panic!("{}", fault));
    let (checked, filled, changed) = job::mesh_and_tell(&job, &ready).unwrap_or_else(|trouble| panic!("{}", trouble));
    let count = checked.made.mesh.element_count();
    assert!(ready.cut.len() == 1 && filled.len() > 2 && filled.iter().all(|own| own.filling == Filling::HexesAndWedges) && changed.is_empty(), "take another part for this test: {:?} {:?}", filled, changed);
    let mut in_rows = filled.clone();
    for own in in_rows.iter_mut() {
        own.filling = Filling::Mostly;
        own.why = String::from("it leans too much here");
    }
    let last = in_rows.pop().expect("a piece");
    let all_but_one = Ok((checked, filled, in_rows));
    assert!(job::another(&job, &ready, &all_but_one).is_none(), "a piece keeps its sweep");
    let none = all_but_one.map(|(checked, filled, mut changed): (_, _, Vec<_>)| {
        changed.push(last);
        (checked, filled, changed)
    });
    let (next, what) = job::another(&job, &ready, &none).expect("the cuts were of no use");
    assert!(what.starts_with(&format!("another try without the cuts through {}, ", ready.cut[0])) && what.contains("it leans too much here") && next.whole == ready.cut, "{}", what);
    count
}

/// A box with walls of a hundredth of its width all around a cavity is swept from its outside to the cavity, but the layers lean by a little more than is good without a doubt. The search for cuts has nothing to do there,
/// and so the box isn't said to be cut. Tetrahedra would be ten million.
fn nothing_to_cut() -> usize {
    let text = std::fs::read("tests/corpus/parts/polyhedra/cavity_thin.step").expect("the tests run in the repository");
    let job = job("size 1/10\nelements auto");
    let ready = prepare(&job, &text).unwrap_or_else(|fault| panic!("{}", fault));
    assert!(ready.cut.is_empty() && ready.done.len() == 1 && ready.done[0].what == "part stays whole, since no cut would help enough", "{:?} is cut", ready.cut);
    let (checked, filled, changed) = job::mesh_and_tell(&job, &ready).unwrap_or_else(|trouble| panic!("{}", trouble));
    let (count, worst) = (checked.made.mesh.element_count(), checked.accepted.solid.as_ref().expect("a solid").quality.scaled_jacobian.value);
    assert!(changed.is_empty() && filled[0].filling == Filling::HexesAndWedges && count < 300 && worst > 0.5, "{} elements, and the worst has a scaled Jacobian of {}: {:?}", count, worst, filled);
    count
}

/// A core along an axis comes after all other cuts where only a part of a solid turns, and where a wall is thin. The planner allows a search only so many
/// steps, and one that tries cores before lines ends without the cuts for the first of these. For the last one a core has to come before all other cuts.
fn cores_last() -> usize {
    let mut elements = 0;
    let (auto, cut) = ("size 1/12\nauto\nelements auto", "size 1/10\ncut corners\nelements hex8 wedge6");
    for (file, lines, most) in [("combined/manifold", auto, 1700), ("features/vessel_bore", auto, 370), ("turned/plate_with_flare", cut, 2800)] {
        let text = std::fs::read(&format!("tests/corpus/parts/{}.step", file)).expect("the tests run in the repository");
        let job = job(lines);
        let made = prepare(&job, &text).map_err(Trouble::Fault).and_then(|ready| job::mesh_and_tell(&job, &ready)).unwrap_or_else(|trouble| panic!("{}: {}", file, trouble));
        let count = made.0.made.mesh.element_count();
        assert!(made.1.iter().all(|own| matches!(own.filling, Filling::Hexes | Filling::HexesAndWedges)) && count < most, "{} has {} elements, and less than {} are enough: {:?}", file, count, most, made.1);
        elements += count;
    }
    elements
}

/// What the planner chooses, and that the lines which it prints give the same mesh when they stand in the job
fn choices() -> usize {
    // Each file with the words of its steps, and how many of its solids get hexahedra in second order. No sweep fits an octahedron, and it is cut into blocks. Neither fits
    // a rod with a wide hole across it, so that gets rows in first order.
    let cases = [
        ("joined/can_in_courses", "unite merge-faces idealise-shells", 0), ("joined/post_on_floor", "idealise-shells idealise-beams link", 0), ("joined/can_on_ring", "idealise-shells link", 1),
        ("joined/panel_of_plates", "unite idealise-shells", 0), ("joined/tower", "share", 4), ("joined/shifted", "share cut cut", 2), ("joined/flanges", "share", 2), ("joined/round_pad", "share", 2),
        ("polyhedra/octahedron", "cut", 16), ("pierced/rod_wide_hole", "", 0),
    ];
    let (mut elements, mut mostly) = (0, 0);
    for (file, steps, swept) in cases {
        let text = std::fs::read(&format!("tests/corpus/parts/{}.step", file)).expect("the tests run in the repository");
        let made = |lines: &str| {
            let job = job(&format!("size 1/12\n{}", lines));
            let ready = prepare(&job, &text).unwrap_or_else(|fault| panic!("{}, {}: {}", file, lines, fault));
            let (made, filled, changed) = job::mesh_and_tell(&job, &ready).unwrap_or_else(|trouble| panic!("{}, {}: {}", file, lines, trouble));
            assert!(changed.is_empty(), "{}: {} had to change", file, changed.len());
            (ready, made.made.mesh, filled)
        };
        for (order, hexes, others) in [("", "hex20 wedge15", "tet10 quad8 line3"), (" first-order", "hex8 wedge6", "tet4 quad4 line2")] {
            let (ready, mesh, filled) = made(&format!("auto\nelements auto{}", order));
            // `share bodies 0-3`: what it did
            let mut lines: Vec<&str> = ready.done.iter().filter(|done| done.what.starts_with('`')).map(|done| done.what[1..].split('`').next().unwrap()).collect();
            let words = |line: &&str| if line.starts_with("idealise") { line.split(' ').take(2).collect::<Vec<&str>>().join("-") } else { String::from(line.split(' ').next().unwrap()) };
            assert_eq!(lines.iter().map(words).collect::<Vec<String>>().join(" "), steps, "{}", file);
            let bodies = ready.done.iter().filter(|done| done.what.starts_with("body ")).count();
            assert_eq!(bodies, load(&text, None, 0.0).expect("a model").model().topology().bodies.len(), "{}: each body has a reason", file);
            if order.is_empty() {
                assert_eq!(filled.iter().filter(|own| own.filling != Filling::Tets).count(), swept, "{}", file);
            }
            let shapes = format!("elements {}", others);
            let own: Vec<String> = filled.iter().filter(|own| own.filling != Filling::Tets).map(|own| {
                format!("elements {} bodies {}", if own.filling == Filling::Mostly { "hex8 tet4" } else { hexes }, own.body.number())
            }).collect();
            mostly += filled.iter().filter(|own| own.filling == Filling::Mostly).count();
            lines.push(&shapes);
            lines.extend(own.iter().map(String::as_str));
            let (_, same, again) = made(&lines.join("\n"));
            // Only bodies with rows of hexahedra are left to look at, since they are swept if that goes.
            let what = |filled: &[planner::Filled]| filled.iter().filter(|own| own.filling == Filling::Mostly).map(|own| own.body).collect::<Vec<_>>();
            assert!(what(&again) == what(&filled) && again.len() == what(&filled).len(), "the job says all by itself: {:?}", again);
            assert!(io::native(&mesh) == io::native(&same), "{}: another mesh from\n{}", file, lines.join("\n"));
            elements += mesh.element_count();
        }
    }
    assert!(mostly > 0, "none of them has rows of hexahedra");

    // Shapes for some bodies stand as they are, and the planner chooses around them.
    let text = std::fs::read("tests/corpus/parts/joined/flanges.step").expect("the tests run in the repository");
    let job_ = job("size 1/12\nauto\nelements auto\nelements tet10 bodies 1");
    let ready = prepare(&job_, &text).expect("two flanges");
    let (_, filled, _) = job::mesh_and_tell(&job_, &ready).unwrap_or_else(|trouble| panic!("{}", trouble));
    assert!(filled.len() == 1 && filled[0].filling == Filling::Tets && filled[0].why.contains("shares a face"), "{:?}", filled);
    // `auto` for one body leaves the others to other lines.
    for (more, ties) in [("", None), ("tie bodies 0 to bodies 1\n", Some(1)), ("share\n", Some(0))] {
        let job_ = job(&format!("size 1/12\nauto bodies 0\n{}elements auto", more));
        let ready = prepare(&job_, &text).unwrap_or_else(|fault| panic!("one flange, {}: {}", more, fault));
        match (job::mesh(&job_, &ready), ties) {
            (Ok(made), Some(ties)) => assert_eq!(made.made.mesh.ties.len(), ties),
            (Err(Trouble::Fault(fault)), None) => assert!(fault.reason == assembly::TOUCHING_BODIES, "{}", fault),
            (Err(trouble), _) => panic!("one flange, {}: {}", more, trouble),
            (Ok(_), None) => panic!("the other flange isn't joined"),
        }
    }
    elements
}

/// If nothing can hold an end of a shell or a beam, the planner tries again with something less for that body. Here the faults are made up.
fn loose_ends(file: &str) -> Vec<usize> {
    let text = std::fs::read(&format!("tests/corpus/parts/joined/{}.step", file)).expect("the tests run in the repository");
    let mut now = job("size 1/12\nauto\nelements auto");
    let mut thin = Vec::new();
    loop {
        let ready = prepare(&now, &text).unwrap_or_else(|fault| panic!("{}", fault));
        let all = ready.model().topology();
        thin.push(ready.idealised.len());
        // The last body that isn't solid, by one of its edges
        let own = all.bodies.ids().filter(|&body| all.bodies[body].kind != geom_api::BodyKind::Solid).last();
        let edge = own.and_then(|body| {
            let of_faces = all.bodies[body].shells.iter().flat_map(|&shell| &all.shells[shell].faces).flat_map(|side| &all.faces[side.face].loops).flat_map(|ring| &ring.edges).map(|step| step.edge);
            of_faces.chain(all.bodies[body].edges.iter().copied()).next()
        });
        let subject = edge.map_or(Subject::Request, |edge| Subject::Edge(edge.number()));
        let fault = |reason: fault::Reason| Err(Trouble::Fault(fault::Fault::new(reason, subject.clone(), String::from("made up"))));
        // Another reason has nothing to do with it, and at most takes the planner's cuts back.
        let other = job::another(&now, &ready, &fault(NOT_SUPPORTED)).map(|(next, _)| (next.failed.len(), next.whole.len()));
        assert!(other == if ready.cut.is_empty() { None } else { Some((now.failed.len(), now.whole.len() + ready.cut.len())) }, "{:?} with {:?} cut", other, ready.cut);
        if ready.idealised.is_empty() {
            break;
        }
        let (next, what) = job::another(&now, &ready, &fault(pipeline::LINK_TOO_COARSE)).expect("one body more can be a solid");
        assert!(what.contains("made up") && next.failed.len() == now.failed.len() + 1, "{}", what);
        now = next;
    }
    thin
}

/// A shell or a beam of the planner that goes through a solid makes way for a solid. The checker's place says which one it is.
fn through_solids() {
    let text = |file: &str| std::fs::read(&format!("tests/corpus/parts/{}.step", file)).expect("the tests run in the repository");
    let bar = job("size 1/10\noverlap keep\nauto\nelements auto");
    let ready = prepare(&bar, &text("overlaps/long_bar")).unwrap_or_else(|fault| panic!("{}", fault));
    let meshed = job::mesh_and_tell(&bar, &ready);
    assert!(ready.idealised == [1] && matches!(&meshed, Err(Trouble::Refused(found)) if found.first[0].reason == "solid-pierced"), "a beam goes through the block");
    let (again, what) = job::another(&bar, &ready, &meshed).expect("the bar can be a solid");
    assert!(again.failed.len() == 1 && again.failed[0].bodies == [1] && what.contains("solid-pierced"), "{}", what);
    let ready = prepare(&again, &text("overlaps/long_bar")).unwrap_or_else(|fault| panic!("{}", fault));
    let meshed = job::mesh_and_tell(&again, &ready);
    assert!(ready.idealised.is_empty() && meshed.is_ok() && job::another(&again, &ready, &meshed).is_none());

    // A post stands on a thin floor. What was found is made up.
    let both = job("size 1/12\nauto\nelements auto");
    let ready = prepare(&both, &text("joined/post_on_floor")).unwrap_or_else(|fault| panic!("{}", fault));
    assert_eq!(ready.idealised, [0, 1]);
    let found = |reason: &'static str, places: &[[f64; 3]]| {
        let first: Vec<meshcheck::Refusal> = places.iter().map(|&at| meshcheck::Refusal { reason, place: Some(at), detail: String::from("made up") }).collect();
        Err(Trouble::Refused(meshcheck::Refusals { count: first.len(), first, facets: Vec::new() }))
    };
    let [post, floor] = [[2.0, 1.0, 20.0], [25.0, 0.0, -1.0]];
    for (places, bodies) in [(vec![post], vec![[1]]), (vec![floor], vec![[0]]), (vec![floor, post, floor], vec![[0], [1]])] {
        for reason in ["solid-pierced", "inside-solid"] {
            let (next, _) = job::another(&both, &ready, &found(reason, &places)).expect("both can be solids");
            assert_eq!(next.failed.iter().map(|failed| failed.bodies.clone()).collect::<Vec<Vec<usize>>>(), bodies, "{} at {:?}", reason, places);
        }
    }
    assert!(job::another(&both, &ready, &found("inverted-element", &[post])).is_none(), "that has nothing to do with the post");
}

/// The planner cuts solids before it makes shells and beams of others, as nothing can be cut afterwards.
fn cut_before_beams() {
    let text = std::fs::read("tests/corpus/parts/joined/post_on_notched.step").expect("the tests run in the repository");
    // Whether the block is cut, and whether that has to be explained
    for (more, is_cut, is_told) in [
        ("", true, false),
        ("\nmaterial STEEL bodies named thin", true, false),
        // The post is the last body and gets another number, and the block would be only a part of itself.
        ("\nmaterial STEEL bodies 1", false, true),
        ("\nmaterial STEEL bodies 0", false, false),
    ] {
        let own = job(&format!("size 1/12\nauto\nelements auto{}", more));
        let ready = prepare(&own, &text).unwrap_or_else(|fault| panic!("{:?}: {}", more, fault));
        let told: Vec<&str> = ready.done.iter().map(|done| done.what.as_str()).collect();
        assert!(ready.idealised == [1] && ready.cut.is_empty() != is_cut && told.iter().any(|what| what.starts_with("nothing is cut")) == is_told, "{:?}: {:?}", more, told);
        let (checked, filled, _) = job::mesh_and_tell(&own, &ready).unwrap_or_else(|trouble| panic!("{:?}: {}", more, trouble));
        // One cut at the notch, and the outline of the post goes through to the other side of the piece below it.
        assert!(filled.len() == if is_cut { 2 } else { 1 } && filled.iter().all(|own| (own.filling == Filling::HexesAndWedges) == is_cut), "{:?}: {:?}", more, filled);
        let steel = checked.made.mesh.regions.iter().filter(|region| checked.made.mesh.materials[region.material as usize] == "STEEL").count();
        assert_eq!(steel, usize::from(!more.is_empty()), "{:?}", more);
    }
    // A line of the job that makes the beam comes before the planner's turn.
    let own = job("size 1/12\nidealise beams bodies 1\nlink\nelements auto");
    let ready = prepare(&own, &text).unwrap_or_else(|fault| panic!("{}", fault));
    let told = &ready.done.last().expect("two steps").what;
    assert!(ready.cut.is_empty() && told.starts_with("nothing is cut: solids have become shells or beams already"), "{}", told);
}

/// Cuts that leave some pieces which can't be swept, by a line of the job and by the planner's choice
/// One point of a saddle that is ten million times too far out, as in a damaged file. The surface would need hundreds of millions of triangles, and that is said before any is made.
fn wild_surface() {
    let good = String::from_utf8(std::fs::read("tests/corpus/parts/freeform/saddle.step").expect("the tests run in the repository")).unwrap();
    let bad = good.replacen("(5.,9.99999999997729,22.)", "(5.,9999999.999977289,22.)", 1);
    assert!(bad != good, "the saddle has other points now");
    let said = |text: String| watched(Limits { seconds: Some(20.0), ..Limits::default() }, move || {
        let job = job("size 1/10\nelements tet10");
        let ready = prepare(&job, text.as_bytes()).unwrap();
        job::mesh_and_tell(&job, &ready).err().map(|trouble| match trouble { Trouble::Fault(fault) => fault, Trouble::Refused(_) => panic!("by the checker") })
    }).unwrap_or_else(|_| panic!("still busy after 20 s"));
    assert!(said(good.clone()).is_none());
    let fault = said(bad).expect("no mesh can follow this surface");
    let is_right = fault.reason.0 == "creased-surface" && fault.detail.contains("too-many-elements") && fault.detail.contains("triangles would be needed to follow the bends of this surface");
    assert!(is_right && fault.place.is_some(), "{}", fault);
}

/// Roundings that are tiny beside a solid make rows of hexahedra narrow all the way through it. Where that is too much and the planner chose them, the solid gets tetrahedra. What a user asked
/// for is refused.
fn too_much() -> usize {
    let text = std::fs::read("tests/corpus/parts/rounded/rounded_box_tight.step").expect("the tests run in the repository");
    let made = |lines: &str| {
        // Cuts of the planner's own are another matter.
        let job = Job { whole: ["part/1", "part/2"].map(String::from).to_vec(), ..job(lines) };
        job::mesh_and_tell(&job, &prepare(&job, &text).unwrap())
    };
    let mut elements = 0;
    // The whole box can be swept, with about 1.8e5 hexahedra. With a corner cut off, neither part can, and rows would be made of about 1.6e5 tetrahedra.
    // Tetrahedra at the wanted size end with 8.5e4 elements and have up to 9.1e4 on the way.
    let corner = "cut plane 26 19 13 1 1.2 1.5\n";
    for (cut, limit, why) in [
        ("", 95_000, "hexahedra would take about 1.8e5 elements, and the limit is 95000"),
        ("", 5_000_000, "hexahedra would take about 1.8e5 elements, and tetrahedra would be fewer"),
        (corner, 95_000, "hexahedra in rows would be made of about 1.6e5 tetrahedra, and the limit is 95000"),
    ] {
        let of = |last: &str| made(&format!("size 1/8\nlimit {}\n{}elements {}", limit, cut, last)).unwrap_or_else(|trouble| panic!("{}{}: {}", cut, limit, trouble));
        let ((alone, _, _), (checked, first, changed)) = (of("tet4"), of("auto first-order"));
        assert!(changed.is_empty() && first.iter().all(|own| own.filling == Filling::Tets), "{}: {:?}, then {:?}", limit, first, changed);
        assert!(first[0].why.contains(why), "{}: {}", limit, first[0].why);
        assert!(io::native(&checked.made.mesh) == io::native(&alone.made.mesh), "{}: another mesh than with tetrahedra", limit);
        elements += checked.made.mesh.element_count();
    }
    // Who asks for them gets them.
    let (swept, _, _) = made("size 1/8\nelements hex8").unwrap_or_else(|trouble| panic!("{}", trouble));
    assert!(swept.made.mesh.element_count() > 150_000, "{} elements", swept.made.mesh.element_count());
    let Err(Trouble::Fault(fault)) = made(&format!("size 1/8\nlimit 95000\n{}elements hex8 tet4", corner)) else { panic!("nobody asked for tetrahedra alone") };
    assert!(fault.reason == fault::TOO_MANY && fault.detail.contains("hexahedra are made of tetrahedra here"), "{}", fault);
    let Err(Trouble::Fault(fault)) = made("size 1/8\nlimit 60000\nelements hex8") else { panic!("nobody asked for tetrahedra") };
    assert!(fault.reason == fault::TOO_MANY, "{}", fault);
    elements
}

/// Half a pipe with a branch of 0.92 of its width, cut from the edge outside to the one inside
fn across_a_wall() {
    let text = std::fs::read("tests/corpus/parts/combined/tee_half.step").expect("the tests run in the repository");
    let whole = load(&text, None, 0.0).expect("a tee").work.volume();
    // The straight part of the branch, from beyond the pipe to its end, and what the wall of the pipe adds to it at most
    let (tube, wall) = (PI * (46.0 * 46.0 - 41.0 * 41.0) / 2.0 * 80.0, PI * 46.0 * 46.0 / 2.0 * 6.0);
    let ready = prepare(&job("size 1/20\ncut from edge 1 to edges 21-22\nelements hex20"), &text).unwrap_or_else(|fault| panic!("{}", fault));
    let model = ready.model();
    let sizes: Vec<f64> = model.topology().bodies.ids().map(|body| model.volume(body).value.abs()).collect();
    assert!(sizes.len() == 2 && sizes.iter().any(|size| *size > tube && *size < tube + 5.0 * wall), "{:?}, and the branch has {} or more", sizes, tube);
    is_close("both pieces", ready.work.volume(), whole);
    job::mesh(&job("size 1/20\nelements hex20"), &ready).unwrap_or_else(|trouble| panic!("{}", trouble));
    // Edge 5 is at the end of the pipe, and goes around another axis.
    let fault = prepare(&job("size 1/20\ncut from edge 1 to edge 5\nelements hex20"), &text).err().expect("they aren't across from each other");
    assert!(fault.reason == partition::CUT_UNCLEAR && fault.place.is_some() && fault.detail.contains("line 4 of the job"), "{}", fault);
    // An edge of another solid isn't left out without a word: the end of the pipe, which the plane cuts off.
    let apart = |lines: &str| prepare(&job(&format!("size 1/20\ncut plane 0 0 90 0 0 1\n{}\nelements hex20", lines)), &text);
    apart("cut from edge 1 to edge 22").unwrap_or_else(|fault| panic!("{}", fault));
    let fault = apart("cut from edges 1 5 to edge 22").err().expect("edge 5 has nothing across from it in its solid");
    assert!(fault.reason == partition::NOTHING_TO_CUT && fault.subject == Subject::Edge(5), "{}", fault);
}

fn own_cuts() -> usize {
    let text = |file: &str| std::fs::read(&format!("tests/corpus/parts/{}.step", file)).expect("the tests run in the repository");
    let made = |file: &str, job: &Job| {
        let ready = prepare(job, &text(file)).unwrap_or_else(|fault| panic!("{}: {}", file, fault));
        let checked = job::mesh_and_tell(job, &ready).unwrap_or_else(|trouble| panic!("{}: {}", file, trouble));
        (ready, checked)
    };
    let by_hand = job("size 1/12\ncut corners partly\nelements hex8 tet4");
    let share = |checked: &checked::Checked| {
        let shapes = checked.accepted.solid.as_ref().unwrap().shapes;
        shapes[3].1 / shapes.iter().map(|shape| shape.1).sum::<f64>()
    };
    // A knob: a round base, a neck with a groove and a dome. It turns around its axis, so a core and two halves around it are all that it takes.
    let knob = "dialects/inches";
    let (ready, (cut, _, _)) = made(knob, &by_hand);
    assert!(ready.model().topology().bodies.len() == 3 && ready.done[0].left.is_empty() && share(&cut) > 0.9, "{:?}, {}", ready.done[0].left, share(&cut));
    is_close(knob, ready.work.volume(), load(&text(knob), None, 0.0).expect("a knob").work.volume());
    // A rod through the tube of a ring, with nine tenths of the volume in the ring
    let ring = "combined/ring_and_rod";
    let (ready, (cut, _, _)) = made(ring, &by_hand);
    let whole = load(&text(ring), None, 0.0).expect("a ring and a rod").work.volume();
    let left = &ready.done[0].left;
    assert!(ready.model().topology().bodies.len() == 2 && left.len() == 1 && left[0].reason == partition::NO_CUTS, "{:?}", left);
    assert!(left[0].detail.starts_with("1 of 2 pieces with 90.9% of the volume can't be swept. The largest: "), "{}", left[0]);
    is_close(ring, ready.work.volume(), whole);
    let (_, (uncut, _, _)) = made(ring, &job("size 1/12\nelements hex8 tet4"));
    assert!(share(&cut) > share(&uncut) + 0.05, "{} of the volume in hexahedra, and {} without cuts", share(&cut), share(&uncut));
    // The whole of it can't be cut, so in second order the planner leaves it whole. In first order it does what the line says.
    let (ready, (same, _, _)) = made(ring, &job("size 1/12\nelements auto first-order"));
    assert!(ready.cut.len() == 1 && ready.done[0].what.starts_with("`cut corners partly body 0`: ") && ready.done[0].left.len() == 1, "{}", ready.done[0].what);
    assert!(io::native(&same.made.mesh) == io::native(&cut.made.mesh), "another mesh than with the line");
    let (ready, (second, _, _)) = made(ring, &job("size 1/12\nelements auto"));
    assert!(ready.cut.is_empty() && ready.done[0].what.contains("stays whole, since `cut corners body 0` wouldn't do: no-cuts-found"), "{}", ready.done[0].what);
    assert!(share(&second) == 0.0);
    // Cuts leave pieces of this one that can be swept, but one of them comes out too badly and gets tetrahedra. In second order the others get them too, so another try leaves it whole.
    let once = job("size 1/10\nelements auto");
    let (ready, meshed) = made("polyhedra/block_leaning_on_plate", &once);
    let (next, why) = job::another(&once, &ready, &Ok(meshed)).expect("the cuts were in vain");
    assert!(ready.cut.len() == 1 && why.contains("another try without the cuts") && why.contains("one has a scaled Jacobian of 0.1"), "{}", why);
    let (ready, (same, _, changed)) = made("polyhedra/block_leaning_on_plate", &next);
    assert!(ready.cut.is_empty() && changed.is_empty() && share(&same) == 0.0, "{:?}", changed);
    let (ready, _) = made("polyhedra/block_leaning_on_plate", &job("size 1/10\nelements auto first-order"));
    assert!(ready.cut.len() == 1 && ready.done[0].left.is_empty(), "{}", ready.done[0].what);
    // A drilled block falls into pieces that can all be swept, in either order, and so does a round one with a head and a dome.
    for (file, least) in [("features/counterbore", 0.95), ("turned/mixed_two_faces", 0.85)] {
        for order in ["", " first-order"] {
            let (ready, (all, _, _)) = made(file, &job(&format!("size 1/12\nelements auto{}", order)));
            let done = ready.done.last().expect("it was cut");
            assert!(ready.cut.len() == 1 && done.left.is_empty() && share(&all) > least, "{}{}: {} of the volume in hexahedra", file, order, share(&all));
        }
    }
    // A plate between two blocks needs the outline of each on its other side, and no cut. That divides the faces of the blocks, so these get the lines too.
    let plate = "joined/blocks_on_both_sides";
    let (ready, (all, _, _)) = made(plate, &job("size 1/10\nshare\nelements auto"));
    let quality = &all.accepted.solid.as_ref().unwrap().quality;
    assert!(ready.model().topology().bodies.len() == 3 && ready.cut.len() == 3 && ready.done[1].what.starts_with("`cut corners bodies 0 1 2`: "), "{:?} {}", ready.cut, ready.done[1].what);
    let shapes = all.accepted.solid.as_ref().unwrap().shapes;
    assert!(shapes[0].0 + shapes[1].0 == 0 && share(&all) > 0.95, "{} of the volume in hexahedra, and not all else in wedges: {:?}", share(&all), shapes);
    assert!(quality.scaled_jacobian.value > 0.5, "scaled Jacobians from {}", quality.scaled_jacobian.value);
    // A line of the job that names one of them keeps that one as it is, and lines on the plate would only spoil it.
    let (ready, _) = made(plate, &job("size 1/10\nshare\nmaterial STEEL bodies 2\nelements auto"));
    assert!(ready.cut.is_empty() && ready.done[1].what.ends_with("stays whole, since no cut would help enough"), "{}", ready.done[1].what);
    // A very narrow element in one of its pieces takes the cuts back, and one in a solid that wasn't cut doesn't.
    let drilled = job("size 1/12\nelements auto");
    let (ready, (mut all, filled, changed)) = made("features/counterbore", &drilled);
    let least = &mut all.accepted.solid.as_mut().unwrap().quality.smallest_angle;
    let kept = std::mem::replace(&mut least.value, 0.5);
    assert!(kept > 3.0, "{} degrees", kept);
    let meshed = Ok((all, filled, changed));
    let (again, what) = job::another(&drilled, &ready, &meshed).expect("an element is too narrow");
    assert!(again.whole == ready.cut && what.ends_with("has an angle of 0.50 degrees"), "{}", what);
    let Ok((all, filled, changed)) = meshed else { unreachable!() };
    let mut elsewhere = filled.clone();
    elsewhere.iter_mut().for_each(|own| own.name = String::from("another/1"));
    let renamed = Ok((all, elsewhere, changed));
    assert!(job::another(&drilled, &ready, &renamed).is_none(), "it has nothing to do with another body");
    let Ok((mut all, _, changed)) = renamed else { unreachable!() };
    all.accepted.solid.as_mut().unwrap().quality.smallest_angle.value = kept;
    assert!(job::another(&drilled, &ready, &Ok((all, filled, changed))).is_none(), "all went well");
    // A line that names a face by its number would mean another one after a cut, and one that names the solid only a part of it. What lies on a plane still does.
    for (line, is_cut) in [("size 0.1 faces 0", None), ("size 0.5 faces on plane 0 0 0 0 0 1", Some(true)), ("material STEEL bodies 0", Some(false)), ("elements tet4 bodies all", Some(false))] {
        let ready = prepare(&job(&format!("size 1/12\nelements auto first-order\n{}", line)), &text(knob)).unwrap_or_else(|fault| panic!("{}: {}", line, fault));
        assert!(ready.cut.is_empty() != is_cut.unwrap_or(false), "{}: {:?}", line, ready.done.iter().map(|done| done.what.clone()).collect::<Vec<String>>());
        assert!(ready.done.is_empty() == (is_cut == Some(false)) && (is_cut.is_some() || ready.done[0].what.starts_with("nothing is cut, since ")), "{}", line);
    }
    // Two balls that meet are a core and two halves around it. The elements around the core are small where the balls meet at a small angle, so with a coarse size that would be far more of
    // them than the balls need otherwise. With a finer one it isn't.
    let (ready, _) = made("combined/snowman", &job("size 1/10\nelements auto first-order"));
    assert!(ready.cut.is_empty() && ready.done[0].what.contains("elements in place of"), "{}", ready.done[0].what);
    let (ready, (all, _, _)) = made("combined/snowman", &job("size 1/20\nelements auto first-order"));
    let solid = all.accepted.solid.as_ref().unwrap();
    assert!(ready.cut.len() == 1 && solid.shapes[0].0 + solid.shapes[1].0 == 0 && solid.quality.scaled_jacobian.value > 0.25, "{:?}", solid.shapes);
    // The search cuts this ball with a hole into halves that are swept around the hole. Few sides fit around it, and they were far too long at the outside of the ball before nodes slid there.
    // If pieces lack more of the volume than sides of the wanted size explain, which no solid that we know still does, the cuts are taken back. So that is said of them here.
    for (order, least, allowed) in [(" first-order", 0.1, 0.137), ("", 0.001, 0.00187)] {
        let ball = job(&format!("size 1/10\nelements auto{}", order));
        let (ready, (mut checked, filled, changed)) = made("pierced/ball_drilled", &ball);
        let of_solids = |own: &&mut meshcheck::Compared| own.kind == meshcheck::Kind::Body;
        let [of_mesh, of_geometry] = checked.accepted.measures.iter_mut().filter(of_solids).fold([0.0; 2], |sum, own| [sum[0] + own.of_mesh, sum[1] + own.of_geometry]);
        assert!(ready.cut.len() == 1 && 1.0 - of_mesh / of_geometry < least, "{} of the volume is lost", 1.0 - of_mesh / of_geometry);
        for (lost, is_too_much) in [(0.95 * allowed, false), (1.05 * allowed, true)] {
            checked.accepted.measures.iter_mut().filter(of_solids).for_each(|own| own.of_mesh = (1.0 - lost) * own.of_geometry);
            let meshed = Ok((checked, filled.clone(), changed.clone()));
            let another = job::another(&ball, &ready, &meshed);
            assert!(another.is_some() == is_too_much, "{} of the volume is lost, and {} is allowed", lost, allowed);
            assert!(another.is_none_or(|(again, what)| again.whole == ready.cut && what.contains("the pieces of part lack ")));
            checked = meshed.map(|made| made.0).unwrap_or_else(|trouble: Trouble| panic!("{}", trouble));
        }
    }
    // Cuts are taken back if more than a third of the solid ends with tetrahedra alone after them, and not for less.
    let drilled = job("size 1/12\nelements auto first-order");
    let (ready, (all, filled, _)) = made("features/counterbore", &drilled);
    let volume = |own: &planner::Filled| all.accepted.measures.iter().find(|one| one.kind == meshcheck::Kind::Body && one.entity == own.body.number()).expect("it has a volume").of_geometry;
    let mut lost: Vec<planner::Filled> = filled.clone();
    lost.iter_mut().for_each(|own| own.filling = Filling::Tets);
    lost.sort_by(|one, other| volume(one).total_cmp(&volume(other)));
    let whole: f64 = lost.iter().map(volume).sum();
    let part = |some: &[planner::Filled]| some.iter().map(volume).sum::<f64>() / whole;
    let few = (0..lost.len()).rev().find(|&count| part(&lost[..count]) < 1.0 / 3.0).expect("no piece at all is little");
    assert!(few > 0 && few < lost.len(), "{} of {} pieces", few, lost.len());
    let mut elsewhere = lost.clone();
    elsewhere.iter_mut().for_each(|own| own.name = String::from("another/1"));
    let (little, much) = (lost[..few].to_vec(), lost[..few + 1].to_vec());
    let first = much[0].to_string();
    let meshed = Ok((all, filled.clone(), little));
    assert!(job::another(&drilled, &ready, &meshed).is_none(), "only little of it was lost");
    let Ok((all, ..)) = meshed else { unreachable!() };
    let meshed = Ok((all, filled.clone(), elsewhere));
    assert!(job::another(&drilled, &ready, &meshed).is_none(), "it has nothing to do with another body");
    let Ok((all, ..)) = meshed else { unreachable!() };
    let (again, what) = job::another(&drilled, &ready, &Ok((all, filled, much))).expect("much of it was lost");
    assert!(again.whole == ready.cut && what == format!("another try without the cuts through {}, since they lead to this: {}", ready.cut[0], first), "{}", what);
    // More of this one has hexahedra with the cuts than without, but one of the elements is far too narrow, and so it gets another try without them.
    let wye = job("size 1/20\nsmallest 1/400\nturn 30\nelements auto first-order");
    let (ready, (first, filled, changed)) = made("combined/wye_equal", &wye);
    assert!(ready.cut.len() == 1, "the wye isn't cut any more: take another part for this test");
    let (again, what) = job::another(&wye, &ready, &Ok((first, filled, changed))).expect("it was cut");
    assert!(again.whole == ready.cut && what.starts_with("another try without the cuts through ") && what.contains(" has an angle of "), "{}", what);
    let (ready_again, (second, _, changed)) = made("combined/wye_equal", &again);
    assert!(ready_again.cut.is_empty() && changed.is_empty() && share(&second) > 0.5, "{}", share(&second));
    let elements = [&cut, &uncut, &same, &second].iter().map(|checked| checked.made.mesh.element_count()).sum();
    let second = Ok((second, Vec::new(), changed));
    assert!(job::another(&again, &ready_again, &second).is_none(), "all went well");
    // Without any mesh nobody knows which cut it was, so all are taken back.
    let trouble = Err(Trouble::Fault(fault::Fault::new(NOT_SUPPORTED, Subject::Request, String::from("a reason"))));
    assert!(job::another(&wye, &ready, &trouble).is_some_and(|(all, _)| all.whole == ready.cut) && job::another(&again, &ready_again, &trouble).is_none());
    elements
}

fn main() {
    assert_eq!(NOT_SUPPORTED.0, "not-supported");
    good_files();
    let bad = bad_files();
    let found = selections();
    steps();
    open_solids();
    loose_vertices();
    touching_edges();
    wild_surface();
    // A floor doesn't stay a shell without its post, and neither does one course of a can beside solid ones.
    through_solids();
    cut_before_beams();
    across_a_wall();
    assert_eq!([loose_ends("post_on_floor"), loose_ends("can_in_courses")], [vec![2, 0], vec![4, 3, 2, 0]]);
    let elements = meshes() + thin_meshes() + cuts() + joints() + overlaps() + links() + choices() + few_fine() + cores_last() + measured() + cut_after_all() + nothing_to_cut() + no_sweep_left() + own_cuts() + too_much();
    println!("job: ok, {} wrong files refused, {} entities found by their places, {} elements", bad, found, elements);
}
