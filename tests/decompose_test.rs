//! crates: arena fault geom_api geom_shape geom_model prep partition mesh_core mesh_surface survey mesh_hex pipeline checked meshcheck model_samples
//! build: release
//! How badly shaped the elements of a sweep would be, by hand, and cuts for solids with inner corners, whose pieces are meshed.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::collections::BTreeSet;

use arena::Id;
use checked::mesh_checked;
use fault::{Fault, Subject};
use geom_api::{Body, BodyKind, Edge, Face, Geometry};
use geom_api::vector::{Vector, add as add_to, scale};
use geom_model::Model;
use geom_shape::{Basic, Kind, Path, Place, Surface, Swept};
use mesh_hex::{CORNERS_DISAGREE, Sweep, fit_together};
use mesh_surface::Outline;
use model_samples::{Bend, Maker, Side, X, Z, ball, cylinder, head_solid, plane, reversed, volume};
use partition::{Lack, Judge, NO_CUTS, Together, WORK, cut_corners, cut_corners_to_fit, cut_layers, decompose};
use pipeline::{Filling, Order, Request, Steps};
use prep::Work;
use survey::Wishes;

fn solid(name: &str, build: &dyn Fn(&mut Maker)) -> Model {
    let mut maker = Maker::default();
    build(&mut maker);
    maker.finished(name)
}

/// A plate of 4 by 2 by 1 with two holes 1 apart, whose radii grow on the way up
fn countersunk(low: f64, high: f64) -> Model {
    solid("countersunk", &|maker| {
        let centres = [[1.5, 1.0], [2.5, 1.0]];
        let rings = centres.map(|[x, y]| [([x, y, 0.0], low), ([x, y, 1.0], high)].map(|(at, radius)| maker.circle_from(at, Z, X, radius)));
        let below = rings.iter().map(|ring| vec![ring[0]]).collect();
        let above = rings.iter().map(|ring| reversed(&[ring[1]])).collect();
        maker.block([4.0, 2.0, 1.0], [below, above]);
        let mut inwards = Vec::new();
        for ([x, y], [bottom, top]) in centres.into_iter().zip(rings) {
            inwards.push(maker.draft.faces.len());
            let cone = Surface::Basic(Basic { place: Place::at([x, y, 0.0]), kind: Kind::Cone { radius: low, slope: high - low } });
            maker.face("hole", cone, vec![vec![bottom], reversed(&[top])]);
        }
        maker.body("plate", BodyKind::Solid, &inwards);
    })
}

/// A plate of 4 by 2 by 1 with a hole of radius 0.2, and with a circle around it on both ends
fn circled(low: f64, high: f64) -> Model {
    solid("circled", &|maker| {
        let ring = |maker: &mut Maker, radius: f64, z: f64| maker.circle_from([2.0, 1.0, z], Z, X, radius);
        let [[below, bottom], [above, top]] = [(low, 0.0), (high, 1.0)].map(|(radius, z)| [ring(maker, radius, z), ring(maker, 0.2, z)]);
        maker.block([4.0, 2.0, 1.0], [vec![vec![below]], vec![reversed(&[above])]]);
        maker.face("below", plane([0.0; 3], [0.0, 0.0, -1.0]), vec![reversed(&[below]), vec![bottom]]);
        maker.face("above", plane([0.0, 0.0, 1.0], Z), vec![vec![above], reversed(&[top])]);
        let inwards = [maker.draft.faces.len()];
        let side = Surface::Basic(Basic { place: Place::at([2.0, 1.0, 0.0]), kind: Kind::Cylinder { radius: 0.2 } });
        maker.face("hole", side, vec![vec![bottom], reversed(&[top])]);
        maker.body("plate", BodyKind::Solid, &inwards);
    })
}

/// A long bar of 2 by 1 with a hole of radius 0.3 through its middle, which widens to 0.8 in its upper half, and one of radius 0.2 that is 1 away from it
fn beside_long_sides(long: f64) -> Model {
    solid("beside long sides", &|maker| {
        let (middle, beside) = ([0.5 * long, 1.0], [0.5 * long + 1.5, 1.0]);
        let mut ring = |[x, y]: [f64; 2], radius: f64, z: f64| maker.circle_from([x, y, z], Z, X, radius);
        let wide = [ring(middle, 0.3, 0.0), ring(middle, 0.3, 0.5), ring(middle, 0.8, 1.0)];
        let small = [ring(beside, 0.2, 0.0), ring(beside, 0.2, 1.0)];
        maker.block([long, 2.0, 1.0], [vec![vec![wide[0]], vec![small[0]]], vec![reversed(&[wide[2]]), reversed(&[small[1]])]]);
        let first = maker.draft.faces.len();
        let mut side = |[x, y]: [f64; 2], z: f64, kind: Kind, [low, high]: [(usize, bool); 2]| {
            maker.face("hole", Surface::Basic(Basic { place: Place::at([x, y, z]), kind }), vec![vec![low], reversed(&[high])]);
        };
        side(middle, 0.0, Kind::Cylinder { radius: 0.3 }, [wide[0], wide[1]]);
        side(middle, 0.5, Kind::Cone { radius: 0.3, slope: 1.0 }, [wide[1], wide[2]]);
        side(beside, 0.0, Kind::Cylinder { radius: 0.2 }, small);
        maker.body("bar", BodyKind::Solid, &[first, first + 1, first + 2]);
    })
}

/// A wide plate with two holes 2 apart, of radius 0.3 in the lower half, from where they widen to 0.5
fn widened_twice() -> Model {
    solid("widened twice", &|maker| {
        let centres = [[5.0, 4.0], [7.0, 4.0]];
        let rings = centres.map(|[x, y]| [(0.0, 0.3), (0.5, 0.3), (1.0, 0.5)].map(|(z, radius)| maker.circle_from([x, y, z], Z, X, radius)));
        maker.block([12.0, 8.0, 1.0], [rings.iter().map(|ring| vec![ring[0]]).collect(), rings.iter().map(|ring| reversed(&[ring[2]])).collect()]);
        let first = maker.draft.faces.len();
        for ([x, y], ring) in centres.into_iter().zip(rings) {
            let sides = [(0.0, Kind::Cylinder { radius: 0.3 }), (0.5, Kind::Cone { radius: 0.3, slope: 0.4 })];
            for ((z, kind), pair) in sides.into_iter().zip(ring.windows(2)) {
                maker.face("hole", Surface::Basic(Basic { place: Place::at([x, y, z]), kind }), vec![vec![pair[0]], reversed(&[pair[1]])]);
            }
        }
        maker.body("plate", BodyKind::Solid, &(first..first + 4).collect::<Vec<usize>>());
    })
}

