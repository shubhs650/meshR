//! Figures about the shapes of triangles and quadrilaterals. They decide whether a mesh is valid only for elements that are all but a line.

use crate::file::File;
use crate::quality::{Extreme, FLAT, add_flat, cross, dot, length, sub};
use crate::refusal::Refusals;

/// Over all flat elements, by their corners alone
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Figures {
    /// At a corner, in degrees
    pub smallest_angle: Extreme,
    pub largest_angle: Extreme,
    /// The longest side over the shortest one for a quadrilateral, and over the smallest height for a triangle, times the root of 3/4
    pub aspect: Extreme,
    /// How far the angles are from 60 or 90 degrees, as a part of how far they could be: 0 if all are the same
    pub skew: Extreme,
    /// The angle between the normals of the two triangles that make a quadrilateral, in degrees, for the worse of its diagonals
    pub warp: Extreme,
    /// The area at a corner over the product of its sides, for the worst corner: 1 for a square and a regular triangle
    pub scaled_jacobian: Extreme,
}

pub(crate) fn measure(file: &File) -> Result<Option<Figures>, Refusals> {
    let mut found = Refusals::new();
    let Some(first) = file.flats.first().map(|flat| flat.number) else { return Ok(None) };
    let none = |value| Extreme { value, element: first };
    let mut figures = Figures {
        smallest_angle: none(f64::INFINITY),
        largest_angle: none(0.0),
        aspect: none(0.0),
        skew: none(0.0),
        warp: none(0.0),
        scaled_jacobian: none(f64::INFINITY),
    };
    for flat in &file.flats {
        let element = flat.number;
        let corners: Vec<[f64; 3]> = flat.corners().iter().map(|&node| file.place(node)).collect();
        let count = corners.len();
        let at = |k: usize| corners[k % count];
        let least = |extreme: &mut Extreme, value: f64| if value < extreme.value { *extreme = Extreme { value, element } };
        let most = |extreme: &mut Extreme, value: f64| if value > extreme.value { *extreme = Extreme { value, element } };
        let regular = if count == 3 { 60.0 } else { 90.0 };
        let normals: Vec<[f64; 3]> = (0..count).map(|k| cross(sub(at(k + 1), at(k)), sub(at(k + count - 1), at(k)))).collect();
        let sum = normals.iter().fold([0.0; 3], |sum, normal| [0, 1, 2].map(|k| sum[k] + normal[k]));
        let sides: Vec<f64> = (0..count).map(|k| length(sub(at(k + 1), at(k)))).collect();
        for k in 0..count {
            let (one, other) = (sub(at(k + 1), at(k)), sub(at(k + count - 1), at(k)));
            let angle = length(normals[k]).atan2(dot(one, other)).to_degrees();
            least(&mut figures.smallest_angle, angle);
            most(&mut figures.largest_angle, angle);
            most(&mut figures.skew, ((angle - regular) / (180.0 - regular)).max((regular - angle) / regular));
            let part = dot(normals[k], sum) / (length(sum) * sides[k] * sides[(k + count - 1) % count]);
            least(&mut figures.scaled_jacobian, part / regular.to_radians().sin());
        }
        let longest = sides.iter().fold(0.0f64, |most, &side| most.max(side));
        let height = (0..count).map(|k| length(normals[k]) / sides[k].max(sides[(k + count - 1) % count])).fold(f64::INFINITY, f64::min);
        if !(height >= FLAT * longest) {
            add_flat(&mut found, element, file.middle(flat.corners()), height / longest);
        }
        if count == 3 {
            // The smallest height is over the longest side.
            most(&mut figures.aspect, longest * longest / length(normals[0]) * 0.75f64.sqrt());
        } else {
            most(&mut figures.aspect, longest / sides.iter().fold(f64::INFINITY, |least, &side| least.min(side)));
            for [k, m] in [[0, 2], [1, 3]] {
                most(&mut figures.warp, length(cross(normals[k], normals[m])).atan2(dot(normals[k], normals[m])).to_degrees());
            }
        }
    }
    found.finish()?;
    Ok(Some(figures))
}
