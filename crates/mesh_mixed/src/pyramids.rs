//! Pyramids between quadrilaterals and tetrahedra, by opening the ring around a diagonal

use std::collections::{BTreeMap, BTreeSet};

use exact::{Point, orient};
use fault::{Fault, Reason, Subject};
use geom_api::vector::{Vector, add, cross, dot, length, scale, sub};
use mesh_core::{Entity, Facet, Mesh, Shape};

/// There is no room for a pyramid on a quadrilateral.
pub const NO_PYRAMID: Reason = Reason("no-pyramid");

/// A tetrahedron, a pyramid whose last node is the top, or a wedge or a hexahedron, which stays as it is
#[derive(Clone)]
struct Element {
    nodes: Vec<u32>,
    region: u32,
    is_there: bool,
}

struct Opening<'a> {
    mesh: &'a Mesh,
    nodes: Vec<Point>,
    elements: Vec<Element>,
    /// The elements at each node, and some that are gone
    at: Vec<Vec<u32>>,
}

/// Six times the volume of a tetrahedron, positive if it is a valid one
fn volume([a, b, c, d]: [Vector; 4]) -> f64 {
    dot(cross(sub(b, a), sub(c, a)), sub(d, a))
}

/// 1 for a regular tetrahedron, and 0 for a flat one
pub fn shape_of(corners: [Vector; 4]) -> f64 {
    let mut sum = 0.0;
    for i in 0..4 {
        for j in 0..i {
            let way = sub(corners[i], corners[j]);
            sum += dot(way, way);
        }
    }
    let mean = (sum / 6.0).sqrt();
    std::f64::consts::SQRT_2 * volume(corners) / (mean * mean * mean)
}

/// What `shape_of` gives at the corners of a pyramid with equal edges
const RIGHT_CORNER: f64 = 0.7698;

/// How good a pyramid is: 1 with equal edges, and 0 or less if it is flat at a corner of its base
pub fn shape_of_pyramid(base: [Vector; 4], top: Vector) -> f64 {
    let worst = (0..4).map(|k| shape_of([base[k], base[(k + 1) % 4], base[(k + 3) % 4], top])).fold(f64::INFINITY, f64::min);
    if worst > 0.0 && !is_open(base, top) { 0.0 } else { worst / RIGHT_CORNER }
}

/// Whether the top is in front of the base everywhere, by coefficients that bound a polynomial of degree 2 in both directions
fn is_open(base: [Vector; 4], top: Vector) -> bool {
    let value = |s: f64, t: f64| {
        let mix = |a: Vector, b: Vector, t: f64| add(scale(a, 1.0 - t), scale(b, t));
        let (low, high) = (mix(base[0], base[1], s), mix(base[3], base[2], s));
        let along = mix(sub(base[1], base[0]), sub(base[2], base[3]), t);
        dot(cross(along, sub(high, low)), sub(top, mix(low, high, t)))
    };
    let places = [0.0, 0.5, 1.0];
    let values = places.map(|s| places.map(|t| value(s, t)));
    // The middle coefficient of a parabola is twice its value halfway less the mean of its ends.
    let bend = |[a, b, c]: [f64; 3]| [a, 2.0 * b - 0.5 * (a + c), c];
    let rows = values.map(bend);
    (0..3).all(|k| bend([rows[0][k], rows[1][k], rows[2][k]]).into_iter().all(|value| value > 0.0))
}

/// Heights of the first try, as parts of the base's mean side: each this much of the one before
const LOWER: f64 = 0.7;
const HEIGHTS: usize = 24;

/// How many times a search for a better place may halve its step
const HALVES: usize = 7;

/// Elements below this get more care.
const GOOD: f64 = 0.35;
const PASSES: usize = 5;

