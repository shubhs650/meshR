//! How far a sweep is from one with layers of one thickness, square to the sides around them

use arena::Id;
use geom_api::vector::{Vector, distance};
use geom_api::{Edge, Geometry};
use mesh_surface::Outline;

use crate::sweep::{Rim, Sweep};

/// The strain is 1 if layers lean by this, as the tangent of an angle: 20 degrees,
const LEAN: f64 = 0.36;
/// or if the ends are off a right angle with the sides by this many degrees,
const SLANT: f64 = 50.0;
/// or if the body is this many times as thick at one place as at another.
const UNEVEN: f64 = 3.0;

/// How badly the elements of a sweep will be shaped, with elements of about some size: up to 1 is good enough
pub fn strain(geometry: &dyn Geometry, sweep: &Sweep, size: f64) -> f64 {
    let rims: Vec<(Vec<f64>, Vec<Id<Edge>>)> = sweep.rims.iter().map(|rim| steps(geometry, rim)).collect();
    // The way through the middle of the body, and those along its rims
    let area = sweep.caps.iter().flatten().map(|&face| geometry.area(face).value).sum::<f64>() / 2.0;
    let mut ways: Vec<f64> = rims.iter().map(|rim| rim.0.iter().sum()).collect();
    ways.push(geometry.volume(sweep.body).value / area);
    let most = ways.iter().fold(0.0f64, |most, &way| most.max(way));
    let least = ways.iter().fold(f64::INFINITY, |least, &way| least.min(way));
    (lean(geometry, &rims, size) / LEAN).max(sweep.slant / SLANT).max((most / least - 1.0) / (UNEVEN - 1.0))
}

/// How long each step of a rim is on the way from source to target, and points along the rim's lowest side
fn steps(geometry: &dyn Geometry, rim: &Rim) -> (Vec<f64>, Vec<Id<Edge>>) {
    let long = |side: &mesh_surface::Side| side.iter().map(|step| geometry.length(step.0).value).sum::<f64>();
    let mut low = Vec::new();
    let steps = rim.steps.iter().enumerate().map(|(k, bands)| {
        let of_band = bands.iter().map(|band| {
            let (below, height) = match &band.outline {
                Outline::Corners([below, one, _, other]) => (below, 0.5 * (long(one) + long(other))),
                Outline::Rings([below, above]) => (below, geometry.area(band.face).value / (0.5 * (long(below) + long(above)))),
            };
            if k == 0 {
                low.extend(below.iter().map(|step| step.0));
            }
            height
        });
        let heights: Vec<f64> = of_band.collect();
        heights.iter().sum::<f64>() / heights.len() as f64
    }).collect();
    (steps, low)
}

/// Where the layers end on a rim, as parts of the way from source to target, if each step has layers of one height
fn heights(steps: &[f64], size: f64) -> Vec<[f64; 2]> {
    let whole: f64 = steps.iter().sum();
    let counts: Vec<f64> = steps.iter().map(|step| (step / size).round().max(1.0)).collect();
    let count: f64 = counts.iter().sum();
    let mut at = [0.0; 2];
    let mut ends = vec![at];
    for (step, layers) in steps.iter().zip(&counts) {
        at = [at[0] + layers / count, at[1] + step / whole];
        ends.push(at);
    }
    ends
}

fn at(ends: &[[f64; 2]], part: f64) -> f64 {
    let k = ends.partition_point(|end| end[0] < part).clamp(1, ends.len() - 1);
    let ([a, x], [b, y]) = (ends[k - 1], ends[k]);
    x + (y - x) * ((part - a) / (b - a)).clamp(0.0, 1.0)
}

/// The tangent of the angle by which a layer leans at the most between two rims, with elements of about some size. 0 if only one has more than one step
fn lean(geometry: &dyn Geometry, rims: &[(Vec<f64>, Vec<Id<Edge>>)], size: f64) -> f64 {
    let mut most: f64 = 0.0;
    for (i, (steps, edges)) in rims.iter().enumerate() {
        for (other_steps, other_edges) in &rims[i + 1..] {
            // A side with one step follows the others.
            if steps.len() == 1 || other_steps.len() == 1 {
                continue;
            }
            let ends = [heights(steps, size), heights(other_steps, size)];
            let high = 0.5 * (steps.iter().sum::<f64>() + other_steps.iter().sum::<f64>());
            let off = ends.iter().flatten().map(|end| (at(&ends[0], end[0]) - at(&ends[1], end[0])).abs()).fold(0.0, f64::max) * high;
            let points = edges.iter().flat_map(|&edge| {
                let range = geometry.edge_range(edge);
                (0..12).map(move |k| geometry.on_edge(edge, range.low + (range.high - range.low) * k as f64 / 12.0).point)
            });
            let near = |point: Vector| other_edges.iter().map(|&edge| {
                let range = geometry.edge_range(edge);
                // Close enough for this
                (0..48).map(|k| distance(point, geometry.on_edge(edge, range.low + (range.high - range.low) * k as f64 / 48.0).point)).fold(f64::INFINITY, f64::min)
            }).fold(f64::INFINITY, f64::min);
            let apart = points.map(near).fold(f64::INFINITY, f64::min);
            most = most.max(off / apart.max(1e-9 * high));
        }
    }
    most
}