/// A long bar of 2 by 1 with an edge around it, 0.6 above its lower end, and a hole of radius 0.3 near its middle with one that is 0.4 above it
fn stepped_bar(long: f64) -> Model {
    solid("stepped bar", &|maker| {
        let ring = [0.0, 0.4, 1.0].map(|z| maker.circle_from([0.47 * long, 1.0, z], Z, X, 0.3));
        maker.flat("below", &[[0.0; 3], [0.0, 2.0, 0.0], [long, 2.0, 0.0], [long, 0.0, 0.0]], vec![vec![ring[0]]]);
        maker.flat("above", &[[0.0, 0.0, 1.0], [long, 0.0, 1.0], [long, 2.0, 1.0], [0.0, 2.0, 1.0]], vec![reversed(&[ring[2]])]);
        let around = [[0.0, 0.0], [long, 0.0], [long, 2.0], [0.0, 2.0], [0.0, 0.0]];
        for pair in around.windows(2) {
            let ([x, y], [p, q]) = (pair[0], pair[1]);
            for [low, high] in [[0.0, 0.6], [0.6, 1.0]] {
                maker.flat("side", &[[x, y, low], [p, q, low], [p, q, high], [x, y, high]], Vec::new());
            }
        }
        let first = maker.draft.faces.len();
        for pair in ring.windows(2) {
            let side = Surface::Basic(Basic { place: Place::at([0.47 * long, 1.0, 0.0]), kind: Kind::Cylinder { radius: 0.3 } });
            maker.face("hole", side, vec![vec![pair[0]], reversed(&[pair[1]])]);
        }
        maker.body("bar", BodyKind::Solid, &[first, first + 1]);
    })
}

/// Strains that can be worked out by hand: each shape has one thing that is bad about its best sweep.
fn strains() {
    let of = |name: &str, model: &Model, size: f64, should: f64| {
        let strain = pipeline::strain(model, Id::new(0), size, Steps::Even).unwrap_or_else(|fault| panic!("{}: {}", name, fault));
        assert!((strain - should).abs() < 0.02 * should.max(0.05), "{}: a strain of {} and not {}", name, strain, should);
    };
    of("block", &countersunk(0.2, 0.2), 0.3, 0.0);
    // The holes are 0.8 apart below and 0.2 above, four times less, where 2.2 times is a strain of 1.
    of("countersunk", &countersunk(0.1, 0.4), 0.3, 3.0 / 1.2);
    // The circle is 0.4 away from the hole below and 0.1 above, where 5 times is a strain of 1 for what is inside the ends.
    of("circled", &circled(0.6, 0.3), 0.3, 3.0 / 4.0);
    // The hole is 0.7 from the long sides where its cone begins, and 0.2 above. They are 160 long, and the smaller hole is nearer than most of their places.
    of("beside long sides", &beside_long_sides(160.0), 0.3, 2.5 / 1.2);
    // The cones are 22 degrees off a right angle with the end. Seen from the far side of one hole, the other one is behind it.
    of("widened twice", &widened_twice(), 0.5, 0.4f64.atan().to_degrees() / 50.0);
    // With one layer on each side of the edges, it goes up by 0.2 on the way of 0.7 from the hole to the sides.
    of("stepped bar", &stepped_bar(160.0), 1.0, 0.2 / 0.7 / 0.36);
    let ring = solid("ring", &|maker| maker.hoop("ring", &[[1.0, 0.0], [2.0, 0.0], [2.0, 1.0], [1.0, 0.1]]));
    // Ten times as thick outside, where 5 times is a strain of 1. From the inside to the outside it would be pinched far more.
    of("ring", &ring, 0.3, 9.0 / 4.0);
    let steps = |outside: f64, inside: f64, wall: f64| {
        solid("steps", &|maker| maker.hoop("steps", &[[1.0, 0.0], [1.0 + wall, 0.0], [1.0 + wall, outside], [1.0 + wall, 2.0], [1.0, 2.0], [1.0, inside]]))
    };
    // An edge around the outside is 0.4 above the one around the inside, and the wall is 0.1 thick. Through the wall the elements lean by the angle of that,
    // where 50 degrees are a strain of 1.
    of("steps", &steps(1.2, 0.8, 0.1), 1.0, (0.4f64 / 0.1).atan().to_degrees() / 50.0);
    // Here they lean by 81 degrees. The edge outside is 0.4 away from the end of the ring and the one inside is 1.6 away from it, which counts less. Along the axis, layers of a size
    // of 1 would lean by 2 for each 1, which is a strain of 5.6.
    of("steps far apart", &steps(1.6, 0.4, 0.2), 1.0, (1.2f64 / 0.2).atan().to_degrees() / 50.0);
}

/// A dome with a wall of 0.1 whose outside and inside have an edge around them, at these angles from its axis
fn dome(outside: f64, inside: f64) -> Model {
    solid("dome", &|maker| {
        let at = |radius: f64, angle: f64| [radius * angle.to_radians().sin(), radius * angle.to_radians().cos()];
        let centre = [0.0, 0.0];
        let mut inwards = maker.lathe("outside", &[
            (at(1.1, 80.0), Bend::Left(centre)), (at(1.1, outside), Bend::Left(centre)), ([0.0, 1.1], Bend::Straight),
        ], false);
        inwards.extend(maker.lathe("inside", &[
            ([0.0, 1.0], Bend::Right(centre)), (at(1.0, inside), Bend::Right(centre)), (at(1.0, 80.0), Bend::Straight), (at(1.1, 80.0), Bend::Straight),
        ], false));
        maker.body("dome", BodyKind::Solid, &inwards);
    })
}

/// The way between two edges of a dome is within its wall if they are close, and else it goes through the hollow below it.
fn ways_out() {
    let strain = |outside: f64, inside: f64| pipeline::strain(&dome(outside, inside), Id::new(0), 0.2, Steps::Even);
    assert!(strain(45.0, 45.0).is_ok_and(|strain| strain < 0.1), "{:?}", strain(45.0, 45.0));
    for (outside, inside) in [(60.0, 20.0), (15.0, 60.0)] {
        let fault = strain(outside, inside).err().unwrap_or_else(|| panic!("a dome with edges at {} and {} degrees was swept", outside, inside));
        assert!(fault.reason == mesh_hex::NOT_SWEPT && fault.place.is_some() && fault.detail.contains("leaves the body"), "{}", fault);
    }
}

