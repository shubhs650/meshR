//! crates: arena fault geom_api geom_shape geom_model virtual_topo prep model_samples
//! build: release
//! Models with one flaw or one feature each, whose repair has a known volume and known numbers of faces, edges and vertices. Every step is
//! undone as well.

use std::f64::consts::PI;

use fault::Subject;
use geom_api::vector::{Vector, add};
use geom_api::{BodyKind, Geometry};
use geom_shape::{Basic, Kind as Form, Place, Surface};
use model_samples::{Maker, Side, Step, X, Y, Z, ball, check, cylinder, fits, is_close, plane, reversed, scaled, state, volume, work};
use prep::{Kind, Work};

/// The side of a cylinder along z between two circles, with the normal away from the axis
fn around(maker: &mut Maker, name: &str, centre: Vector, height: f64, radius: f64) -> usize {
    let top = add(centre, [0.0, 0.0, height]);
    let rings = [maker.circle(centre, Z, radius), maker.circle(top, Z, radius)];
    maker.face(name, cylinder(centre, Z, radius), vec![vec![rings[0]], reversed(&[rings[1]])])
}

/// A block of 4 by 3 by 1 with a hole through it, a blind one, and a round boss
fn drilled() -> Maker {
    let mut maker = Maker::default();
    let ring = |maker: &mut Maker, x: f64, y: f64, z: f64, radius: f64| maker.circle([x, y, z], Z, radius);
    let below = vec![vec![ring(&mut maker, 1.0, 1.0, 0.0, 0.2)]];
    let above = [(1.0, 1.0, 0.2), (2.0, 2.0, 0.3), (3.0, 1.0, 0.4)].map(|(x, y, radius)| reversed(&[ring(&mut maker, x, y, 1.0, radius)])).to_vec();
    maker.block([4.0, 3.0, 1.0], [below, above]);
    let through = around(&mut maker, "through", [1.0, 1.0, 0.0], 1.0, 0.2);
    let blind = around(&mut maker, "blind", [2.0, 2.0, 0.5], 0.5, 0.3);
    let floor = ring(&mut maker, 2.0, 2.0, 0.5, 0.3);
    maker.face("floor", plane([2.0, 2.0, 0.5], Z), vec![vec![floor]]);
    around(&mut maker, "boss", [3.0, 1.0, 1.0], 0.6, 0.4);
    let lid = ring(&mut maker, 3.0, 1.0, 1.6, 0.4);
    maker.face("lid", plane([3.0, 1.0, 1.6], Z), vec![vec![lid]]);
    maker.body("drilled", BodyKind::Solid, &[through, blind]);
    // Seen from above, the loop of a hole runs against the clock, and that of a face around it with it.
    maker
}

fn features() {
    let mut work = work(drilled());
    let whole = 12.0 - PI * 0.04 - PI * 0.09 * 0.5 + PI * 0.16 * 0.6;
    is_close("the drilled block", volume(work.model()), whole);
    let before = state(&work);
    assert_eq!(before.1, [11, 18, 8]);
    assert!(work.remove_features(Kind::Hole, 0.5).is_empty());
    check("without the small hole", &mut work, whole + PI * 0.04, [10, 16, 8], before);
    assert!(work.remove_features(Kind::Hole, 0.7).is_empty());
    check("without holes", &mut work, whole + PI * 0.04 + PI * 0.045, [8, 14, 8], before);
    assert!(work.remove_features(Kind::Boss, 1.0).is_empty());
    check("without the boss", &mut work, whole - PI * 0.096, [9, 16, 8], before);
    assert!(work.remove_features(Kind::Boss, 0.7).is_empty() && work.changes().is_empty(), "nothing is that small");
    let floor = work.model().topology().faces.ids().find(|&face| work.model().topology().faces[face].name == "floor").unwrap();
    work.remove_features_of(&[floor.index()]).unwrap();
    check("without the hole of a floor", &mut work, whole + PI * 0.045, [9, 16, 8], before);
    let fault = work.remove_features_of(&[0]).unwrap_err();
    assert_eq!(fault.reason, prep::NOT_REMOVABLE, "{}", fault);

    // Groups come along, and hold what they need.
    let id = |work: &Work, name: &str| {
        let faces = &work.model().topology().faces;
        Subject::Face(faces.ids().find(|&face| faces[face].name == name).unwrap().number())
    };
    let (top, blind) = (id(&work, "above"), id(&work, "blind"));
    work.add_to_group("load", &[top]).unwrap();
    work.add_to_group("bolt", &[blind]).unwrap();
    let failed = work.remove_features(Kind::Hole, 0.7);
    assert_eq!(failed.len(), 1, "{:?}", failed);
    assert_eq!(failed[0].1.reason, prep::GROUP_LOST);
    is_close("with the bolt's hole", volume(work.model()), whole + PI * 0.04);
    assert_eq!(work.groups()[0].members, [id(&work, "above")]);
    assert_eq!(work.groups()[1].members, [id(&work, "blind")]);
    assert!(work.add_to_group("load", &[Subject::Face(99)]).is_err());
}

