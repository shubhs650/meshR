//! crates: crew section arena fault geom_api geom_model prep idealise partition pipeline io mesh_core survey meshcheck checked job
//! build: release
//! Parts of the collection that once were broken, refused or never done, cut and meshed again. `tests/corpus/run.py` judges the
//! whole collection by other means. This is what has to stay as it is in the few that each showed a fault of its own.

use std::collections::BTreeMap;

use arena::Id;
use checked::Trouble;
use fault::{Fault, Reason, Subject};
use geom_api::vector::distance;
use geom_api::{Body, Geometry};
use geom_model::Model;
use job::{mesh, prepare, read};
use partition::cut_corners_twice;
use pipeline::Steps;

struct Part {
    file: &'static str,
    /// A part of the diagonal
    size: u32,
    pieces: usize,
    /// How many elements are too few and too many
    elements: [usize; 2],
    /// What the worst corner's scaled Jacobian has to reach, in the first and in the second order: about 95% of what it was when this was written, as the
    /// least change of a net moves it a little
    worst: [f64; 2],
}

const fn part(file: &'static str, size: u32, pieces: usize, elements: [usize; 2], worst: [f64; 2]) -> Part {
    Part { file, size, pieces, elements, worst }
}

const PARTS: [Part; 54] = [
    // 20 times 20 cubes, with tunnels in all three directions. Layers cut it, where a search from corner to corner found no end.
    part("polyhedra/sponge_2", 12, 60, [400, 400], [0.999, 0.999]),
    // Five ridges that turn by 54 degrees: layers follow the ridges, and the ends are no discs.
    part("freeform/star_column", 10, 1, [8937, 10923], [0.66, 0.66]),
    // A steep move of the hole from one end to the other
    part("pierced/plate_slanted_hole", 10, 1, [1462, 1786], [0.26, 0.29]),
    // A groove that only inner nodes can give way to
    part("turned/pulley", 10, 4, [5976, 7304], [0.42, 0.4]),
    // Two equal pipes meet in halves of ellipses. One cut goes from those outside to those inside, where the planes of both take two and make three pieces.
    part("combined/tee_equal", 12, 2, [247, 301], [0.46, 0.46]),
    // The cut from the edge outside to the one inside is a strip that goes around half a pipe. Places across it were once looked for at its other end.
    part("combined/tee_half", 20, 2, [219, 267], [0.54, 0.54]),
    // Only one of the two edges between the pipes has corners. Where that is the one outside, elements get flat unless the inside is meshed first.
    part("combined/tee_one_bore", 12, 2, [781, 955], [0.27, 0.27]),
    part("combined/tee_one_outside", 12, 2, [1712, 2092], [0.295, 0.295]),
    part("combined/tee_one_bore_half", 12, 2, [678, 828], [0.277, 0.277]),
    // The inside is no good net here, and meshed first it would take many more elements.
    part("combined/tee_half_leaning", 12, 2, [214, 262], [0.425, 0.425]),
    // The neck comes off along the shell, and its outline goes on through the wall. A cut across the wall gives worse elements here, since its row outside has other corners than the one inside.
    part("combined/hand_hole_half", 12, 2, [380, 464], [0.68, 0.68]),
    // With the outline of the base plate on the inside of the shell, the shell stays in one piece.
    part("combined/ribs_on_shell", 12, 3, [437, 533], [0.64, 0.64]),
    part("combined/ribs_on_shell_half", 12, 3, [214, 262], [0.5, 0.5]),
    // Each nozzle comes off by a cut square to the shell. Other cuts gave 10 pieces, worse elements and ten times the search.
    part("combined/nozzles_near", 12, 3, [396, 484], [0.64, 0.64]),
    // Straight across the wall, the outline of this nozzle would nearly touch the bore, which leans, so it follows that. A cut across the wall gives 0.54.
    part("pierced/nozzle_leaning_30", 12, 2, [526, 644], [0.62, 0.62]),
    // Three outlines on the inside of one pipe, where cuts leave 12 pieces and a corner of 0.44
    part("pierced/nozzles_in_a_row", 12, 4, [1520, 1856], [0.61, 0.61]),
    // No edge says where to cut a ring. It takes a plane through its axis.
    part("turned/torus", 5, 2, [907, 1109], [0.76, 0.76]),
    // Its edges go around in arcs, and its section is a spline.
    part("turned/o_ring", 10, 2, [907, 1109], [0.76, 0.76]),
    part("turned/napkin_ring", 10, 2, [130, 158], [0.475, 0.475]),
    // Segments beside its narrow hole are 146 times shorter than those far from it, so its discs get no net, and the plan has to know that.
    part("turned/torus_fat", 10, 2, [39040, 47720], [0.63, 0.68]),
    // Only the inside of a face bends, not its edges.
    part("freeform/bump", 10, 1, [130, 158], [0.64, 0.64]),
    part("freeform/rod_bent", 10, 1, [2016, 2464], [0.54, 0.54]),
    part("freeform/twist_whole", 10, 1, [157, 191], [0.63, 0.63]),
    part("turned/bearing_ring", 10, 2, [594, 726], [0.66, 0.66]),
    part("prisms/washer_eccentric_200", 10, 1, [117, 143], [0.56, 0.56]),
    // The hole in it needs a block with flat sides, and so does a long pocket that ends within a rod.
    part("pierced/rod_cross_hole", 10, 5, [1388, 1696], [0.56, 0.56]),
    // This one leans and misses the bar's axis.
    part("pierced/rod_leaning_hole", 10, 5, [2136, 2610], [0.475, 0.435]),
    part("combined/slot_in_rod", 10, 8, [2065, 2523], [0.54, 0.54]),
    // A blind bore needs a core and halves, and the wings beside it need planes that part them from it. Without fillets at the wings other cuts will do.
    part("combined/socket_filleted", 20, 7, [4660, 5696], [0.41, 0.41]),
    part("combined/socket_with_plate", 20, 7, [4714, 5762], [0.41, 0.41]),
    // The cut that leaves the least goes along the ball and leads nowhere. The flanges have to come off first, by the smallest cuts for what they free.
    part("combined/valve", 12, 4, [469, 573], [0.49, 0.49]),
    part("combined/valve_with_bolts", 12, 4, [3218, 3932], [0.555, 0.555]),
    // The wall beside the hole is thin, and layers at other heights on its two sides would lean there.
    part("prisms/hole_at_edge_1000", 10, 1, [788, 964], [0.67, 0.67]),
    // The boss is close to the edge of the block, and what lies between leans, inside and on the faces. Nodes on faces and edges have to slide there.
    part("combined/boss_near_edge", 12, 6, [1061, 1297], [0.465, 0.465]),
    part("combined/boss_on_block", 12, 6, [974, 1192], [0.525, 0.495]),
    // Beside a wall a thousandth as thick as the ring, no node lies across from another one before they slide.
    part("prisms/washer_eccentric_2000", 10, 1, [153, 187], [0.31, 0.31]),
    // In second order the worst corner is at the bottom of a wave, on a face.
    part("freeform/waves", 10, 1, [1190, 1456], [0.71, 0.71]),
    // Where the round dimples come near each other, the segments around each have to be as short as those across.
    part("turned/plate_with_dimples", 10, 13, [3636, 4444], [0.45, 0.45]),
    // It has two faces, which meet at its only edge. An edge around its top makes three of them, and a layer goes around it.
    part("turned/ball_half", 10, 1, [270, 330], [0.44, 0.48]),
    // The rod goes on through the ball as a core.
    part("turned/ball_on_rod", 20, 3, [5306, 6486], [0.65, 0.65]),
    // Two nodes of its curve had the same place, where the curve's parameter suddenly runs 97 times as fast.
    part("prisms/strip_uneven", 120, 1, [2527, 3089], [0.93, 0.93]),
    // Branches that lean and are nearly as wide as their pipe: each needs cuts straight down through the wall of one of the two. Cuts that lean with the branch gave 5 pieces with up to 7,000 elements, of which the worst had 0.1 to 0.25.
    part("pierced/branch_30_0_6", 12, 3, [823, 1007], [0.43, 0.43]),
    part("pierced/branch_45_0_7", 12, 3, [563, 689], [0.49, 0.49]),
    part("pierced/branch_60_0_7", 12, 2, [412, 504], [0.595, 0.595]),
    part("pierced/branch_75_0_94", 12, 2, [353, 433], [0.475, 0.53]),
    // Nodes slide around its holes. That may cost a little of the volume, since most of the sheet is flat and loses nothing.
    part("prisms/tubesheet_61", 12, 1, [6810, 8360], [0.5, 0.63]),
    // The first start of the rows on their sources gives 0.6 and 0.585, and another one these.
    part("turned/plug_with_tip", 10, 3, [2420, 2960], [0.7, 0.7]),
    part("combined/lug_on_pad", 12, 3, [317, 387], [0.62, 0.62]),
    // A block at each corner, for solids that nothing can be swept through
    part("polyhedra/tetrahedron", 10, 4, [240, 272], [0.7, 0.7]),
    part("polyhedra/octahedron", 10, 16, [260, 316], [0.34, 0.3]),
    part("pierced/two_cylinders_common", 10, 16, [560, 690], [0.55, 0.55]),
    part("combined/eighth_of_ball", 10, 4, [187, 229], [0.73, 0.73]),
    // The two roundings meet in an edge, where a layer around the whole block has corners of 0.22 and 0.08.
    part("combined/round_edges_two", 10, 15, [655, 801], [0.51, 0.51]),
    // Without the planes beside the triangles at its corners, layers around the whole block have a worst corner of 0.29.
    part("combined/block_drilled_across", 12, 54, [2480, 3032], [0.41, 0.41]),
];