/// A round bar whose ends have two arcs each, which begin at these angles beside 0
fn arcs(below: f64, above: f64) -> Model {
    solid("bar", &|maker| {
        let mut ring = |z: f64, angle: f64| {
            let centre = [0.0, 0.0, z];
            let ends = [0.0, angle.to_radians()].map(|angle| [angle.cos(), angle.sin(), z]);
            vec![maker.arc(centre, Z, ends[0], ends[1]), maker.arc(centre, Z, ends[1], ends[0])]
        };
        let (low, high) = (ring(0.0, below), ring(1.0, above));
        maker.face("below", plane([0.0; 3], [0.0, 0.0, -1.0]), vec![reversed(&low)]);
        maker.face("above", plane([0.0, 0.0, 1.0], Z), vec![high.clone()]);
        maker.face("side", cylinder([0.0; 3], Z, 1.0), vec![low, reversed(&high)]);
        maker.body("bar", BodyKind::Solid, &[]);
    })
}

/// Vertices of two rims have to be across from each other, since a row of nodes goes up from each.
fn vertices() {
    let strain = |below: f64, above: f64| pipeline::strain(&arcs(below, above), Id::new(0), 0.2, Steps::Even);
    assert!(strain(180.0, 180.0).is_ok_and(|strain| strain < 0.01));
    assert!(strain(180.0, 170.0).is_ok_and(|strain| strain < 1.0));
    for above in [90.0, 60.0, 300.0] {
        let fault = strain(180.0, above).err().unwrap_or_else(|| panic!("vertices at 180 and {} degrees were joined", above));
        assert!(fault.reason == mesh_hex::NOT_SWEPT && fault.place.is_some(), "{}", fault);
    }
    // Vertices on smooth edges mean nothing, and are taken out before a cut is looked for.
    let mut work = Work::new(arcs(180.0, 60.0), Vec::new());
    let cuts = decompose(&mut work, &[0], &|model, body| pipeline::strain(model, body, 0.2, Steps::Even)).unwrap_or_else(|fault| panic!("{}", fault));
    assert!(cuts.is_empty() && work.model().topology().edges.len() == 2, "{:?}", cuts);
    // Curves in files are often only near what they stand for, and turn a little where they meet. Then the same has to come out for a corner of 3 degrees.
    let mut work = Work::new(lens(3.0), Vec::new());
    let cuts = decompose(&mut work, &[0], &|model, body| pipeline::strain(model, body, 0.2, Steps::Even)).unwrap_or_else(|fault| panic!("{}", fault));
    assert!(cuts.is_empty() && work.model().topology().edges.len() == 2, "{:?}", cuts);
    // At 8 degrees they are corners that somebody drew.
    let fault = decompose(&mut Work::new(lens(8.0), Vec::new()), &[0], &|model, body| pipeline::strain(model, body, 0.2, Steps::Even)).err();
    assert!(fault.as_ref().is_some_and(|fault| fault.reason == NO_CUTS), "{:?}", fault);
}

/// A ring that has to be halved, and beside it a solid with an inner corner. The cut through the ring's axis begins at no edge, and the search for the other
/// solid's cuts comes across it, since the wall of the step is in the same plane.
fn neighbours() {
    let model = solid("neighbours", &|maker| {
        maker.face("ring", Surface::Basic(Basic { place: Place::at([0.0; 3]), kind: Kind::Torus { major: 2.0, minor: 0.5 } }), Vec::new());
        maker.body("ring", BodyKind::Solid, &[]);
        maker.boxes("step", &[[[-1.0, 4.0, 0.0], [1.0, 5.0, 0.3]], [[-1.0, 4.0, 0.0], [0.0, 5.0, 0.9]]]);
    });
    let mut work = Work::new(model.clone(), Vec::new());
    let bodies: Vec<usize> = (0..model.topology().bodies.len()).collect();
    let judge = |model: &Model, body: Id<Body>| pipeline::strain(model, body, 0.25, Steps::Even);
    decompose(&mut work, &bodies, &judge).unwrap_or_else(|fault| panic!("{}", fault));
    let now = work.model();
    assert!(now.topology().bodies.ids().all(|body| judge(now, body).is_ok()) && (volume(now) - volume(&model)).abs() < 1e-7 * volume(&model));
}

/// Two solids that are cut one after the other. Layers draw the foot of a lug on the lower side of its plate too, and the plate can only be swept as long as both parts of that side stay apart.
/// The search for the other solid's cuts makes one face of parts that lie on one surface, but only there.
fn one_by_one() {
    let model = solid("one by one", &|maker| {
        maker.boxes("plate", &[[[0.0; 3], [2.0, 1.0, 0.1]], [[0.8, 0.4, 0.0], [1.2, 0.6, 0.4]]]);
        maker.boxes("other", &[[[5.0, 0.0, 0.0], [7.0, 1.0, 0.1]], [[5.8, 0.4, 0.0], [6.2, 0.6, 0.4]]]);
    });
    let faces = |work: &Work, name: &str| {
        let topology = work.model().topology();
        let own = |body: &Id<Body>| topology.bodies[*body].name.starts_with(name);
        topology.bodies.ids().filter(own).flat_map(|body| &topology.bodies[body].shells).map(|&shell| topology.shells[shell].faces.len()).collect::<Vec<usize>>()
    };
    let mut work = Work::new(model, Vec::new());
    cut_layers(&mut work, &[0], Z).unwrap_or_else(|fault| panic!("{}", fault));
    let before = faces(&work, "plate");
    // Four sides, and two parts of each of the others
    assert_eq!(before.iter().sum::<usize>(), 8 + 6, "faces of the plate and its lug");
    let other = work.model().topology().bodies.ids().position(|body| work.model().topology().bodies[body].name == "other").expect("it is there");
    let judge = |model: &Model, body: Id<Body>| pipeline::strain(model, body, 0.1, Steps::Even);
    decompose(&mut work, &[other], &judge).unwrap_or_else(|fault| panic!("{}", fault));
    assert_eq!(faces(&work, "plate"), before, "the faces of the plate change when the other solid is cut");
    let now = work.model();
    assert!(faces(&work, "other").len() == 2 && now.topology().bodies.ids().all(|body| judge(now, body).is_ok()));
}