/// Two rings around z, as the loops of a face between them whose normal points away from the axis
fn band(maker: &mut Maker, low: (f64, f64), high: (f64, f64)) -> Vec<Vec<Step>> {
    let rings = [low, high].map(|(z, radius)| maker.circle([0.0, 0.0, z], Z, radius));
    vec![vec![rings[0]], reversed(&rings[1..])]
}

/// Holes and bosses that lead to something larger, and rings that are neither
fn large_and_small() {
    let origin = [0.0; 3];
    let disc = PI * 0.01;
    // A hole into a cave, once a ball and once a bottle. The bottle has no edge that parts it from its neck.
    let deep = (0.25f64 - 0.01).sqrt();
    let cap = |height: f64, radius: f64| PI * height * height * (3.0 * radius - height) / 3.0;
    let mut maker = Maker::default();
    let ring = maker.circle([1.0, 1.0, 2.0], Z, 0.1);
    maker.block([2.0, 2.0, 2.0], [Vec::new(), vec![reversed(&[ring])]]);
    let foot = maker.circle([1.0, 1.0, 1.0 + deep], Z, 0.1);
    let neck = maker.face("neck", cylinder([1.0, 1.0, 1.0], Z, 0.1), vec![reversed(&[ring]), vec![foot]]);
    let ring = maker.circle([1.0, 1.0, 1.0 + deep], Z, 0.1);
    let cave = maker.face("cave", ball([1.0; 3], Z, 0.5), vec![reversed(&[ring])]);
    maker.body("a cave", BodyKind::Solid, &[neck, cave]);
    let mut work = model_samples::work(maker);
    let hole = PI / 6.0 - cap(0.5 - deep, 0.5) + disc * (1.0 - deep);
    is_close("a block with a cave", volume(work.model()), 8.0 - hole);
    let before = state(&work);
    assert!(work.remove_features(Kind::Hole, 0.3).is_empty());
    check("a closed cave", &mut work, 8.0 - PI / 6.0, [7, 12, 8], before);
    work.remove_features_of(&[neck]).unwrap();
    check("a cave without its neck", &mut work, 8.0 - PI / 6.0, [7, 12, 8], before);

    let mut maker = Maker::default();
    let ring = maker.circle([1.0, 1.0, 2.0], Z, 0.1);
    maker.block([2.0, 2.0, 2.0], [Vec::new(), vec![reversed(&[ring])]]);
    let neck = around(&mut maker, "neck", [1.0, 1.0, 1.7], 0.3, 0.1);
    let rings = [(1.7, 0.1), (1.2, 0.6)].map(|(z, radius)| maker.circle([1.0, 1.0, z], Z, radius));
    let cone = Surface::Basic(Basic { place: Place::at([1.0, 1.0, 1.2]), kind: Form::Cone { radius: 0.6, slope: -1.0 } });
    let shoulder = maker.face("shoulder", cone, vec![vec![rings[1]], reversed(&rings[..1])]);
    let side = around(&mut maker, "side", [1.0, 1.0, 0.5], 0.7, 0.6);
    let ring = maker.circle([1.0, 1.0, 0.5], Z, 0.6);
    maker.face("ground", plane([1.0, 1.0, 0.5], Z), vec![vec![ring]]);
    maker.body("a bottle", BodyKind::Solid, &[neck, shoulder, side]);
    let mut work = model_samples::work(maker);
    let bottle = disc * 0.3 + PI * 0.5 / 3.0 * (0.36 + 0.06 + 0.01) + PI * 0.36 * 0.7;
    is_close("a block with a bottle in it", volume(work.model()), 8.0 - bottle);
    let before = state(&work);
    assert!(work.remove_features(Kind::Hole, 0.3).is_empty() && work.changes().is_empty(), "the neck is small, and the bottle isn't");
    assert!(work.remove_features(Kind::Hole, 1.0).is_empty());
    check("without the bottle", &mut work, 8.0, [6, 12, 8], before);

    // A ball at the end of a rod is a part of what stands out.
    let mut maker = Maker::default();
    let ring = maker.circle([1.0, 1.0, 1.0], Z, 0.1);
    maker.block([2.0, 2.0, 1.0], [Vec::new(), vec![reversed(&[ring])]]);
    around(&mut maker, "rod", [1.0, 1.0, 1.0], 1.0, 0.1);
    let ring = maker.circle([1.0, 1.0, 2.0], Z, 0.1);
    maker.face("ball", ball([1.0, 1.0, 2.0 + deep], Z, 0.5), vec![vec![ring]]);
    maker.body("a rod", BodyKind::Solid, &[]);
    let mut work = model_samples::work(maker);
    is_close("a block with a rod", volume(work.model()), 4.0 + disc + PI / 6.0 - cap(0.5 - deep, 0.5));
    let before = state(&work);
    assert!(work.remove_features(Kind::Boss, 1.0).is_empty());
    check("without the rod", &mut work, 4.0, [6, 12, 8], before);

    // A shallow hole far from the middle of the model, just within the limit
    let mut maker = Maker::default();
    let ring = maker.circle([1.0, 1.0, 10.0], Z, 0.3);
    maker.block([2.0, 2.0, 10.0], [Vec::new(), vec![reversed(&[ring])]]);
    let blind = around(&mut maker, "blind", [1.0, 1.0, 9.8], 0.2, 0.3);
    let ring = maker.circle([1.0, 1.0, 9.8], Z, 0.3);
    maker.face("ground", plane([1.0, 1.0, 9.8], Z), vec![vec![ring]]);
    maker.body("a tower", BodyKind::Solid, &[blind]);
    let mut work = model_samples::work(maker);
    let before = state(&work);
    assert!(work.remove_features(Kind::Hole, 0.601).is_empty());
    check("without a hole far from the middle", &mut work, 40.0, [6, 12, 8], before);

    // A hole along the axis of a ball goes around both of its poles.
    let mut maker = Maker::default();
    let high = (1.0f64 - 0.04).sqrt();
    let loops = band(&mut maker, (-high, 0.2), (high, 0.2));
    maker.face("ball", ball(origin, Z, 1.0), loops.clone());
    let hole = maker.face("hole", cylinder(origin, Z, 0.2), loops);
    maker.body("a bead", BodyKind::Solid, &[hole]);
    let mut work = model_samples::work(maker);
    is_close("a bead", volume(work.model()), 4.0 / 3.0 * PI * high * high * high);
    let before = state(&work);
    assert!(work.remove_features(Kind::Hole, 0.5).is_empty());
    check("a bead without its hole", &mut work, 4.0 / 3.0 * PI, [1, 0, 0], before);

    // A flat top on a cone isn't a hole in its tip, and half a ball on a shaft isn't one with a boss.
    let mut maker = Maker::default();
    maker.turned(&[(1.0, 0.0), (0.1, 0.2)]);
    maker.body("a cone", BodyKind::Solid, &[]);
    let mut cone = model_samples::work(maker);
    let mut maker = Maker::default();
    let rings = [0.0, 1.0].map(|z| maker.circle([0.0, 0.0, z], Z, 0.1));
    maker.face("shaft", cylinder(origin, Z, 0.1), vec![vec![rings[0]], reversed(&rings[1..])]);
    maker.face("top", ball([0.0, 0.0, 1.0], Z, 0.1), vec![vec![rings[1]]]);
    maker.face("foot", ball(origin, Z, 0.1), vec![reversed(&rings[..1])]);
    maker.body("a pill", BodyKind::Solid, &[]);
    let mut pill = model_samples::work(maker);
    is_close("a pill", volume(pill.model()), disc + 4.0 / 3.0 * PI * 1e-3);
    for work in [&mut cone, &mut pill] {
        for kind in [Kind::Hole, Kind::Boss] {
            assert!(work.remove_features(kind, 0.5).is_empty() && work.changes().is_empty(), "{:?}: {}", kind, work.changes()[0]);
        }
    }

    // A tube whose bore widens to a sharp edge at its foot: the bore leads back to the face where it starts.
    let mut maker = Maker::default();
    let loops = band(&mut maker, (0.0, 0.5), (1.0, 0.5));
    maker.face("side", cylinder(origin, Z, 0.5), loops);
    let loops = band(&mut maker, (0.0, 0.5), (1.0, 0.1));
    let cone = Surface::Basic(Basic { place: Place::at(origin), kind: Form::Cone { radius: 0.5, slope: -0.4 } });
    let bore = maker.face("bore", cone, loops);
    let rings = [0.5, 0.1].map(|radius| maker.circle([0.0, 0.0, 1.0], Z, radius));
    maker.face("top", plane([0.0, 0.0, 1.0], Z), vec![vec![rings[0]], reversed(&rings[1..])]);
    maker.body("a sharp tube", BodyKind::Solid, &[bore]);
    let mut work = model_samples::work(maker);
    is_close("a sharp tube", volume(work.model()), PI * 0.25 - PI / 3.0 * (0.25 + 0.05 + 0.01));
    assert!(work.remove_features(Kind::Hole, 2.0).is_empty() && work.changes().is_empty(), "nothing is left to close the bore");
}

