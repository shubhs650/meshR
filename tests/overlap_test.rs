//! crates: samples meshcheck mesh_core mesh_mixed io exact
//! build: release
//! Solids that are where others are, each meshed by itself. The checker takes them if the file names every pair, judges each solid as if it were alone, and
//! still sees what no pair excuses. The engine finds the pairs, and about how much they have in common.

use std::collections::BTreeSet;

use mesh_core::{Entity, Mesh};
use samples::joined::{block, both, faces_where, near, rolled, same};
use samples::{Fill, Random};

type Vector = [f64; 3];
/// Two corners of a box
type Bounds = [Vector; 2];

const FILLS: [Fill; 4] = [Fill::Tets, Fill::Hex, Fill::Wedges, Fill::Pyramids];

fn answer(mesh: &Mesh) -> String {
    match meshcheck::check(io::native(mesh).as_bytes()) {
        Ok(_) => "valid".to_string(),
        Err(refusals) => refusals.first[0].reason.to_string(),
    }
}

/// Some meshes in one file, whose bodies are 0, 1, 2 and so on
fn all(parts: &[Mesh]) -> Mesh {
    let mut whole = parts[0].clone();
    for (number, part) in parts.iter().enumerate().skip(1) {
        let named = |entity: Entity| match entity {
            Entity::Body(id) => Entity::Body(id + number as u32),
            Entity::Face(id) => Entity::Face(id + 100 * number as u32),
            Entity::Edge(id) => Entity::Edge(id + 100 * number as u32),
            Entity::Vertex(id) => Entity::Vertex(id + 100 * number as u32),
            Entity::Back(id) => Entity::Back(id + 100 * number as u32),
        };
        whole.append(part, &named);
    }
    whole
}

fn filled(fill: Fill, is_second_order: bool, cells: [usize; 3], [low, high]: Bounds) -> Mesh {
    block(fill, is_second_order, cells, low, high, &same)
}

/// How far two boxes go into each other in each direction. Below 0 it is how far they are apart.
fn depths(one: &Bounds, other: &Bounds) -> Vector {
    [0, 1, 2].map(|k| one[1][k].min(other[1][k]) - one[0][k].max(other[0][k]))
}

/// Boxes at random places. Some of their sides are in one plane, and some boxes are there twice, since that is how parts are drawn.
fn random_boxes(random: &mut Random, count: usize) -> Vec<Bounds> {
    let mut boxes: Vec<Bounds> = Vec::new();
    for _ in 0..count {
        let round = |x: i64| x as f64 / 4.0;
        let low = [0, 1, 2].map(|_| round(random.around(7)));
        let own = [low, [0, 1, 2].map(|k| low[k] + round(3 + random.around(2).abs() * 2))];
        boxes.push(if !boxes.is_empty() && random.around(20) == 0 { boxes[0] } else { own });
    }
    boxes
}

fn pairs_of(boxes: &[Bounds], holds: &dyn Fn(Vector) -> bool) -> Vec<[u32; 2]> {
    let count = boxes.len();
    (0..count).flat_map(|a| (a + 1..count).map(move |b| [a, b])).filter(|&[a, b]| holds(depths(&boxes[a], &boxes[b]))).map(|pair| pair.map(|k| k as u32)).collect()
}

