//! Volumes, areas and lengths against what the file says that the geometry has.

use exact::six_volumes;

use crate::curved::Curved;
use crate::file::{File, Kind, Measure};
use crate::refusal::{Refusals, one};

/// A volume, an area or a length
#[derive(Clone, Debug, PartialEq)]
pub struct Compared {
    pub kind: Kind,
    pub entity: u32,
    pub of_mesh: f64,
    pub of_geometry: f64,
    /// What the file expects the mesh to have more, because its elements are flat
    pub difference: f64,
    pub allowance: f64,
}

/// Each body has a volume within its allowance, and each face an area.
pub(crate) fn check_measures(file: &File, curved: Option<&(Curved, Vec<f64>)>) -> Result<Vec<Compared>, Refusals> {
    // How many parts of the sums make one cubic step
    let part = if curved.is_some() { 720.0 } else { 6.0 };
    let bodies = file.bodies();
    let mut volumes = vec![0i128; bodies.len()];
    for (number, tet) in file.tets.iter().enumerate() {
        let [a, b, c, d] = tet.map(|node| file.nodes[node as usize]);
        let place = bodies.binary_search(&file.body(number)).expect("every region's body is listed");
        // They don't overlap. Straight ones fit in a cube of side 2^41, so six volumes stay below 6 * 2^123. Curved ones were
        // found to fit in a cube of side 2^39, so 720 volumes stay below 720 * 2^117.
        volumes[place] += match curved {
            Some((elements, _)) => elements.volumes[number],
            None => six_volumes(a, b, c, d),
        };
    }
    let cube = file.step * file.step * file.step;
    let volumes: Vec<f64> = volumes.iter().map(|&volume| volume as f64 / part * cube).collect();
    let areas = file.facets.iter().enumerate().map(|(number, facet)| match curved {
        Some((_, facets)) => facets[number] * file.step * file.step,
        None => area(file, facet.nodes),
    }).collect::<Vec<f64>>();
    settle(file, with_faces(file, &volumes, file.facets.iter().zip(areas).map(|(facet, area)| (facet.face, area))))
}

/// The volume of each body, in the order of `File::bodies`, and the area of each face
pub(crate) fn with_faces(file: &File, volumes: &[f64], areas: impl Iterator<Item = (u32, f64)>) -> Vec<(Kind, u32, f64)> {
    let mut faces: Vec<u32> = file.facets.iter().map(|facet| facet.face).collect();
    faces.sort_unstable();
    faces.dedup();
    let mut sums = vec![0.0; faces.len()];
    for (face, area) in areas {
        sums[faces.binary_search(&face).expect("every face is listed")] += area;
    }
    let bodies = file.bodies().into_iter().zip(volumes).map(|(body, &volume)| (Kind::Body, body, volume));
    bodies.chain(faces.into_iter().zip(sums).map(|(face, area)| (Kind::Face, face, area))).collect()
}

/// Compares what the mesh has with what the geometry says. Each entity has to be in both, once.
pub(crate) fn settle(file: &File, compared: Vec<(Kind, u32, f64)>) -> Result<Vec<Compared>, Refusals> {
    let mut found = Refusals::new();
    let mut is_met = vec![false; file.measures.len()];
    let mut all = Vec::new();
    // In the order of what they measure, since a file may have a million of them
    let of = |number: usize| (file.measures[number].kind, file.measures[number].entity);
    let mut order: Vec<usize> = (0..file.measures.len()).collect();
    order.sort_by_key(|&number| of(number));
    for (kind, entity, of_mesh) in compared {
        let first = order.partition_point(|&number| of(number) < (kind, entity));
        let mut stated = order[first..].iter().copied().take_while(|&number| of(number) == (kind, entity));
        let Some(number) = stated.next() else {
            found.add("missing-measure", None, || format!("the file doesn't say how large {} {} is", kind.name(), entity));
            continue;
        };
        if stated.next().is_some() {
            return Err(one("duplicate-measure", format!("{} {} is measured twice", kind.name(), entity)));
        }
        is_met[number] = true;
        let Measure { value: of_geometry, difference, allowance, .. } = file.measures[number];
        if !((of_mesh - of_geometry - difference).abs() <= allowance) {
            let reason = match kind {
                Kind::Body => "wrong-volume",
                Kind::Edge => "wrong-length",
                _ => "wrong-area",
            };
            found.add(reason, None, || {
                let expected = format!("{} {:+}, give or take {}", of_geometry, difference, allowance);
                format!("{} {} has {} in the mesh, and the geometry says {}", kind.name(), entity, of_mesh, expected)
            });
        }
        all.push(Compared { kind, entity, of_mesh, of_geometry, difference, allowance });
    }
    for (measure, is_met) in file.measures.iter().zip(is_met) {
        if !is_met {
            let reason = if matches!(measure.kind, Kind::Body | Kind::Face) || file.is_thin() { "missing-entity" } else { "not-supported" };
            found.add(reason, None, || format!("{} {} has a measure and no elements", measure.kind.name(), measure.entity));
        }
    }
    found.finish()?;
    Ok(all)
}

fn area(file: &File, nodes: [u32; 3]) -> f64 {
    let [a, b, c] = nodes.map(|node| file.nodes[node as usize]);
    let along = |to: exact::Point| [to.x() - a.x(), to.y() - a.y(), to.z() - a.z()].map(|steps| steps as f64 * file.step);
    let (u, v) = (along(b), along(c));
    let [x, y, z] = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
    0.5 * (x * x + y * y + z * z).sqrt()
}
