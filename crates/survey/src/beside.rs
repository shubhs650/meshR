//! Sources along edges beside faces that bend more than the edges do, such as the long sides of fillets

use arena::Id;
use geom_api::{Face, Geometry};
use geom_api::vector::length;
use size_field::Source;

use crate::Rules;
use crate::gaps::Narrow;

/// Looks at each edge in this many places at least.
const SAMPLES: usize = 32;

/// No edge gets more sources than this from one of its faces.
const MOST: f64 = 20_000.0;

pub fn find(geometry: &dyn Geometry, rules: &Rules) -> Vec<Narrow> {
    let topology = geometry.topology();
    let faces: Vec<Id<Face>> = topology.faces.ids().collect();
    crew::map(faces.len(), &|number| {
        let face = faces[number];
        let mut sources = Vec::new();
        for step in topology.faces[face].loops.iter().flat_map(|ring| &ring.edges) {
            let edge = step.edge;
            let range = geometry.edge_range(edge);
            let whole = range.high - range.low;
            // The next place can't be told from this one on an edge that is hardly longer than nothing.
            let far = range.low.abs().max(range.high.abs());
            if far + whole / MOST <= far {
                continue;
            }
            let sizes: Vec<f64> = (0..=SAMPLES).map(|k| {
                let at = geometry.on_edge(edge, range.low + whole * k as f64 / SAMPLES as f64);
                let on = geometry.on_face(face, geometry.project_to_face(face, at.point).uv);
                let size = rules.on_face(face, &on);
                if size < 0.99 * rules.on_edge(edge, &at) { size } else { f64::INFINITY }
            }).collect();
            let mut t = range.low;
            while t < range.high {
                let place = (t - range.low) / whole * SAMPLES as f64;
                let place = (place as usize).min(SAMPLES - 1);
                let size = sizes[place].min(sizes[place + 1]);
                if !size.is_finite() {
                    t = (range.low + whole * (place + 1) as f64 / SAMPLES as f64).max(t + whole / MOST);
                    continue;
                }
                let long = (size / length(geometry.on_edge(edge, t).first)).max(whole / MOST).min(whole / SAMPLES as f64);
                let point = geometry.on_edge(edge, t + long / 2.0).point;
                sources.push(Narrow { edge, source: Source { point, radius: size / 2.0, size }, rough: size, long: 0.0, width: f64::INFINITY, is_layered: false });
                t += long;
            }
        }
        sources
    }).into_iter().flatten().collect()
}
