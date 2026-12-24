//! Areas of quadrilaterals and lengths of beams, as `middles` has them for triangles

use arena::Id;
use fault::Fault;
use geom_api::vector::{Vector, add, cross, distance, length, scale, sub};
use geom_api::{Edge, Geometry};
use mesh_core::{Entity, Measure};

use crate::middles::{Missing, ROUNDING, doubt};
use crate::{Middles, Quad, Skin};

/// Gauss's rule with 5 points between 0 and 1
const GAUSS: [[f64; 2]; 5] = [
    [0.046_910_077_030_668, 0.118_463_442_528_094_5],
    [0.230_765_344_947_158_5, 0.239_314_335_249_683_2],
    [0.5, 0.284_444_444_444_444_4],
    [0.769_234_655_052_841_5, 0.239_314_335_249_683_2],
    [0.953_089_922_969_332, 0.118_463_442_528_094_5],
];

/// Weights of three points at 0, 1/2 and 1 for the parabola through them, and for its slope
fn parabola(t: f64) -> [[f64; 3]; 2] {
    [[(1.0 - t) * (1.0 - 2.0 * t), 4.0 * t * (1.0 - t), t * (2.0 * t - 1.0)], [4.0 * t - 3.0, 4.0 - 8.0 * t, 4.0 * t - 1.0]]
}

/// The area of the surface through 3 by 3 points that is a parabola in each direction
fn area(points: &[[Vector; 3]; 3]) -> f64 {
    let mut total = 0.0;
    for [s, one] in GAUSS {
        for [t, other] in GAUSS {
            let ([x, dx], [y, dy]) = (parabola(s), parabola(t));
            let sum = |along: [f64; 3], across: [f64; 3]| {
                (0..3).flat_map(|j| (0..3).map(move |k| (j, k))).fold([0.0; 3], |sum, (j, k)| add(sum, scale(points[j][k], across[j] * along[k])))
            };
            total += one * other * length(cross(sum(dx, y), sum(x, dy)));
        }
    }
    total
}

/// The points of a quadrilateral with the middles of its sides and its centre, relative to its first corner
fn points([a, b, c, d]: [Vector; 4], [ab, bc, cd, da]: [Vector; 4], centre: Vector) -> [[Vector; 3]; 3] {
    [[a, ab, b], [da, centre, bc], [d, cd, c]].map(|row| row.map(|at| sub(at, a)))
}

/// The centre that a quadrilateral with eight nodes has
fn centre(corners: [Vector; 4], middles: [Vector; 4]) -> Vector {
    let sum = |all: [Vector; 4]| all.into_iter().fold([0.0; 3], add);
    add(scale(sum(middles), 0.5), scale(sum(corners), -0.25))
}

impl Skin {
    /// What a quadrilateral has less than the true surface over it. `nodes` are the middles that it has, if it has any.
    pub(crate) fn missing_of_quad(&self, geometry: &dyn Geometry, quad: &Quad, middles: &Middles, nodes: Option<&Middles>) -> Missing {
        let corners = quad.nodes.map(|node| self.position(node));
        let of = |all: &Middles| [0, 1, 2, 3].map(|k| all.get(quad.nodes[k], quad.nodes[(k + 1) % 4]));
        let straight = [0, 1, 2, 3].map(|k| scale(add(corners[k], corners[(k + 1) % 4]), 0.5));
        let sides = of(middles);
        let guess = centre(corners, sides);
        let truth = area(&points(corners, sides, geometry.project_to_face(quad.face, guess).point));
        let flat = area(&points(corners, straight, centre(corners, straight)));
        let doubt = doubt((0..4).map(|k| (corners[k], corners[(k + 1) % 4], sides[k])));
        // Curved elements through the true middles are as sure as the extrapolation, as for triangles.
        let has = match nodes.map(of) {
            None => flat,
            Some(own) if own == sides => truth,
            Some(own) => area(&points(corners, own, centre(corners, own))),
        };
        Missing { area: truth - has, area_doubt: doubt * (truth - flat).abs().max(1e-3 * (truth - has).abs()), ..Missing::default() }
    }

    /// The lengths of edges with beams, and how much those of the mesh should differ from them. `is_curved` says whether the beams go
    /// through the middles.
    pub fn lengths(&self, geometry: &dyn Geometry, middles: &Middles, is_curved: bool, edges: &[Id<Edge>]) -> Result<Vec<Measure>, Fault> {
        let mut sums = vec![[0.0; 2]; geometry.topology().edges.len()];
        for segment in &self.segments {
            let [a, b] = segment.nodes.map(|node| self.position(node));
            let middle = middles.get(segment.nodes[0], segment.nodes[1]);
            // Halving a chord leaves a quarter of what was missing.
            let missing = 4.0 / 3.0 * (distance(a, middle) + distance(middle, b) - distance(a, b));
            let sum = &mut sums[segment.edge.index()];
            sum[0] += if is_curved { 0.0 } else { missing };
            sum[1] += doubt([(a, b, middle)].into_iter()) * missing;
        }
        Ok(edges.iter().map(|&edge| {
            let (whole, [missing, doubt]) = (geometry.length(edge), sums[edge.index()]);
            let ends = 2.0 * (self.snapped + geometry.looseness_of_edge(edge));
            let allowance = ROUNDING * whole.value + whole.error + doubt + ends;
            Measure { entity: Entity::Edge(edge.number()), value: whole.value, difference: -missing, allowance }
        }).collect())
    }
}
