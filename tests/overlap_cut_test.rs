//! crates: arena fault geom_api geom_shape geom_model virtual_topo prep partition model_samples step_samples
//! build: release
//! Solids that are in the same place somewhere, of which one loses that part. What each has left is known, or the step has to refuse.

use geom_api::Geometry;
use geom_api::vector::{Vector, cross, unit};
use geom_model::Model;
use geom_shape::Place;
use model_samples::{bar, boxed, changed, fits, together};
use partition::{NOTHING_OVERLAPS, OVERLAP_UNCLEAR, part_overlaps};
use prep::Work;
use step_samples::Random;

type Bounds = [Vector; 2];

/// How far apart lines may be and still be one
const TOLERANCE: f64 = 1e-3;

fn volume([low, high]: &Bounds) -> f64 {
    (0..3).map(|k| high[k] - low[k]).product()
}

/// One of the first whole numbers
fn number(random: &mut Random, count: usize) -> usize {
    (((random.next() + 1.0) / 2.0 * count as f64) as usize).min(count - 1)
}

/// What each box has left: every place belongs to the strongest box there. One that is kept is stronger, then the smaller one, then the first one.
fn shares(boxes: &[Bounds], kept: &[usize]) -> Vec<f64> {
    let levels: [Vec<f64>; 3] = [0, 1, 2].map(|k| {
        let mut own: Vec<f64> = boxes.iter().flat_map(|[low, high]| [low[k], high[k]]).collect();
        own.sort_by(f64::total_cmp);
        own.dedup();
        own
    });
    let mut left = vec![0.0; boxes.len()];
    for x in levels[0].windows(2) {
        for y in levels[1].windows(2) {
            for z in levels[2].windows(2) {
                let cell: Bounds = [[x[0], y[0], z[0]], [x[1], y[1], z[1]]];
                let holds = |own: &Bounds| (0..3).all(|k| own[0][k] <= cell[0][k] && cell[1][k] <= own[1][k]);
                let strongest = (0..boxes.len()).filter(|&one| holds(&boxes[one])).min_by(|&a, &b| {
                    kept.contains(&b).cmp(&kept.contains(&a)).then(volume(&boxes[a]).total_cmp(&volume(&boxes[b]))).then(a.cmp(&b))
                });
                if let Some(own) = strongest {
                    left[own] += volume(&cell);
                }
            }
        }
    }
    left
}

/// What each solid has left after the step, by its number before it
fn left(work: &Work, count: usize) -> Vec<f64> {
    let model = work.model();
    let mut found = vec![0.0; count];
    for (body, from) in model.topology().bodies.ids().zip(work.followed()) {
        assert_eq!(from.len(), 1);
        found[from[0]] += model.volume(body).value;
    }
    found
}

fn cut(model: &Model, kept: &[usize]) -> Result<Work, fault::Fault> {
    let mut work = Work::new(model.clone(), Vec::new());
    work.follow_bodies();
    let bodies: Vec<usize> = (0..model.topology().bodies.len()).collect();
    part_overlaps(&mut work, &bodies, kept, TOLERANCE)?;
    Ok(work)
}

fn blocks(boxes: &[Bounds]) -> Model {
    together(&boxes.iter().enumerate().map(|(number, own)| boxed(&format!("box {}", number), &[*own])).collect::<Vec<_>>())
}

fn are_right(what: &str, boxes: &[Bounds], kept: &[usize]) {
    let wanted = shares(boxes, kept);
    let model = blocks(boxes);
    match cut(&model, kept) {
        Err(fault) => assert!(fault.reason == NOTHING_OVERLAPS && boxes.iter().zip(&wanted).all(|(own, left)| (volume(own) - left).abs() < 1e-9), "{}: {}", what, fault),
        Ok(mut work) => {
            assert!(work.open().is_empty() && work.model().topology().faults().is_empty(), "{}: {:?}", what, work.open());
            fits(what, work.model());
            let found = left(&work, boxes.len());
            assert!(found.iter().zip(&wanted).all(|(a, b)| (a - b).abs() < 1e-7), "{}: {:?} and not {:?}", what, found, wanted);
            // It is one step, which can be taken back.
            assert!(work.undo() && work.model().topology().faces.len() == model.topology().faces.len());
        }
    }
}

/// Boxes whose shares are worked out cell by cell
fn boxes_are_right(random: &mut Random) -> usize {
    // The first one is cut into two pieces by the second one, and loses one of them and some of the other one to the third.
    let pieces: [Bounds; 3] = [[[0.0; 3], [100.0, 2.0, 2.0]], [[4.0, -4.0, -4.0], [6.0, 6.0, 6.0]], [[-1.0, -0.5, -0.5], [8.0, 2.5, 2.5]]];
    are_right("the shorter piece is lost completely", &pieces, &[]);
    are_right("the second one is kept", &pieces, &[1]);
    let longer: [Bounds; 3] = [pieces[0], [[4.0, -20.0, -20.0], [6.0, 20.0, 20.0]], [[3.0, -0.5, -0.5], [101.0, 2.5, 2.5]]];
    are_right("the longer piece is lost completely", &longer, &[1, 2]);
    // The first one to lose something gets faces with both of the others, which are then on the same side of one face before their own turn comes.
    let three: [Bounds; 3] = [[[1.0, 0.0, 3.0], [3.5, 1.0, 6.0]], [[0.0, 0.0, 3.0], [2.5, 0.5, 3.5]], [[0.5, 0.0, 2.5], [1.5, 3.0, 5.0]]];
    are_right("two solids on one side of a face of a third one", &three, &[]);
    // The larger one loses, and with `kept` the smaller one.
    let two: [Bounds; 2] = [[[0.0; 3], [2.0; 3]], [[1.0; 3], [4.0; 3]]];
    assert_eq!(shares(&two, &[]), [8.0, 26.0]);
    assert_eq!(shares(&two, &[1]), [7.0, 27.0]);
    are_right("two boxes", &two, &[]);
    are_right("two boxes, and the larger one is kept", &two, &[1]);
    let rounds = 150;
    for round in 0..rounds {
        let boxes: Vec<Bounds> = (0..2 + round % 4).map(|_| {
            let low = [0, 1, 2].map(|_| number(random, 8) as f64 / 2.0);
            [low, [0, 1, 2].map(|k| low[k] + 0.5 + number(random, 6) as f64 / 2.0)]
        }).collect();
        let kept: Vec<usize> = if round % 3 == 0 { vec![round % boxes.len()] } else { Vec::new() };
        are_right(&format!("round {}: {:?}, kept {:?}", round, boxes, kept), &boxes, &kept);
    }
    rounds + 6
}

