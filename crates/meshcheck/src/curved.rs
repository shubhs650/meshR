//! Elements with a node in the middle of each edge. `docs/algorithms/curved-tets.md` has the method.

use std::ops::Range;

use exact::LIMIT;

use crate::at_once::in_parts;
use crate::apart::{Bezier, Measure, Search};
use crate::bricks;
use crate::file::File;
use crate::quality::Extreme;
use crate::refusal::Refusals;
use crate::tree::{Bounds, Tree};

/// The corners of each edge, in the order in which the file has the nodes in their middles
pub(crate) const EDGES: [[usize; 2]; 6] = [[0, 1], [1, 2], [2, 0], [0, 3], [1, 3], [2, 3]];

type Steps = [i64; 3];

fn steps(file: &File, node: u32) -> Steps {
    let node = file.nodes[node as usize];
    [node.x(), node.y(), node.z()]
}

/// Twice the control point of an edge, for its ends and its middle
fn control(a: Steps, b: Steps, middle: Steps) -> Steps {
    [0, 1, 2].map(|k| 4 * middle[k] - a[k] - b[k])
}

/// Whether twice a control point is within half of the grid. Then all of an element is within a quarter of it.
fn is_on_grid(point: Steps) -> bool {
    point.iter().all(|&at| at.abs() <= LIMIT / 2)
}

/// The node in the middle of each edge
pub(crate) struct Middles {
    /// The corners, the lower number first, and the middle, in increasing order
    edges: Vec<[u32; 3]>,
}

impl Middles {
    /// None if nothing has an edge between them
    pub fn find(&self, a: u32, b: u32) -> Option<u32> {
        let place = self.edges.partition_point(|&[low, high, _]| (low, high) < (a.min(b), a.max(b)));
        self.edges.get(place).filter(|edge| edge[..2] == [a.min(b), a.max(b)]).map(|edge| edge[2])
    }

    pub fn of(&self, a: u32, b: u32) -> u32 {
        let place = self.edges.partition_point(|&[low, high, _]| (low, high) < (a.min(b), a.max(b)));
        self.edges[place][2]
    }
}

/// All elements at an edge have the same node in its middle, and it is no corner and in no other edge.
pub(crate) fn check_middles(file: &File) -> Result<Middles, Refusals> {
    let mut found = Refusals::new();
    let mut edges = Vec::with_capacity(6 * file.tets.len());
    for (tet, middles) in file.tets.iter().zip(&file.middles) {
        for ([a, b], &middle) in EDGES.into_iter().zip(middles) {
            edges.push([tet[a].min(tet[b]), tet[a].max(tet[b]), middle]);
        }
    }
    for brick in &file.bricks {
        let corners = brick.corners();
        edges.extend(bricks::edges_of(brick).iter().zip(brick.middles()).map(|(&[a, b], &middle)| [corners[a].min(corners[b]), corners[a].max(corners[b]), middle]));
    }
    for flat in &file.flats {
        let corners = flat.corners();
        for (k, &middle) in flat.middles().iter().enumerate() {
            let (a, b) = (corners[k], corners[(k + 1) % corners.len()]);
            edges.push([a.min(b), a.max(b), middle]);
        }
    }
    for line in &file.lines {
        let [a, b] = line.ends;
        edges.extend(line.middle.map(|middle| [a.min(b), a.max(b), middle]));
    }
    edges.sort_unstable();
    edges.dedup();
    for pair in edges.windows(2) {
        if pair[0][..2] == pair[1][..2] {
            let [a, b, one] = pair[0];
            let detail = || format!("the edge {}-{} has node {} in its middle and also node {}", a, b, one, pair[1][2]);
            found.add("middles-disagree", Some(file.place(one)), detail);
        }
    }
    let mut is_taken = vec![false; file.nodes.len()];
    let of_thin = file.flats.iter().flat_map(|flat| flat.corners()).chain(file.lines.iter().flat_map(|line| &line.ends));
    let of_bricks = file.bricks.iter().flat_map(|brick| brick.corners());
    for &corner in file.tets.iter().flatten().chain(of_bricks).chain(of_thin) {
        is_taken[corner as usize] = true;
    }
    for &[a, b, middle] in &edges {
        if is_taken[middle as usize] {
            let detail = || format!("node {} is in the middle of the edge {}-{}, and also a corner or in another edge", middle, a, b);
            found.add("middle-shared", Some(file.place(middle)), detail);
        }
        is_taken[middle as usize] = true;
    }
    found.finish()?;
    Ok(Middles { edges })
}

