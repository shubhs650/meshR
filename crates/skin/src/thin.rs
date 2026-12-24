//! What quadrilaterals miss, and lengths of beams, as `middles` has them for triangles

use arena::Id;
use fault::Fault;
use geom_api::vector::{Vector, add, cross, distance, dot, length, scale, sub};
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

/// What may be wrong with a volume where the centre isn't where the sides promise, and where the face isn't on the surface through both, as parts of
/// the prisms that high
const OFF: [f64; 2] = [0.1, 0.5];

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

/// Where such a surface is, relative to the first corner
fn place(points: &[[Vector; 3]; 3], [s, t]: [f64; 2]) -> Vector {
    let [along, across] = [parabola(s)[0], parabola(t)[0]];
    (0..3).flat_map(|j| (0..3).map(move |k| (j, k))).fold([0.0; 3], |sum, (j, k)| add(sum, scale(points[j][k], across[j] * along[k])))
}

/// How much the space under such a surface counts, seen from the origin: the volume of a closed one is the sum over its parts
fn under(points: &[[Vector; 3]; 3]) -> f64 {
    let mut total = 0.0;
    for [s, one] in GAUSS {
        for [t, other] in GAUSS {
            let ([x, dx], [y, dy]) = (parabola(s), parabola(t));
            let sum = |along: [f64; 3], across: [f64; 3]| {
                (0..3).flat_map(|j| (0..3).map(move |k| (j, k))).fold([0.0; 3], |sum, (j, k)| add(sum, scale(points[j][k], across[j] * along[k])))
            };
            total += one * other * dot(sum(x, y), cross(sum(dx, y), sum(x, dy))) / 3.0;
        }
    }
    total
}

/// The volume between a quadrilateral with straight sides and one with curved ones, positive in front. `centres` are theirs, and all points are
/// relative to the first corner.
fn between(corners: [Vector; 4], straight: [Vector; 4], curved: [Vector; 4], centres: [Vector; 2]) -> f64 {
    let whole = under(&points(corners, curved, centres[1])) - under(&points(corners, straight, centres[0]));
    // At each side, the flat piece between a line and a parabola closes it. It has 4/3 of the area of the triangle in it.
    let walls: f64 = (0..4).map(|k| {
        let [from, to, middle] = [corners[k], corners[(k + 1) % 4], curved[k]].map(|at| sub(at, corners[0]));
        dot(cross(from, to), middle) * 4.0 / 3.0 / 6.0
    }).sum();
    whole + walls
}

/// The length of the parabola through three points
fn arc(a: Vector, middle: Vector, b: Vector) -> f64 {
    let speed = |t: f64| {
        let [x, y, z] = parabola(t)[1];
        length(add(add(scale(a, x), scale(middle, y)), scale(b, z)))
    };
    GAUSS.iter().map(|&[t, weight]| weight * speed(t)).sum()
}

/// The points of a quadrilateral with the middles of its sides and its centre, relative to its first corner
fn points([a, b, c, d]: [Vector; 4], [ab, bc, cd, da]: [Vector; 4], centre: Vector) -> [[Vector; 3]; 3] {
    [[a, ab, b], [da, centre, bc], [d, cd, c]].map(|row| row.map(|at| sub(at, a)))
}

/// The centre that a quadrilateral with eight nodes has
pub(crate) fn centre(corners: [Vector; 4], middles: [Vector; 4]) -> Vector {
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
        let on = geometry.project_to_face(quad.face, guess);
        let patch = points(corners, sides, on.point);
        let truth = area(&patch);
        let middle = centre(corners, straight);
        let flat = area(&points(corners, straight, middle));
        // Where the surface inside isn't what the sides promise, as beside the tip of a cone, or where it bends one way and then the other
        let off = [[0.25, 0.5], [0.5, 0.25]].map(|at| geometry.project_to_face(quad.face, add(corners[0], place(&patch, at))).distance);
        let off = off[0].max(off[1]);
        let bulge = distance(guess, middle);
        let part = if bulge > 0.0 { on.distance.max(off) / bulge } else { 0.0 };
        // And where an edge isn't, so that the face ends elsewhere
        let ends: f64 = (0..4).map(|k| middles.stray(quad.nodes[k], quad.nodes[(k + 1) % 4]) * distance(corners[k], corners[(k + 1) % 4])).sum();
        let turns = doubt((0..4).map(|k| (corners[k], corners[(k + 1) % 4], sides[k])));
        let volume = between(corners, straight, sides, [middle, on.point]);
        // Eight nodes on a ball put the centre below it.
        let (has, has_volume) = nodes.map(of).map_or((flat, 0.0), |own| {
            let centre = centre(corners, own);
            (area(&points(corners, own, centre)), between(corners, straight, own, [middle, centre]))
        });
        Missing {
            area: truth - has,
            area_doubt: (part * (2.0 + part) + turns) * (truth - flat).abs() + ends,
            volume: volume - has_volume,
            volume_doubt: turns * volume.abs() + (OFF[0] * on.distance + OFF[1] * off) * truth,
        }
    }

    /// The lengths of edges with beams, and how much those of the mesh should differ from them. `nodes` are the middles of curved beams.
    pub fn lengths(&self, geometry: &dyn Geometry, middles: &Middles, nodes: Option<&Middles>, edges: &[Id<Edge>]) -> Result<Vec<Measure>, Fault> {
        let mut sums = vec![[0.0; 2]; geometry.topology().edges.len()];
        for segment in &self.segments {
            let [a, b] = segment.nodes.map(|node| self.position(node));
            let middle = middles.get(segment.nodes[0], segment.nodes[1]);
            // Halving a chord leaves a quarter of what was missing.
            let missing = 4.0 / 3.0 * (distance(a, middle) + distance(middle, b) - distance(a, b));
            let sum = &mut sums[segment.edge.index()];
            let own = nodes.map(|nodes| nodes.get(segment.nodes[0], segment.nodes[1]));
            sum[0] += own.map_or(missing, |own| if own == middle { 0.0 } else { arc(a, middle, b) - arc(a, own, b) });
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
