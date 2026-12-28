//! Follows the cells on the sides of a sweep from the source up to the target, across all faces

use std::collections::BTreeMap;

use fault::{Fault, INTERNAL, Subject};

use crate::faces::{Cell, Faces};
use crate::layers::{Net, side};
use crate::sweep::Sweep;

/// The nodes above each node at the source, that one included
pub type Columns = BTreeMap<u32, Vec<u32>>;

/// The columns of all walls of a sweep. Without walls there are none.
pub fn columns(faces: &Faces, sweep: &Sweep) -> Result<Columns, Fault> {
    let mut columns = Columns::new();
    for wall in &sweep.walls {
        let cells: Vec<Cell> = wall.bands.iter().flat_map(|band| &faces.cells[band.face.index()]).cloned().collect();
        let starts = wall.low.iter().flat_map(|step| faces.strung[step.0.index()].windows(2)).map(|pair| [pair[0], pair[1]]);
        let broken = || Fault::new(INTERNAL, Subject::Face(wall.bands[0].face.number()), String::from("the cells on the sides of its body aren't in columns"));
        climb(&cells, starts, &mut columns).ok_or_else(broken)?;
    }
    Ok(columns)
}

/// Goes up from sides of cells at the lower end of a net until no cell follows. None if the net isn't one of rows and columns.
pub fn climb(cells: &[Cell], starts: impl Iterator<Item = [u32; 2]>, columns: &mut Columns) -> Option<()> {
    let net = Net::new(cells);
    for [a, b] in starts {
        let mut ways = [vec![a], vec![b]];
        let (mut low, mut cell) = ([a, b], net.beside.get(&side(a, b))?[0]);
        loop {
            let ahead = net.beyond(cell, low[0], low[1])?;
            // The one after the second node comes first.
            let &[next, first] = &ahead[..] else { return None };
            low = [first, next];
            ways[0].push(first);
            ways[1].push(next);
            // A net that closes on its way up has no upper end.
            if ways[0].len() > cells.len() + 1 {
                return None;
            }
            match net.next(first, next, cell) {
                Some(other) => cell = other,
                None => break,
            }
        }
        for way in ways {
            if columns.entry(way[0]).or_insert_with(|| way.clone()) != &way {
                return None;
            }
        }
    }
    Some(())
}
