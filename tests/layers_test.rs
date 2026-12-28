//! crates: arena fault geom_api geom_shape geom_model prep partition survey pipeline checked meshcheck model_samples step_samples
//! build: release
//! Solids of layers with different outlines: they are cut between their layers, each outline is carried through all of them, and hexahedra fill them.

use std::f64::consts::PI;

use checked::mesh_checked;
use geom_api::{BodyKind, Geometry};
use geom_model::Model;
use geom_shape::{Basic, Kind, Place, Surface};
use model_samples::{Maker, Side, Z, changed, fits, reversed, volume};
use partition::{NOTHING_TO_CUT, cut_layers, decompose};
use pipeline::{Filling, Order, Request, Steps};
use prep::Work;
use step_samples::Random;
use survey::Wishes;

fn rectangle([x, y]: [f64; 2], [p, q]: [f64; 2]) -> Vec<Side> {
    [[x, y, 0.0], [p, y, 0.0], [p, q, 0.0], [x, q, 0.0]].map(Side::Straight).to_vec()
}

/// A slot with round ends, along x
fn slot([x, y]: [f64; 2], p: f64, radius: f64) -> Vec<Side> {
    vec![
        Side::Straight([x, y - radius, 0.0]), Side::Around([p, y - radius, 0.0], [p, y, 0.0], true),
        Side::Straight([p, y + radius, 0.0]), Side::Around([x, y + radius, 0.0], [x, y, 0.0], true),
    ]
}

/// A round outline of two halves
fn round([x, y]: [f64; 2], radius: f64) -> Vec<Side> {
    [1.0, -1.0].map(|side| Side::Around([x + side * radius, y, 0.0], [x, y, 0.0], true)).to_vec()
}

/// A plate of 4 by 3 by 1, on which pockets, bosses and holes are put one after the other
struct Plate {
    maker: Maker,
    inwards: Vec<usize>,
}

const BELOW: usize = 0;
const ABOVE: usize = 1;

impl Plate {
    fn new() -> Plate {
        let mut maker = Maker::default();
        maker.block([4.0, 3.0, 1.0], [Vec::new(), Vec::new()]);
        Plate { maker, inwards: Vec::new() }
    }

    /// With another plate of 5 by 3 by 0.5 on top, which sticks out on one side
    fn stepped() -> Plate {
        let mut maker = Maker::default();
        maker.flat("below", &[[0.0, 0.0, 0.0], [0.0, 3.0, 0.0], [4.0, 3.0, 0.0], [4.0, 0.0, 0.0]], Vec::new());
        maker.flat("above", &[[0.0, 0.0, 1.5], [5.0, 0.0, 1.5], [5.0, 3.0, 1.5], [0.0, 3.0, 1.5]], Vec::new());
        maker.flat("step", &[[4.0, 0.0, 1.0], [4.0, 3.0, 1.0], [5.0, 3.0, 1.0], [5.0, 0.0, 1.0]], Vec::new());
        for (x, [low, high]) in [(4.0, [0.0, 1.0]), (5.0, [1.0, 1.5])] {
            maker.flat("right", &[[x, 0.0, low], [x, 3.0, low], [x, 3.0, high], [x, 0.0, high]], Vec::new());
        }
        maker.flat("left", &[[0.0, 0.0, 0.0], [0.0, 0.0, 1.5], [0.0, 3.0, 1.5], [0.0, 3.0, 0.0]], Vec::new());
        let outline = [[0.0, 0.0], [4.0, 0.0], [4.0, 1.0], [5.0, 1.0], [5.0, 1.5], [0.0, 1.5]];
        maker.flat("front", &outline.map(|[x, z]| [x, 0.0, z]), Vec::new());
        maker.flat("back", &[5, 4, 3, 2, 1, 0].map(|k: usize| [outline[k][0], 3.0, outline[k][1]]), Vec::new());
        Plate { maker, inwards: Vec::new() }
    }