/// Parts that can't be cut into sweeps, with what the reason says
const REFUSED: [(&str, u32, &str, &str); 3] = [
    ("pierced/rod_wide_hole", 10, "no-cuts-found", "doesn't lead from the source to the target"),
    ("turned/cone_needle", 10, "no-cuts-found", "degrees across a tip here"),
    // Five sides meet at each of its corners.
    ("polyhedra/icosahedron", 10, "no-cuts-found", "between two others"),
];

/// Faces that were hard to cover with triangles: the file, what the job says beside the geometry, and what the smallest angle has to reach
const TETS: [(&str, &str, f64); 3] = [
    // It leans out and comes back, so both of its ends look the same way and its middle is far off.
    ("freeform/rod_bent", "size 1/10\nturn 20", 29.0),
    ("freeform/tube_bent", "size 1/10", 15.0),
    // Its hole is 0.1 wide, and its tube 20.
    ("turned/torus_fat", "size 1/10", 29.0),
];

/// What the job or the drawing has wrong, for which the checker's word alone would say that meshR is wrong: with the reason, and what it says
const FAULTS: [(&str, &str, &str, &str); 9] = [
    ("broken/cones_tip_to_tip", "size 1/10\nelements tet4", "not-supported", "hang together at this point alone"),
    ("broken/sharing_edge", "size 1/10\nelements tet4", "not-supported", "hang together along this edge alone"),
    ("sheets/behind_axis", "size 1/12\naxisymmetric faces all\nelements quad8", "behind-axis", "goes 1.000e1 to the other side"),
    ("sheets/cylinder_open", "size 1/12\nplane-stress 1 faces all\nelements tri3", "off-plane", "out of it"),
    ("sheets/three_plates", "size 1/12\nplane-stress 1 faces 0\nshell 2 faces 1-2", "wrong-section", "can't be in one mesh"),
    // `elements` names no shape for what there is.
    ("settings/bracket", "size 5\nelements quad8", "bad-request", "is a solid, and `elements` has no shape for it"),
    ("sheets/square", "size 1/12\nplane-stress 1 faces all\nelements tet10", "bad-request", "is a sheet, and"),
    ("thin/sheet", "size 1/12\nidealise shells\nelements hex20 line3", "bad-request", "is a sheet, and"),
    ("frames/member_round", "size 1/12\nidealise beams\nelements quad8", "bad-request", "is a wire, and"),
];

