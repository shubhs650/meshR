//! crates: geom_api optimise samples
//! The measure of a tetrahedron, its slope, and the way uphill, against their definitions.

use geom_api::vector::{Vector, add, cross, distance, dot, length, scale, sub};
use optimise::{quality, sines, uphill};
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
    for _ in 0..20_000 {
        let [a, b, c, d] = [0; 4].map(|_| vector(&mut random, 1000));
        let volume = dot(cross(sub(b, a), sub(c, a)), sub(d, a));
        if volume.abs() < 1e6 { continue; }
        signs[(volume > 0.0) as usize] += 1;
        // At the edges from a, b and c to d, and then at those across from them
        let by_hand = [sine(a, d, b, c), sine(b, d, c, a), sine(c, d, a, b), sine(b, c, a, d), sine(c, a, b, d), sine(a, b, c, d)];
        let all = sines([a, b, c, d]);
        for k in 0..6 {
            assert!((all[k].0 - by_hand[k]).abs() < 1e-9, "angle {}: {} and {}", k, all[k].0, by_hand[k]);
        }
        // The least of them, counted from the good side
        let least = by_hand.iter().fold(f64::INFINITY, |least, sine| least.min(sine.abs()));
        assert!((quality([a, b, c, d]).abs() - least).abs() < 1e-9 && quality([a, b, c, d]) * volume > 0.0);
        // The slope tells how they change when d moves a little.
        let step = scale(vector(&mut random, 10), 1e-4);
        let (more, less) = (sines([a, b, c, add(d, step)]), sines([a, b, c, sub(d, step)]));
        for k in 0..6 {
            let change = (more[k].0 - less[k].0) / 2.0;
            assert!((change - dot(all[k].1, step)).abs() < 1e-4 * length(all[k].1) * length(step) + 1e-10);
        }
    }
    assert!(signs[0] > 5000 && signs[1] > 5000);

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
