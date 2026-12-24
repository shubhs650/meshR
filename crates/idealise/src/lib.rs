//! Makes sheets with a thickness of thin solids. `docs/algorithms/mid-surface.md` has the method.

mod cells;
mod joints;
mod lines;
mod measure;
mod members;
mod outline;
mod step;
mod walls;

use std::collections::BTreeMap;

use fault::{Fault, Reason, Subject};
use geom_api::vector::Vector;
use geom_api::{BodyKind, Geometry};
use geom_model::{Draft, DraftBody, DraftFace, Model};

pub use crate::measure::{Plank, Slender, Walled, slender, walled};
pub use crate::step::{beams, shells};

use crate::lines::Lines;
use crate::walls::{Wall, Walls};

/// A part of the solid is no wall and no end of one.
pub const NOT_THIN: Reason = Reason("not-thin");
/// The thickness of a wall changes too much for one number.
pub const TAPERED: Reason = Reason("tapered");
/// Walls go on into each other, and no surface at one distance from a common side lies within all of them.
pub const NO_COMMON_SURFACE: Reason = Reason("no-common-surface");
/// The surfaces between the sides of walls don't meet as the walls do.
pub const NO_JOINT: Reason = Reason("no-joint");
/// The sheet with its thickness has another volume than the solid.
pub const OTHER_VOLUME: Reason = Reason("other-volume");
/// The solid isn't a straight member of a frame.
pub const NOT_A_MEMBER: Reason = Reason("not-a-member");

/// What counts as thin or slender
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limits {
    /// How much the thickness of one wall may vary, as a part of it
    pub taper: f64,
    /// The largest thickness of a wall, as a part of its width
    pub ratio: f64,
    /// How far the volume may be from the solid's, as a part of it
    pub volume: f64,
    /// How often the width of a member has to go into its length
    pub slender: f64,
    /// Members that are this far apart still touch, as a part of the smaller one's width
    pub gap: f64,
}

impl Default for Limits {
    fn default() -> Limits {
        Limits { taper: 0.1, ratio: 1.0, volume: 0.1, slender: 2.0, gap: 0.02 }
    }
}

/// A face of a sheet. Its shell's normal is the one that points out of the body, by `is_outward` of its use.
#[derive(Clone, Debug)]
pub struct Plate {
    pub thickness: f64,
    /// The least and the largest distance between the solid's faces
    pub range: [f64; 2],
    /// How far the face lies from the middle of the wall along the shell's normal, in thicknesses
    pub offset: f64,
    /// The solid's faces on the side to which that normal points, and on the other one
    pub front: Vec<usize>,
    pub back: Vec<usize>,
    /// A place on it
    pub at: Vector,
    /// Plates with the same number go on into each other.
    pub run: usize,
}

/// A sheet in place of a solid. The faces, edges and vertices of the draft have the numbers of these lists.
pub struct Thinned {
    pub draft: Draft,
    pub plates: Vec<Plate>,
    /// The solid's edges for each edge, and its vertices for each vertex. There may be more edges and vertices in the draft
    pub edges: Vec<Vec<usize>>,
    pub vertices: Vec<Vec<usize>>,
    /// For each face at the end of a wall, the edges in its place
    pub ends: BTreeMap<usize, Vec<usize>>,
    /// Of the solid, and of the sheet with its thickness
    pub volume: [f64; 2],
}

