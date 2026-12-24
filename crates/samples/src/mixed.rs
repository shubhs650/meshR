//! Lattices whose cells are filled with solid elements of any kind

use std::collections::BTreeMap;

use crate::bricks::{BrickDraft, edges, faces};

type Cell = [usize; 3];

/// What a cell becomes
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fill {
    Hex,
    /// Two, with their triangles across the third axis
    Wedges,
    /// Six, whose diagonals go on in the next cell
    Tets,
    /// Six, with their tops in the middle
    Pyramids,
    /// Pyramids on hexahedra and other pyramids, and tetrahedra on all other sides
    Between,
}

pub struct Mixture<'a> {
    pub cells: Cell,
    /// What each cell becomes, and its body
    pub fill: &'a dyn Fn(Cell) -> Option<(Fill, u32)>,
    pub is_second_order: bool,
    /// Where a point goes, in steps. Its coordinates count cells.
    pub place: &'a dyn Fn([f64; 3]) -> [f64; 3],
}

/// The corners of a cell, by how far they are along each axis
const CUBE: [Cell; 8] = [[0, 0, 0], [1, 0, 0], [1, 1, 0], [0, 1, 0], [0, 0, 1], [1, 0, 1], [1, 1, 1], [0, 1, 1]];
/// Seen from inside, so that they are the base of a pyramid with its top in the middle: turning counterclockwise from there
const INWARD: [[usize; 4]; 6] = [[0, 1, 2, 3], [4, 7, 6, 5], [0, 4, 5, 1], [1, 5, 6, 2], [2, 6, 7, 3], [3, 7, 4, 0]];
/// The cell beyond each of them
const BEYOND: [[i64; 3]; 6] = [[0, 0, -1], [0, 0, 1], [0, -1, 0], [1, 0, 0], [0, 1, 0], [-1, 0, 0]];
/// The ways from the first corner to the last one along the edges, with two turned so that all have positive volume
const TETS: [[usize; 4]; 6] = [[0, 1, 2, 6], [0, 2, 3, 6], [0, 3, 7, 6], [0, 7, 4, 6], [0, 4, 5, 6], [0, 5, 1, 6]];

impl Mixture<'_> {
    pub fn draft(&self) -> BrickDraft {
        let mut draft = BrickDraft::plain(Vec::new(), Vec::new(), 0);
        // By places in half cells
        let mut known: BTreeMap<Cell, u32> = BTreeMap::new();
        let mut at: Vec<Cell> = Vec::new();
        for i in 0..self.cells[0] {
            for j in 0..self.cells[1] {
                for k in 0..self.cells[2] {
                    let Some((fill, body)) = (self.fill)([i, j, k]) else { continue };
                    let region = draft.regions.iter().position(|&other| other == body).unwrap_or_else(|| {
                        draft.regions.push(body);
                        draft.regions.len() - 1
                    }) as u32;
                    for corners in self.parts([i, j, k], fill) {
                        let mut places: Vec<Cell> = corners.iter().map(|&corner| {
                            if corner == 8 { [2 * i + 1, 2 * j + 1, 2 * k + 1] } else { [0, 1, 2].map(|x| 2 * ([i, j, k][x] + CUBE[corner][x])) }
                        }).collect();
                        if self.is_second_order {
                            // Those on the way to a middle are at quarters, which are taken as they come: twice as fine
                            let middles: Vec<Cell> = edges(corners.len()).iter().map(|&[a, b]| [0, 1, 2].map(|x| places[a][x] + places[b][x])).collect();
                            places.iter_mut().for_each(|place| *place = place.map(|x| 2 * x));
                            places.extend(middles);
                        } else {
                            places.iter_mut().for_each(|place| *place = place.map(|x| 2 * x));
                        }
                        let nodes = places.iter().map(|&place| {
                            *known.entry(place).or_insert_with(|| {
                                draft.nodes.push((self.place)(place.map(|x| x as f64 / 4.0)).map(|x| x.round() as i64));
                                at.push(place);
                                draft.nodes.len() as u32 - 1
                            })
                        }).collect();
                        draft.bricks.push((region, nodes));
                    }
                }
            }
        }
        // A face looks towards the plane of the lattice that it is in.
        let ways: Vec<Vec<u32>> = draft.bricks.iter().map(|(_, nodes)| {
            faces(nodes.len()).iter().map(|face| {
                let places: Vec<Cell> = face.iter().map(|&corner| at[nodes[corner] as usize]).collect();
                (0..3).find(|&x| places.iter().all(|place| place[x] == places[0][x])).map_or(0, |x| (3 * places[0][x] + x + 1) as u32)
            }).collect()
        }).collect();
        draft.close_by(&|brick, face| ways[brick][face]);
        draft
    }

    /// The corners of each element, where 8 is the middle of the cell
    fn parts(&self, cell: Cell, fill: Fill) -> Vec<Vec<usize>> {
        match fill {
            Fill::Hex => vec![(0..8).collect()],
            Fill::Wedges => vec![vec![0, 1, 2, 4, 5, 6], vec![0, 2, 3, 4, 6, 7]],
            Fill::Tets => TETS.iter().map(|corners| corners.to_vec()).collect(),
            Fill::Pyramids | Fill::Between => INWARD.iter().zip(BEYOND).flat_map(|(base, beyond)| {
                let next = [0, 1, 2].map(|x| cell[x] as i64 + beyond[x]);
                let is_within = (0..3).all(|x| next[x] >= 0 && next[x] < self.cells[x] as i64);
                let neighbour = if is_within { (self.fill)(next.map(|x| x as usize)) } else { None };
                let is_soft = fill == Fill::Between && neighbour.is_none_or(|(fill, _)| fill == Fill::Between);
                if !is_soft {
                    return vec![vec![base[0], base[1], base[2], base[3], 8]];
                }
                // The diagonal starts at the corner that is nearest to the origin, as it does in the next cell.
                let first = (0..4).min_by_key(|&k| CUBE[base[k]].iter().sum::<usize>()).unwrap_or(0);
                let corner = |k: usize| base[(first + k) % 4];
                vec![vec![corner(0), corner(1), corner(2), 8], vec![corner(0), corner(2), corner(3), 8]]
            }).collect(),
        }
    }
}