impl Opening<'_> {
    fn position(&self, node: u32) -> Vector {
        self.mesh.frame.position(self.nodes[node as usize])
    }

    /// How good an element is with one of its nodes somewhere else, or nothing if it isn't valid there
    fn quality(&self, element: &Element, node: u32, there: Point) -> Option<f64> {
        let place = |other: u32| if other == node { there } else { self.nodes[other as usize] };
        let positions: Vec<Vector> = element.nodes.iter().map(|&other| self.mesh.frame.position(place(other))).collect();
        let found = match element.nodes[..] {
            [a, b, c, d] if orient(place(a), place(b), place(c), place(d)) > 0 => shape_of([positions[0], positions[1], positions[2], positions[3]]),
            [a, b, c, d, top] => {
                let base = [a, b, c, d];
                if !(0..4).all(|k| orient(place(base[k]), place(base[(k + 1) % 4]), place(base[(k + 3) % 4]), place(top)) > 0) {
                    return None;
                }
                shape_of_pyramid([positions[0], positions[1], positions[2], positions[3]], positions[4])
            }
            // Wedges and hexahedra don't move.
            _ => return None,
        };
        (found > 0.0).then_some(found)
    }

    /// The worst of some elements with a node somewhere, or nothing if one isn't valid
    fn worst(&self, elements: &[u32], node: u32, there: Point) -> Option<f64> {
        elements.iter().try_fold(f64::INFINITY, |worst, &element| Some(worst.min(self.quality(&self.elements[element as usize], node, there)?)))
    }

    fn around(&self, node: u32) -> Vec<u32> {
        self.at[node as usize].iter().copied().filter(|&element| self.elements[element as usize].is_there).collect()
    }

    /// Moves a node to where the worst element at it is best, from a place where all are valid.
    fn settle(&mut self, node: u32, elements: &[u32], reach: f64) {
        let mut place = self.position(node);
        let Some(mut best) = self.worst(elements, node, self.nodes[node as usize]) else { return };
        let mut step = reach;
        for _ in 0..HALVES {
            let mut is_better = true;
            while is_better {
                is_better = false;
                for way in [[1.0, 0.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, 1.0], [0.0, 0.0, -1.0]] {
                    let next = add(place, scale(way, step));
                    let Ok(point) = self.mesh.frame.snap(next) else { continue };
                    if let Some(found) = self.worst(elements, node, point).filter(|&found| found > 1.0001 * best) {
                        (best, place, is_better) = (found, next, true);
                        self.nodes[node as usize] = point;
                    }
                }
            }
            step /= 2.0;
        }
    }

    fn add(&mut self, nodes: Vec<u32>, region: u32) -> u32 {
        let number = self.elements.len() as u32;
        nodes.iter().for_each(|&node| self.at[node as usize].push(number));
        self.elements.push(Element { nodes, region, is_there: true });
        number
    }

    /// Puts a pyramid onto a quadrilateral, whose first and third corner have an edge between them. Gives six times the volume that the body gets more.
    fn open(&mut self, quad: [u32; 4]) -> Result<f64, Fault> {
        let [p, q, r, s] = quad;
        let ring: Vec<u32> = self.around(p).into_iter().filter(|&element| self.elements[element as usize].nodes.contains(&r)).collect();
        let at = quad.map(|node| self.position(node));
        let middle = scale(add(at[0], at[2]), 0.5);
        let fault = |detail: &str| Fault::new(NO_PYRAMID, Subject::Request, format!("{} on the quadrilateral of nodes {:?}", detail, quad)).at(middle);
        if ring.iter().any(|&element| self.elements[element as usize].nodes.len() != 4) {
            return Err(fault("there is more than tetrahedra"));
        }
        let flat = ring.iter().copied().find(|&element| quad.iter().all(|node| self.elements[element as usize].nodes.contains(node)));
        if let (Some(flat), 1) = (flat, ring.len()) {
            self.elements[flat as usize].is_there = false;
            let less = volume([at[0], at[1], at[2], at[3]]).abs();
            return Ok(self.open([q, r, s, p])? - less);
        }
        let Some(&first) = ring.first() else { return Err(fault("there is no tetrahedron")) };
        let region = self.elements[first as usize].region;

        // Into the body is where the ring's other nodes are.
        let normal = cross(sub(at[2], at[0]), sub(at[3], at[1]));
        let side: f64 = ring.iter().flat_map(|&element| &self.elements[element as usize].nodes).map(|&node| dot(sub(self.position(node), middle), normal)).sum();
        let way = scale(normal, if side < 0.0 { -1.0 } else { 1.0 } / length(normal));
        let long = (0..4).map(|k| length(sub(at[(k + 1) % 4], at[k]))).sum::<f64>() / 4.0;
        let base = if side < 0.0 { [p, s, r, q] } else { quad };

        let top = self.nodes.len() as u32;
        self.nodes.push(self.nodes[p as usize]);
        self.at.push(Vec::new());
        let mut own = vec![self.add([&base[..], &[top]].concat(), region)];
        for &old in &ring {
            for gone in [p, r] {
                let nodes = self.elements[old as usize].nodes.iter().map(|&node| if node == gone { top } else { node }).collect();
                own.push(self.add(nodes, self.elements[old as usize].region));
            }
            self.elements[old as usize].is_there = false;
        }
        let mut best: Option<(f64, Point)> = None;
        let mut height = long;
        for _ in 0..HEIGHTS {
            let point = self.mesh.frame.snap(add(middle, scale(way, height)))?;
            if let Some(found) = self.worst(&own, top, point).filter(|found| best.is_none_or(|best| *found > best.0)) {
                best = Some((found, point));
            }
            height *= LOWER;
        }
        let Some((_, point)) = best else { return Err(fault("there is no room for a pyramid")) };
        self.nodes[top as usize] = point;
        self.settle(top, &own, 0.1 * long);

        let up = self.position(top);
        let corners = base.map(|node| self.position(node));
        let part = |i: usize, j: usize, k: usize| volume([corners[i], corners[j], corners[k], up]);
        Ok(0.5 * (part(1, 2, 3) + part(1, 3, 0) - part(0, 1, 2) - part(0, 2, 3)))
    }
}

