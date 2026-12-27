//! How many triangles there are on faces, and beams on wires

use geom_api::vector::{between, distance};
use geom_api::{BodyKind, Geometry};
use size_field::Sizes;
use skin::Skin;

use crate::Wishes;
use crate::walls::Sample;

/// How many even triangles with sides of h there are on an area of h^2
const PER_SQUARE: f64 = 2.31;

/// About how many triangles each face takes, first by its size alone, and then with its edges: the ends of its segments are corners of triangles, also where the segments are much shorter
/// than wanted. The skin is the rough one.
pub fn on_faces(geometry: &dyn Geometry, samples: &[Sample], skin: &Skin, sizes: &dyn Sizes) -> [Vec<f64>; 2] {
    let topology = geometry.topology();
    let mut by_size = vec![0.0; topology.faces.len()];
    for sample in samples {
        by_size[sample.face.index()] += PER_SQUARE * sample.area / sizes.at(sample.at).powi(2);
    }
    let segments: Vec<f64> = topology.edges.ids().zip(along_edges(geometry, skin, sizes)).map(|(edge, sum)| {
        let is_closed = topology.edges[edge].ends.is_none_or(|[start, end]| start == end);
        sum.round().max(if is_closed { 3.0 } else { 1.0 })
    }).collect();
    let with_edges = topology.faces.ids().map(|face| {
        let rings = &topology.faces[face].loops;
        let around: f64 = rings.iter().flat_map(|ring| &ring.edges).map(|step| segments[step.edge.index()]).sum();
        // A flat polygon without a node inside has two triangles less than corners, and each hole in it adds two to that.
        by_size[face.index()].max(around + 2.0 * rings.len() as f64 - 4.0)
    });
    let with_edges = with_edges.collect();
    [by_size, with_edges]
}

/// How long each edge is in segments of the wanted size
fn along_edges(geometry: &dyn Geometry, skin: &Skin, sizes: &dyn Sizes) -> Vec<f64> {
    let mut sums = vec![0.0; geometry.topology().edges.len()];
    for segment in &skin.segments {
        let [a, b] = segment.nodes.map(|node| skin.position(node));
        sums[segment.edge.index()] += distance(a, b) / sizes.at(between(a, b, 0.5));
    }
    sums
}

/// About how many tetrahedra there are for each triangle that is there only because of short edges: where the solid is thinner than the elements are large, and where it is thicker. Three models of
/// ABC with many small faces have 8 to 12, and needles less than one.
const BESIDE_SHORT: [f64; 2] = [0.5, 8.0];

/// About how many more tetrahedra short edges lead to, in all solids that aren't swept
pub fn beside_short_edges(geometry: &dyn Geometry, wishes: &Wishes, samples: &[Sample], sizes: &dyn Sizes, [by_size, with_edges]: &[Vec<f64>; 2]) -> f64 {
    let topology = geometry.topology();
    // The area of each face, and that of it with room for an element behind it
    let mut areas = vec![[0.0; 2]; topology.faces.len()];
    for sample in samples {
        let [all, roomy] = &mut areas[sample.face.index()];
        *all += sample.area;
        *roomy += sample.room(sizes.at(sample.at)) * sample.area;
    }
    let solids = topology.bodies.ids().filter(|body| topology.bodies[*body].kind == BodyKind::Solid && !wishes.swept.contains(body));
    solids.map(|body| {
        let faces = || topology.bodies[body].shells.iter().flat_map(|&shell| &topology.shells[shell].faces).map(|side| side.face.index());
        let sum = |of: &dyn Fn(usize) -> f64| faces().map(of).sum::<f64>();
        let more = sum(&|face| with_edges[face] - by_size[face]);
        let (all, roomy) = (sum(&|face| areas[face][0]), sum(&|face| areas[face][1]));
        let [thin, thick] = BESIDE_SHORT;
        if all > 0.0 { more * (thin + (thick - thin) * roomy / all) } else { 0.0 }
    }).sum()
}

/// About how many triangles all sheets take, and beams all wires. The skin is the rough one.
pub fn estimate(geometry: &dyn Geometry, skin: &Skin, sizes: &dyn Sizes, on_faces: &[f64]) -> [f64; 2] {
    let topology = geometry.topology();
    let bodies = || topology.bodies.ids().map(|body| &topology.bodies[body]);
    let mut is_sheet = vec![false; topology.faces.len()];
    for &shell in bodies().filter(|body| body.kind == BodyKind::Sheet).flat_map(|body| &body.shells) {
        topology.shells[shell].faces.iter().for_each(|side| is_sheet[side.face.index()] = true);
    }
    let mut is_wire = vec![false; topology.edges.len()];
    bodies().flat_map(|body| &body.edges).for_each(|edge| is_wire[edge.index()] = true);
    let triangles = on_faces.iter().zip(&is_sheet).filter(|(_, is_sheet)| **is_sheet).map(|(count, _)| count).sum();
    let beams = along_edges(geometry, skin, sizes).iter().zip(&is_wire).filter(|(_, is_wire)| **is_wire).map(|(sum, _)| sum).sum();
    [triangles, beams]
}
