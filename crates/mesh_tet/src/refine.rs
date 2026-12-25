//! Points inside, where tetrahedra are too large or badly shaped.

use exact::Point;
use fault::{Fault, Reason, Subject, TOO_MANY};
use geom_api::vector::{Vector, add, between, cross, distance, dot, length, scale, sub, unit};
use mesh_core::Frame;
use size_field::Sizes;

use crate::tets::{ACROSS, EDGES, Found, Tets};

/// A size that isn't a positive number
pub const BAD_SIZE: Reason = Reason("bad-size");

/// A tetrahedron is too large if the radius of its sphere is more than this part of the wanted size. A regular one with
/// edges of the wanted size has 0.61.
const LARGEST_RADIUS: f64 = 0.78;
/// It is badly shaped if its sphere's radius is more than this many times its shortest edge.
const WORST_SHAPE: f64 = 1.6;
/// A new node keeps this part of the wanted size away from others, or this part of the sphere's radius if that is less.
const APART: f64 = 0.7;
/// The same for nodes that recovery added
const CLOSE: f64 = 0.2;
/// The same for its height over the skin
const HEIGHT: f64 = 0.4;
/// Nodes go closer to the skin than the size asks for only where its edges have at least this part of the wanted size.
/// Where it is much finer, in thin places above all, that would only make more flat elements.
const FINE: f64 = 0.4;
/// Where the skin isn't that fine, two nodes inside keep 0.7 of this part of the wanted size apart, even in a small and badly shaped element.
const LEAST: f64 = 0.65;
/// A triangle on a wall is thin if it is lower than this part of its longest side.
const THIN: f64 = 0.3;
/// Over a thin one, as at the tip of a needle, a node keeps this part of its longest side away, since elements with a closer one would be flat.
const LOW: f64 = 0.2;
/// Tetrahedra wait in this many rows, by how much too large they are. Each row is for a factor of the square root of 2.
const ROWS: usize = 40;

struct Waiting {
    tet: u32,
    corners: [u32; 4],
}

struct Refinement<'a> {
    frame: Frame,
    sizes: &'a dyn Sizes,
    limit: usize,
    /// The nodes below this one are on the skin.
    on_skin: u32,
    /// The nodes from there on were added here.
    first: u32,
    /// The wanted size at each node. This and all other lengths here are in steps of the grid.
    wanted: Vec<f64>,
    places: Vec<Vector>,
    /// Whether the skin is fine at each of its nodes
    is_fine: Vec<bool>,
    rows: Vec<Vec<Waiting>>,
    /// No row above this one has anything.
    top: usize,
}

/// Adds nodes until each tetrahedron is about as large as wanted, or can't be made smaller without a node too close to
/// others or to the skin. Returns how many were added.
pub(crate) fn refine(frame: &Frame, tets: &mut Tets, on_skin: u32, sizes: &dyn Sizes, limit: usize) -> Result<usize, Fault> {
    let mut work = Refinement {
        frame: frame.clone(),
        sizes,
        limit,
        on_skin,
        first: tets.nodes().len() as u32,
        wanted: Vec::with_capacity(tets.nodes().len()),
        places: Vec::new(),
        is_fine: vec![false; on_skin as usize],
        rows: (0..ROWS).map(|_| Vec::new()).collect(),
        top: 0,
    };
    for &node in tets.nodes() {
        work.note_node(node)?;
    }
    let first = tets.nodes().len();
    for tet in tets.all() {
        let corners = tets.corners(tet);
        work.note_skin(tets, tet);
        // Something small may be in the middle of a large one, where no node knows of it yet.
        let middle = scale(corners.iter().fold([0.0; 3], |sum, &node| add(sum, work.places[node as usize])), 0.25);
        let wanted = work.size_at(on_grid(middle).expect("the middle is on the grid"))?;
        work.queue(tet, corners, wanted);
    }
    while let Some((tet, centre, radius)) = work.next(tets) {
        work.add_near(tets, tet, centre, radius)?;
    }
    Ok(tets.nodes().len() - first)
}

fn steps(point: Point) -> Vector {
    [point.x() as f64, point.y() as f64, point.z() as f64]
}

fn on_grid(place: Vector) -> Option<Point> {
    let [x, y, z] = place.map(|step| step.round());
    // The conversion turns what isn't a number into 0, and all that is too large into something off the grid.
    if x.is_finite() && y.is_finite() && z.is_finite() { Point::new(x as i64, y as i64, z as i64) } else { None }
}

/// The centre of the sphere through the four points, seen from the first one
fn centre_of([a, b, c, d]: [Vector; 4]) -> Vector {
    let (u, v, w) = (sub(b, a), sub(c, a), sub(d, a));
    let (vw, wu, uv) = (cross(v, w), cross(w, u), cross(u, v));
    let sum = add(add(scale(vw, dot(u, u)), scale(wu, dot(v, v))), scale(uv, dot(w, w)));
    scale(sum, 0.5 / dot(u, vw))
}

