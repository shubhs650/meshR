//! How many elements shells and beams take

use geom_api::vector::{between, distance};
use geom_api::{BodyKind, Geometry};
use size_field::Sizes;
use skin::Skin;

use crate::walls::Sample;

/// How many even triangles with sides of h there are on an area of h^2
const PER_SQUARE: f64 = 2.31;

/// About how many triangles each face takes
pub fn on_faces(geometry: &dyn Geometry, samples: &[Sample], sizes: &dyn Sizes) -> Vec<f64> {
    let mut counts = vec![0.0; geometry.topology().faces.len()];
    for sample in samples {
        counts[sample.face.index()] += PER_SQUARE * sample.area / sizes.at(sample.at).powi(2);
    }
    counts
}

/// About how many triangles all sheets take, and beams all wires. The skin is the rough one.
pub fn estimate(geometry: &dyn Geometry, samples: &[Sample], skin: &Skin, sizes: &dyn Sizes) -> [f64; 2] {
    let topology = geometry.topology();
    let mut is_sheet = vec![false; topology.faces.len()];
    let mut is_wire = vec![false; topology.edges.len()];
    for body in topology.bodies.ids().map(|body| &topology.bodies[body]) {
        if body.kind == BodyKind::Sheet {
            body.shells.iter().flat_map(|&shell| &topology.shells[shell].faces).for_each(|side| is_sheet[side.face.index()] = true);
        }
        body.edges.iter().for_each(|edge| is_wire[edge.index()] = true);
    }
    let on_sheets = samples.iter().filter(|sample| is_sheet[sample.face.index()]);
    let triangles: f64 = on_sheets.map(|sample| PER_SQUARE * sample.area / sizes.at(sample.at).powi(2)).sum();
    let beams: f64 = skin.segments.iter().filter(|segment| is_wire[segment.edge.index()]).map(|segment| {
        let [a, b] = segment.nodes.map(|node| skin.position(node));
        distance(a, b) / sizes.at(between(a, b, 0.5))
    }).sum();
    [triangles, beams]
}