/// Two boxes with an inner corner between them: the first one lies, and the second one stands on its end
fn angle(high: f64) -> Work {
    Work::new(solid("angle", &|maker| maker.boxes("angle", &[[[0.0; 3], [3.0, 1.0, 1.0]], [[0.0; 3], [1.0, 1.0, high]]])), Vec::new())
}

/// The error of a judge that is made up for a test
fn stuck(body: Id<Body>) -> Fault {
    Fault::new(mesh_hex::NOT_SWEPT, Subject::Body(body.number()), String::from("the test says so"))
}

/// Of two vertices that would do for a piece, the first one is on the face that it shares with the other piece, and spoils that. The second one doesn't.
fn spoiling() {
    let edges = |model: &Model, body: Id<Body>| -> BTreeSet<Id<Edge>> {
        let topology = model.topology();
        let faces = topology.bodies[body].shells.iter().flat_map(|&shell| topology.shells[shell].faces.iter().map(|side| side.face));
        faces.flat_map(|face| topology.faces[face].loops.iter().flat_map(|ring| ring.edges.iter().map(|step| step.edge))).collect()
    };
    let is_small = |model: &Model, body: Id<Body>| model.volume(body).value.abs() < 1.1;
    // The large piece has 15 edges, since the small one stands on a part of its face. The small one has 12 and needs another.
    let judge = |model: &Model, body: Id<Body>| {
        let (is_cut, wanted) = (model.topology().bodies.len() == 2, if is_small(model, body) { 13 } else { 15 });
        if is_cut && edges(model, body).len() == wanted { Ok(0.1) } else { Err(stuck(body)) }
    };
    let lacking = |model: &Model, body: Id<Body>| {
        let bodies: Vec<Id<Body>> = model.topology().bodies.ids().collect();
        if bodies.len() < 2 || !is_small(model, body) {
            return Vec::new();
        }
        let others = edges(model, if bodies[0] == body { bodies[1] } else { bodies[0] });
        [true, false].map(|is_shared| {
            let edge = edges(model, body).into_iter().find(|edge| others.contains(edge) == is_shared).expect("a box has both kinds");
            let range = model.edge_range(edge);
            Lack::Vertices(vec![(edge, model.on_edge(edge, 0.5 * (range.low + range.high)).point)])
        }).to_vec()
    };
    let mut work = angle(2.0);
    cut_corners(&mut work, &[0], &[&judge], &lacking, WORK, false).unwrap_or_else(|fault| panic!("a vertex was put where it spoils the other piece: {}", fault));
    assert!(work.model().topology().bodies.ids().all(|body| judge(work.model(), body).is_ok()));
}

/// One cut leaves a small piece that can't be swept, and the other one two pieces that can, though badly. Only the second one ends with a mesh.
fn whole() {
    // What is left over may be filled otherwise if the job says so. Then a small rest is better than elements that lean a lot, but not than those that lean a little.
    for (is_partly, strain, wanted) in [(false, 2.0, 1.5), (true, 2.0, 0.5), (true, 1.4, 1.5)] {
        let judge = |model: &Model, body: Id<Body>| match model.volume(body).value.abs() {
            size if model.topology().bodies.len() == 1 || size < 1.4 => Err(stuck(body)),
            size if (size - 1.5).abs() < 0.1 || (size - 2.0).abs() < 0.1 => Ok(strain),
            _ => Ok(0.1),
        };
        let mut work = angle(1.5);
        let cuts = cut_corners(&mut work, &[0], &[&judge], &|_, _| Vec::new(), WORK, is_partly).unwrap_or_else(|fault| panic!("cuts that do were dropped: {}", fault));
        let model = work.model();
        let least = model.topology().bodies.ids().map(|body| model.volume(body).value.abs()).fold(f64::INFINITY, f64::min);
        assert!(model.topology().bodies.len() == 2 && (least - wanted).abs() < 1e-9, "{} pieces, the least with {}, by {:?}", model.topology().bodies.len(), least, cuts);
    }
}

/// Every pair of round faces may be two ends that need an edge around them. A block with 30 hollow balls has hundreds of pairs, and the search doesn't try them all.
fn many_balls() {
    let model = solid("bubbles", &|maker| {
        let mut counts = vec![maker.block([30.0, 2.0, 2.0], [Vec::new(), Vec::new()]).len()];
        let hollows: Vec<usize> = (0..30).map(|k| maker.face("hollow", ball([0.5 + k as f64, 1.0, 1.0], Z, 0.3), Vec::new())).collect();
        counts.resize(31, 1);
        maker.shells("bubbles", &counts, &hollows);
    });
    let count = AtomicUsize::new(0);
    let judge = |_: &Model, body: Id<Body>| {
        count.fetch_add(1, Ordering::SeqCst);
        Err(stuck(body))
    };
    let faces = model.topology().faces.len();
    let most = 40 * faces;
    let fault = cut_corners(&mut Work::new(model, Vec::new()), &[0], &[&judge], &|_, _| Vec::new(), most, false).err();
    assert!(fault.as_ref().is_some_and(|fault| fault.reason == NO_CUTS), "{:?}", fault);
    // 40 tries are allowed. Without a limit 109 solids would be looked at, since edges can be drawn around 14 of the balls: the planes through the others touch what is beside them.
    assert!((15..45).contains(&count.load(Ordering::SeqCst)), "{} solids were looked at", count.load(Ordering::SeqCst));
}

/// Bent bars with slanted ends, far from each other, are cut with as much work as one of them needs. If they had one search together, the first ones would take all of it.
fn far_apart() {
    let model = solid("bars", &|maker| {
        for k in 0..5 {
            let at = [3.0 * k as f64, 0.0];
            let outline = [[0.0, 0.0], [1.0, 0.5], [2.0, 0.0], [2.3, 1.0], [1.0, 1.5], [-0.3, 1.0]].map(|[x, y]| [x + at[0], y, 0.0]);
            maker.prism_between(&outline.map(Side::Straight), [0.0, 1.0]);
            maker.body(&format!("bar {}", k), BodyKind::Solid, &[]);
        }
    });
    // It needs one cut, though it could be swept as it is. No layers part it, since each of its sides looks another way.
    let judge = |model: &Model, body: Id<Body>| if model.volume(body).value > 2.4 { Err(stuck(body)) } else { Ok(0.0) };
    let cuts = |bodies: &[usize], most: usize| cut_corners(&mut Work::new(model.clone(), Vec::new()), bodies, &[&judge], &|_, _| Vec::new(), most, false);
    let least = (0..100).map(|k| 8 * k).find(|&most| cuts(&[2], most).is_ok()).expect("one cut is enough");
    assert!(least > 0, "{:?}", cuts(&[2], 0));
    let done = cuts(&[0, 1, 2, 3, 4], least).unwrap_or_else(|fault| panic!("{}", fault));
    assert!(done.len() == 5, "{:?}", done);
}

