//! Which elements share a face.

use crate::mesh::Mesh;

/// Face `face` of element `element`, which counts through the mesh's blocks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Side {
    pub element: u32,
    pub face: u8,
}

/// For each face of each solid element, the side that touches it.
pub struct Neighbours {
    /// Where each element's faces start
    starts: Vec<usize>,
    across: Vec<Option<Side>>,
    /// Sides whose face more than two elements have, one for each such face
    crowded: Vec<Side>,
}

impl Neighbours {
    pub fn of(mesh: &Mesh) -> Neighbours {
        let (mut starts, mut sides) = (Vec::with_capacity(mesh.element_count() + 1), Vec::new());
        let mut count = 0;
        for block in mesh.blocks() {
            let faces = block.shape().faces();
            for element in 0..block.len() {
                let nodes = block.nodes(element);
                let number = starts.len() as u32;
                starts.push(count);
                count += faces.len();
                for (face, corners) in faces.iter().enumerate() {
                    let mut key = [u32::MAX; 4];
                    for (place, &corner) in corners.iter().enumerate() {
                        key[place] = nodes[corner];
                    }
                    key.sort_unstable();
                    sides.push((key, Side { element: number, face: face as u8 }));
                }
            }
        }
        starts.push(count);
        // The sides differ, so the order is one that no thread count or sorting method could change.
        sides.sort_unstable();

        let mut across = vec![None; count];
        let mut crowded = Vec::new();
        let mut first = 0;
        while first < sides.len() {
            let mut end = first + 1;
            while end < sides.len() && sides[end].0 == sides[first].0 {
                end += 1;
            }
            let (one, other) = (sides[first].1, sides[end - 1].1);
            if end - first == 2 {
                across[starts[one.element as usize] + one.face as usize] = Some(other);
                across[starts[other.element as usize] + other.face as usize] = Some(one);
            } else if end - first > 2 {
                crowded.push(one);
            }
            first = end;
        }
        Neighbours { starts, across, crowded }
    }

    /// None if the face is on the boundary, or if more than two elements have it.
    pub fn across(&self, side: Side) -> Option<Side> {
        self.across[self.starts[side.element as usize] + side.face as usize]
    }

    pub fn crowded(&self) -> &[Side] {
        &self.crowded
    }
}
