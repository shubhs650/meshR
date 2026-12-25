//! The point that is furthest from the planes around it, for a new node that has to see all faces of a hole.

use geom_api::vector::{Vector, add, dot, scale};

/// All `x` with `dot(normal, x) >= from`. The normal has length 1 and points inwards.
#[derive(Clone, Copy, Debug)]
pub struct Half {
    pub normal: Vector,
    pub from: f64,
}

impl Half {
    /// How far a point is within
    pub fn depth(&self, point: Vector) -> f64 {
        dot(self.normal, point) - self.from
    }
}

/// More steps than this only come from rounding that goes in circles.
const STEPS: usize = 200;

/// The point whose least depth in all half-spaces is the largest, and that depth, which is negative if they have nothing in common. The point is sought within about `reach`
/// from the origin, and what is beyond counts as nothing. None if rounding spoils the search.
///
/// This is a linear program in the point's three coordinates and the depth. Four planes decide it: their normals surround the origin, and the point is equally deep in all of
/// them. The search begins with four planes far out, and as long as the point is less deep in another plane, that one takes the place of the one of the four that keeps the
/// others around the origin. The depth gets less with each step, so it ends.
pub fn deepest(halves: &[Half], reach: f64) -> Option<(Vector, f64)> {
    let third = 1.0 / 3.0f64.sqrt();
    let far = [[1.0, 1.0, 1.0], [1.0, -1.0, -1.0], [-1.0, 1.0, -1.0], [-1.0, -1.0, 1.0]].map(|way| Half { normal: scale(way, third), from: -reach });
    let mut four = far;
    // How much of each normal it takes for a sum of 0, with a total of 1
    let mut parts = [0.25; 4];
    for _ in 0..STEPS {
        let row = |half: &Half| [half.normal[0], half.normal[1], half.normal[2], -1.0];
        let answer = solve([row(&four[0]), row(&four[1]), row(&four[2]), row(&four[3])], four.map(|half| half.from))?;
        let (point, depth) = ([answer[0], answer[1], answer[2]], answer[3]);
        let worst = halves.iter().min_by(|one, two| one.depth(point).total_cmp(&two.depth(point)))?;
        if worst.depth(point) >= depth - 1e-12 * reach {
            return Some((point, depth));
        }
        // How the four together make up for the new one's normal
        let column = |k: usize| four.map(|half| if k < 3 { half.normal[k] } else { 1.0 });
        let shares = solve([column(0), column(1), column(2), column(3)], [worst.normal[0], worst.normal[1], worst.normal[2], 1.0])?;
        let leaves = (0..4).filter(|&k| shares[k] > 1e-14).min_by(|&i, &k| (parts[i] / shares[i]).total_cmp(&(parts[k] / shares[k])))?;
        let much = parts[leaves] / shares[leaves];
        for k in 0..4 {
            parts[k] = (parts[k] - much * shares[k]).max(0.0);
        }
        (parts[leaves], four[leaves]) = (much, *worst);
    }
    None
}

/// The solution of four linear equations, by elimination with the largest pivot. None if they don't have exactly one.
fn solve(mut rows: [[f64; 4]; 4], mut right: [f64; 4]) -> Option<[f64; 4]> {
    for k in 0..4 {
        let pivot = (k..4).max_by(|&i, &j| rows[i][k].abs().total_cmp(&rows[j][k].abs()))?;
        rows.swap(k, pivot);
        right.swap(k, pivot);
        if !(rows[k][k].abs() > 1e-300) {
            return None;
        }
        for i in k + 1..4 {
            let part = rows[i][k] / rows[k][k];
            for j in k..4 {
                rows[i][j] -= part * rows[k][j];
            }
            right[i] -= part * right[k];
        }
    }
    let mut answer = [0.0; 4];
    for k in (0..4).rev() {
        let rest: f64 = (k + 1..4).map(|j| rows[k][j] * answer[j]).sum();
        answer[k] = (right[k] - rest) / rows[k][k];
    }
    if answer.iter().all(|value| value.is_finite()) { Some(answer) } else { None }
}

/// The half-space in front of a triangle, whose corners turn counterclockwise seen from there. None if the triangle is flat.
pub fn before([a, b, c]: [Vector; 3]) -> Option<Half> {
    use geom_api::vector::{cross, sub, unit};
    let normal = unit(cross(sub(b, a), sub(c, a)))?;
    // The mean of the corners is as good as each of them, and better with rounding.
    Some(Half { normal, from: dot(normal, scale(add(add(a, b), c), 1.0 / 3.0)) })
}