/// Stairs of three steps. Whichever cut comes first, a corner of two squares remains that nothing helps. Layers leave more at first, but one cut more is enough then.
fn dead_end() {
    let model = solid("stairs", &|maker| {
        let outline = [[0.0, 0.0], [5.0, 0.0], [5.0, 1.0], [4.0, 1.0], [4.0, 2.0], [1.0, 2.0], [1.0, 7.0], [0.0, 7.0]].map(|[x, y]| [x, y, 0.0]);
        maker.prism_between(&outline.map(Side::Straight), [0.0, 1.0]);
        maker.body("stairs", BodyKind::Solid, &[]);
    });
    // What can be swept, from where to where along both axes, with its volume. The one with 7 is the whole without the column on the left.
    let good = [[0.0, 1.0, 2.0, 7.0, 5.0], [0.0, 4.0, 1.0, 2.0, 4.0], [4.0, 5.0, 0.0, 1.0, 1.0], [0.0, 4.0, 0.0, 1.0, 4.0], [1.0, 4.0, 0.0, 2.0, 6.0], [1.0, 5.0, 0.0, 2.0, 7.0]];
    let judge = |model: &Model, body: Id<Body>| {
        let topology = model.topology();
        let faces = topology.bodies[body].shells.iter().flat_map(|&shell| &topology.shells[shell].faces);
        let edges = faces.flat_map(|side| &topology.faces[side.face].loops).flat_map(|ring| &ring.edges);
        let points: Vec<Vector> = edges.map(|step| model.on_edge(step.edge, model.edge_range(step.edge).low).point).collect();
        let end = |axis: usize, sign: f64| sign * points.iter().map(|point| sign * point[axis]).fold(f64::INFINITY, f64::min);
        let own = [end(0, 1.0), end(0, -1.0), end(1, 1.0), end(1, -1.0), model.volume(body).value];
        let is_good = good.iter().any(|good| own.iter().zip(good).all(|(own, good)| (own - good).abs() < 1e-6));
        if is_good { Ok(0.0) } else { Err(stuck(body)) }
    };
    let mut work = Work::new(model, Vec::new());
    let done = cut_corners(&mut work, &[0], &[&judge], &|_, _| Vec::new(), WORK, false).unwrap_or_else(|fault| panic!("{}", fault));
    assert!(done[0].contains("in layers") && work.model().topology().bodies.len() == 4, "{:?}", done);
}

/// Two pieces are swept past the face between them. It has to have the same four sides for both, from whichever each one starts.
fn sides() {
    let mut work = angle(1.5);
    let judge = |model: &Model, body: Id<Body>| if model.topology().bodies.len() == 1 { Err(stuck(body)) } else { pipeline::strain(model, body, 0.25, Steps::Even) };
    decompose(&mut work, &[0], &judge).unwrap_or_else(|fault| panic!("{}", fault));
    let model = work.model();
    let sweeps = mesh_hex::sweeps(model, 0.25).unwrap_or_else(|fault| panic!("{}", fault));
    let faces = |sweep: &Sweep| -> BTreeSet<Id<Face>> { sweep.rims.iter().flat_map(|rim| rim.steps.iter().flatten()).map(|band| band.face).collect() };
    let shared = *faces(&sweeps[0]).intersection(&faces(&sweeps[1])).next().expect("both are swept past the cut");
    let with = |change: &dyn Fn([mesh_surface::Side; 4]) -> [mesh_surface::Side; 4]| {
        let mut sweeps = sweeps.clone();
        for band in sweeps[1].rims.iter_mut().flat_map(|rim| rim.steps.iter_mut().flatten()).filter(|band| band.face == shared) {
            let Outline::Corners(sides) = band.outline.clone() else { panic!("it has four sides") };
            band.outline = Outline::Corners(change(sides));
        }
        fit_together(model, &sweeps)
    };
    assert!(with(&|[a, b, c, d]| [b, c, d, a]).is_ok(), "a sweep across the other one was refused");
    let fault = with(&|[a, b, c, d]| [[a, b].concat(), Vec::new(), [c, d].concat(), Vec::new()]).expect_err("two corners in place of four fit");
    assert!(fault.reason == CORNERS_DISAGREE && fault.subject == Subject::Face(shared.number()), "{}", fault);
}

/// A bar between two arcs that make corners of so many degrees where they meet, with one face around it. Its rim below is one edge, and that above two.
fn lens(turn: f64) -> Model {
    solid("lens", &|maker| {
        let half = 0.5 * turn.to_radians();
        let ends = [[half.cos(), 0.0], [-half.cos(), 0.0]];
        let high = [-1.0, 1.0].map(|side| {
            let [from, to] = if side < 0.0 { ends } else { [ends[1], ends[0]] };
            maker.arc([0.0, side * half.sin(), 1.0], Z, [from[0], 0.0, 1.0], [to[0], 0.0, 1.0])
        });
        let below = high.map(|step| {
            let path = maker.draft.edges[step.0].path.clone();
            Path::new(path.curve().moved(&Place::at([0.0, 0.0, -1.0]), 1.0), [path.range().low, path.range().high], false)
        });
        let whole = Path::joined(&[(&below[0], true), (&below[1], true)], true);
        let start = maker.vertex([ends[0][0], 0.0, 0.0]);
        let low = maker.edge([start; 2], whole.clone());
        let side = Swept::new(whole.curve().clone(), Z, [whole.range().low, whole.range().high], true).expect("it has a direction");
        maker.face("below", plane([0.0; 3], [0.0, 0.0, -1.0]), vec![reversed(&[low])]);
        maker.face("above", plane([0.0, 0.0, 1.0], Z), vec![high.to_vec()]);
        maker.face("side", Surface::Swept(Box::new(side)), vec![vec![low], reversed(&high)]);
        maker.body("lens", BodyKind::Solid, &[]);
    })
}

