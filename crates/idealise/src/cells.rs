//! What the lines on a leaf bound, and which of it has a wall

use std::collections::BTreeMap;

use fault::{Fault, Subject};
use geom_api::vector::{Vector, distance};
use geom_model::{Draft, DraftEdge, DraftVertex};
use geom_shape::Surface;
use virtual_topo::{Region, Ring};

use crate::NO_JOINT;
use crate::lines::Lines;
use crate::walls::Walls;

/// A part of a leaf between lines
pub struct Cell {
    pub leaf: usize,
    /// With the cell on the left, seen with the leaf's normal towards the eye
    pub loops: Vec<Ring>,
    pub wall: usize,
    /// The solid's faces to which the leaf's normal points, and those behind
    pub front: Vec<usize>,
    pub back: Vec<usize>,
    /// A place in it
    pub at: Vector,
}

/// A draft with the spots and lines, but without faces
pub fn frame(lines: &Lines) -> Draft {
    let mut draft = Draft::default();
    for (number, spot) in lines.spots.iter().enumerate() {
        draft.vertices.push(DraftVertex { name: format!("corner {}", number), point: spot.at, from: vec![number] });
    }
    for (number, line) in lines.lines.iter().enumerate() {
        let ends = line.ends.unwrap_or_else(|| {
            draft.vertices.push(DraftVertex { name: format!("on line {}", number), point: line.path.at(line.path.range().low).point, from: Vec::new() });
            [draft.vertices.len() - 1; 2]
        });
        let range = line.path.range();
        let off = [(range.low, ends[0]), (range.high, ends[1])].map(|(t, end)| distance(line.path.at(t).point, draft.vertices[end].point));
        draft.edges.push(DraftEdge { name: format!("line {}", number), ends, path: line.path.clone(), off: off[0].max(off[1]), from: vec![number], length: None });
    }
    draft
}

/// The cells of a leaf that have a wall, and the leaf's surface as they need it
pub fn find(draft: &Draft, walls: &Walls, lines: &Lines, leaf: usize) -> Result<(Surface, Vec<Cell>), Fault> {
    let own: Vec<usize> = (0..lines.lines.len()).filter(|&line| lines.lines[line].leaves.contains(&leaf)).collect();
    let name = walls.leaves[leaf].sides.first().map_or(String::new(), |side| format!("face {}", side.0));
    let what = format!("the lines on the wall of {}", name);
    let (surface, parts) = virtual_topo::cells(draft, &walls.leaves[leaf].surface, &own, NO_JOINT, &what)?;
    let mut cells = Vec::new();
    for loops in parts {
        if let Some(found) = judged(draft, walls, &surface, leaf, loops)? {
            cells.push(found);
        }
    }
    Ok((surface, cells))
}

/// How many places a cell has along u and v
const GRID: usize = 12;

/// How many places away from its lines tell enough of a cell
const ENOUGH: usize = 5;

/// A cell with its wall, or none if there is no material
fn judged(draft: &Draft, walls: &Walls, surface: &Surface, leaf: usize, loops: Vec<Ring>) -> Result<Option<Cell>, Fault> {
    let region = Region::new(draft, surface, &loops);
    // Beside a joint, there is the inside of the other wall and no side of this one.
    let room = 0.6 * walls.walls.iter().map(|wall| wall.thickness).fold(0.0, f64::max);
    let mut places: Vec<(f64, Vector)> =
        region.places(GRID).into_iter().map(|point| (region.nearest(point).map_or(f64::INFINITY, |near| near.1.distance), point)).collect();
    if places.iter().filter(|place| place.0 > room).count() < ENOUGH {
        // It is narrow, and no place in it is further from its lines than the middles of the largest circles in it.
        places.extend(region.circles());
    }
    places.sort_by(|a, b| b.0.total_cmp(&a.0));
    let deep = places.iter().filter(|place| place.0 > room).count();
    places.truncate(deep.max(ENOUGH));
    let sides = &walls.leaves[leaf].sides;
    let thick = walls.leaves[leaf].walls.iter().map(|&wall| walls.walls[wall].thickness).fold(0.0, f64::max);
    let beside = |point: Vector, is_front: bool| {
        let near = sides.iter().filter(|side| side.1 == is_front).filter_map(|&(face, _)| Some((walls.sides[&face].holds(point)?, face)));
        near.filter(|near| near.0 <= 1.5 * thick).min_by(|a, b| a.0.total_cmp(&b.0)).map(|near| near.1)
    };
    let (mut both, mut one, mut none) = (BTreeMap::<[usize; 2], usize>::new(), 0, 0);
    for &(_, point) in &places {
        match [beside(point, true), beside(point, false)] {
            [Some(front), Some(back)] => *both.entry([front, back]).or_default() += 1,
            [None, None] => none += 1,
            _ => one += 1,
        }
    }
    let full: usize = both.values().sum();
    let at = places.first().map(|place| place.1);
    let fault = |detail: String| {
        let fault = Fault::new(NO_JOINT, Subject::Face(sides[0].0 as u32), format!("in the wall behind face {}, {}", sides[0].0, detail));
        if let Some(at) = at { fault.at(at) } else { fault }
    };
    if places.is_empty() {
        return Err(fault(String::from("a part is too narrow to look into")));
    }
    if 10 * full <= places.len() && none > one {
        return Ok(None);
    }
    if 10 * none > places.len() || 2 * full < places.len() {
        return Err(fault(format!("a part has material at {} of {} places, only one side of a wall at {}, and nothing at {}", full, places.len(), one, none)));
    }
    let (&[front, back], &most) = both.iter().max_by_key(|entry| entry.1).expect("there is one");
    let wall = walls.leaves[leaf].walls.iter().copied().find(|&wall| {
        let faces = walls.walls[wall].faces;
        faces == [front, back] || faces == [back, front]
    });
    let Some(wall) = wall else {
        return Err(fault(format!("faces {} and {} are at its sides and aren't a wall", front, back)));
    };
    // Other pairs of faces on the same surfaces are fine, as on both sides of a line that only one side has.
    let is_like = |&[a, b]: &[usize; 2]| {
        let own = walls.leaves[leaf].walls.iter().map(|&wall| &walls.walls[wall]).find(|wall| wall.faces == [a, b] || wall.faces == [b, a]);
        own.is_some_and(|own| (own.thickness - walls.walls[wall].thickness).abs() <= 0.02 * own.thickness)
    };
    let like: usize = both.iter().filter(|(pair, _)| is_like(pair)).map(|(_, count)| count).sum();
    if 10 * like < 9 * full {
        return Err(fault(format!("a part has more than one thickness: {} of {} places are between faces {} and {}", most, full, front, back)));
    }
    let list = |side: usize| {
        let mut faces: Vec<usize> = both.keys().map(|pair| pair[side]).collect();
        faces.sort();
        faces.dedup();
        faces
    };
    Ok(Some(Cell { leaf, loops, wall, front: list(0), back: list(1), at: places[0].1 }))
}