fn determinant(a: Steps, b: Steps, c: Steps) -> i128 {
    let minor = |j: usize, k: usize| a[j] as i128 * b[k] as i128 - a[k] as i128 * b[j] as i128;
    minor(1, 2) * c[0] as i128 + minor(2, 0) * c[1] as i128 + minor(0, 1) * c[2] as i128
}

/// The 20 sums that bound the determinant of an element, with the corners that each belongs to, or none if a number is too large
fn sums(corners: [Steps; 4], middles: [Steps; 6]) -> Option<[([usize; 3], i128); 20]> {
    let mut controls = [[[0i64; 3]; 4]; 4];
    for (k, corner) in corners.iter().enumerate() {
        controls[k][k] = corner.map(|at| 2 * at);
    }
    for ([a, b], middle) in EDGES.into_iter().zip(middles) {
        controls[a][b] = control(corners[a], corners[b], middle);
        controls[b][a] = controls[a][b];
    }
    if !controls.iter().flatten().all(|&point| is_on_grid(point)) {
        return None;
    }
    // How F changes along each edge from corner 0, at each corner
    let along = [1, 2, 3].map(|k| [0, 1, 2, 3].map(|j: usize| [0, 1, 2].map(|x: usize| controls[k][j][x] - controls[0][j][x])));
    let mut all = [([0; 3], 0i128); 20];
    let mut place = 0;
    for j in 0..4 {
        for k in j..4 {
            for m in k..4 {
                let mut sum = 0;
                let orders = [[j, k, m], [k, m, j], [m, j, k], [j, m, k], [m, k, j], [k, j, m]];
                for (number, order) in orders.iter().enumerate() {
                    if !orders[..number].contains(order) {
                        sum += determinant(along[0][order[0]], along[1][order[1]], along[2][order[2]]);
                    }
                }
                all[place] = ([j, k, m], sum);
                place += 1;
            }
        }
    }
    Some(all)
}

/// How many different orders three corners have
fn orders([j, k, m]: [usize; 3]) -> i128 {
    if j == m { 1 } else if j == k || k == m { 3 } else { 6 }
}

/// What the elements hold
pub(crate) struct Curved {
    /// 720 times the volume of each element, in cubic steps
    pub volumes: Vec<i128>,
    /// A bound below the smallest determinant in an element, as a part of its mean one
    pub evenness: Extreme,
}

/// The determinant of each element is positive everywhere.
pub(crate) fn check_elements(file: &File) -> Result<Curved, Refusals> {
    let mut found = Refusals::new();
    let mut all = Curved { volumes: Vec::with_capacity(file.tets.len()), evenness: Extreme { value: f64::INFINITY, element: 0 } };
    for (part, more) in in_parts(file.tets.len(), &|numbers| check_part(file, numbers)) {
        found.append(more);
        all.volumes.extend(part.volumes);
        all.evenness = all.evenness.least(part.evenness);
    }
    found.finish()?;
    Ok(all)
}

fn check_part(file: &File, numbers: Range<usize>) -> (Curved, Refusals) {
    let mut found = Refusals::new();
    let mut volumes = Vec::with_capacity(numbers.len());
    let mut evenness = Extreme { value: f64::INFINITY, element: 0 };
    for number in numbers {
        let (tet, middles) = (&file.tets[number], &file.middles[number]);
        let place = || Some(file.middle(tet));
        let Some(sums) = sums(tet.map(|node| steps(file, node)), middles.map(|node| steps(file, node))) else {
            found.add("curve-off-grid", place(), || format!("element {} bends too far out for exact arithmetic", number));
            continue;
        };
        let is_corner = |at: [usize; 3]| at[0] == at[2];
        if let Some(&(at, _)) = sums.iter().find(|&&(at, sum)| is_corner(at) && sum <= 0) {
            found.add("inverted-element", place(), || format!("element {} is flat or turned over at node {}", number, tet[at[0]]));
        } else if sums.iter().any(|&(_, sum)| sum <= 0) {
            let detail = || format!("element {} may be flat or turned over somewhere inside: the bound of its determinant isn't positive", number);
            found.add("element-not-shown-valid", place(), detail);
        }
        // The factor is 6, 2 or 1.
        let volume: i128 = sums.iter().map(|&(at, sum)| 6 / orders(at) * sum).sum();
        let least = sums.iter().map(|&(at, sum)| sum as f64 / orders(at) as f64).fold(f64::INFINITY, f64::min);
        let value = least / (volume as f64 / 120.0);
        if value < evenness.value {
            evenness = Extreme { value, element: number as u32 };
        }
        volumes.push(volume);
    }
    (Curved { volumes, evenness }, found)
}