/// The same with a face for each arc, both on one surface that ends and begins again at a corner. Its normals there differ by more than a right angle, but all corners of these faces have 90 degrees.
fn ends_of_a_surface() {
    let model = solid("two sides", &|maker| {
        let (turn, high) = (120.0f64.to_radians(), [0.0, 0.0, 1.0]);
        let half = 0.5 * turn;
        let ends = [[half.cos(), 0.0, 0.0], [-half.cos(), 0.0, 0.0]];
        let mut rim = |up: Vector| [
            maker.arc(add_to([0.0, -half.sin(), 0.0], up), Z, add_to(ends[0], up), add_to(ends[1], up)),
            maker.arc(add_to([0.0, half.sin(), 0.0], up), Z, add_to(ends[1], up), add_to(ends[0], up)),
        ];
        let [low, above] = [[0.0; 3], high].map(|up| rim(up));
        let posts = ends.map(|end| maker.line(end, add_to(end, high)));
        let paths = low.map(|step| maker.draft.edges[step.0].path.clone());
        let whole = Path::joined(&[(&paths[0], true), (&paths[1], true)], true);
        let side = Swept::new(whole.curve().clone(), Z, [whole.range().low, whole.range().high], true).expect("it has a direction");
        maker.face("below", plane([0.0; 3], [0.0, 0.0, -1.0]), vec![reversed(&low)]);
        maker.face("above", plane(high, Z), vec![above.to_vec()]);
        for k in 0..2 {
            let back = |step: (usize, bool)| (step.0, !step.1);
            maker.face("side", Surface::Swept(Box::new(side.clone())), vec![vec![low[k], posts[1 - k], back(above[k]), back(posts[k])]]);
        }
        maker.body("lens", BodyKind::Solid, &[]);
    });
    let strain = pipeline::strain(&model, Id::new(0), 0.3, Steps::Even).unwrap_or_else(|fault| panic!("two faces on one surface: {}", fault));
    assert!(strain < 1e-6, "all sides are upright, and the strain is {}", strain);
}

struct Case {
    name: &'static str,
    model: Model,
    size: f64,
    pieces: usize,
    elements: usize,
    worst: f64,
}

/// Judges that are asked one after the other. The second one has no say if the first one is content. If that isn't, the cut it likes the most may be one with which the second one can't do
/// anything, and then the search has to start all over.
fn judges() {
    let judge = |wanted: [f64; 2]| move |model: &Model, body: Id<Body>| {
        let size = model.volume(body).value.abs();
        if wanted.iter().any(|wanted| (size - wanted).abs() < 1e-6) { Ok(0.1) } else { Err(stuck(body)) }
    };
    let sizes = |judges: &[Judge]| -> Vec<f64> {
        let mut work = angle(1.5);
        cut_corners(&mut work, &[0], judges, &|_, _| Vec::new(), WORK, false).unwrap_or_else(|fault| panic!("two judges, and no cut: {}", fault));
        let model = work.model();
        let mut sizes: Vec<f64> = model.topology().bodies.ids().map(|body| (1e6 * model.volume(body).value.abs()).round() / 1e6).collect();
        sizes.sort_by(f64::total_cmp);
        sizes
    };
    // One cut leaves a box of 0.5 on one of 3, and the other one a box of 1.5 beside one of 2.
    let (across, beside, one_of_two, none) = (judge([0.5, 3.0]), judge([1.5, 2.0]), judge([2.0, 2.0]), judge([0.0, 0.0]));
    assert_eq!(sizes(&[&beside, &none]), [1.5, 2.0]);
    assert_eq!(sizes(&[&none, &beside]), [1.5, 2.0]);
    assert_eq!(sizes(&[&one_of_two, &beside]), [1.5, 2.0]);
    assert_eq!(sizes(&[&one_of_two, &across]), [0.5, 3.0]);

    // Pieces that don't fit each other: the next judge has a say, and if he finds nothing better they are kept.
    let either = |model: &Model, body: Id<Body>| beside(model, body).or_else(|_| across(model, body));
    let fitting = |judges: &[Judge]| {
        let mut work = angle(1.5);
        let asked = AtomicUsize::new(0);
        let fits = |model: &Model| {
            asked.fetch_add(1, Ordering::SeqCst);
            !model.topology().bodies.ids().any(|body| (model.volume(body).value.abs() - 2.0).abs() < 1e-6)
        };
        cut_corners_to_fit(&mut work, &[0], judges, &|_, _| Vec::new(), Together { fits: &fits, count: &|_| 1.0, worst: &|_| None }, WORK, false).unwrap_or_else(|fault| panic!("judges, pieces that don't fit, and no cut: {}", fault));
        let model = work.model();
        let largest = model.topology().bodies.ids().map(|body| model.volume(body).value.abs()).fold(0.0, f64::max);
        ((1e6 * largest).round() / 1e6, asked.load(Ordering::SeqCst))
    };
    assert_eq!(sizes(&[&either]), [1.5, 2.0]);
    assert!(fitting(&[&either]).0 == 2.0 && fitting(&[&either]).1 > 0);
    assert_eq!(fitting(&[&either, &across]).0, 3.0);
    assert_eq!(fitting(&[&either, &none]).0, 2.0);
}

/// The sorted volumes of the pieces that the search ends with, if a judge says these strains for these volumes and refuses all others
fn ends_with(boxes: &[[Vector; 2]], known: &[(f64, f64)]) -> Vec<f64> {
    ends_together(boxes, known, &|_| 1.0, &|_| None)
}

/// The same, if a number of pieces gets so many elements, and so good a worst corner
fn ends_together(boxes: &[[Vector; 2]], known: &[(f64, f64)], count: &(dyn Fn(usize) -> f64 + Sync), worst: &(dyn Fn(usize) -> Option<f64> + Sync)) -> Vec<f64> {
    let pieces = |model: &Model| model.topology().bodies.len();
    let judge = |model: &Model, body: Id<Body>| {
        let size = model.volume(body).value.abs();
        known.iter().find(|known| (size - known.0).abs() < 1e-6).map(|known| known.1).ok_or_else(|| stuck(body))
    };
    let mut work = Work::new(solid("steps", &|maker| maker.boxes("steps", boxes)), Vec::new());
    let together = Together { fits: &|_| true, count: &|model| count(pieces(model)), worst: &|model| worst(pieces(model)) };
    cut_corners_to_fit(&mut work, &[0], &[&judge], &|_, _| Vec::new(), together, WORK, false).unwrap_or_else(|fault| panic!("no cut for {:?}: {}", known, fault));
    let model = work.model();
    let mut sizes: Vec<f64> = model.topology().bodies.ids().map(|body| (1e6 * model.volume(body).value.abs()).round() / 1e6).collect();
    sizes.sort_by(f64::total_cmp);
    sizes
}