/// A block of 4 by 4 by 1 with a pocket of depth 0.3 in the middle of its top, whose outline is turned by an angle. The outline goes
/// counterclockwise, by the corners and, where an arc of a radius leads to the next one, that radius.
fn pocketed(angle: f64, outline: &[(f64, f64, Option<f64>)]) -> Maker {
    let mut maker = Maker::default();
    let (s, c) = angle.sin_cos();
    let at = |k: usize, z: f64| {
        let (x, y, _) = outline[k % outline.len()];
        [2.0 + x * c - y * s, 2.0 + x * s + y * c, z]
    };
    // An arc is half a turn here, so its centre is half of the way.
    let centre = |k: usize, z: f64| scaled(add(at(k, z), at(k + 1, z)), 0.5);
    let mut ring = |maker: &mut Maker, z: f64| -> Vec<Step> {
        (0..outline.len()).map(|k| match outline[k].2 {
            Some(_) => maker.arc(centre(k, z), Z, at(k, z), at(k + 1, z)),
            None => maker.line(at(k, z), at(k + 1, z)),
        }).collect()
    };
    let (mouth, foot) = (ring(&mut maker, 1.0), ring(&mut maker, 0.7));
    maker.block([4.0, 4.0, 1.0], [Vec::new(), vec![reversed(&mouth)]]);
    let mut round = Vec::new();
    for (k, corner) in outline.iter().enumerate() {
        let name = format!("wall {}", k);
        let Some(radius) = corner.2 else {
            maker.flat(&name, &[at(k, 0.7), at(k, 1.0), at(k + 1, 1.0), at(k + 1, 0.7)], Vec::new());
            continue;
        };
        let up = maker.line(at(k + 1, 0.7), at(k + 1, 1.0));
        let down = maker.line(at(k, 1.0), at(k, 0.7));
        round.push(maker.face(&name, cylinder(centre(k, 0.7), Z, radius), vec![vec![foot[k], up, reversed(&mouth[k..k + 1])[0], down]]));
    }
    maker.face("floor", plane([2.0, 2.0, 0.7], Z), vec![foot]);
    maker.body("a block with a pocket", BodyKind::Solid, &round);
    maker
}