/// Boxes by themselves: what overlaps is known, so the engine has to find just that, and the checker has to miss every pair that isn't named.
fn random_places(random: &mut Random) {
    let (mut pairs, mut left_out, mut touching) = (0, 0, 0);
    for round in 0..120 {
        let boxes = random_boxes(random, 2 + round % 5);
        let is_second_order = round % 3 == 2;
        let parts: Vec<Mesh> = boxes.iter().enumerate().map(|(number, own)| {
            let fill = FILLS[(round + number) % if is_second_order { 3 } else { 4 }];
            filled(fill, is_second_order, [1 + number % 3, 2, 1 + round % 2], *own)
        }).collect();
        let mut mesh = all(&parts);
        let loose: Vec<u32> = (0..boxes.len() as u32).collect();
        let found = mesh_mixed::overlaps(&mesh, &loose);
        let known = pairs_of(&boxes, &|depth| depth.iter().all(|&x| x > 0.0));
        let near = pairs_of(&boxes, &|depth| depth.iter().all(|&x| x >= 0.0));
        let named: Vec<[u32; 2]> = found.iter().map(|own| own.bodies).collect();
        assert_eq!(named, near, "round {}: {:?}", round, boxes);
        for own in &found {
            let [a, b] = own.bodies.map(|body| boxes[body as usize]);
            let true_volume: f64 = depths(&a, &b).iter().product();
            assert!((own.volume - true_volume).abs() <= 0.04 * true_volume, "round {}: {} and not {}", round, own.volume, true_volume);
            assert!([a, b].iter().all(|own_box| (0..3).all(|k| own.at[k] >= own_box[0][k] - 1e-6 && own.at[k] <= own_box[1][k] + 1e-6)), "{:?} isn't in both", own.at);
        }
        mesh.overlaps = named;
        assert_eq!(answer(&mesh), "valid", "round {}: {:?}", round, boxes);
        for pair in &known {
            let mut other = mesh.clone();
            other.overlaps.retain(|own| own != pair);
            assert_ne!(answer(&other), "valid", "round {}: nobody said that {:?} overlap in {:?}", round, pair, boxes);
            left_out += 1;
        }
        // Boxes that only touch have facets in one place, or nodes, or a side in a face. All of that is an accident if nobody names it.
        for pair in near.iter().filter(|pair| !known.contains(pair)) {
            let mut other = mesh.clone();
            other.overlaps.retain(|own| own != pair);
            let answer = answer(&other);
            touching += (answer != "valid") as usize;
            // Two nodes in one place are never right there, even if both bodies overlap with a third one.
            let places = pair.map(|body| parts[body as usize].nodes().iter().copied().collect::<BTreeSet<_>>());
            assert!(answer != "valid" || places[0].is_disjoint(&places[1]), "round {}: {:?} have nodes in one place in {:?}", round, pair, boxes);
        }
        pairs += near.len();
    }
    assert!(left_out > 120 && touching > 20, "{} {}", left_out, touching);
    println!("  boxes at random: {} pairs found and accepted, {} of them refused if they aren't named, and {} that touch", pairs, left_out, touching);
}

/// Pieces of pipes around one axis, whose chords don't lie on each other. What two have in common is one more piece, so its volume is known.
fn pipes() {
    let (mut worst, mut curved): (f64, f64) = (0.0, 0.0);
    // The angle of each in units of 0.8, the length, and the radius less 0.5, each from and to
    let one: Bounds = [[-1.0, 0.0, 0.5], [1.0, 2.0, 1.0]];
    for (other, is_touching) in [
        ([[-0.6, 0.5, 0.8], [1.3, 2.5, 1.4]], false), ([[-0.5, 0.5, 0.0], [0.5, 1.5, 2.0]], false), ([[-0.5, 0.5, 0.6], [0.7, 1.5, 0.9]], false), ([[-1.0, 0.0, 0.5], [1.0, 2.0, 1.0]], false),
        ([[-0.6, 0.5, 1.0], [0.8, 1.5, 1.5]], true), ([[-0.6, 2.0, 0.7], [0.8, 3.0, 1.5]], true),
    ] {
        for (fills, is_second_order, fine) in [([Fill::Tets, Fill::Hex], false, 2), ([Fill::Hex, Fill::Wedges], true, 1), ([Fill::Wedges, Fill::Tets], true, 2)] {
            let depth = depths(&one, &other);
            let middle = 0.5 + 0.5 * (one[0][2].max(other[0][2]) + one[1][2].min(other[1][2]));
            let known = 0.8 * depth[0] * depth[1] * depth[2] * middle;
            let made = |fill: Fill, cells: [usize; 3], [low, high]: Bounds| block(fill, is_second_order, cells.map(|count| count * fine), low, high, &rolled);
            let mut mesh = all(&[made(fills[0], [4, 2, 1], one), made(fills[1], [5, 3, 1], other)]);
            let found = mesh_mixed::overlaps(&mesh, &[0, 1]);
            assert_eq!(found.len(), 1, "{:?} with {:?}", other, fills);
            let own = found[0];
            if is_touching {
                assert!(own.volume <= 0.03, "{:?}", own);
                curved = curved.max(own.volume);
            } else {
                let off = own.volume / known - 1.0;
                worst = worst.max(off.abs());
                assert!(off.abs() < 0.08, "{} and not {}: {:?} with {:?}", own.volume, known, other, fills);
            }
            // The place is in both, up to the chords.
            let at = [own.at[0].atan2(own.at[2]) / 0.8, own.at[1], own.at[0].hypot(own.at[2]) - 0.5];
            assert!([one, other].iter().all(|around| (0..3).all(|k| at[k] >= around[0][k] - 0.05 && at[k] <= around[1][k] + 0.05)), "{:?}", at);
            assert!(is_touching || answer(&mesh) != "valid", "nobody said that they overlap");
            mesh.overlaps = vec![[0, 1]];
            assert_eq!(answer(&mesh), "valid", "{:?} with {:?}", other, fills);
        }
    }
    // Further apart than the chords go
    for second in [false, true] {
        let [near, far] = [[[-0.6, 0.5, 1.2], [0.8, 1.5, 1.5]], [[-0.6, 2.1, 0.7], [0.8, 3.0, 1.5]]];
        for other in [near, far] {
            let mesh = all(&[one, other].map(|[low, high]| block(Fill::Hex, second, [6, 2, 1], low, high, &rolled)));
            assert_eq!(mesh_mixed::overlaps(&mesh, &[0, 1]), Vec::new());
            assert_eq!(answer(&mesh), "valid");
        }
    }
    println!("  pieces of pipes: common volumes are at most {:.1}% off, and {:.4} where they only touch", 100.0 * worst, curved);
}