/// Rules about solids that can be swept, though some elements are bad. A cut that leaves a small piece with worse ones doesn't help. And one piece more has to be worth it: it has
/// to leave less than half of what is bad, with no more than twice the elements. If bad ones are left, the ends of the search are meshed, and the best one counts.
fn few_pieces() {
    let two = [[[0.0; 3], [3.0, 1.0, 1.0]], [[0.0; 3], [1.0, 1.0, 1.5]]];
    assert_eq!(ends_with(&two, &[(3.5, 2.0), (0.5, 2.5), (3.0, 0.1)]), [3.5]);
    assert_eq!(ends_with(&two, &[(3.5, 2.0), (0.5, 1.5), (3.0, 0.1)]), [0.5, 3.0]);
    // Three steps with heights of 3.1, 2 and 0.8. One cut across the highest leaves 1.1 and 4.8, which can't be cut any further. Two cuts leave the three columns.
    let three = [[[0.0; 3], [3.0, 1.0, 0.8]], [[0.0; 3], [2.0, 1.0, 2.0]], [[0.0; 3], [1.0, 1.0, 3.1]]];
    let with = |high: f64, middle: f64| ends_with(&three, &[(1.1, 1.6), (4.8, 1.5), (3.1, high), (2.0, middle), (0.8, 0.1)]);
    assert_eq!(with(0.1, 1.5), [0.8, 2.0, 3.1]);
    assert_eq!(with(1.5, 0.1), [1.1, 4.8]);

    // What is said of all pieces together: how many elements they get, and what their worst corner is once they are meshed. That counts where some may be bad.
    let (two, three_of_them) = (vec![1.1, 4.8], vec![0.8, 2.0, 3.1]);
    let good = [(1.1, 1.6), (4.8, 1.5), (3.1, 0.1), (2.0, 0.1), (0.8, 1.4)];
    let few = |most: f64| move |pieces: usize| if pieces == 3 { most } else { 100.0 };
    assert_eq!(ends_together(&three, &good, &few(190.0), &|_| None), three_of_them);
    assert_eq!(ends_together(&three, &good, &few(210.0), &|_| None), two);
    let doubtful = [(1.1, 1.6), (4.8, 1.5), (3.1, 1.5), (2.0, 0.1), (0.8, 0.1)];
    let asked = AtomicUsize::new(0);
    let shaped = |own: [Option<f64>; 2], count: &(dyn Fn(usize) -> f64 + Sync)| ends_together(&three, &doubtful, count, &|pieces| {
        asked.fetch_add(1, Ordering::SeqCst);
        own[pieces - 2]
    });
    assert_eq!(shaped([Some(0.3), Some(0.36)], &few(190.0)), three_of_them);
    assert_eq!(shaped([Some(0.3), Some(0.34)], &few(190.0)), two);
    assert_eq!(shaped([None, Some(0.1)], &few(190.0)), three_of_them);
    assert_eq!(shaped([Some(0.3), None], &few(190.0)), two);
    assert!(asked.load(Ordering::SeqCst) == 8, "both ends were to be meshed four times, and {} were", asked.load(Ordering::SeqCst));
    assert_eq!(shaped([Some(0.3), Some(0.9)], &few(210.0)), two);
    assert_eq!(shaped([Some(0.3), Some(0.9)], &|_| 1.1e4), two);
    assert!(asked.load(Ordering::SeqCst) == 9, "only the first end was to be meshed once more, and {} were", asked.load(Ordering::SeqCst) - 8);
}