/// How wide a pocket is doesn't depend on how it lies.
fn width() {
    let half = [0.3, 0.2];
    let square = |[a, b]: [f64; 2]| vec![(-a, -b, None), (a, -b, None), (a, b, None), (-a, b, None)];
    // A slot of length 1, ends included, and a round pocket of two halves
    let slot = vec![(-0.3, -0.2, None), (0.3, -0.2, Some(0.2)), (0.3, 0.2, None), (-0.3, 0.2, Some(0.2))];
    let disc = vec![(-0.3, 0.0, Some(0.3)), (0.3, 0.0, Some(0.3))];
    let shapes = [
        ("a pocket", square(half), 0.24, 0.26f64.sqrt()),
        ("a slot", slot, 0.24 + PI * 0.04, 0.58f64.sqrt()),
        ("a round pocket", disc, PI * 0.09, 0.6),
    ];
    for (name, outline, area, wide) in shapes {
        for angle in [0.0, 0.2, PI / 4.0, 1.3, 2.9] {
            let what = format!("{} turned by {}", name, angle);
            let mut work = work(pocketed(angle, &outline));
            is_close(&what, volume(work.model()), 16.0 - 0.3 * area);
            let before = state(&work);
            assert!(work.remove_features(Kind::Hole, wide * (1.0 - 1e-5)).is_empty() && work.changes().is_empty(), "{} is wider", what);
            // Exactly as wide as the limit is within it, however the last digit is rounded.
            assert!(work.remove_features(Kind::Hole, wide).is_empty());
            assert_eq!(work.changes().len(), 1, "{} is as wide as that", what);
            check(&what, &mut work, 16.0, [6, 12, 8], before);
        }
    }
}