/// How many times as many elements there may be as the plan says, and the other way round
const ABOUT: f64 = 1.6;

/// The number of pieces, the number of elements that the plan says, and what the checker found
fn meshed(file: &str, size: u32, elements: &str) -> Result<(usize, f64, meshcheck::Accepted), Trouble> {
    done(file, &format!("size 1/{}\ncut corners\nelements {}", size, elements))
}

fn done(file: &str, lines: &str) -> Result<(usize, f64, meshcheck::Accepted), Trouble> {
    let text = std::fs::read(&format!("tests/corpus/parts/{}.step", file)).expect("the tests run in the repository");
    let job = read(&format!("meshr-job 1\ngeometry part.step\n{}\n", lines)).expect("a good job");
    let ready = prepare(&job, &text).map_err(Trouble::Fault)?;
    let checked = mesh(&job, &ready)?;
    Ok((ready.model().topology().bodies.ids().count(), checked.made.estimate, checked.accepted))
}

/// If no piece is ever good enough, the search ends once it has done as much work as it may, and says so. A gear has a place to cut from beside each of its 24 teeth.
fn endless() {
    let text = std::fs::read("tests/corpus/parts/prisms/gear.step").expect("the tests run in the repository");
    let ready = prepare(&read("meshr-job 1\ngeometry part.step\nsize 1/12\nelements hex8\n").expect("a good job"), &text).unwrap_or_else(|fault| panic!("the gear: {}", fault));
    let mut work = ready.work.clone();
    let judge = |_: &Model, body: Id<Body>| -> Result<f64, Fault> { Err(Fault::new(Reason("not-sweepable"), Subject::Body(body.number()), String::from("it is never good enough"))) };
    let fault = partition::decompose(&mut work, &[0], &judge).err().expect("nothing is good enough");
    assert!(fault.reason.0 == "no-cuts-found" && fault.detail.contains("after as much work as one search may do") && fault.detail.ends_with("it is never good enough"), "{}", fault);
    assert!(work.changes().is_empty(), "a search without success changes nothing");
}