/// A curved triangle. Equal numbers have to mean equal corners, and if two of them are equal, equal middles between them.
#[derive(Clone, Copy, Debug)]
pub struct CurvedTriangle {
    pub nodes: [u32; 3],
    pub corners: [[i64; 3]; 3],
    /// From each corner to the next
    pub middles: [[i64; 3]; 3],
}

impl CurvedTriangle {
    /// The control points, twice as large, straight and curved
    fn bezier(&self) -> Bezier<2, 6> {
        let ([a, b, c], [ab, bc, ca]) = (self.corners, self.middles);
        let [p, q, r] = self.corners.map(|corner| corner.map(|at| 2 * at));
        let sum = |p: Steps, q: Steps| [0, 1, 2].map(|k| p[k] + q[k]);
        Bezier { points: [[p, q, r, sum(a, b), sum(b, c), sum(c, a)], [p, q, r, control(a, b, ab), control(b, c, bc), control(c, a, ca)]] }
    }
}

/// Whether it is certain that two curved triangles meet only in what they share, and that neither crosses itself. All numbers have
/// to be below 2^36.
pub fn shown_apart(one: &CurvedTriangle, other: &CurvedTriangle) -> bool {
    let mut search = Search::new();
    let (p, q) = (one.bezier(), other.bezier());
    search.is_one_to_one(&p) && search.is_one_to_one(&q) && search.are_apart([&p, &q], [one.nodes, other.nodes])
}

fn facet(file: &File, middles: &Middles, nodes: [u32; 3]) -> Bezier<2, 6> {
    let [a, b, c] = nodes;
    let sides = [middles.of(a, b), middles.of(b, c), middles.of(c, a)];
    CurvedTriangle { nodes, corners: nodes.map(|node| steps(file, node)), middles: sides.map(|node| steps(file, node)) }.bezier()
}

/// The outer facets meet only in the nodes and edges that they share, all the way from straight to curved.
pub(crate) fn check_boundary(file: &File, middles: &Middles) -> Result<(), Refusals> {
    let outside: Vec<[u32; 3]> = file.facets.iter().filter(|facet| facet.is_outside()).map(|facet| facet.nodes).collect();
    let facets: Vec<Bezier<2, 6>> = outside.iter().map(|&nodes| facet(file, middles, nodes)).collect();
    let mut found = Refusals::new();
    let place = |number: usize| Some(file.middle(&outside[number]));
    let mut search = Search::new();
    for (number, facet) in facets.iter().enumerate() {
        if !search.is_one_to_one(facet) {
            let detail = || format!("the facet of nodes {:?} may cross itself", outside[number]);
            found.add_facets("facets-not-shown-apart", place(number), &[outside[number]], detail);
        }
    }
    let boxes: Vec<Bounds> = facets.iter().map(|facet| Bounds::of_steps(facet.points.iter().flatten())).collect();
    Tree::new(&boxes).pairs(|one, other| {
        let (one, other) = (one as usize, other as usize);
        if !search.are_apart([&facets[one], &facets[other]], [outside[one], outside[other]]) {
            let detail = || format!("the facets of nodes {:?} and {:?} may meet where they share nothing", outside[one], outside[other]);
            found.add_facets("facets-not-shown-apart", place(one), &[outside[one], outside[other]], detail);
        }
    });
    found.finish()
}

/// Nodes and weights of Gauss's rule with 8 points on 0 to 1. The nodes are where Legendre's polynomial of degree 8 is 0, by Newton's method, and `x` there has the weight
/// `2 / ((1 - x^2) P'(x)^2)` on -1 to 1.
pub(crate) const GAUSS: [[f64; 2]; 8] = [
    [0.9801449282487682, 0.05061426814518809],
    [0.8983332387068135, 0.11119051722668723],
    [0.7627662049581645, 0.1568533229389437],
    [0.591717321247825, 0.181341891689181],
    [0.4082826787521751, 0.181341891689181],
    [0.2372337950418355, 0.1568533229389437],
    [0.10166676129318658, 0.11119051722668723],
    [0.019855071751231856, 0.05061426814518809],
];

/// The area of each facet, in square steps
pub(crate) fn areas(file: &File, middles: &Middles) -> Vec<f64> {
    // The control points are twice as large.
    let by = Measure::new();
    file.facets.iter().map(|flat| facet(file, middles, flat.nodes).area(&by) / 4.0).collect()
}