/// A hole of radius 0.2 through a block, with one of radius 0.4 around its upper half. A loop of the step in it is around the small one, so
/// that is a hole of its own as well.
fn stepped(is_upside_down: bool) -> Maker {
    let mut maker = Maker::default();
    let ring = |maker: &mut Maker, z: f64, radius: f64| maker.circle([1.0, 1.0, z], Z, radius);
    let [narrow, wide] = if is_upside_down { [0.4, 0.2] } else { [0.2, 0.4] };
    let below = vec![vec![ring(&mut maker, 0.0, narrow)]];
    let above = vec![reversed(&[ring(&mut maker, 1.0, wide)])];
    maker.block([2.0, 2.0, 1.0], [below, above]);
    let low = around(&mut maker, "low", [1.0, 1.0, 0.0], 0.5, narrow);
    let high = around(&mut maker, "high", [1.0, 1.0, 0.5], 0.5, wide);
    let [inner, outer] = [0.2, 0.4].map(|radius| ring(&mut maker, 0.5, radius));
    let way = if is_upside_down { -1.0 } else { 1.0 };
    let loops = if is_upside_down { vec![reversed(&[outer]), vec![inner]] } else { vec![vec![outer], reversed(&[inner])] };
    maker.face("step", plane([1.0, 1.0, 0.5], scaled(Z, way)), loops);
    maker.body("a stepped hole", BodyKind::Solid, &[low, high]);
    maker
}

/// A hole that leads through another one goes with it, whichever is found first.
fn steps_in_holes() {
    for is_upside_down in [false, true] {
        let mut work = work(stepped(is_upside_down));
        let (narrow, wide) = (PI * 0.04 * 0.5, PI * 0.16 * 0.5);
        is_close("a block with a stepped hole", volume(work.model()), 4.0 - narrow - wide);
        let before = state(&work);
        assert_eq!(before.1, [9, 16, 8]);
        assert!(work.remove_features(Kind::Hole, 0.5).is_empty());
        check("without the narrow part", &mut work, 4.0 - wide, [8, 14, 8], before);
        assert!(work.remove_features(Kind::Hole, 0.9).is_empty());
        assert_eq!(work.changes().len(), 1, "both go in one step");
        check("without the stepped hole", &mut work, 4.0, [6, 12, 8], before);

        // If the wide part has to stay, the narrow one still goes, and the other is named.
        let name = if is_upside_down { "low" } else { "high" };
        let faces = &work.model().topology().faces;
        let seat = Subject::Face(faces.ids().find(|&face| faces[face].name == name).unwrap().number());
        work.add_to_group("seat", &[seat]).unwrap();
        let failed = work.remove_features(Kind::Hole, 0.9);
        assert_eq!(failed.len(), 1, "{:?}", failed);
        assert_eq!(failed[0].1.reason, prep::GROUP_LOST);
        is_close("with the seat of the bolt", volume(work.model()), 4.0 - wide);
    }
}

/// The outline of a square of side 2 with one corner rounded or cut
fn outline(corner: &str) -> Vec<Side> {
    let mut sides = vec![Side::Straight([0.0, 0.0, 0.0]), Side::Straight([2.0, 0.0, 0.0])];
    match corner {
        "round" => sides.extend([Side::Around([2.0, 1.7, 0.0], [1.7, 1.7, 0.0], true), Side::Straight([1.7, 2.0, 0.0])]),
        "cut" => sides.extend([Side::Straight([2.0, 1.8, 0.0]), Side::Straight([1.8, 2.0, 0.0])]),
        "oval" => sides.extend([Side::Oval([2.0, 1.8, 0.0], [1.7, 1.8, 0.0]), Side::Straight([1.7, 2.0, 0.0])]),
        // The corner is hollow, with a fillet in it.
        "hollow" => sides.extend([
            Side::Straight([2.0, 1.0, 0.0]), Side::Around([1.2, 1.0, 0.0], [1.2, 1.2, 0.0], false), Side::Straight([1.0, 1.2, 0.0]),
            Side::Straight([1.0, 2.0, 0.0]),
        ]),
        _ => sides.push(Side::Straight([2.0, 2.0, 0.0])),
    }
    sides.push(Side::Straight([0.0, 2.0, 0.0]));
    sides
}