/// A round piece whose curved face reaches a flat one only between its nodes. The engine has to name the pair, though the flat pieces that it looks at are apart, since the
/// checker can't show that the faces are.
fn bulges() {
    // The piece goes from -0.65 to 0.95 in units of 0.8, and the top is at 0, an eighth from the middle of its facet, where no piece has a corner.
    let round = |second: bool| block(Fill::Hex, second, [4, 2, 1], [-0.65, 0.0, 0.5], [0.95, 2.0, 1.0], &rolled);
    for (second, high, is_near) in [(true, 1.4999, true), (true, 1.4995, true), (true, 1.51, false), (false, 1.51, false)] {
        let mut mesh = all(&[round(second), filled(Fill::Hex, second, [1; 3], [[-2.0, -1.0, high], [2.0, 3.0, 2.5]])]);
        let found = mesh_mixed::overlaps(&mesh, &[0, 1]);
        assert_eq!(!found.is_empty(), is_near, "{} at {}: {:?}", second, high, found);
        assert_eq!(answer(&mesh) == "valid", !is_near, "{} at {}", second, high);
        if is_near {
            mesh.overlaps = vec![[0, 1]];
            assert_eq!(answer(&mesh), "valid", "{} at {}", second, high);
        }
    }
}

/// What no pair excuses
fn faults() -> usize {
    let boxes: [Bounds; 3] = [[[0.0; 3], [2.0; 3]], [[1.0; 3], [3.0; 3]], [[1.5, 1.5, -1.0], [2.5, 2.5, 4.0]]];
    let mut kinds = 0;
    for fill in FILLS {
        let parts: Vec<Mesh> = boxes.iter().map(|own| filled(fill, false, [2; 3], *own)).collect();
        let whole = all(&parts);
        let mut refused = |what: &str, reason: &str, damage: &dyn Fn(&mut Mesh)| {
            let mut mesh = whole.clone();
            mesh.overlaps = vec![[0, 1], [0, 2], [1, 2]];
            damage(&mut mesh);
            assert_eq!(answer(&mesh), reason, "{} with {:?}", what, fill);
            kinds += (reason != "valid") as usize;
        };
        refused("nothing", "valid", &|_| {});
        refused("a pair the wrong way round", "bad-overlap", &|mesh| mesh.overlaps[1] = [2, 0]);
        refused("a pair twice", "bad-overlap", &|mesh| mesh.overlaps.push([0, 1]));
        refused("a body with itself", "bad-overlap", &|mesh| mesh.overlaps.push([1, 1]));
        refused("a body that isn't there", "bad-overlap", &|mesh| mesh.overlaps.push([1, 7]));
        // An element of the third body turned inside out, and a node of it that is moved through a face
        refused("an element inside out", "inverted-element", &|mesh| {
            let node = (0..mesh.nodes().len() as u32).rev().find(|&node| {
                let at = mesh.position(node);
                near(at[0], 2.0) && near(at[1], 2.0) && near(at[2], 1.5)
            }).expect("the third body has it in its middle");
            let point = mesh.frame.snap([2.0, 2.0, 9.0]).expect("it is there");
            mesh.set_node(node, point);
        });
        // Bodies 1 and 2 share a node. It would hold them together, whatever is said of the pair.
        let mut mesh = whole.clone();
        mesh.overlaps = vec![[0, 1], [0, 2], [1, 2]];
        let other = filled(fill, false, [2; 3], [[3.0; 3], [4.0; 3]]);
        let corner = (0..mesh.nodes().len() as u32).find(|&node| mesh.position(node).iter().all(|&x| near(x, 3.0))).expect("a corner of the second box");
        let own = (0..other.nodes().len() as u32).find(|&node| other.position(node).iter().all(|&x| near(x, 3.0))).expect("its first corner");
        let named = |entity: Entity| match entity {
            Entity::Body(_) => Entity::Body(3),
            Entity::Face(id) => Entity::Face(id + 300),
            Entity::Edge(id) => Entity::Edge(id + 300),
            Entity::Vertex(id) => Entity::Vertex(id + 300),
            Entity::Back(id) => Entity::Back(id + 300),
        };
        mesh.append_onto(&other, &named, &[(own, corner)].into_iter().collect());
        mesh.overlaps.push([1, 3]);
        assert_eq!(answer(&mesh), "bad-overlap", "a node of both, with {:?}", fill);
        kinds += 1;
    }
    // A crack in a body that overlaps with another one: some elements get nodes of their own at a place where others have theirs.
    let halves = [[[0.0; 3], [1.0, 2.0, 2.0]], [[1.0, 0.0, 0.0], [2.0; 3]]].map(|own| filled(Fill::Tets, false, [1, 2, 2], own));
    let mut split = all(&[halves[0].clone(), filled(Fill::Tets, false, [2; 3], boxes[1]), halves[1].clone()]);
    split.regions.iter_mut().for_each(|region| if region.body == 2 {
        (region.body, region.entity) = (0, Entity::Body(0));
    });
    split.facets.iter_mut().flat_map(|facet| [&mut facet.front, &mut facet.back]).for_each(|side| if *side == Some(2) { *side = Some(0) });
    split.measures.retain(|measure| measure.entity != Entity::Body(2));
    split.measures.iter_mut().for_each(|measure| if measure.entity == Entity::Body(0) { measure.value = 8.0 });
    split.overlaps = vec![[0, 1]];
    assert_eq!(answer(&split), "coincident-nodes", "a crack in a body that overlaps with another one");
    // A pair that is named doesn't excuse another one, nor a body that runs into itself.
    let parts = [filled(Fill::Tets, false, [2; 3], boxes[0]), filled(Fill::Tets, false, [2; 3], boxes[1])];
    let mut cracked = both(&parts[0], &parts[1]);
    cracked.regions.iter_mut().for_each(|region| region.body = 0);
    cracked.regions.iter_mut().for_each(|region| region.entity = Entity::Body(0));
    cracked.facets.iter_mut().for_each(|facet| {
        facet.front = facet.front.map(|_| 0);
        facet.back = facet.back.map(|_| 0);
    });
    cracked.measures.retain(|measure| measure.entity != Entity::Body(100));
    assert_ne!(answer(&cracked), "valid", "one body that runs into itself");
    kinds + 2
}