    /// Adds the sides over an outline between two heights, and an end where it isn't open towards a face. The faces at its ends come back.
    fn add(&mut self, outline: &[Side], heights: [f64; 2], towards: [Option<usize>; 2], is_hollow: bool) -> [usize; 2] {
        let first = self.maker.draft.faces.len();
        self.maker.prism_between(outline, heights);
        let mut ends = [first, first + 1];
        for end in [1, 0] {
            let Some(other) = towards[end] else { continue };
            let own = self.maker.draft.faces.remove(first + end);
            // Normals of both faces are along z, so they are alike or opposite.
            let normal = |face: &geom_model::DraftFace| match &face.surface {
                geom_shape::Surface::Basic(basic) => basic.place.z[2],
                _ => panic!("it is flat"),
            };
            let is_alike = normal(&own) * normal(&self.maker.draft.faces[other]) > 0.0;
            self.maker.draft.faces[other].loops.push(if is_alike { reversed(&own.loops[0]) } else { own.loops[0].clone() });
            if end == 0 {
                ends[1] = first;
            }
            ends[end] = other;
        }
        if is_hollow {
            self.inwards.extend(first..self.maker.draft.faces.len());
        }
        ends
    }

    fn finished(mut self, name: &str) -> Model {
        self.maker.body(name, BodyKind::Solid, &self.inwards);
        self.maker.finished(name)
    }
}

/// The first plate with a hole of 0.25 that widens to 0.45 at the top, and a block of 2 by 3 by 0.4 on one half whose wall goes through the middle of it
fn countersunk() -> Model {
    let mut maker = Maker::default();
    let ring = |maker: &mut Maker, z: f64, radius: f64| {
        let [low, high] = [-radius, radius].map(|y| [2.0, 1.5 + y, z]);
        [maker.arc([2.0, 1.5, z], Z, low, high), maker.arc([2.0, 1.5, z], Z, high, low)]
    };
    let hole = [(0.0, 0.25), (0.7, 0.25), (1.0, 0.45)];
    let rings = hole.map(|(z, radius)| ring(&mut maker, z, radius));
    maker.flat("below", &[[0.0; 3], [0.0, 3.0, 0.0], [4.0, 3.0, 0.0], [4.0, 0.0, 0.0]], vec![rings[0].to_vec()]);
    let around = [[0.0, 0.0], [4.0, 0.0], [4.0, 3.0], [0.0, 3.0]];
    for k in 0..4 {
        let ([x, y], [p, q]) = (around[k], around[(k + 1) % 4]);
        let mut corners = vec![[x, y, 0.0], [p, q, 0.0], [p, q, 1.0], [x, y, 1.0]];
        if k % 2 == 0 {
            corners.insert(3, [2.0, y, 1.0]);
        }
        maker.flat("side", &corners, Vec::new());
    }
    let first = maker.draft.faces.len();
    let cone = Surface::Basic(Basic { place: Place::at([2.0, 1.5, 0.7]), kind: Kind::Cone { radius: 0.25, slope: 0.2 / 0.3 } });
    maker.face("hole", model_samples::cylinder([2.0, 1.5, 0.0], Z, 0.25), vec![rings[0].to_vec(), reversed(&rings[1])]);
    maker.face("slope", cone, vec![rings[1].to_vec(), reversed(&rings[2])]);
    let corners = [[2.0, 1.95, 1.0], [2.0, 3.0, 1.0], [2.0, 0.0, 1.0], [2.0, 1.05, 1.0]];
    let upper = [
        Side::Straight([0.0; 3]), Side::Straight([2.0, 0.0, 0.0]), Side::Around([2.0, 1.05, 0.0], [2.0, 1.5, 0.0], false), Side::Straight([2.0, 1.95, 0.0]),
        Side::Straight([2.0, 3.0, 0.0]), Side::Straight([0.0, 3.0, 0.0]),
    ];
    let block = maker.prism_between(&upper, [1.0, 1.4]);
    maker.draft.faces.remove(block[0]);
    let mut outline = vec![maker.line(corners[2], [4.0, 0.0, 1.0]), maker.line([4.0, 0.0, 1.0], [4.0, 3.0, 1.0]), maker.line([4.0, 3.0, 1.0], corners[1]), maker.line(corners[1], corners[0])];
    outline.extend(reversed(&rings[2][..1]));
    outline.push(maker.line(corners[3], corners[2]));
    maker.face("above", model_samples::plane([0.0, 0.0, 1.0], Z), vec![outline]);
    maker.body("countersunk", BodyKind::Solid, &[first, first + 1, block[4] - 1]);
    maker.finished("countersunk")
}