/// Where every element has the same size, the nodes of a curve are evenly spaced, however its parameter runs.
fn evenly() {
    let text = std::fs::read("tests/corpus/parts/prisms/strip_uneven.step").expect("the tests run in the repository");
    for elements in ["hex8", "tet4"] {
        for size in [60, 80, 100, 120, 150, 200] {
            let job = read(&format!("meshr-job 1\ngeometry part.step\nsize 1/{}\nelements {}\n", size, elements)).expect("a good job");
            let ready = prepare(&job, &text).unwrap_or_else(|fault| panic!("the strip: {}", fault));
            let checked = mesh(&job, &ready).unwrap_or_else(|trouble| panic!("{} of 1/{}: {}", elements, size, trouble));
            let mesh = &checked.made.mesh;
            let mut steps: BTreeMap<u32, [f64; 2]> = BTreeMap::new();
            for segment in &mesh.segments {
                let [a, b] = segment.nodes.map(|node| mesh.position(node));
                let long = distance(a, b);
                let own = steps.entry(segment.edge).or_insert([long, long]);
                *own = [own[0].min(long), own[1].max(long)];
            }
            let worst = steps.values().map(|[least, most]| most / least).fold(1.0, f64::max);
            assert!(worst < 1.05, "{} of 1/{}: some segments are {:.2} times as long as others of the same edge", elements, size, worst);
        }
    }
}

/// What the search for cuts keeps, it takes many times. Here everything is worked out again each time, and has to be the same.
fn kept() {
    // Neither can be cut into pieces that can all be swept, so the search goes on for long.
    // In the second one an edge comes to be the same line with another range.
    let threads = ["polyhedra/star_hollow", "combined/random_11"].map(|file| std::thread::spawn(move || {
        let text = std::fs::read(&format!("tests/corpus/parts/{}.step", file)).expect("the tests run in the repository");
        let ready = prepare(&read("meshr-job 1\ngeometry part.step\nsize 1/12\nelements hex8\n").expect("a good job"), &text).unwrap_or_else(|fault| panic!("{}: {}", file, fault));
        let mut work = ready.work.clone();
        let [low, high] = work.model().bounds();
        let size = distance(low, high) / 12.0;
        let judges = [Steps::Even, Steps::Any].map(|steps| move |model: &Model, body: Id<Body>| pipeline::strain(model, body, size, steps));
        let (done, counts) = cut_corners_twice(&mut work, &[0], &[&judges[0], &judges[1]], &job::lacking);
        assert!(done.is_err() && counts[0] > 30 && counts[1] > 300, "{}: {} surfaces and {} lists again, and {:?}", file, counts[0], counts[1], done);
    }));
    for thread in threads {
        thread.join().unwrap_or_else(|_| panic!("what was kept isn't what comes out now"));
    }
}

