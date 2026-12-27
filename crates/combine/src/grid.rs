//! A regular grid for the inside of a body, along its flat faces

use std::collections::BTreeMap;

use geom_api::vector::{Vector, add, cross, dot, length, scale, sub, unit};
use mesh_tet::Volume;
use size_field::Sizes;

use crate::quads::sorted;
use crate::{on_grid, steps};

/// A face is flat if the areas of its triangles add up to this part of what they are as vectors, and two directions are the same if their cosine is as much.
const FLAT: f64 = 0.99999;

/// Nodes where three families of planes meet
#[derive(Clone, Copy, Debug)]
pub(crate) struct Grid {
    pub ways: [Vector; 3],
    pub far: [f64; 3],
    start: [f64; 3],
}

impl Grid {
    pub fn place(&self, key: [i64; 3]) -> Vector {
        (0..3).fold([0.0; 3], |sum, k| add(sum, scale(self.ways[k], self.start[k] + key[k] as f64 * self.far[k])))
    }

    /// The node before a place along all three directions. Where two flat faces are nearly level, `far` may be a step or less, and the model has
    /// 2^40 of them.
    pub fn before(&self, place: Vector) -> [i64; 3] {
        [0, 1, 2].map(|k| ((dot(place, self.ways[k]) - self.start[k]) / self.far[k]).floor() as i64)
    }
}

/// A flat face: its normal, how far out it is along that, and its area
struct Flat {
    normal: Vector,
    out: f64,
    area: f64,
}

/// The direction that most of the flat faces have which are square to `others`
fn main_way(flats: &[Flat], others: &[Vector]) -> Option<Vector> {
    let is_square = |flat: &&Flat| others.iter().all(|&other| dot(other, flat.normal).abs() < 1e-3);
    let mut best: Option<(f64, Vector)> = None;
    for flat in flats.iter().filter(is_square) {
        let area = flats.iter().filter(|other| dot(other.normal, flat.normal).abs() > FLAT).map(|other| other.area).sum();
        if best.is_none_or(|best| area > best.0 * (1.0 + 1e-9)) {
            best = Some((area, flat.normal));
        }
    }
    let way = best?.1;
    unit(others.iter().fold(way, |way, &other| sub(way, scale(other, dot(way, other)))))
}

/// A grid for each body, by the tags of its tetrahedra, which have no nodes inside yet
pub(crate) fn grids(volume: &Volume, sizes: &dyn Sizes) -> BTreeMap<u32, Grid> {
    let (tets, frame) = (&volume.tets, &volume.skin.frame);
    let place = |node: u32| steps(tets.node(node));
    let faces: BTreeMap<[u32; 3], u32> = volume.skin.triangles.iter().map(|triangle| (sorted(triangle.nodes), triangle.face.number())).collect();
    // For each body its faces with their areas as vectors and as numbers, and a place on each, its sizes with the volumes that have them, and all nodes
    let mut areas: BTreeMap<(u32, u32), (Vector, f64, Vector)> = BTreeMap::new();
    let mut parts: BTreeMap<u32, Vec<(f64, f64)>> = BTreeMap::new();
    let mut nodes: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for tet in tets.all() {
        let (tag, corners) = (tets.tag(tet), tets.corners(tet));
        let at = corners.map(place);
        let middle = scale(at.iter().fold([0.0; 3], |sum, &corner| add(sum, corner)), 0.25);
        let size = on_grid(middle).map_or(0.0, |point| sizes.at(frame.position(point)) / frame.step());
        parts.entry(tag).or_default().push((size, dot(cross(sub(at[1], at[0]), sub(at[2], at[0])), sub(at[3], at[0])).abs()));
        nodes.entry(tag).or_default().extend(corners);
        for corner in (0..4).filter(|&corner| tets.is_shut(tet, corner)) {
            let own = tets.face(tet, corner);
            let Some(&face) = faces.get(&sorted(own)) else { continue };
            let [a, b, c] = own.map(place);
            // It looks inwards.
            let area = scale(cross(sub(b, a), sub(c, a)), -0.5);
            let sum = areas.entry((tag, face)).or_insert(([0.0; 3], 0.0, a));
            (sum.0, sum.1) = (add(sum.0, area), sum.1 + length(area));
        }
    }
    let mut grids = BTreeMap::new();
    for (&tag, own) in &mut parts {
        let flats: Vec<Flat> = areas.range((tag, 0)..=(tag, u32::MAX)).filter(|(_, (sum, area, _))| length(*sum) > FLAT * area).filter_map(|(_, &(sum, area, at))| {
            let normal = unit(sum)?;
            Some(Flat { normal, out: dot(normal, at), area })
        }).collect();
        own.sort_by(|one, other| one.0.total_cmp(&other.0));
        let half = own.iter().map(|part| part.1).sum::<f64>() / 2.0;
        let mut sum = 0.0;
        let size = own.iter().find(|part| { sum += part.1; sum >= half }).map_or(0.0, |part| part.0);
        if !(size > 0.0) {
            continue;
        }
        let first = main_way(&flats, &[]).unwrap_or([1.0, 0.0, 0.0]);
        let second = main_way(&flats, &[first]).or_else(|| {
            let least = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]].into_iter().min_by(|&one, &other| dot(one, first).abs().total_cmp(&dot(other, first).abs()))?;
            unit(sub(least, scale(first, dot(least, first))))
        });
        let Some(second) = second else { continue };
        let ways = [first, second, cross(first, second)];
        let own: Vec<Vector> = nodes[&tag].iter().map(|&node| place(node)).collect();
        let (mut far, mut start) = ([size; 3], [0.0; 3]);
        for k in 0..3 {
            // The largest flat faces on both sides. Rows from them are rows of the grid then.
            let side = |sign: f64| flats.iter().filter(|flat| sign * dot(flat.normal, ways[k]) > FLAT).max_by(|one, other| one.area.total_cmp(&other.area)).map(|flat| sign * flat.out);
            let [low, high] = [side(-1.0), side(1.0)];
            start[k] = match (low, high) {
                (Some(low), Some(high)) if high > low => {
                    far[k] = (high - low) / mesh_line::rows((high - low) / size) as f64;
                    low
                }
                (Some(one), _) | (_, Some(one)) => one,
                _ => {
                    let along = |by: fn(f64, f64) -> f64, from: f64| own.iter().map(|&at| dot(at, ways[k])).fold(from, by);
                    (along(f64::min, f64::INFINITY) + along(f64::max, f64::NEG_INFINITY)) / 2.0
                }
            };
        }
        grids.insert(tag, Grid { ways, far, start });
    }
    grids
}