impl Refinement<'_> {
    fn size_at(&self, point: Point) -> Result<f64, Fault> {
        let place = self.frame.position(point);
        let wanted = self.sizes.at(place);
        if wanted > 0.0 && wanted.is_finite() {
            return Ok(wanted / self.frame.step());
        }
        Err(Fault::new(BAD_SIZE, Subject::Request, format!("the wanted size here is {}", wanted)).at(place))
    }

    fn note_node(&mut self, point: Point) -> Result<(), Fault> {
        self.wanted.push(self.size_at(point)?);
        self.places.push(steps(point));
        Ok(())
    }

    /// Notes where the skin's edges on this tetrahedron are much shorter than wanted.
    fn note_skin(&mut self, tets: &Tets, tet: u32) {
        for corner in (0..4).filter(|&corner| tets.is_shut(tet, corner)) {
            let nodes = tets.face(tet, corner);
            for k in 0..3 {
                let ends = [nodes[k], nodes[(k + 1) % 3]].map(|node| node as usize);
                let long = distance(self.places[ends[0]], self.places[ends[1]]);
                for end in ends.into_iter().filter(|&end| long < FINE * self.wanted[end]) {
                    self.is_fine[end] = true;
                }
            }
        }
    }

    /// Puts the tetrahedron in its row if it should be smaller.
    fn queue(&mut self, tet: u32, corners: [u32; 4], most: f64) {
        let points = corners.map(|node| self.places[node as usize]);
        let radius = length(centre_of(points));
        let wanted = corners.iter().map(|&node| self.wanted[node as usize]).sum::<f64>() * 0.25;
        let excess = self.excess(corners, points, radius, wanted.min(most));
        if excess > 1.0 {
            let row = ((excess.log2() * 2.0) as usize).min(ROWS - 1);
            self.top = self.top.max(row);
            self.rows[row].push(Waiting { tet, corners });
        }
    }

    /// Above 1 if the tetrahedron is too large or badly shaped
    fn excess(&self, corners: [u32; 4], points: [Vector; 4], radius: f64, wanted: f64) -> f64 {
        let mut shortest = f64::INFINITY;
        for i in 0..3 {
            for j in i + 1..4 {
                // Recovery's nodes may be close to others. That is no reason for more of them.
                if !self.is_added(corners[i]) && !self.is_added(corners[j]) {
                    shortest = shortest.min(distance(points[i], points[j]));
                }
            }
        }
        // Flat ones have no sphere, but they are as badly shaped as can be.
        let radius = if radius.is_finite() { radius } else { 1e9 * wanted };
        (radius / (LARGEST_RADIUS * wanted)).max(radius / (WORST_SHAPE * shortest))
    }

    /// The next one that is still there, with the centre and radius of its sphere
    fn next(&mut self, tets: &Tets) -> Option<(u32, Vector, f64)> {
        loop {
            let Some(Waiting { tet, corners }) = self.rows[self.top].pop() else {
                if self.top == 0 {
                    return None;
                }
                self.top -= 1;
                continue;
            };
            if tets.corners(tet) == corners {
                let points = corners.map(|node| self.places[node as usize]);
                let centre = centre_of(points);
                return Some((tet, add(points[0], centre), length(centre)));
            }
        }
    }

    /// A place at the right height over the middle of the tetrahedron's smallest face. A flat one next to the skin has the
    /// centre of its sphere far away, if not outside. If the face is on the skin, also returns its shortest edge, as the
    /// skin may be finer than the wanted size.
    fn over_smallest(&self, tets: &Tets, tet: u32, points: [Vector; 4]) -> (Vector, f64) {
        let mut best = (f64::INFINITY, points[0], f64::INFINITY);
        for (corner, &face) in ACROSS.iter().enumerate() {
            let [a, b, c] = face.map(|k| points[k]);
            let normal = cross(sub(b, a), sub(c, a));
            let area = length(normal);
            if area < best.0 {
                // A regular tetrahedron on a triangle of this area has this height.
                let height = 0.877 * area.sqrt();
                let towards = if dot(normal, sub(points[corner], a)) < 0.0 { -height } else { height };
                let middle = scale(add(add(a, b), c), 1.0 / 3.0);
                let shortest = distance(a, b).min(distance(b, c)).min(distance(c, a));
                let edge = if tets.is_shut(tet, corner) { shortest } else { f64::INFINITY };
                best = (area, add(middle, scale(normal, towards / area)), edge);
            }
        }
        (best.1, best.2)
    }

    /// A place over the middle of the tetrahedron's shortest edge, if both of its ends are on the skin, and the edge's length.
    /// A long one that hardly rises from the skin has nothing better.
    fn over_edge(&self, tets: &mut Tets, tet: u32) -> Option<(Vector, f64)> {
        let corners = tets.corners(tet);
        let mut best = (f64::INFINITY, corners[0], corners[0]);
        for [i, j, _, _] in EDGES {
            let (a, b) = (corners[i], corners[j]);
            if a < self.on_skin && b < self.on_skin {
                let apart = distance(self.places[a as usize], self.places[b as usize]);
                if apart < best.0 {
                    best = (apart, a, b);
                }
            }
        }
        let (edge, a, b) = best;
        let mut star = Vec::new();
        let mut up = [0.0; 3];
        for node in [a, b] {
            tets.around_node(node, &mut star);
            for &tet in &star {
                for corner in (0..4).filter(|&corner| tets.is_shut(tet, corner)) {
                    let [p, q, r] = tets.face(tet, corner).map(|node| self.places[node as usize]);
                    up = add(up, cross(sub(q, p), sub(r, p)));
                }
            }
        }
        let middle = between(self.places[a as usize], self.places[b as usize], 0.5);
        // The height of a regular tetrahedron
        unit(up).map(|up| (add(middle, scale(up, 0.816 * edge)), edge))
    }

    /// Adds a node at the centre of the tetrahedron's sphere, or else in another place close to it, if there is room.
    fn add_near(&mut self, tets: &mut Tets, tet: u32, centre: Vector, radius: f64) -> Result<(), Fault> {
        let points = tets.corners(tet).map(|node| self.places[node as usize]);
        let middle = scale(points.iter().fold([0.0; 3], |sum, &point| add(sum, point)), 0.25);
        let anywhere = |place| (place, f64::INFINITY);
        let places = [anywhere(centre), anywhere(between(middle, centre, 0.5)), anywhere(middle)];
        for number in 0..5 {
            let (place, most) = match number {
                0..3 => places[number],
                3 => self.over_smallest(tets, tet, points),
                _ => match self.over_edge(tets, tet) {
                    Some(over) => over,
                    None => return Ok(()),
                },
            };
            let Some(point) = on_grid(place) else { continue };
            let Found::Tet(home) = tets.locate(point, Some(tet), true) else { continue };
            let place = steps(point);
            // A fine skin is a reason to go closer to it, but not to put the inner nodes closer to each other.
            let wanted = self.size_at(point)?;
            let inside = wanted.min(radius);
            let is_fine = most < FINE * wanted;
            if is_fine && number == 4 {
                continue;
            }
            let corners = tets.corners(home);
            let is_even = corners.iter().all(|&node| node >= self.on_skin || !self.is_fine[node as usize]);
            let apart = [if is_fine { inside } else { inside.min(most) }, if is_even { inside.max(LEAST * wanted) } else { inside }];
            if self.is_close(&corners, place, apart) {
                continue;
            }
            let node = tets.add_node(point);
            if tets.dig(node, home) && self.has_room(tets, place, apart) {
                tets.fill(node);
                self.note_node(point)?;
                if tets.count() > self.limit {
                    let detail = format!("the wanted sizes need more than {} elements", self.limit);
                    return Err(Fault::new(TOO_MANY, Subject::Request, detail).at(self.frame.position(point)));
                }
                for &tet in tets.filled() {
                    if !tets.is_empty_slot(tet) {
                        self.queue(tet, tets.corners(tet), f64::INFINITY);
                    }
                }
                return Ok(());
            }
            tets.drop_last_node();
        }
        Ok(())
    }

    /// Whether recovery added the node
    fn is_added(&self, node: u32) -> bool {
        self.on_skin <= node && node < self.first
    }

    /// Whether a node is too close. Those that recovery added may be in bad places, and must not keep good ones empty.
    /// `apart` is for nodes on the skin and for those inside.
    fn is_close(&self, nodes: &[u32], place: Vector, apart: [f64; 2]) -> bool {
        nodes.iter().any(|&node| {
            let least = match node {
                node if node < self.on_skin => APART * apart[0],
                node if node < self.first => CLOSE * apart[0],
                _ => APART * apart[1],
            };
            distance(self.places[node as usize], place) < least
        })
    }

    fn has_room(&self, tets: &Tets, place: Vector, apart: [f64; 2]) -> bool {
        for (nodes, is_shut) in tets.border() {
            if self.is_close(&nodes, place, apart) {
                return false;
            }
            let [a, b, c] = nodes.map(|node| self.places[node as usize]);
            if is_shut {
                let normal = cross(sub(b, a), sub(c, a));
                let long = distance(a, b).max(distance(b, c)).max(distance(c, a));
                let is_thin = length(normal) < THIN * long * long;
                let least = (HEIGHT * apart[0]).max(if is_thin { LOW * long } else { 0.0 });
                if dot(normal, sub(place, a)) < least * length(normal) {
                    return false;
                }
            }
        }
        true
    }
}