/// A block with all twelve edges and all eight corners rounded
fn rounded(size: Vector, radius: f64) -> Maker {
    let mut maker = Maker::default();
    let inner = |k: usize, up: bool| if up { size[k] - radius } else { radius };
    let axes = [X, Y, Z];
    let far = |k: usize, up: bool| if up { axes[k] } else { scaled(axes[k], -1.0) };
    let centre = |at: [bool; 3]| [inner(0, at[0]), inner(1, at[1]), inner(2, at[2])];
    // Where the ball around a corner's centre touches the side across an axis
    let touch = |at: [bool; 3], k: usize| add(centre(at), scaled(far(k, at[k]), radius));
    for k in 0..3 {
        let (i, j) = ((k + 1) % 3, (k + 2) % 3);
        for up in [false, true] {
            let corners: Vec<Vector> = [(false, false), (true, false), (true, true), (false, true)].map(|(a, b)| {
                let mut at = [up; 3];
                (at[i], at[j]) = (a, b);
                touch(at, k)
            }).to_vec();
            let corners: Vec<Vector> = if up { corners } else { corners.into_iter().rev().collect() };
            maker.flat(&format!("flat {} {}", k, up), &corners, Vec::new());
        }
        // The four edges along this axis
        for (a, b) in [(false, false), (true, false), (true, true), (false, true)] {
            let at = |up: bool| {
                let mut at = [up; 3];
                (at[i], at[j]) = (a, b);
                at
            };
            let [low, high] = [at(false), at(true)];
            // Around the axis by the right hand
            let (from, to) = if a == b { (i, j) } else { (j, i) };
            let arcs = [low, high].map(|at| maker.arc(centre(at), axes[k], touch(at, from), touch(at, to)));
            let sides = [from, to].map(|side| maker.line(touch(low, side), touch(high, side)));
            let ring = vec![arcs[0], sides[1], (arcs[1].0, !arcs[1].1), (sides[0].0, !sides[0].1)];
            maker.face(&format!("fillet {} {} {}", k, a, b), cylinder(centre(low), axes[k], radius), vec![ring]);
        }
    }
    for number in 0..8 {
        let at = [number & 1 == 1, number & 2 == 2, number & 4 == 4];
        // Counterclockwise as seen from outside, if an even number of ways goes down
        let is_even = at.iter().filter(|up| !**up).count() % 2 == 0;
        let ring: Vec<Step> = (0..3).map(|k| {
            let axis = (k + 2) % 3;
            let (from, to) = (touch(at, k), touch(at, (k + 1) % 3));
            let z = if is_even == at[axis] { axes[axis] } else { scaled(axes[axis], -1.0) };
            let z = if is_even { z } else { scaled(z, 1.0) };
            maker.arc(centre(at), z, from, to)
        }).collect();
        let ring = if is_even { ring } else { reversed(&ring) };
        let across = add(far(0, at[0]), far(1, !at[1]));
        maker.face(&format!("corner {}", number), ball(centre(at), scaled(across, 0.5f64.sqrt()), radius), vec![ring]);
    }
    maker.body("rounded", BodyKind::Solid, &[]);
    maker
}