struct Case {
    name: &'static str,
    model: Model,
    volume: f64,
    pieces: usize,
    /// How many elements of about 0.21 there are. No layer is a whole number and a half of them high, where a rounding would decide, and the least scaled Jacobian, up to a tenth
    elements: usize,
    worst: f64,
}

fn cases() -> Vec<Case> {
    let mut cases = Vec::new();
    let mut add = |name: &'static str, volume: f64, pieces: usize, elements: usize, worst: f64, build: &dyn Fn(&mut Plate)| {
        let mut plate = if name.starts_with("a step") { Plate::stepped() } else { Plate::new() };
        build(&mut plate);
        cases.push(Case { name, model: plate.finished(name), volume, pieces, elements, worst });
    };
    add("a pocket above and a boss below that cross", 12.0 - 0.6 + 1.2, 3, 1450, 0.74, &|plate| {
        plate.add(&rectangle([0.5, 0.5], [2.5, 1.5]), [0.7, 1.0], [None, Some(ABOVE)], true);
        plate.add(&rectangle([1.5, 1.0], [3.5, 2.5]), [-0.4, 0.0], [None, Some(BELOW)], false);
    });
    add("pockets on both sides whose outlines have parts in common", 12.0 - 1.2, 3, 1524, 0.75, &|plate| {
        plate.add(&rectangle([0.5, 0.5], [2.5, 1.5]), [0.7, 1.0], [None, Some(ABOVE)], true);
        plate.add(&rectangle([1.5, 0.5], [3.5, 1.5]), [0.0, 0.3], [Some(BELOW), None], true);
    });
    add("a slot above a round boss", 12.0 - 0.3 * (2.0 + 0.25 * PI) + 0.3 * 0.64 * PI, 3, 1480, 0.56, &|plate| {
        plate.add(&slot([1.0, 1.5], 3.0, 0.5), [0.7, 1.0], [None, Some(ABOVE)], true);
        plate.add(&round([3.0, 1.6], 0.8), [-0.3, 0.0], [None, Some(BELOW)], false);
    });
    add("a pocket in a pocket with a hole through its floor, and a slot below", 12.0 - 0.9 - 0.2 * 1.0 - 0.5 * 0.04 * PI - 0.2 * (1.0 + 0.0625 * PI), 4, 3590, 0.55, &|plate| {
        let [floor, _] = plate.add(&rectangle([0.5, 0.5], [2.5, 2.0]), [0.7, 1.0], [None, Some(ABOVE)], true);
        let [second, _] = plate.add(&rectangle([0.8, 0.8], [1.8, 1.8]), [0.5, 0.7], [None, Some(floor)], true);
        plate.add(&round([1.2, 1.2], 0.2), [0.0, 0.5], [Some(BELOW), Some(second)], true);
        plate.add(&slot([1.7, 1.2], 3.7, 0.25), [0.0, 0.2], [Some(BELOW), None], true);
    });
    // Beside the edge of the step nothing is drawn on the plate below, but its outline has two more corners there.
    add("a step with a pocket beside its edge", 19.5 - 0.18, 3, 2811, 0.75, &|plate| {
        plate.add(&rectangle([4.0, 1.0], [4.6, 2.0]), [1.2, 1.5], [None, Some(ABOVE)], true);
    });
    // The wall of the block ends at the wide end of the slope, and further down its line has to go on to the narrow end.
    let hole = PI * (0.0625 * 0.7 + 0.1 * (0.0625 + 0.2025 + 0.1125));
    cases.push(Case { name: "a countersunk hole under the wall of a block", model: countersunk(), volume: 12.0 - hole + 0.4 * (6.0 - 0.10125 * PI), pieces: 3, elements: 2490, worst: 0.45 });
    cases
}

