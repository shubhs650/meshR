//! crates: arena fault geom_api geom_shape geom_model virtual_topo prep assembly partition model_samples step_samples
//! build: release
//! Cuts around bosses, pipes and pockets that aren't round. What is cut out has a known section, so both pieces have known volumes.

use std::f64::consts::PI;

use assembly::{tolerance_of, unite};
use fault::Fault;
use geom_api::vector::Vector;
use geom_api::{BodyKind, Geometry};
use geom_model::Model;
use geom_shape::Place;
use model_samples::{Side, alone, bar, boxed, changed, fits, is_close, place, together};
use partition::{NOTHING_TO_CUT, cut_around, part_overlaps};
use prep::Work;
use step_samples::Random;

const X: Vector = [1.0, 0.0, 0.0];
const Z: Vector = [0.0, 0.0, 1.0];

/// An outline around the origin with its area. Each has at least two sides that aren't on one cylinder.
struct Outline {
    name: &'static str,
    sides: Vec<Side>,
    area: f64,
}

fn at(x: f64, y: f64) -> Vector {
    [x, y, 0.0]
}

fn outlines() -> Vec<Outline> {
    let straight = |points: &[[f64; 2]]| points.iter().map(|&[x, y]| Side::Straight(at(x, y))).collect::<Vec<Side>>();
    vec![
        Outline { name: "square", sides: straight(&[[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]]), area: 4.0 },
        Outline { name: "triangle", sides: straight(&[[-1.0, -0.8], [1.2, -0.8], [0.1, 1.1]]), area: 0.5 * 2.2 * 1.9 },
        Outline { name: "angle", sides: straight(&[[-1.0, -1.0], [1.0, -1.0], [1.0, -0.2], [-0.3, -0.2], [-0.3, 1.0], [-1.0, 1.0]]), area: 2.0 * 0.8 + 0.7 * 1.2 },
        Outline {
            name: "long hole",
            sides: vec![Side::Straight(at(-0.7, -0.6)), Side::Around(at(0.7, -0.6), at(0.7, 0.0), true), Side::Straight(at(0.7, 0.6)), Side::Around(at(-0.7, 0.6), at(-0.7, 0.0), true)],
            area: 1.4 * 1.2 + PI * 0.36,
        },
        // A straight side, and an arc of more than half a turn
        Outline {
            name: "flattened circle",
            sides: vec![Side::Around(at(0.6, 0.8), at(0.0, 0.0), true), Side::Straight(at(0.6, -0.8))],
            area: PI - (2.0 * 0.6_f64.acos() - (2.0 * 0.6_f64.acos()).sin()) / 2.0,
        },
        // A round side that goes inwards
        Outline {
            name: "bitten square",
            sides: vec![Side::Straight(at(-1.0, -1.0)), Side::Straight(at(1.0, -1.0)), Side::Straight(at(1.0, 1.0)), Side::Around(at(0.5, 1.0), at(0.0, 1.0), false), Side::Straight(at(-0.5, 1.0)), Side::Straight(at(-1.0, 1.0))],
            area: 4.0 - PI * 0.125,
        },
    ]
}

fn prism(outline: &Outline, heights: [f64; 2]) -> Model {
    alone("boss", &|maker| {
        let faces = maker.prism_between(&outline.sides, heights);
        // The first two are its ends. The normal of a cylinder points into the solid at a hollow side.
        let hollow = faces[2..].iter().zip(&outline.sides).filter(|(_, side)| matches!(side, Side::Around(_, _, false)));
        maker.body("boss", BodyKind::Solid, &hollow.map(|own| *own.0).collect::<Vec<usize>>());
    })
}

/// One solid of two that run into each other, or what is left of the first one without the second one
fn joined(base: &Model, tool: &Model, is_boss: bool) -> Model {
    let mut work = Work::new(together(&[base.clone(), tool.clone()]), Vec::new());
    let tolerance = tolerance_of(work.model());
    part_overlaps(&mut work, &[0, 1], &[1], tolerance).expect("both overlap");
    if is_boss {
        unite(&mut work, &[0, 1], tolerance).expect("they touch");
    } else {
        work.apply("without the tool", &mut |draft| {
            draft.bodies.truncate(1);
            Ok(Default::default())
        }).expect("the rest stays");
    }
    assert_eq!(work.model().topology().bodies.len(), 1);
    work.model().clone()
}

