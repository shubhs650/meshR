//! Whether elements cover the space in front of the boundary.

use exact::{Point, orient, turn};

use crate::crossing::open_axis;
use crate::faces::FACES;
use crate::file::File;
use crate::refusal::Refusals;
use crate::tree::Bounds;

/// Whether the tetrahedron covers the points close to `a` in the triangle `abc`, just in front of it. The note says how.
fn covers(corners: [Point; 4], [a, b, c]: [Point; 3]) -> bool {
    FACES.iter().all(|face| {
        let [p, q, r] = face.map(|k| corners[k]);
        for point in [a, b, c] {
            match orient(p, q, r, point) {
                0 => {}
                // The fourth corner is behind the face, where the sign is negative.
                sign => return sign < 0,
            }
        }
        // The face lies in the triangle's plane. The front is inside if the face points the other way.
        let axis = open_axis([a, b, c]).expect("a triangle has an area");
        turn(p, q, r, axis) != turn(a, b, c, axis)
    })
}

/// In front of each piece of the boundary, there is nothing. `pieces` has one facet of each.
pub(crate) fn check_cover(file: &File, pieces: &[u32]) -> Result<(), Refusals> {
    let mut found = Refusals::new();
    let fronts: Vec<(u32, [Point; 3], Bounds)> = pieces
        .iter()
        .map(|&number| {
            let facet = &file.facets[number as usize];
            let [a, b, c] = facet.nodes.map(|node| file.nodes[node as usize]);
            let points = if facet.front.is_none() { [a, b, c] } else { [a, c, b] };
            (number, points, Bounds::of(&points[..1]))
        })
        .collect();
    for (number, tet) in file.tets.iter().enumerate() {
        let corners = tet.map(|node| file.nodes[node as usize]);
        let bounds = Bounds::of(&corners);
        for (facet, points, start) in &fronts {
            if bounds.touches(start) && covers(corners, *points) {
                found.add("overlapping-elements", Some(file.middle(tet)), || {
                    format!("element {} covers the outside of the boundary at facet {}", number, facet)
                });
            }
        }
    }
    found.finish()
}