fn main() {
    strains();
    ends_of_a_surface();
    judges();
    few_pieces();
    vertices();
    neighbours();
    one_by_one();
    spoiling();
    whole();
    sides();
    many_balls();
    far_apart();
    dead_end();
    ways_out();
    let mut cases: Vec<Case> = Vec::new();
    let mut add = |name: &'static str, model: Model, size: f64, pieces: usize, elements: usize, worst: f64| cases.push(Case { name, model, size, pieces, elements, worst });
    add("collar", solid("collar", &|maker| {
        maker.hoop("tube", &[[0.9, 0.0], [1.0, 0.0], [1.0, 1.0], [1.2, 1.0], [1.2, 1.2], [1.0, 1.2], [1.0, 2.0], [0.9, 2.0]]);
    }), 0.1, 2, 1800, 0.99);
    // One cut around the lug's four walls does it, where planes along them would leave seven pieces.
    add("lug", solid("lug", &|maker| maker.boxes("plate", &[[[0.0; 3], [2.0, 1.0, 0.1]], [[0.8, 0.4, 0.0], [1.2, 0.6, 0.4]]])), 0.1, 2, 224, 0.99);
    // The cut of the second one is tried on the first one too, where it does nothing.
    add("two lugs", solid("two lugs", &|maker| {
        maker.boxes("plate", &[[[0.0; 3], [2.0, 1.0, 0.1]], [[0.8, 0.4, 0.0], [1.2, 0.6, 0.4]]]);
        maker.boxes("other", &[[[5.0, 0.0, 0.0], [7.0, 1.0, 0.1]], [[5.8, 0.4, 0.0], [6.2, 0.6, 0.4]]]);
    }), 0.1, 4, 448, 0.99);
    add("groove", solid("groove", &|maker| {
        maker.hoop("tube", &[[0.8, 0.0], [1.0, 0.0], [1.0, 1.0], [0.9, 1.0], [0.9, 1.2], [1.0, 1.2], [1.0, 2.0], [0.8, 2.0]]);
    }), 0.1, 3, 2394, 0.99);
    // Its two legs are cut off where the arc between them begins. What is left below has a side that turns by 90 degrees there, so no layers lead across, and
    // only halves of it can be swept around. The outer leg has a bevel, so with the ends of these halves on its foot it needs the same cut.
    add("fork", solid("fork", &|maker| {
        let centre = [1.3, 0.5];
        let inwards = maker.lathe("ring", &[
            ([1.0, 0.0], Bend::Straight), ([1.6, 0.0], Bend::Straight), ([1.6, 0.7], Bend::Straight), ([1.53, 1.0], Bend::Straight), ([1.5, 1.0], Bend::Straight), ([1.5, 0.5], Bend::Right(centre)),
            ([1.1, 0.5], Bend::Straight), ([1.1, 1.0], Bend::Straight), ([1.0, 1.0], Bend::Straight),
        ], true);
        maker.body("fork", BodyKind::Solid, &inwards);
    }), 0.1, 5, 5866, 0.34);
    // One hole from below and one through the side. No edge has an inner corner, so what parts them is a plane between them.
    add("crossing holes", solid("crossing holes", &|maker| {
        let hole = |maker: &mut Maker, centre: Vector, way: Vector, long: f64, radius: f64| {
            let ends = [0.0, long].map(|high| maker.circle(add_to(centre, scale(way, high)), way, radius));
            let first = maker.draft.faces.len();
            maker.face("hole", cylinder(centre, way, radius), vec![vec![ends[0]], reversed(&[ends[1]])]);
            (ends, first)
        };
        let ([below, above], one) = hole(maker, [1.0, 1.0, 0.0], Z, 1.0, 0.3);
        let ([front, back], other) = hole(maker, [3.0, 0.0, 0.5], [0.0, 1.0, 0.0], 2.0, 0.2);
        let faces = maker.block([4.0, 2.0, 1.0], [vec![vec![below]], vec![reversed(&[above])]]);
        maker.draft.faces[faces[2]].loops.push(vec![front]);
        maker.draft.faces[faces[4]].loops.push(reversed(&[back]));
        maker.body("plate", BodyKind::Solid, &[one, other]);
    }), 0.2, 2, 2446, 0.62);
    // A bent sheet with a hole in each leg can be swept through its wall as it is.
    add("bent sheet", solid("bent sheet", &|maker| {
        let centre = [0.5, 0.5, 0.0];
        let faces = maker.prism(&[
            Side::Straight([0.5, 0.0, 0.0]), Side::Straight([3.0, 0.0, 0.0]), Side::Straight([3.0, 0.2, 0.0]), Side::Around([0.5, 0.2, 0.0], centre, false),
            Side::Straight([0.2, 0.5, 0.0]), Side::Straight([0.2, 3.0, 0.0]), Side::Straight([0.0, 3.0, 0.0]), Side::Around([0.0, 0.5, 0.0], centre, true),
        ], 2.0);
        let mut inwards = vec![faces[2 + 3]];
        for (at, way, sides) in [([2.0, 0.0, 1.0], [0.0, 1.0, 0.0], [0, 2]), ([0.0, 2.0, 1.0], X, [6, 4])] {
            let ends = [0.0, 0.2].map(|high| maker.circle(add_to(at, scale(way, high)), way, 0.3));
            maker.draft.faces[faces[2 + sides[0]]].loops.push(vec![ends[0]]);
            maker.draft.faces[faces[2 + sides[1]]].loops.push(reversed(&[ends[1]]));
            inwards.push(maker.draft.faces.len());
            maker.face("hole", cylinder(at, way, 0.3), vec![vec![ends[0]], reversed(&[ends[1]])]);
        }
        maker.body("sheet", BodyKind::Solid, &inwards);
    }), 0.11, 1, 1896, 0.7);
    // A net of rings on its crown would have many times the cells that the crown needs.
    add("thin head", head_solid(1.0, 0.004, 1.8, 0.2, 0.1), 0.2, 1, 2292, 0.7);
    let (mut elements, mut wrong) = (0, 0);
    for Case { name, model, size, pieces, elements: should, worst } in &cases {
        let judge = |model: &Model, body: Id<Body>| -> Result<f64, Fault> { pipeline::strain(model, body, *size, Steps::Even) };
        let mut work = Work::new(model.clone(), Vec::new());
        let bodies: Vec<usize> = (0..work.model().topology().bodies.len()).collect();
        let cuts = decompose(&mut work, &bodies, &judge).unwrap_or_else(|fault| panic!("{}: {}", name, fault));
        let found = work.model().topology().bodies.len();
        assert!((volume(work.model()) - volume(model)).abs() < 1e-7 * volume(model), "{}: the pieces have another volume", name);
        assert!(found == *pieces && cuts.is_empty() == (found == 1), "{}: {} pieces by {:?}", name, found, cuts);
        for order in [Order::First, Order::Second] {
            let request = Request { order, filling: Filling::Hexes, ..Request::with(Wishes::new(*size)) };
            let checked = mesh_checked(work.model(), &request).unwrap_or_else(|trouble| panic!("{}: {}", name, trouble));
            let count = checked.made.mesh.element_count();
            let least = checked.accepted.solid.expect("it is solid").quality.scaled_jacobian.value;
            if count.abs_diff(*should) * 10 > *should || least < *worst {
                println!("{} {:?}: {} elements, scaled Jacobians from {:.3}", name, order, count, least);
                wrong += 1;
            }
            elements += count;
        }
    }
    assert!(wrong == 0, "{} meshes have changed", wrong);
    // Five sides meet at its tip and are beside each other all around, so that no two of them can be ends. There is no inner corner to cut from, and blocks need three or four sides at each corner.
    let name = "a pyramid with five sides";
    let around = |k: usize| [(1.3 * k as f64).cos(), (1.3 * k as f64).sin(), 0.0];
    let five = solid(name, &|maker| {
        maker.flat("base", &[4, 3, 2, 1, 0].map(around), Vec::new());
        for k in 0..5 {
            maker.flat("side", &[around(k), around((k + 1) % 5), [0.1, 0.2, 0.8]], Vec::new());
        }
        maker.body(name, BodyKind::Solid, &[]);
    });
    let before = volume(&five);
    let mut work = Work::new(five, Vec::new());
    let fault = decompose(&mut work, &[0], &|model, body| pipeline::strain(model, body, 0.1, Steps::Even)).err().unwrap_or_else(|| panic!("{} was cut", name));
    assert!(fault.reason == NO_CUTS && fault.place.is_some() && fault.detail.contains("a face at the side has 1 and 2 edges below and above"), "{}", fault);
    assert!(work.model().topology().bodies.len() == 1 && volume(work.model()) == before, "a refusal leaves the model as it was");
    println!("decompose: ok, {} solids are cut into {} pieces with {} elements", cases.len(), cases.iter().map(|case| case.pieces).sum::<usize>(), elements);
}
