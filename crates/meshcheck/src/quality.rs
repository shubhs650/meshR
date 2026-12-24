//! Figures about the shapes of elements. They never decide whether a mesh is valid.

use crate::faces::FACES;
use crate::file::File;

/// The most extreme value and the element that has it
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Extreme {
    pub value: f64,
    pub element: u32,
}

/// Over all tetrahedra
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quality {
    /// In degrees. A regular tetrahedron has 70.53.
    pub smallest_angle: Extreme,
    pub largest_angle: Extreme,
    /// Three times the radius of the ball inside over that of the ball around: 1 if regular, 0 if flat
    pub radius_ratio: Extreme,
    /// The volume as a part of what the three edges at a corner could span, times the square root of 2, at the worst
    /// corner: 1 if regular, 0 if flat
    pub scaled_jacobian: Extreme,
    /// The longest edge over the smallest height, times the square root of 2/3: 1 if regular
    pub aspect: Extreme,
    /// For a second-order mesh, whose other figures are those of its straight version: a bound below the smallest determinant in
    /// an element over its mean one, 1 if its edges are straight
    pub evenness: Option<Extreme>,
}

pub(crate) type Vector = [f64; 3];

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

pub(crate) fn measure(file: &File) -> Quality {
    let none = |value| Extreme { value, element: 0 };
    let mut quality = Quality {
        smallest_angle: none(f64::INFINITY),
        largest_angle: none(0.0),
        radius_ratio: none(f64::INFINITY),
        scaled_jacobian: none(f64::INFINITY),
        aspect: none(0.0),
        evenness: None,
    };
    for (element, tet) in file.tets.iter().enumerate() {
        let element = element as u32;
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
        least(&mut quality.radius_ratio, 3.0 * inner / outer);

        let mut widest = 0.0f64;
        for corner in 0..4 {
            let [a, b, c] = [1, 2, 3].map(|k| edge(corner, (corner + k) % 4));
            widest = widest.max(a * b * c);
        }
        least(&mut quality.scaled_jacobian, 2f64.sqrt() * six_volumes / widest);

        let longest = edges.iter().flatten().fold(0.0f64, |most, &edge| most.max(edge));
        let largest = doubled.iter().fold(0.0f64, |most, &area| most.max(area));
        most(&mut quality.aspect, (2.0f64 / 3.0).sqrt() * longest * largest / six_volumes);
    }
    quality
}