/// The volumes of the pieces after a cut around the boss or the pocket
fn cut_it(model: &Model) -> Result<Vec<f64>, Fault> {
    let faces = &model.topology().faces;
    let walls: Vec<usize> = faces.ids().filter(|&face| faces[face].name.contains("side ")).map(|face| face.index()).collect();
    assert!(!walls.is_empty(), "no wall among {:?}", faces.ids().map(|face| faces[face].name.clone()).collect::<Vec<String>>());
    let mut work = Work::new(model.clone(), Vec::new());
    cut_around(&mut work, &walls, tolerance_of(model))?;
    fits("pieces", work.model());
    let own = work.model();
    Ok(own.topology().bodies.ids().map(|body| own.volume(body).value).collect())
}

fn main() {
    let mut random = Random(5);
    let mut count = 0;
    let plate = boxed("plate", &[[[-3.0, -2.5, -0.5], [2.8, 2.6, 0.0]]]);
    let rod = changed(&bar("rod", [0.0; 3], 2.0, 8.0), &place([-4.0, 0.0, -2.0], X, Z), 1.0, 3);
    for outline in outlines() {
        // A boss on a plate, one that ends below it too, a pocket in a thick plate, and a boss on a round rod
        let cases = [
            ("on a plate", joined(&plate, &prism(&outline, [-0.2, 1.5]), true), Some(2.0 * outline.area)),
            ("through a plate", joined(&plate, &prism(&outline, [-1.5, 1.5]), true), Some(3.0 * outline.area)),
            ("pocket", joined(&plate, &prism(&outline, [-0.3, 1.0]), false), Some(0.2 * outline.area)),
            ("on a rod", joined(&rod, &prism(&outline, [-1.0, 1.0]), true), None),
        ];
        for (name, model, piece) in cases {
            for turn in 0..3 {
                let what = format!("{} {}, turn {}", outline.name, name, turn);
                let size = [1.0, 0.01, 300.0][turn];
                let to = if turn == 0 { Place::HOME } else { place([random.next(), random.next(), random.next()].map(|k| 10.0 * k), [random.next(), random.next(), 0.3], [0.2, random.next(), 1.0]) };
                let own = changed(&model, &to, size, turn as u64);
                let whole = own.volume(own.topology().bodies.ids().next().expect("there is one")).value;
                let pieces = cut_it(&own).unwrap_or_else(|fault| panic!("{}: {}", what, fault));
                assert_eq!(pieces.len(), 2, "{}: {:?}", what, pieces);
                is_close(&what, pieces.iter().sum(), whole);
                if let Some(piece) = piece {
                    let scale = size * size * size;
                    let nearest = pieces.iter().map(|own| (own / scale - piece).abs()).fold(f64::INFINITY, f64::min);
                    assert!(nearest < 1e-6 * piece, "{}: {:?} and not {}", what, pieces.iter().map(|own| own / scale).collect::<Vec<f64>>(), piece);
                }
                count += 1;
            }
        }
        // Nothing is left to cut below a hole that goes through.
        let through = joined(&plate, &prism(&outline, [-1.0, 1.0]), false);
        assert_eq!(cut_it(&through).expect_err("a hole all through").reason, NOTHING_TO_CUT, "{}", outline.name);
    }
    // A round boss has a surface of its own to cut along.
    let halves = [Side::Around(at(1.0, 0.0), at(0.0, 0.0), true), Side::Around(at(-1.0, 0.0), at(0.0, 0.0), true)];
    let round = joined(&plate, &prism(&Outline { name: "round", sides: halves.to_vec(), area: PI }, [-0.2, 1.0]), true);
    let refused = cut_it(&round).expect_err("a round boss");
    assert_eq!(refused.reason, NOTHING_TO_CUT, "{}", refused);
    println!("around: ok, {} cuts around {} outlines", count, outlines().len());
}
