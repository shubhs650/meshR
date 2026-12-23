//! crates: exact
use exact::{Axis, LIMIT, Point, in_sphere, in_sphere_moved, orient, turn};

fn p(x: i64, y: i64, z: i64) -> Point { Point::new(x, y, z).unwrap() }

fn main() {
    let (o, x, y, z) = (p(0, 0, 0), p(1, 0, 0), p(0, 1, 0), p(0, 0, 1));
    assert_eq!(orient(o, x, y, z), 1);
    assert_eq!(orient(x, o, y, z), -1);
    assert_eq!(orient(o, x, y, p(5, -7, 0)), 0);
    assert_eq!(turn(o, x, y, Axis::Z), 1);
    assert_eq!(turn(o, y, z, Axis::X), 1);
    assert_eq!(turn(o, z, x, Axis::Y), 1);
    assert!(Point::new(LIMIT + 1, 0, 0).is_none() && Point::new(0, -LIMIT - 1, 0).is_none());
    let far = p(LIMIT, LIMIT, LIMIT);
    assert_eq!(in_sphere(o, x, y, z, far), -1);
    assert_eq!(in_sphere(o, x, y, z, p(1, 1, 1)), 0);
    assert_eq!(in_sphere(p(-9, 0, 0), p(9, 0, 1), p(0, 9, 0), p(0, 0, 9), o), 1 * orient(p(-9, 0, 0), p(9, 0, 1), p(0, 9, 0), p(0, 0, 9)));
    assert_eq!(in_sphere_moved([o, x, y, z, p(1, 1, 1)], [0, 1, 2, 3, 4]), -1);
    println!("exact: ok");
}
