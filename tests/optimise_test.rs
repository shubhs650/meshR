//! crates: geom_api optimise samples
//! The measure of a tetrahedron, its slope, and the way uphill, against their definitions.

use geom_api::vector::{Vector, add, cross, distance, dot, length, scale, sub};
use optimise::{parts, quality, uphill};
use samples::Random;

fn vector(random: &mut Random, size: i64) -> Vector {
    [0, 1, 2].map(|_| random.around(size) as f64)
}

/// The sine of the angle between the faces at the edge from a to b, whose other corners are c and d
fn sine(a: Vector, b: Vector, c: Vector, d: Vector) -> f64 {
    let along = scale(sub(b, a), 1.0 / distance(a, b));
    let across = |point: Vector| { let away = sub(point, a); sub(away, scale(along, dot(away, along))) };
    let (p, q) = (across(c), across(d));
    dot(along, cross(p, q)) / (length(p) * length(q))
}

fn main() {
    let mut random = Random(5);
    let regular = [[1.0, 1.0, 1.0], [-1.0, 1.0, -1.0], [1.0, -1.0, -1.0], [-1.0, -1.0, 1.0]];
    assert!((quality(regular).abs() - 8f64.sqrt() / 3.0).abs() < 1e-15);
    assert_eq!(quality([[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 1.0, 0.0]]), 0.0);
    assert_eq!(quality([[1.0; 3]; 4]), 0.0);

    let mut signs = [0; 2];
    let mut needles = 0;
    for round in 0..20_000 {
        let [a, b, mut c, mut d] = [0; 4].map(|_| vector(&mut random, 1000));
        let is_needle = round % 2 == 1;
        if is_needle {
            // Two corners close to a, and the third far away
            c = add(a, scale(sub(c, a), 1e-3));
            d = add(a, scale(sub(d, a), 1e-3));
        }
        let volume = dot(cross(sub(b, a), sub(c, a)), sub(d, a));
        if volume.abs() < if is_needle { 1.0 } else { 1e6 } { continue; }
        signs[(volume > 0.0) as usize] += 1;
        // At the edges from a, b and c to d, and then at those across from them
        let by_hand = [sine(a, d, b, c), sine(b, d, c, a), sine(c, d, a, b), sine(b, c, a, d), sine(c, a, b, d), sine(a, b, c, d)];
        let all = parts([a, b, c, d]);
        for k in 0..6 {
            assert!((all[k].0 - by_hand[k]).abs() < 1e-9, "angle {}: {} and {}", k, all[k].0, by_hand[k]);
        }
        // The least height over the longest edge. A millionth of it counts as much as an angle of 1e-5, and otherwise its square decides.
        let faces = [[a, b, c], [a, b, d], [b, c, d], [c, a, d]].map(|[a, b, c]| length(cross(sub(b, a), sub(c, a))));
        let longest = [[a, b], [b, c], [c, a], [a, d], [b, d], [c, d]].iter().fold(0.0f64, |most, [a, b]| most.max(length(sub(*b, *a))));
        let part = volume.abs() / faces.iter().fold(0.0f64, |most, &face| most.max(face)) / longest;
        let height = 1e-5 * (part / 1e-6).powi(2);
        assert!((all[6].0 / height - 1.0).abs() < 1e-9, "height {} and {}", all[6].0, height);
        // The least of all, counted from the good side
        let least = by_hand.iter().fold(height, |least, sine| least.min(sine.abs()));
        needles += (least == height) as usize;
        let sine = quality([a, b, c, d]) * volume.signum();
        // A height has no sign, so a needle that is turned over counts by its angles.
        let least = if volume > 0.0 { least } else { by_hand.iter().fold(f64::INFINITY, |least, sine| least.min(sine.abs())) };
        assert!((sine - least).abs() < 1e-9 && sine > 0.0);
        // The slope tells how they change when d moves a little.
        let step = scale(vector(&mut random, 10), if is_needle { 1e-7 } else { 1e-4 });
        let (more, less) = (parts([a, b, c, add(d, step)]), parts([a, b, c, sub(d, step)]));
        for k in 0..7 {
            let change = (more[k].0 - less[k].0) / 2.0;
            let rounding = 1e-10 * all[k].0.abs().max(1.0);
            assert!((change - dot(all[k].1, step)).abs() < 1e-4 * length(all[k].1) * length(step) + rounding, "part {} of {:?}", k, [a, b, c, d]);
        }
    }
    assert!(signs[0] > 5000 && signs[1] > 5000 && needles > 100, "{:?} {}", signs, needles);

    // Going uphill raises each of them at least as fast as the square of its length says, and no way is much better.
    let mut flat = 0;
    for _ in 0..5_000 {
        let count = 1 + random.below(6);
        let lift = vector(&mut random, 300);
        let slopes: Vec<Vector> = (0..count).map(|_| add(lift, vector(&mut random, 300))).collect();
        let way = uphill(&slopes);
        let speed = slopes.iter().fold(f64::INFINITY, |least, &slope| least.min(dot(slope, way)));
        assert!(speed >= 0.998 * dot(way, way), "{} for {:?}", speed, way);
        if length(way) == 0.0 { flat += 1; }
        for _ in 0..20 {
            let other = vector(&mut random, 100);
            if length(other) == 0.0 { continue; }
            let unit = scale(other, 1.0 / length(other));
            let other = slopes.iter().fold(f64::INFINITY, |least, &slope| least.min(dot(slope, unit)));
            assert!(other <= length(way) * (1.0 + 1e-9) + 1e-9, "{} beats {}", other, length(way));
        }
    }
    assert!(uphill(&[]) == [0.0; 3] && flat > 50, "{}", flat);
    println!("optimise: ok, angles, slopes and ways uphill as defined");
}
