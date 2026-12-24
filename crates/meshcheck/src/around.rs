//! How often a closed surface turns around a point.

use exact::{Point, orient};

use crate::bricks::Half;
use crate::file::File;
use crate::tree::{Bounds, Tree};

/// How often to ask in another direction
const DIRECTIONS: i64 = 40;

/// Flat triangles with their boxes
pub(crate) struct Around {
    /// Its corners, and whether the material is behind it
    triangles: Vec<([Point; 3], bool)>,
    tree: Tree,
}

impl Around {
    /// The flat triangles between the corners of the outer facets
    pub fn of<const N: usize>(file: &File, all: &[Half<N>]) -> Around {
        Around::new(all.iter().map(|half| (half.nodes.map(|node| file.nodes[node as usize]), half.is_front())).collect())
    }

    pub fn new(triangles: Vec<([Point; 3], bool)>) -> Around {
        let boxes: Vec<Bounds> = triangles.iter().map(|triangle| Bounds::of(&triangle.0)).collect();
        Around { triangles, tree: Tree::new(&boxes) }
    }

    /// How often those that count turn around a point that isn't on them. None if every line from it meets an edge.
    pub fn turns(&self, start: Point, counts: &dyn Fn(usize) -> bool) -> Option<i64> {
        let far = exact::LIMIT;
        'directions: for k in 0..DIRECTIONS {
            // Almost along an axis, so that the line passes few boxes
            let aside = |by: i64, at: i64| (at + (k * by + 12_345_679) % (1 << 26) - (1 << 25)).clamp(-far, far);
            let end = match k % 3 {
                0 => Point::new(far, aside(377_914_271, start.y()), aside(618_033_988, start.z())),
                1 => Point::new(aside(377_914_271, start.x()), far, aside(618_033_988, start.z())),
                _ => Point::new(aside(377_914_271, start.x()), aside(618_033_988, start.y()), far),
            }?;
            let mut near = Vec::new();
            self.tree.touching(&Bounds::of(&[start, end]), |number| near.push(number as usize));
            let mut turns = 0;
            for number in near.into_iter().filter(|&number| counts(number)) {
                let ([a, b, c], is_front) = self.triangles[number];
                let (from, to) = (orient(a, b, c, start), orient(a, b, c, end));
                if from * to > 0 {
                    continue;
                }
                let sides = [orient(start, end, a, b), orient(start, end, b, c), orient(start, end, c, a)];
                if sides.contains(&1) && sides.contains(&-1) {
                    continue;
                }
                if from * to == 0 || sides.contains(&0) {
                    continue 'directions;
                }
                // From behind to the front is out of the material.
                turns += if (to > 0) == is_front { 1 } else { -1 };
            }
            return Some(turns);
        }
        None
    }
}