/// A solid of which one side is missing: whatever loses its part to it would be open there, so nothing may come out.
fn open_ones() -> usize {
    let two = blocks(&[[[0.0; 3], [4.0; 3]], [[1.0, 1.0, 3.0], [2.0, 2.0, 5.0]]]);
    let mut refused = 0;
    for missing in 0..6 {
        let mut draft = two.draft();
        draft.bodies[1].shells[0].remove(missing);
        let done = draft.finish().expect("it can be put together");
        let mut work = Work::new(done.model, done.open);
        let answer = part_overlaps(&mut work, &[0, 1], &[], TOLERANCE);
        // The first solid only loses what is within it, so the side above it isn't needed.
        match answer {
            Err(fault) => {
                assert!(fault.reason == OVERLAP_UNCLEAR, "{}", fault);
                refused += 1;
            }
            Ok(_) => assert!((work.model().volume(work.model().topology().bodies.ids().next().expect("two bodies")).value - 63.0).abs() < 1e-7, "side {} is missing", missing),
        }
    }
    assert_eq!(refused, 5);
    refused
}

/// Two solids whose sides are a few tolerances from each other, or at a very small angle. Nobody can say which of two answers is right there, but what comes out has to be
/// a closed solid with nearly the volume that it should have, or a refusal.
fn close_ones(random: &mut Random) -> [usize; 2] {
    let mut done = [0, 0];
    for round in 0..400 {
        let steps = [0.0, 0.0, 0.4, 0.9, 1.1, 1.6, 2.5, 4.0, 7.0];
        let mut off = || steps[number(random, steps.len())] * [-1.0, 1.0][number(random, 2)] * TOLERANCE;
        let first: Bounds = [[0.0; 3], [2.0, 1.5, 1.0]];
        let mut second = first;
        for k in 0..3 {
            for end in 0..2 {
                second[end][k] += off();
            }
        }
        // Along one direction the second one goes on, or ends in the first one.
        let along = round % 3;
        second[1][along] = if round % 2 == 0 { 3.0 } else { 0.7 };
        let is_round = round % 5 == 4;
        let tilt = if round % 4 < 2 { 0.0 } else { off() };
        let axis = unit([random.next(), random.next(), random.next()]).expect("a direction");
        let x = unit(cross(axis, [0.3, 0.5, 0.8])).expect("another direction");
        let (sin, cos) = tilt.sin_cos();
        let y = cross(axis, x);
        // A turn by the tilt around the axis
        let turned = |v: Vector| -> Vector {
            let [a, b, c] = [x, y, axis].map(|way| (0..3).map(|k| way[k] * v[k]).sum::<f64>());
            [0, 1, 2].map(|k| (a * cos - b * sin) * x[k] + (a * sin + b * cos) * y[k] + c * axis[k])
        };
        let place = Place { origin: [0.0; 3], x: turned([1.0, 0.0, 0.0]), y: turned([0.0, 1.0, 0.0]), z: turned([0.0, 0.0, 1.0]) };
        let (one, other, common) = if is_round {
            // A bar in a bar that is as thick, and goes on or ends in it
            let radius = 1.0 + second[0][0];
            let height = if round % 2 == 0 { 3.0 } else { 0.7 };
            let area = std::f64::consts::PI;
            (bar("one", [0.0; 3], 1.0, 2.0), bar("other", [second[0][1], second[0][2], 0.0], radius, height), area * height.min(2.0))
        } else {
            let common: f64 = (0..3).map(|k| first[1][k].min(second[1][k]) - first[0][k].max(second[0][k])).product();
            (boxed("one", &[first]), boxed("other", &[second]), common)
        };
        let whole = [&one, &other].map(model_samples::volume);
        let model = together(&[one, changed(&other, &place, 1.0, round as u64)]);
        match cut(&model, &[]) {
            Ok(work) => {
                let sum: f64 = left(&work, 2).iter().sum();
                let is_right = (sum - (whole[0] + whole[1] - common)).abs() < 0.12;
                assert!(work.open().is_empty() && work.model().topology().faults().is_empty(), "round {}: {:?}", round, work.open());
                assert!(is_right, "round {}: {} and not {}", round, sum, whole[0] + whole[1] - common);
                done[0] += 1;
            }
            Err(fault) => {
                assert!(fault.reason == OVERLAP_UNCLEAR, "round {}: {}", round, fault);
                done[1] += 1;
            }
        }
    }
    assert!(done[0] > 250, "{:?}", done);
    done
}

fn main() {
    let mut random = Random(23);
    let boxes = boxes_are_right(&mut random);
    let open = open_ones();
    let close = close_ones(&mut random);
    println!("overlap_cut: ok, {} sets of boxes are divided as they should be, and of 400 close pairs {} are, and {} are refused, as are {} with an open solid", boxes, close[0], close[1], open);
}
