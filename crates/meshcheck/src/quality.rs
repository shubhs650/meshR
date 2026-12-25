//! Figures about the shapes of elements. They decide whether a mesh is valid only for elements that are all but flat.

use std::ops::Range;

use crate::at_once::in_parts;
use crate::faces::FACES;
use crate::file::File;
use crate::refusal::Refusals;

/// The most extreme value and the element that has it
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Extreme {
    pub value: f64,
    pub element: u32,
}

impl Extreme {
    /// The lesser one, and the first if both are the same
    pub(crate) fn least(self, next: Extreme) -> Extreme {
        if next.value < self.value { next } else { self }
    }

    pub(crate) fn most(self, next: Extreme) -> Extreme {
        if next.value > self.value { next } else { self }
    }
}

/// Over all solid elements. Hexahedra and wedges are measured with straight edges: at each corner, by the three edges that meet there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quality {
    /// In degrees. A regular tetrahedron has 70.53, a cube 90, and a regular wedge 60 and 90.
    pub smallest_angle: Extreme,
    pub largest_angle: Extreme,
    /// Three times the radius of the ball inside over that of the ball around: 1 if regular, 0 if flat
    /// for tetrahedra alone
    pub radius_ratio: Option<Extreme>,
    /// What the three edges at a corner span, as a part of what edges of these lengths span in a regular element, at the worst corner: 1 if regular,
    /// 0 if flat
    pub scaled_jacobian: Extreme,
    /// Of a tetrahedron the longest edge over the smallest height, times the square root of 2/3, and of the others the longest edge over the
    /// shortest: 1 if regular
    pub aspect: Extreme,
    /// The largest angle in degrees between the normals at two opposite corners of a face with four corners
    pub warp: Option<Extreme>,
    /// A bound below the smallest determinant in an element over its mean one. It is 1 for a parallelepiped and a tetrahedron, or for anything with
    /// straight edges that a parallelepiped's half makes, and there is none if all are straight tetrahedra.
    pub evenness: Option<Extreme>,
}

pub(crate) type Vector = [f64; 3];

/// An element that is lower than this part of its longest edge has a volume by the exact signs, and no solver can use it. Walls are thinner than a
/// thousandth of the elements in them only by mistake, so nothing useful comes near.
pub(crate) const FLAT: f64 = 1e-6;

pub(crate) fn add_flat(found: &mut Refusals, number: u32, place: Vector, part: f64) {
    let detail = || format!("element {} has a height of {:.1e} times its longest edge", number, part);
    found.add("flat-element", Some(place), detail);
}

pub(crate) fn sub(a: Vector, b: Vector) -> Vector {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub(crate) fn dot(a: Vector, b: Vector) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(crate) fn cross(a: Vector, b: Vector) -> Vector {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

pub(crate) fn length(a: Vector) -> f64 {
    dot(a, a).sqrt()
}

pub(crate) fn measure(file: &File) -> Result<Quality, Refusals> {
    let mut flat = Refusals::new();
    let (mut quality, _) = measure_part(file, 0..0);
    for (part, more) in in_parts(file.tets.len(), &|numbers| measure_part(file, numbers)) {
        flat.append(more);
        quality = Quality {
            smallest_angle: quality.smallest_angle.least(part.smallest_angle),
            largest_angle: quality.largest_angle.most(part.largest_angle),
            scaled_jacobian: quality.scaled_jacobian.least(part.scaled_jacobian),
            aspect: quality.aspect.most(part.aspect),
            radius_ratio: quality.radius_ratio.zip(part.radius_ratio).map(|(all, part)| all.least(part)),
            ..quality
        };
    }
    flat.finish()?;
    Ok(quality)
}

fn measure_part(file: &File, numbers: Range<usize>) -> (Quality, Refusals) {
    let mut flat = Refusals::new();
    let none = |value| Extreme { value, element: 0 };
    let mut quality = Quality {
        smallest_angle: none(f64::INFINITY),
        largest_angle: none(0.0),
        scaled_jacobian: none(f64::INFINITY),
        aspect: none(0.0),
        radius_ratio: None,
        warp: None,
        evenness: None,
    };
    let mut radius_ratio = none(f64::INFINITY);
    for number in numbers {
        let (element, tet) = (number as u32, &file.tets[number]);
        // Steps, relative to the first corner, so that a mesh far from its origin loses nothing
        let first = file.nodes[tet[0] as usize];
        let corners = tet.map(|node| {
            let node = file.nodes[node as usize];
            [node.x() - first.x(), node.y() - first.y(), node.z() - first.z()].map(|steps| steps as f64)
        });
        let normals = FACES.map(|face| {
            let [a, b, c] = face.map(|k| corners[k]);
            cross(sub(b, a), sub(c, a))
        });
        let doubled = normals.map(length);
        let six_volumes = dot(cross(corners[1], corners[2]), corners[3]);

        let least = |extreme: &mut Extreme, value: f64| if value < extreme.value { *extreme = Extreme { value, element } };
        let most = |extreme: &mut Extreme, value: f64| if value > extreme.value { *extreme = Extreme { value, element } };
        for one in 0..4 {
            for other in 0..one {
                // The angle inside is what the outward normals lack to a half turn.
                let across = length(cross(normals[one], normals[other]));
                let angle = across.atan2(-dot(normals[one], normals[other])).to_degrees();
                least(&mut quality.smallest_angle, angle);
                most(&mut quality.largest_angle, angle);
            }
        }

        let edge = |a: usize, b: usize| length(sub(corners[a], corners[b]));
        let edges = [[edge(0, 1), edge(2, 3)], [edge(0, 2), edge(1, 3)], [edge(0, 3), edge(1, 2)]];
        let surface: f64 = doubled.iter().sum();
        let inner = six_volumes / surface;
        // The products of opposite edges are the sides of a triangle whose area gives the outer radius.
        let [p, q, r] = edges.map(|[one, other]| one * other);
        let under = (p + q + r) * (p + q - r) * (p - q + r) * (q + r - p);
        let outer = under.max(0.0).sqrt() / (4.0 * six_volumes);
        least(&mut radius_ratio, 3.0 * inner / outer);

        let mut widest = 0.0f64;
        for corner in 0..4 {
            let [a, b, c] = [1, 2, 3].map(|k| edge(corner, (corner + k) % 4));
            widest = widest.max(a * b * c);
        }
        least(&mut quality.scaled_jacobian, 2f64.sqrt() * six_volumes / widest);

        let longest = edges.iter().flatten().fold(0.0f64, |most, &edge| most.max(edge));
        let largest = doubled.iter().fold(0.0f64, |most, &area| most.max(area));
        most(&mut quality.aspect, (2.0f64 / 3.0).sqrt() * longest * largest / six_volumes);
        let part = six_volumes / largest / longest;
        if part < FLAT {
            add_flat(&mut flat, element, file.middle(tet), part);
        }
    }
    quality.radius_ratio = Some(radius_ratio);
    (quality, flat)
}