/// Two solids with faces in one plane, tied there, and a third one that is in the place of both
fn beside_a_tie() {
    let mut mesh = all(&[
        filled(Fill::Tets, false, [2; 3], [[0.0; 3], [2.0; 3]]), filled(Fill::Tets, false, [3; 3], [[0.0, 0.0, 2.0], [2.0, 2.0, 4.0]]),
        filled(Fill::Hex, false, [1, 1, 3], [[0.5, 0.5, 1.0], [1.5, 1.5, 3.0]]),
    ]);
    let level = faces_where(&mesh, &|at| near(at[2], 2.0));
    let (second, first): (Vec<u32>, Vec<u32>) = level.into_iter().partition(|&face| face < 100);
    mesh.ties.push(mesh_core::Tie { first, second, tolerance: 1e-6 });
    let found: BTreeSet<[u32; 2]> = mesh_mixed::overlaps(&mesh, &[0, 1, 2]).into_iter().map(|own| own.bodies).collect();
    assert!(found.contains(&[0, 2]) && found.contains(&[1, 2]));
    mesh.overlaps = vec![[0, 2], [1, 2]];
    assert_eq!(answer(&mesh), "valid");
    mesh.overlaps.pop();
    assert_ne!(answer(&mesh), "valid");
}

fn main() {
    let mut random = Random(41);
    random_places(&mut random);
    pipes();
    bulges();
    beside_a_tie();
    let kinds = faults();
    println!("overlap: ok, {} faults are refused for the right reason", kinds);
}