/// What has no layers along a direction stays as it was, and the reason says why.
fn refusals(model: &Model) {
    let before = (volume(model), model.topology().faces.len());
    let mut work = Work::new(model.clone(), Vec::new());
    for way in [[1.0, 0.0, 0.0], [0.6, 0.0, 0.8], [0.0; 3]] {
        let fault = cut_layers(&mut work, &[0], way).err().unwrap_or_else(|| panic!("layers were cut along {:?}", way));
        assert!(fault.reason == NOTHING_TO_CUT, "{:?}: {}", way, fault);
        assert_eq!((volume(work.model()), work.model().topology().faces.len()), before);
    }
}

fn main() {
    let mut random = Random(5);
    let (mut meshes, mut count) = (0, 0);
    let cases = cases();
    for case in &cases {
        assert!((volume(&case.model) - case.volume).abs() < 1e-9 * case.volume, "{}: a volume of {} and not {}", case.name, volume(&case.model), case.volume);
        for seed in 0..4u64 {
            let (size, place) = ([1.0, 700.0, 0.03, 1.0][seed as usize], random.place());
            let model = if seed == 0 { case.model.clone() } else { changed(&case.model, &place, size, seed) };
            let up = if seed == 0 { Z } else { place.direction(Z) };
            let what = format!("{}, seed {}", case.name, seed);
            let mut work = Work::new(model.clone(), Vec::new());
            cut_layers(&mut work, &[0], up).unwrap_or_else(|fault| panic!("{}: {}", what, fault));
            let now = work.model();
            assert!(work.open().is_empty() && now.topology().faults().is_empty(), "{}: {:?} {:?}", what, work.open(), now.topology().faults());
            fits(&what, now);
            let found = now.topology().bodies.len();
            assert!(found == case.pieces, "{}: {} pieces and not {}", what, found, case.pieces);
            assert!((volume(now) / size.powi(3) - case.volume).abs() < 1e-7 * case.volume, "{}: a volume of {}", what, volume(now));
            for order in [Order::First, Order::Second] {
                let request = Request { order, filling: Filling::Hexes, ..Request::with(Wishes::new(0.21 * size)) };
                let checked = mesh_checked(now, &request).unwrap_or_else(|trouble| panic!("{}: {}", what, trouble));
                let elements = checked.made.mesh.element_count();
                let least = checked.accepted.solid.expect("it is solid").quality.scaled_jacobian.value;
                let is_same = elements.abs_diff(case.elements) * 10 <= case.elements && least >= case.worst;
                assert!(is_same, "{} {:?}: {} elements and scaled Jacobians from {:.3}, and not {} and {}", what, order, elements, least, case.elements, case.worst);
                meshes += 1;
            }
            // The search for cuts finds these layers, or something else that can be swept.
            let mut work = Work::new(model.clone(), Vec::new());
            let cuts = decompose(&mut work, &[0], &|model, body| pipeline::strain(model, body, 0.21 * size, Steps::Even)).unwrap_or_else(|fault| panic!("{}: {}", what, fault));
            let bodies = work.model().topology().bodies.ids();
            let strains: Vec<f64> = bodies.map(|body| pipeline::strain(work.model(), body, 0.21 * size, Steps::Even).unwrap_or_else(|fault| panic!("{}: {}", what, fault))).collect();
            assert!(strains.iter().all(|&strain| strain <= 1.0) && !cuts.is_empty(), "{}: strains of {:?} after {:?}", what, strains, cuts);
            assert!((volume(work.model()) / size.powi(3) - case.volume).abs() < 1e-7 * case.volume, "{}: a volume of {}", what, volume(work.model()));
            println!("{}: {:?}", what, cuts);
            count += 1;
        }
    }
    refusals(&cases[2].model);
    println!("layers: ok, {} solids and {} meshes", count, meshes);
}