fn fillets() {
    let square = 4.0;
    for (corner, truth, left, name, height) in [
        ("round", square - 0.09 * (1.0 - PI / 4.0), square, "a fillet", 1.5),
        ("hollow", square - 1.0 + 0.04 * (1.0 - PI / 4.0), square - 1.0, "a hollow fillet", 1.5),
        ("cut", square - 0.02, square, "a chamfer", 1.5),
        // Wider than it is long
        ("cut", square - 0.02, square, "a chamfer at the corner of a sheet", 0.05),
    ] {
        let mut maker = Maker::default();
        let faces = maker.prism(&outline(corner), height);
        let inwards: &[usize] = if corner == "hollow" { &faces[5..6] } else { &[] };
        maker.body(corner, BodyKind::Solid, inwards);
        let mut work = work(maker);
        is_close(name, volume(work.model()), height * truth);
        let before = state(&work);
        let count = if corner == "hollow" { 6 } else { 4 };
        let failed = if corner == "cut" { work.remove_chamfers(0.3) } else { work.remove_fillets(0.3) };
        assert!(failed.is_empty(), "{}: {:?}", name, failed);
        assert_eq!(work.changes().len(), 1, "{}: it was found", name);
        check(name, &mut work, height * left, [count + 2, 3 * count, 2 * count], before);
        let failed = if corner == "cut" { work.remove_chamfers(0.1) } else { work.remove_fillets(0.1) };
        assert!(failed.is_empty() && work.changes().is_empty(), "{}: it is larger than that", name);
    }

    // The file is a little off: the faces meet beside the ends of the old edges, and the edges know how far.
    let mut maker = Maker::default();
    let faces = maker.prism(&outline("round"), 1.5);
    maker.draft.uncertainty = 1e-6;
    maker.draft.faces[faces[1]].surface = plane([0.0, 0.0, 1.5 + 3e-7], Z);
    maker.body("loose", BodyKind::Solid, &[]);
    let mut loose = work(maker);
    assert!(loose.remove_fillets(0.3).is_empty() && loose.changes().len() == 1);
    fits("a loose block without its fillet", loose.model());
    let gap = |edge| loose.model().gap_of_edge(edge);
    assert!(loose.model().topology().edges.ids().any(|edge| (gap(edge) - 3e-7).abs() < 1e-9), "some edges end at the wrong height");

    // Cuts across a round side, whose edges have to go on around, some of them far
    for turn in [5.0f64, 7.0, 12.0, 20.0, 35.0, 60.0, 80.0] {
        let turn = turn.to_radians();
        let round = [2.0 * turn.cos(), 2.0 * turn.sin(), 0.0];
        let mut maker = Maker::default();
        let faces = maker.prism(&[Side::Straight([0.0; 3]), Side::Around([2.0, 0.0, 0.0], [0.0; 3], true), Side::Straight(round), Side::Straight([0.0, 1.9, 0.0])], 4.0);
        maker.body("cut", BodyKind::Solid, &[]);
        let mut work = work(maker);
        let before = state(&work);
        work.remove_strips(&faces[4..5]).unwrap();
        check("a round side without a cut", &mut work, 4.0 * PI, [5, 9, 6], before);
    }

    // In the thin block, the upright fillets are shorter than they are wide, and in the last one they are as long.
    for (a, b, c, r) in [(3.0, 2.0, 1.0, 0.2), (3.0, 2.0, 0.5, 0.2), (3.0, 2.0, 1.0 + 8.0 * (PI / 32.0).sin(), 0.5)] {
        let mut work = model_samples::work(rounded([a, b, c], r));
        let (x, y, z) = (a - 2.0 * r, b - 2.0 * r, c - 2.0 * r);
        let truth = x * y * z + 2.0 * r * (x * y + y * z + z * x) + PI * r * r * (x + y + z) + 4.0 / 3.0 * PI * r * r * r;
        is_close("a rounded block", volume(work.model()), truth);
        let before = state(&work);
        assert_eq!(before.1, [26, 48, 24]);
        let failed = work.remove_fillets(r);
        assert!(failed.is_empty(), "{:?}", failed);
        check("a block without its fillets", &mut work, a * b * c, [6, 12, 8], before);
    }

    // The top of a hipped roof goes as a chamfer between its longer sides. If it is a square, there is no telling which way.
    for long in [1.0, 0.5] {
        let (a, b, z) = (long + 1.0, 1.5, 0.5);
        let [low, high] = [[[0.0, 0.0, 0.0], [a, 0.0, 0.0], [a, b, 0.0], [0.0, b, 0.0]], [[z, z, z], [a - z, z, z], [a - z, b - z, z], [z, b - z, z]]];
        let mut maker = Maker::default();
        maker.flat("below", &[low[3], low[2], low[1], low[0]], Vec::new());
        maker.flat("top", &high, Vec::new());
        for k in 0..4 {
            let next = (k + 1) % 4;
            maker.flat("side", &[low[k], low[next], high[next], high[k]], Vec::new());
        }
        maker.body("roof", BodyKind::Solid, &[]);
        let mut roof = work(maker);
        let before = state(&roof);
        assert!(roof.remove_chamfers(0.6).is_empty());
        if long == 0.5 {
            assert!(roof.changes().is_empty(), "{}", roof.changes()[0]);
        } else {
            check("a roof with a ridge", &mut roof, 0.84375, [5, 9, 6], before);
        }
    }

    // The radius of an oval fillet goes from 2/15 to 9/20, and the largest one counts.
    let mut maker = Maker::default();
    maker.prism(&outline("oval"), 1.5);
    maker.body("oval", BodyKind::Solid, &[]);
    let mut oval = work(maker);
    is_close("an oval fillet", volume(oval.model()), 1.5 * (square - 0.06 * (1.0 - PI / 4.0)));
    let before = state(&oval);
    assert!(oval.remove_fillets(0.44).is_empty() && oval.changes().is_empty(), "it is larger than that");
    assert!(oval.remove_fillets(0.451).is_empty());
    check("an oval fillet", &mut oval, 1.5 * square, [6, 12, 8], before);

    // The round rim of a disc is a strip between two faces that never meet.
    let mut maker = Maker::default();
    let rings = [-0.2, 0.2].map(|z| maker.circle([0.0, 0.0, z], Z, 1.0));
    let torus = Surface::Basic(Basic { place: Place::at([0.0; 3]), kind: Form::Torus { major: 1.0, minor: 0.2 } });
    maker.face("rim", torus, vec![vec![rings[0]], reversed(&rings[1..])]);
    maker.face("below", plane([0.0, 0.0, -0.2], scaled(Z, -1.0)), vec![reversed(&rings[..1])]);
    maker.face("above", plane([0.0, 0.0, 0.2], Z), vec![vec![rings[1]]]);
    maker.body("disc", BodyKind::Solid, &[]);
    let mut disc = work(maker);
    is_close("a round disc", volume(disc.model()), PI * 0.4 + PI * PI * 0.04 + 4.0 / 3.0 * PI * 0.008);
    let before = state(&disc);
    let failed = disc.remove_fillets(0.2);
    assert!(failed.len() == 1 && failed[0].1.reason == prep::NOT_REMOVABLE, "{:?}", failed);
    assert_eq!(state(&disc), before);

    // Around an axis: a chamfer at the foot, a fillet below a collar, and one at its rim
    for (name, profile, truth, is_fillet) in [
        ("a chamfered shaft", vec![(0.9, 0.0), (1.0, 0.1), (1.0, 2.0)], 2.0 * PI, false),
        ("a cone between shafts", vec![(1.0, 0.0), (1.0, 1.0), (0.9, 1.1), (0.5, 1.1), (0.5, 2.0)], PI * 1.1 + 0.25 * PI * 0.9, false),
    ] {
        let mut maker = Maker::default();
        maker.turned(&profile);
        maker.body(name, BodyKind::Solid, &[]);
        let mut work = model_samples::work(maker);
        let before = state(&work);
        let failed = if is_fillet { work.remove_fillets(0.2) } else { work.remove_chamfers(0.2) };
        assert!(failed.is_empty(), "{}: {:?}", name, failed);
        assert_eq!(work.changes().len(), 1, "{}: it was found", name);
        check(name, &mut work, truth, [before.1[0] - 1, before.1[1] - 1, 0], before);
    }
    // A torus between a shaft and a collar
    let mut maker = Maker::default();
    let at = |z: f64| [0.0, 0.0, z];
    let rings = [(0.0, 0.5), (0.8, 0.5), (1.0, 0.7), (1.0, 1.0), (1.4, 1.0)].map(|(z, radius)| maker.circle(at(z), Z, radius));
    maker.face("foot", plane(at(0.0), scaled(Z, -1.0)), vec![reversed(&rings[..1])]);
    maker.face("shaft", cylinder(at(0.0), Z, 0.5), vec![vec![rings[0]], reversed(&rings[1..2])]);
    let torus = Surface::Basic(Basic { place: Place::at(at(0.8)), kind: Form::Torus { major: 0.7, minor: 0.2 } });
    let hollow = maker.face("hollow", torus, vec![vec![rings[2]], reversed(&rings[1..2])]);
    maker.face("under the collar", plane(at(1.0), scaled(Z, -1.0)), vec![reversed(&rings[3..4]), vec![rings[2]]]);
    maker.face("collar", cylinder(at(1.0), Z, 1.0), vec![vec![rings[3]], reversed(&rings[4..5])]);
    maker.face("head", plane(at(1.4), Z), vec![vec![rings[4]]]);
    maker.body("bolt", BodyKind::Solid, &[hollow]);
    let mut work = model_samples::work(maker);
    let before = state(&work);
    let failed = work.remove_fillets(0.2);
    assert!(failed.is_empty(), "{:?}", failed);
    check("a bolt without the fillet under its head", &mut work, PI * 0.25 + PI * 0.4, [5, 4, 0], before);
}

fn main() {
    features();
    large_and_small();
    width();
    steps_in_holes();
    fillets();
    println!("prep: ok");
}