fn main() {
    crew::use_threads(crew::processors());
    endless();
    kept();
    evenly();
    let mut wrong = 0;
    let mut all = 0;
    let orders = ["hex8", "hex20"];
    let mut made = crew::map(orders.len() * PARTS.len(), &|k| meshed(PARTS[k / 2].file, PARTS[k / 2].size, orders[k % 2])).into_iter();
    for part in &PARTS {
        for (order, elements) in orders.iter().enumerate() {
            let (pieces, estimate, accepted) = match made.next().expect("each part has both orders") {
                Ok(made) => made,
                Err(trouble) => {
                    println!("{} {}: {}", part.file, elements, trouble);
                    wrong += 1;
                    continue;
                }
            };
            let worst = accepted.solid.expect("it has solids").quality.scaled_jacobian;
            let [few, many] = part.elements;
            let share = accepted.elements as f64 / estimate;
            let is_right = pieces == part.pieces && few <= accepted.elements && accepted.elements <= many && worst.value >= part.worst[order]
                && 1.0 / ABOUT < share && share < ABOUT;
            if !is_right {
                println!(
                    "{} {}: {} pieces, {} elements, {:.2} of the estimate, worst {:.4} in {}", part.file, elements, pieces, accepted.elements, share,
                    worst.value, worst.element
                );
                wrong += 1;
            }
            all += accepted.elements;
        }
    }
    let refused = crew::map(REFUSED.len(), &|k| meshed(REFUSED[k].0, REFUSED[k].1, "hex8"));
    for ((file, size, reason, words), made) in REFUSED.into_iter().zip(refused) {
        match made {
            Err(Trouble::Fault(fault)) if fault.reason.0 == reason && fault.detail.contains(words) && fault.place.is_some() => {}
            Err(trouble) => {
                println!("{}: {}", file, trouble);
                wrong += 1;
            }
            Ok((pieces, _, accepted)) => {
                println!("{}: {} pieces and {} elements, where it was refused", file, pieces, accepted.elements);
                wrong += 1;
            }
        }
    }
    let faults = crew::map(FAULTS.len(), &|k| done(FAULTS[k].0, FAULTS[k].1));
    for ((file, lines, reason, words), made) in FAULTS.into_iter().zip(faults) {
        let said = match made {
            Err(Trouble::Fault(fault)) if fault.reason.0 == reason && fault.detail.contains(words) && fault.place.is_some() => continue,
            Err(trouble) => trouble.to_string(),
            Ok((_, _, accepted)) => format!("meshed with {} elements", accepted.elements),
        };
        println!("{} with {:?}: {}", file, lines, said);
        wrong += 1;
    }
    for (file, lines, least) in TETS {
        for elements in ["tet4", "tet10"] {
            let angle = match done(file, &format!("{}\nelements {}", lines, elements)) {
                Ok((_, _, accepted)) => accepted.solid.expect("it has solids").quality.smallest_angle.value,
                Err(trouble) => panic!("{} {}: {}", file, elements, trouble),
            };
            if angle < least {
                println!("{} {}: an angle of {:.1} degrees", file, elements, angle);
                wrong += 1;
            }
        }
    }
    // A ball that is drilled across its axis: its poles are inside of the ring's faces, and the way over them is short, while the way around the axis is long.
    let drilled = "size 1/12\ncut cylinder 0 0 0  1 0 0  4\ncut plane 0 0 0  0 0 1\nelements hex8";
    let (pieces, _, accepted) = done("turned/ball", drilled).unwrap_or_else(|trouble| panic!("a drilled ball: {}", trouble));
    let worst = accepted.solid.expect("it has solids").quality.scaled_jacobian.value;
    assert!(pieces == 4 && accepted.elements < 1300 && worst > 0.12, "a drilled ball: {} pieces, {} elements, worst {}", pieces, accepted.elements, worst);
    // Without a core, a pole of the ball as it is read lies between the two rings of its face, and rows of nodes go straight past that.
    let necked = "size 1/20\ncut plane 0 0 19.364916731037084  0 0 1\nelements hex8";
    let (pieces, _, accepted) = done("turned/ball_on_rod", necked).unwrap_or_else(|trouble| panic!("a ball cut off its rod: {}", trouble));
    let worst = accepted.solid.expect("it has solids").quality.scaled_jacobian.value;
    assert!(pieces == 2 && (3060..3740).contains(&accepted.elements) && worst > 0.38, "a ball cut off its rod: {} pieces, {} elements, worst {}", pieces, accepted.elements, worst);
    // Layers far thinner than the arch of a ring's edge is high: sides a layer away from it have to bend as it does.
    let layered = "size 1/1\nthrough 200\nturn 60\nelements hex20";
    let (_, _, accepted) = done("turned/bearing_ring", layered).unwrap_or_else(|trouble| panic!("a ring of thin layers: {}", trouble));
    let least = accepted.solid.expect("it has solids").quality.evenness.expect("they bend").value;
    assert!(accepted.elements == 14000 && least > 0.7, "a ring of thin layers: {} elements, least determinant {}", accepted.elements, least);
    // Arcs of 60 degrees around close holes, beside corners that are narrower than an arch: middle nodes have to give way, in all layers alike.
    let narrow = "size 1/12\nthrough 2\nturn 60\nelements hex20";
    let (_, _, accepted) = done("prisms/tubesheet_61", narrow).unwrap_or_else(|trouble| panic!("a sheet with close holes: {}", trouble));
    let least = accepted.solid.expect("it has solids").quality.evenness.expect("they bend").value;
    assert!(least > 0.03, "a sheet with close holes: least determinant {}", least);
    // Nodes slide around the pulley's groove, and the middles that are chosen anew afterwards make the worst bent corner 0.38 where it had 0.44. So they have to go back.
    let (_, _, accepted) = meshed("turned/pulley", 10, "hex20").unwrap_or_else(|trouble| panic!("a pulley: {}", trouble));
    let least = accepted.solid.expect("it has solids").quality.evenness.expect("they bend").value;
    assert!(least > 0.56, "a pulley: least determinant {}", least);
    // Halfway along this shaft both rims of the wall in its holes are at the same places, since the number of layers is even. A side without a length can't keep that.
    let (_, _, accepted) = done("turned/center_drilled", "size 1/12\nelements hex8").unwrap_or_else(|trouble| panic!("a drilled shaft: {}", trouble));
    let worst = accepted.solid.expect("it has solids").quality.scaled_jacobian.value;
    assert!(worst > 0.44, "a drilled shaft: worst {}", worst);
    // The tips of a double cone are the worst corners, and nothing mends them. If nodes slide all the same, sides around the cone get uneven, and the mesh lacks 0.23% of the volume.
    let (_, _, accepted) = meshed("turned/cone_double", 10, "hex20").unwrap_or_else(|trouble| panic!("a double cone: {}", trouble));
    let volume = &accepted.measures[0];
    assert!(volume.of_mesh / volume.of_geometry > 0.9985, "a double cone: a volume of {} and not {}", volume.of_mesh, volume.of_geometry);
    // On an egg nodes that slide do make it better, from 0.5. But sides of 30 degrees explain 0.13% of the volume, and uneven ones lack more.
    let (_, _, accepted) = meshed("turned/egg", 10, "hex20").unwrap_or_else(|trouble| panic!("an egg: {}", trouble));
    let (volume, worst) = (&accepted.measures[0], accepted.solid.as_ref().expect("it has solids").quality.scaled_jacobian.value);
    assert!(volume.of_mesh / volume.of_geometry > 0.99875 && worst > 0.55, "an egg: a volume of {} and not {}, worst {}", volume.of_mesh, volume.of_geometry, worst);
    // At the sharp tips of this one the middles of sides give way. Nodes that slide there make corners of 0.21 out of 0.09, but with 0.96% too much volume.
    let (_, _, accepted) = meshed("prisms/cusps", 10, "hex20 wedge15").unwrap_or_else(|trouble| panic!("two tips: {}", trouble));
    let volume = &accepted.measures[0];
    assert!((volume.of_mesh / volume.of_geometry - 1.0).abs() < 1e-3, "two tips: a volume of {} and not {}", volume.of_mesh, volume.of_geometry);
    // Triangles across a whole knuckle would leave middle nodes off it, and the volume 0.24% too large.
    let (_, _, accepted) = done("vessels/head_flat", "size 1/12\nelements tet10").unwrap_or_else(|trouble| panic!("a flat head: {}", trouble));
    let volume = &accepted.measures[0];
    assert!((volume.of_mesh / volume.of_geometry - 1.0).abs() < 1e-5, "a flat head: a volume of {} and not {}", volume.of_mesh, volume.of_geometry);
    // A ridge within a face has a name of its own, however meshing ends there.
    let ridge = done("freeform/roof_in_one_face", "size 1/10\nelements tet4").err().expect("no triangle can lie on it");
    assert!(matches!(&ridge, Trouble::Fault(fault) if fault.reason.0 == "creased-surface" && fault.detail.contains("70 degrees")), "{}", ridge);
    assert!(wrong == 0, "{} results have changed", wrong);
    println!("parts: ok, {} meshed twice with {} elements, {} refused for the right reason", PARTS.len() + TETS.len(), all, REFUSED.len() + FAULTS.len() + 2);
}
