//! Points inside, where tetrahedra are too large or badly shaped.

use exact::Point;
use fault::{Fault, Reason, Subject};
use geom_api::vector::{Vector, add, between, cross, distance, dot, length, scale, sub};
use mesh_core::Frame;
use size_field::Sizes;

use crate::tets::{ACROSS, Found, Tets};

/// More elements than the caller allows
pub const TOO_MANY: Reason = Reason("too-many-elements");
/// A size that isn't a positive number
pub const BAD_SIZE: Reason = Reason("bad-size");

/// A tetrahedron is too large if the radius of its sphere is more than this part of the wanted size. A regular one with
/// edges of the wanted size has 0.61.
const LARGEST_RADIUS: f64 = 0.78;
/// It is badly shaped if its sphere's radius is more than this many times its shortest edge.
const WORST_SHAPE: f64 = 1.6;
/// A new node keeps this part of the wanted size away from others, or this part of the sphere's radius if that is less.
const APART: f64 = 0.7;
/// The same for its height over the skin
const HEIGHT: f64 = 0.4;
/// Tetrahedra wait in this many rows, by how much too large they are. Each row is for a factor of the square root of 2.
const ROWS: usize = 40;
/// Only tetrahedra with a corner this many times as far away as the nearest node make room for a new one.
const REACH: f64 = 6.0;

struct Waiting {
    tet: u32,
    corners: [u32; 4],
}

struct Refinement<'a> {
    frame: Frame,
    sizes: &'a dyn Sizes,
    limit: usize,
    /// The wanted size at each node. This and all other lengths here are in steps of the grid.
    wanted: Vec<f64>,
    places: Vec<Vector>,
    rows: Vec<Vec<Waiting>>,
    /// No row above this one has anything.
    top: usize,
}

/// Adds nodes until each tetrahedron is about as large as wanted, or can't be made smaller without a node too close to
/// others or to the skin. Returns how many were added.
pub(crate) fn refine(frame: &Frame, tets: &mut Tets, sizes: &dyn Sizes, limit: usize) -> Result<usize, Fault> {
    let mut work = Refinement {
        frame: frame.clone(),
        sizes,
        limit,
        wanted: Vec::with_capacity(tets.nodes().len()),
        places: Vec::new(),
        rows: (0..ROWS).map(|_| Vec::new()).collect(),
        top: 0,
    };
    for &node in tets.nodes() {
        work.note_node(node)?;
    }
    let first = tets.nodes().len();
    for tet in tets.all() {
        let corners = tets.corners(tet);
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

    /// Puts the tetrahedron in its row if it should be smaller.
    fn queue(&mut self, tet: u32, corners: [u32; 4], most: f64) {
        let points = corners.map(|node| self.places[node as usize]);
        let radius = length(centre_of(points));
        let wanted = corners.iter().map(|&node| self.wanted[node as usize]).sum::<f64>() * 0.25;
        let excess = self.excess(points, radius, wanted.min(most));
        if excess > 1.0 {
            let row = ((excess.log2() * 2.0) as usize).min(ROWS - 1);
            self.top = self.top.max(row);
            self.rows[row].push(Waiting { tet, corners });
        }
    }

    /// Above 1 if the tetrahedron is too large or badly shaped
    fn excess(&self, points: [Vector; 4], radius: f64, wanted: f64) -> f64 {
        let mut shortest = f64::INFINITY;
        for i in 0..3 {
            for j in i + 1..4 {
                shortest = shortest.min(distance(points[i], points[j]));
            }
        }
        // Flat ones have no sphere, but they are as badly shaped as can be.
        let radius = if radius.is_finite() { radius } else { 1e9 * shortest };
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
    /// centre of its sphere far away, if not outside.
    fn over_smallest(&self, points: [Vector; 4]) -> Vector {
        let mut best = (f64::INFINITY, points[0]);
        for (corner, &face) in ACROSS.iter().enumerate() {
            let [a, b, c] = face.map(|k| points[k]);
            let normal = cross(sub(b, a), sub(c, a));
            let area = length(normal);
            if area < best.0 {
                // A regular tetrahedron on a triangle of this area has this height.
                let height = 0.877 * area.sqrt();
                let towards = if dot(normal, sub(points[corner], a)) < 0.0 { -height } else { height };
                let middle = scale(add(add(a, b), c), 1.0 / 3.0);
                best = (area, add(middle, scale(normal, towards / area)));
            }
        }
        best.1
    }

    /// Adds a node at the centre of the tetrahedron's sphere, or else in another place close to it, if there is room.
    fn add_near(&mut self, tets: &mut Tets, tet: u32, centre: Vector, radius: f64) -> Result<(), Fault> {
        let points = tets.corners(tet).map(|node| self.places[node as usize]);
        let middle = scale(points.iter().fold([0.0; 3], |sum, &point| add(sum, point)), 0.25);
        for place in [centre, between(middle, centre, 0.5), middle, self.over_smallest(points)] {
            let Some(point) = on_grid(place) else { continue };
            let Found::Tet(home) = tets.locate(point, Some(tet), true) else { continue };
            let place = steps(point);
            let apart = self.size_at(point)?.min(radius);
            let nearest = tets
                .corners(home)
                .iter()
                .fold(f64::INFINITY, |least, &node| least.min(distance(self.places[node as usize], place)));
            if nearest < APART * apart {
                continue;
            }
            let node = tets.add_node(point);
            if tets.dig_near(node, home, REACH * nearest) && self.has_room(tets, place, apart) {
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

    fn has_room(&self, tets: &Tets, place: Vector, apart: f64) -> bool {
        for (nodes, is_shut) in tets.border() {
            let [a, b, c] = nodes.map(|node| self.places[node as usize]);
            if [a, b, c].iter().any(|&corner| distance(corner, place) < APART * apart) {
                return false;
            }
            if is_shut {
                let normal = cross(sub(b, a), sub(c, a));
                if dot(normal, sub(place, a)) < HEIGHT * apart * length(normal) {
                    return false;
                }
            }
        }
        true
    }
}