/// Makes a sheet of one solid of a model.
pub fn thin(model: &Model, body: usize, limits: &Limits) -> Result<Thinned, Fault> {
    let draft = model.draft();
    let solid = &draft.bodies[body];
    if solid.kind != BodyKind::Solid {
        return Err(Fault::new(fault::BAD_REQUEST, Subject::Body(body as u32), format!("{} isn't a solid", solid.name)));
    }
    let faces: Vec<(usize, bool)> = solid.shells.iter().flatten().copied().collect();
    let walls = Walls::find(&draft, &faces, limits)?;
    let lines = Lines::find(&draft, &walls)?;
    let mut sheet = cells::frame(&lines);
    let mut cells = Vec::new();
    for leaf in 0..walls.leaves.len() {
        let (surface, found) = cells::find(&sheet, &walls, &lines, leaf)?;
        cells.extend(found.into_iter().map(|cell| (surface.clone(), cell)));
    }
    for &face in walls.leaf_of.iter().filter(|(_, leaf)| leaf.is_some()).map(|(face, _)| face) {
        if !cells.iter().any(|(_, cell)| cell.front.contains(&face) || cell.back.contains(&face)) {
            let detail = format!("{}: no part of the sheet stands for it", draft.faces[face].name);
            return Err(Fault::new(NO_JOINT, Subject::Face(face as u32), detail).at(walls.sides[&face].places[0]));
        }
    }

    let mut shell = Vec::new();
    for (number, (surface, cell)) in cells.iter().enumerate() {
        sheet.faces.push(DraftFace {
            name: draft.faces[cell.front[0]].name.clone(),
            source: Subject::Face(cell.front[0] as u32),
            label: format!("the middle of {}", draft.faces[cell.front[0]].name),
            surface: surface.clone(),
            loops: cell.loops.clone(),
            inner: Vec::new(),
            from: vec![number],
            known: None,
        });
        shell.push((number, true));
    }
    sheet.bodies.push(DraftBody { name: solid.name.clone(), kind: BodyKind::Sheet, shells: vec![shell], edges: Vec::new(), from: vec![body] });
    sheet.uncertainty = draft.uncertainty;
    sheet.tolerance = draft.tolerance.max(walls.near());
    sheet.settle()?;
    let is_turned = turned(&sheet)?;
    sheet.bodies[0].shells[0].iter_mut().for_each(|side| side.1 = !is_turned[side.0]);

    let plates: Vec<Plate> = cells.iter().zip(&is_turned).map(|((_, cell), &is_turned)| {
        let Wall { thickness, range, run, .. } = walls.walls[cell.wall];
        let below = walls.walls[cell.wall].below(cell_front(&walls, cell));
        let offset = 0.5 - below / thickness;
        let offset = if offset.abs() < 1e-9 { 0.0 } else if is_turned { -offset } else { offset };
        let (front, back) = (cell.front.clone(), cell.back.clone());
        let [front, back] = if is_turned { [back, front] } else { [front, back] };
        Plate { thickness, range, offset, front, back, at: cell.at, run }
    }).collect();
    let area = |face: usize| sheet.faces[face].known.as_ref().map_or(0.0, |known| known.area.value);
    let own: f64 = plates.iter().enumerate().map(|(face, plate)| area(face) * plate.thickness).sum();
    let volume = [model.volume(arena::Id::new(body)).value, own];
    if (volume[1] - volume[0]).abs() > limits.volume * volume[0] {
        let detail = format!("{}: its sheet with the thickness has the volume {:.6e}, and the solid {:.6e}", solid.name, volume[1], volume[0]);
        return Err(Fault::new(OTHER_VOLUME, Subject::Body(body as u32), detail));
    }
    let mut ends: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (&edge, pair) in &walls.beside {
        for &face in pair.iter().filter(|face| walls.leaf_of[face].is_none()) {
            let found = lines.lines.iter().enumerate().filter(|(_, line)| line.from.contains(&edge)).map(|(line, _)| line);
            let list = ends.entry(face).or_default();
            list.extend(found);
            list.sort();
            list.dedup();
        }
    }
    let edges = lines.lines.iter().map(|line| line.from.clone()).collect();
    let vertices = lines.spots.iter().map(|spot| spot.from.clone()).collect();
    Ok(Thinned { draft: sheet, plates, edges, vertices, ends, volume })
}

/// The face of a cell's wall to which the leaf's normal points
fn cell_front(walls: &Walls, cell: &cells::Cell) -> usize {
    let faces = walls.walls[cell.wall].faces;
    if walls.leaves[cell.leaf].sides.iter().any(|side| *side == (faces[0], true)) { faces[0] } else { faces[1] }
}

/// Which faces have to be used turned over, so that normals agree where two faces meet, and point away from what the sheet encloses. The
/// faces are measured.
fn turned(sheet: &Draft) -> Result<Vec<bool>, Fault> {
    let mut uses: BTreeMap<usize, Vec<(usize, bool)>> = BTreeMap::new();
    for (face, shape) in sheet.faces.iter().enumerate() {
        for &(edge, is_forward) in shape.loops.iter().flatten() {
            uses.entry(edge).or_default().push((face, is_forward));
        }
    }
    let mut found: Vec<Option<bool>> = vec![None; sheet.faces.len()];
    for start in 0..sheet.faces.len() {
        if found[start].is_some() {
            continue;
        }
        found[start] = Some(false);
        let mut group = vec![start];
        let mut place = 0;
        while place < group.len() {
            let face = group[place];
            place += 1;
            let is_turned = found[face] == Some(true);
            for &(edge, is_forward) in sheet.faces[face].loops.iter().flatten() {
                let &[a, b] = &uses[&edge][..] else { continue };
                if a.0 == b.0 {
                    continue;
                }
                let (other, other_forward) = if a == (face, is_forward) { b } else { a };
                // Two faces that agree pass their edge in opposite directions.
                let wanted = is_turned != (is_forward == other_forward);
                match found[other] {
                    None => {
                        found[other] = Some(wanted);
                        group.push(other);
                    }
                    Some(own) if own != wanted => {
                        let detail = String::from("the sheet has only one side, and shells need two");
                        return Err(Fault::new(NO_JOINT, sheet.faces[face].source.clone(), detail));
                    }
                    Some(_) => {}
                }
            }
        }
        // Shares of the volume seen from one point
        let share = |face: usize| {
            let known = sheet.faces[face].known.as_ref().map_or([0.0; 2], |known| [known.share.value, known.area.value * known.size]);
            [if found[face] == Some(true) { -known[0] } else { known[0] }, known[1]]
        };
        let [volume, size] = group.iter().map(|&face| share(face)).fold([0.0; 2], |sum, one| [sum[0] + one[0], sum[1] + one[1]]);
        if volume < -1e-9 * size {
            group.iter().for_each(|&face| found[face] = found[face].map(|is_turned| !is_turned));
        }
    }
    Ok(found.into_iter().map(|is_turned| is_turned == Some(true)).collect())
}