/// A mesh with a pyramid on each of some quadrilaterals, behind which there are tetrahedra. For each there are two facets, with an edge from its first to its third corner.
pub fn pyramids(mesh: &Mesh, quads: &[[u32; 4]]) -> Result<Mesh, Fault> {
    let mut opening = Opening { mesh, nodes: mesh.nodes().to_vec(), elements: Vec::new(), at: vec![Vec::new(); mesh.nodes().len()] };
    for block in mesh.blocks() {
        for element in 0..block.len() {
            opening.add(block.nodes(element).to_vec(), block.region(element));
        }
    }
    let mut more: BTreeMap<u32, f64> = BTreeMap::new();
    for &quad in quads {
        let volume = opening.open(quad)? / 6.0;
        let region = opening.elements[opening.elements.len() - 1].region;
        *more.entry(mesh.regions[region as usize].body).or_default() += volume;
    }

    // All nodes inside that are at a bad element, and the pyramids' tops
    let mut is_free = vec![true; opening.nodes.len()];
    mesh.facets.iter().flat_map(|facet| facet.corners()).for_each(|&node| is_free[node as usize] = false);
    let mut near: BTreeSet<u32> = (mesh.nodes().len() as u32..opening.nodes.len() as u32).collect();
    let beside: Vec<u32> = near.iter().flat_map(|&top| opening.around(top)).collect();
    near.extend(beside.iter().flat_map(|&element| opening.elements[element as usize].nodes.iter().copied()).filter(|&node| is_free[node as usize]));
    for _ in 0..PASSES {
        for &node in &near {
            let around = opening.around(node);
            let here = opening.nodes[node as usize];
            if opening.worst(&around, node, here).is_some_and(|worst| worst < GOOD) {
                let position = opening.position(node);
                let ways = around.iter().flat_map(|&element| &opening.elements[element as usize].nodes).map(|&other| length(sub(opening.position(other), position)));
                let reach = ways.filter(|&far| far > 0.0).fold(f64::INFINITY, f64::min);
                opening.settle(node, &around, 0.1 * reach);
            }
        }
    }
    Ok(opening.finished(quads, &more))
}

impl Opening<'_> {
    fn finished(&self, quads: &[[u32; 4]], more: &BTreeMap<u32, f64>) -> Mesh {
        let old = self.mesh;
        let mut mesh = Mesh::new(old.frame.clone());
        (mesh.regions, mesh.sections, mesh.materials) = (old.regions.clone(), old.sections.clone(), old.materials.clone());
        self.nodes.iter().for_each(|&node| { mesh.add_node(node); });
        for element in self.elements.iter().filter(|element| element.is_there) {
            let shape = match element.nodes.len() {
                4 => Shape::Tet4,
                5 => Shape::Pyramid5,
                6 => Shape::Wedge6,
                _ => Shape::Hex8,
            };
            mesh.add_element(shape, &element.nodes, element.region);
        }
        let sorted = |mut nodes: [u32; 3]| {
            nodes.sort_unstable();
            nodes
        };
        // The first half of each quadrilateral becomes the whole, and the second one goes.
        let mut halves: BTreeMap<[u32; 3], Option<[u32; 4]>> = BTreeMap::new();
        for &[p, q, r, s] in quads {
            halves.insert(sorted([p, q, r]), Some([p, q, r, s]));
            halves.insert(sorted([p, r, s]), None);
        }
        for facet in &old.facets {
            let known = match *facet.corners() {
                [a, b, c] => halves.get(&sorted([a, b, c])),
                _ => None,
            };
            match known {
                Some(Some(quad)) => mesh.facets.push(Facet::quadrilateral(*quad, facet.face, facet.front, facet.back)),
                Some(None) => {}
                None => mesh.facets.push(*facet),
            }
        }
        (mesh.segments, mesh.corners) = (old.segments.clone(), old.corners.clone());
        mesh.measures = old.measures.clone();
        for measure in &mut mesh.measures {
            if let Entity::Body(body) = measure.entity {
                measure.difference += more.get(&body).unwrap_or(&0.0);
            }
        }
        mesh
    }
}
