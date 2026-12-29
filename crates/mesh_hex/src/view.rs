//! One body as seen from outside, and the angles between its faces

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use arena::Id;
use geom_api::vector::{Vector, add, cross, dot, length, scale, sub, unit};
use geom_api::{Body, Edge, EdgeUse, Face, Geometry, Vertex};
use mesh_surface::Side;

use crate::graft::Graft;
use crate::sweep::Pair;
use crate::turn::{CORNER, Missing, Strand, matched, turned};

/// At how many places of an edge its angle is looked at
const PLACES: usize = 9;

/// The cosine between a face that stands upright and one that does nearly
const LEVEL: f64 = 1e-3;

/// The cosine of the angle by which faces of one end may look another way than its flat one: 70 degrees
const LEANING: f64 = 0.34;

/// How many places on each edge of a loop tell on which side of it the face is
const TURNING: usize = 8;

/// How near to the tip of a cone its angle is looked at, as a part of the way to the edge
const NEAR: f64 = 1e-3;

/// The least and the greatest angle of material along an edge, in degrees
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Angles {
    pub least: f64,
    pub most: f64,
}

impl Angles {
    /// By how much the way across the edge is off a straight one, at most
    pub fn turn(&self) -> f64 {
        (180.0 - self.least).max(self.most - 180.0)
    }
}

/// A body's edge with the two faces beside it, each with the direction in which its loop runs as seen from outside
#[derive(Clone, Copy)]
pub struct Beside {
    pub faces: [(Id<Face>, bool); 2],
    pub angles: Angles,
}

pub struct View<'a> {
    pub geometry: &'a dyn Geometry,
    pub body: Id<Body>,
    /// The faces of each shell
    pub shells: Vec<Vec<Id<Face>>>,
    /// Outlines that are left out, with the faces within them
    pub hidden: Vec<Graft>,
    /// By the number of the face: whether its normal points out of the body, if it is one of its faces
    outward: Vec<Option<bool>>,
    /// By the number of the edge
    beside: Vec<Option<Beside>>,
    /// The edges whose points were asked for
    strands: RefCell<BTreeMap<Id<Edge>, Rc<Strand<'a>>>>,
    /// Pairs of loops that were looked for, since many ways to sweep ask for the same ones. By a face with two loops and the first edge of the lower
    /// one,
    turned: RefCell<BTreeMap<(Id<Face>, Id<Edge>), Result<Vec<Pair>, Vec<Missing>>>>,
    /// and by a loop at each end, with how far they are from each other
    matched: RefCell<BTreeMap<[Ring; 2], Option<(f64, Vec<Pair>)>>>,
    /// The angles of a face at the corners of a loop
    corners: RefCell<BTreeMap<Ring, Rc<Vec<Option<f64>>>>>,
}

/// A loop of a face, by its number
pub type Ring = (Id<Face>, usize);

/// How far from a corner the normal is looked at, as a part of the ranges of its edges
const BESIDE: f64 = 0.05;

impl<'a> View<'a> {
    /// None if an edge doesn't have two different faces, or a face is on both sides of the body.
    pub fn new(geometry: &'a dyn Geometry, body: Id<Body>) -> Option<View<'a>> {
        let topology = geometry.topology();
        let mut outward = vec![None; topology.faces.len()];
        let mut shells = Vec::new();
        for &shell in &topology.bodies[body].shells {
            let mut faces = Vec::new();
            for side in &topology.shells[shell].faces {
                if outward[side.face.index()].replace(side.is_outward).is_some() {
                    return None;
                }
                faces.push(side.face);
            }
            shells.push(faces);
        }
        let mut view = View {
            geometry, body, shells, hidden: Vec::new(), outward, beside: vec![None; topology.edges.len()],
            strands: RefCell::default(), turned: RefCell::default(), matched: RefCell::default(), corners: RefCell::default(),
        };
        let mut uses: Vec<Vec<(Id<Face>, bool)>> = vec![Vec::new(); topology.edges.len()];
        for &face in view.shells.iter().flatten() {
            for step in view.steps(face) {
                uses[step.edge.index()].push((face, step.is_forward));
            }
        }
        for edge in topology.edges.ids() {
            view.beside[edge.index()] = match uses[edge.index()][..] {
                [] => None,
                [one, other] if one.0 != other.0 && one.1 != other.1 => {
                    Some(Beside { faces: [one, other], angles: view.angles_at(edge, [one, other])? })
                }
                _ => return None,
            };
        }
        Some(view)
    }

    /// The same body as if some outlines and the faces within them weren't there
    pub fn without(&self, grafts: Vec<Graft>) -> View<'a> {
        let is_inside = |face: Id<Face>| grafts.iter().any(|graft| graft.faces().any(|own| own == face));
        let mut view = View {
            geometry: self.geometry, body: self.body, shells: self.shells.iter().map(|shell| shell.iter().copied().filter(|&face| !is_inside(face)).collect()).collect(),
            hidden: Vec::new(), outward: self.outward.clone(), beside: self.beside.clone(), strands: RefCell::new(self.strands.borrow().clone()),
            turned: RefCell::default(), matched: RefCell::default(), corners: RefCell::default(),
        };
        for face in grafts.iter().flat_map(Graft::faces) {
            view.outward[face.index()] = None;
            self.steps(face).iter().for_each(|step| view.beside[step.edge.index()] = None);
        }
        view.hidden = grafts;
        view
    }

    /// An edge with its points
    pub fn strand(&self, edge: Id<Edge>) -> Rc<Strand<'a>> {
        if let Some(known) = self.strands.borrow().get(&edge) {
            return known.clone();
        }
        let strand = Rc::new(Strand::new(self.geometry, edge));
        self.strands.borrow_mut().insert(edge, strand.clone());
        strand
    }

    /// The pairs between the two loops of a face, or the vertices that these lack
    pub fn turned(&self, face: Id<Face>, low: &Side, high: &Side) -> Result<Vec<Pair>, Vec<Missing>> {
        let key = (face, low[0].0);
        if let Some(known) = self.turned.borrow().get(&key) {
            return known.clone();
        }
        let found = turned(self.geometry, face, low, high, CORNER, &|edge| self.strand(edge));
        self.turned.borrow_mut().insert(key, found.clone());
        found
    }

    /// The pairs between two loops at different ends, with how far these are from each other
    pub fn matched(&self, one: Ring, other: Ring) -> Option<(f64, Vec<Pair>)> {
        if let Some(known) = self.matched.borrow().get(&[one, other]) {
            return known.clone();
        }
        let found = matched(self, one, other);
        self.matched.borrow_mut().insert([one, other], found.clone());
        found
    }

    /// The angle that a face has before each edge of one of its loops, in degrees, with the loop as `ring` gives it. None before an edge that closes without a
    /// vertex, and where an edge has no direction. A surface may have another normal just where it ends and begins again, so whether the loop turns left or
    /// right is decided by the normal a little way inside, between both edges.
    pub fn corners(&self, face: Id<Face>, ring: usize) -> Rc<Vec<Option<f64>>> {
        if let Some(known) = self.corners.borrow().get(&(face, ring)) {
            return known.clone();
        }
        let steps = self.ring(face, ring);
        // Where the loop is at an end of an edge, and which way it goes there
        let end = |step: &EdgeUse, is_start: bool| {
            let range = self.geometry.edge_range(step.edge);
            let on = self.geometry.on_edge(step.edge, if step.is_forward == is_start { range.low } else { range.high });
            Some((on.point, scale(unit(on.first)?, if step.is_forward { 1.0 } else { -1.0 })))
        };
        let angles = (0..steps.len()).map(|k| {
            self.geometry.topology().edges[steps[k].edge].ends?;
            let last = &steps[(k + steps.len() - 1) % steps.len()];
            let ((at, before), (_, after)) = (end(last, false)?, end(&steps[k], true)?);
            let across = cross(before, after);
            let near = |step: &EdgeUse, is_start: bool| {
                let range = self.geometry.edge_range(step.edge);
                let part = if step.is_forward == is_start { BESIDE } else { 1.0 - BESIDE };
                self.geometry.on_edge(step.edge, range.low + part * (range.high - range.low)).point
            };
            let inside = add(near(last, false), sub(near(&steps[k], true), at));
            let turns_left = dot(across, self.normal(face, inside)) > 0.0;
            let turn = length(across).atan2(dot(before, after)).to_degrees();
            Some(if turns_left { 180.0 - turn } else { 180.0 + turn })
        });
        let angles = Rc::new(angles.collect::<Vec<_>>());
        self.corners.borrow_mut().insert((face, ring), angles.clone());
        angles
    }

    pub fn faces(&self) -> impl Iterator<Item = Id<Face>> + '_ {
        self.shells.iter().flatten().copied()
    }

    pub fn is_outward(&self, face: Id<Face>) -> bool {
        self.outward[face.index()] == Some(true)
    }

    /// None if it isn't an edge of the body
    pub fn beside(&self, edge: Id<Edge>) -> Option<&Beside> {
        self.beside[edge.index()].as_ref()
    }

    /// The face on the other side of an edge
    pub fn across(&self, edge: Id<Edge>, from: Id<Face>) -> Option<Id<Face>> {
        let [one, other] = self.beside(edge)?.faces;
        Some(if one.0 == from { other.0 } else { one.0 })
    }

    /// The numbers of the loops of a face, without outlines that are left out
    pub fn rings(&self, face: Id<Face>) -> Vec<usize> {
        let is_hidden = |ring: usize| self.hidden.iter().any(|graft| (graft.host, graft.ring) == (face, ring));
        (0..self.geometry.topology().faces[face].loops.len()).filter(|&ring| !is_hidden(ring)).collect()
    }

    /// The edges of all these loops
    pub fn steps(&self, face: Id<Face>) -> Vec<EdgeUse> {
        self.rings(face).into_iter().flat_map(|ring| self.ring(face, ring)).collect()
    }

    /// A loop of a face with the face on its left, as seen from outside
    pub fn ring(&self, face: Id<Face>, ring: usize) -> Vec<EdgeUse> {
        let mut steps = self.geometry.topology().faces[face].loops[ring].edges.clone();
        if !self.is_outward(face) {
            steps.reverse();
            steps.iter_mut().for_each(|step| step.is_forward = !step.is_forward);
        }
        steps
    }

    /// The way from a point of an edge into a face, along the face and across the edge
    pub fn inward(&self, face: Id<Face>, edge: Id<Edge>, is_forward: bool, t: f64) -> Option<(Vector, Vector)> {
        let on = self.geometry.on_edge(edge, t);
        let along = scale(unit(on.first)?, if is_forward { 1.0 } else { -1.0 });
        let normal = self.normal(face, on.point);
        Some((unit(cross(normal, along))?, normal))
    }

    /// The direction out of the body near a point of a face
    pub fn normal(&self, face: Id<Face>, point: Vector) -> Vector {
        let normal = self.geometry.on_face(face, self.geometry.project_to_face(face, point).uv).normal;
        if self.is_outward(face) { normal } else { scale(normal, -1.0) }
    }

    fn angles_at(&self, edge: Id<Edge>, faces: [(Id<Face>, bool); 2]) -> Option<Angles> {
        let range = self.geometry.edge_range(edge);
        let mut angles = Angles { least: 360.0, most: 0.0 };
        for place in 0..PLACES {
            let t = range.low + (range.high - range.low) * (place as f64 + 0.5) / PLACES as f64;
            let [(one, normal), (other, _)] = [self.inward(faces[0].0, edge, faces[0].1, t)?, self.inward(faces[1].0, edge, faces[1].1, t)?];
            // The material begins at the first face and is below it.
            let angle = (-dot(other, normal)).atan2(dot(other, one)).to_degrees();
            // Two faces that nearly touch have either nothing or everything between them. Both are far from smooth.
            let angle = if angle < 0.0 { angle + 360.0 } else { angle };
            angles = Angles { least: angles.least.min(angle), most: angles.most.max(angle) };
        }
        Some(angles)
    }

    /// The groups of faces that meet at edges where the way across turns by less than some degrees
    pub fn smooth_groups(&self, turn: f64) -> Vec<Vec<Id<Face>>> {
        let mut group = vec![usize::MAX; self.outward.len()];
        let mut groups: Vec<Vec<Id<Face>>> = Vec::new();
        for start in self.faces() {
            if group[start.index()] != usize::MAX {
                continue;
            }
            let mut own = vec![start];
            group[start.index()] = groups.len();
            let mut next = 0;
            while next < own.len() {
                let face = own[next];
                next += 1;
                for step in self.steps(face) {
                    let (Some(beside), Some(other)) = (self.beside(step.edge), self.across(step.edge, face)) else { continue };
                    if beside.angles.turn() < turn && group[other.index()] == usize::MAX {
                        group[other.index()] = groups.len();
                        own.push(other);
                    }
                }
            }
            own.sort_unstable();
            groups.push(own);
        }
        groups
    }

    /// Places on the edges of a face
    fn around(&self, face: Id<Face>) -> Vec<Vector> {
        self.steps(face).into_iter().flat_map(|step| {
            let range = self.geometry.edge_range(step.edge);
            (0..PLACES).map(move |place| self.geometry.on_edge(step.edge, range.low + (range.high - range.low) * (place as f64 + 0.5) / PLACES as f64).point)
        }).collect()
    }

    /// The angle across the tip of a cone on a face where it is the narrowest, in degrees, if the face has one
    pub fn across_tip(&self, face: Id<Face>) -> Option<f64> {
        let topology = self.geometry.topology();
        let tip = topology.vertices[*topology.faces[face].points.first()?].point;
        let ways: Vec<Vector> = self.around(face).into_iter().filter_map(|place| {
            let near = add(tip, scale(sub(place, tip), NEAR));
            unit(sub(self.geometry.on_face(face, self.geometry.project_to_face(face, near).uv).point, tip))
        }).collect();
        let axis = unit(ways.iter().fold([0.0; 3], |sum, &way| add(sum, way)))?;
        let most = ways.iter().map(|&way| dot(way, axis)).fold(-1.0, f64::max);
        Some(2.0 * most.clamp(-1.0, 1.0).acos().to_degrees())
    }

    /// The faces, less the edges and more the vertices of some faces that hang together, each one without its holes: 1 for a disk, 0 for a ring, and -1 for what is left of a ring's
    /// whole surface with a hole in it. Two ends that are alike have the same number.
    pub fn characteristic(&self, faces: &[Id<Face>]) -> i64 {
        let topology = self.geometry.topology();
        let edges: BTreeSet<Id<Edge>> = faces.iter().flat_map(|&face| self.steps(face)).map(|step| step.edge).filter(|&edge| topology.edges[edge].ends.is_some()).collect();
        let vertices: BTreeSet<Id<Vertex>> = edges.iter().flat_map(|&edge| topology.edges[edge].ends).flatten().collect();
        let own: i64 = faces.iter().map(|&face| if self.goes_around_twice(face) { 0 } else { 2 } - self.rings(face).len() as i64).sum();
        own - edges.len() as i64 + vertices.len() as i64
    }

    /// Whether a face goes all around its surface both ways, like that of a ring with nothing but holes in it. No loop is around such a face from outside.
    fn goes_around_twice(&self, face: Id<Face>) -> bool {
        let ranges = self.geometry.face_range(face);
        let [Some(wide), Some(high)] = ranges.map(|range| range.period) else { return false };
        let loops = &self.geometry.topology().faces[face].loops;
        let mut known: BTreeSet<Id<Edge>> = BTreeSet::new();
        if !loops.iter().flat_map(|ring| &ring.edges).all(|step| known.insert(step.edge)) {
            // An edge with the face on both of its sides opens it.
            return false;
        }
        loops.iter().all(|ring| {
            let mut places: Vec<[f64; 2]> = Vec::new();
            for step in &ring.edges {
                let range = self.geometry.edge_range(step.edge);
                for k in 0..TURNING {
                    let part = if step.is_forward { k as f64 } else { (TURNING - k) as f64 } / TURNING as f64;
                    let uv = self.geometry.project_to_face(face, self.geometry.on_edge(step.edge, range.low + part * (range.high - range.low)).point).uv;
                    let last = places.last().copied().unwrap_or(uv);
                    places.push([(0, wide), (1, high)].map(|(k, period)| uv[k] - ((uv[k] - last[k]) / period).round() * period));
                }
            }
            let (first, last) = (places[0], places[places.len() - 1]);
            let is_closed = [(0, wide), (1, high)].iter().all(|&(k, period)| (last[k] - first[k]).abs() < 0.5 * period);
            let area: f64 = (0..places.len()).map(|k| (places[k], places[(k + 1) % places.len()])).map(|(a, b)| (a[0] - first[0]) * (b[1] - first[1]) - (b[0] - first[0]) * (a[1] - first[1])).sum();
            is_closed && area < 0.0
        })
    }

    /// The normals at the edges of a face and across the middle of it. On a free surface each one takes a search.
    fn normals(&self, face: Id<Face>) -> impl Iterator<Item = Vector> + '_ {
        let points = self.around(face);
        let across: Vec<Vector> = (0..points.len() / 2).map(|k| scale(add(points[k], points[k + points.len() / 2]), 0.5)).collect();
        points.into_iter().chain(across).map(move |point| self.normal(face, point))
    }

    /// The faces that a face goes on to smoothly
    fn going_on(&self, face: Id<Face>) -> Vec<Id<Face>> {
        let steps = self.steps(face).into_iter();
        steps.filter(|step| self.beside(step.edge).is_some_and(|beside| beside.angles.turn() <= 1.0)).filter_map(|step| self.across(step.edge, face)).collect()
    }

    /// Each flat face with the faces around it that look nearly the same way, whatever the edges between them are, as one with a chamfer around it. If there is such a group, flat faces
    /// without others around them come too, since one of them may be the other end.
    pub fn leaning_groups(&self) -> Vec<Vec<Id<Face>>> {
        // Two faces that look the way of the flat one, or nearly, can't have more than this between them. Most faces are out by that, and this is known.
        let most = LEANING.acos().to_degrees() + 1.0;
        let beside = |face: Id<Face>, most: f64| -> Vec<Id<Face>> {
            let steps = self.steps(face).into_iter().filter(|step| self.beside(step.edge).is_some_and(|beside| beside.angles.turn() < most));
            steps.filter_map(|step| self.across(step.edge, face)).collect()
        };
        let way = |start: Id<Face>| {
            let step = self.geometry.topology().faces[start].loops.first().and_then(|ring| ring.edges.first())?;
            let way = self.normal(start, self.geometry.on_edge(step.edge, self.geometry.edge_range(step.edge).low).point);
            self.normals(start).all(|normal| dot(normal, way) >= 1.0 - LEVEL).then_some(way)
        };
        let mut groups: Vec<Vec<Id<Face>>> = Vec::new();
        // Many flat faces may have the same ones around them.
        let mut known: BTreeMap<Id<Face>, Vec<Vector>> = BTreeMap::new();
        for start in self.faces() {
            let first = beside(start, most);
            let Some(way) = Some(start).filter(|_| !first.is_empty()).and_then(way) else {
                groups.push(vec![start]);
                continue;
            };
            let mut own = vec![start];
            let mut next = 0;
            while next < own.len() {
                let face = own[next];
                for other in if next == 0 { first.clone() } else { beside(face, 2.0 * most) } {
                    if own.contains(&other) {
                        continue;
                    }
                    let normals = known.entry(other).or_insert_with(|| self.normals(other).collect());
                    if normals.iter().all(|&normal| dot(normal, way) > LEANING) {
                        own.push(other);
                    }
                }
                next += 1;
            }
            own.sort_unstable();
            if !groups.contains(&own) {
                groups.push(own);
            }
        }
        if groups.iter().all(|own| own.len() == 1) {
            return Vec::new();
        }
        groups.retain(|own| own.len() > 1 || way(own[0]).is_some());
        groups
    }

    /// Each flat face with the faces around it that go on smoothly and look the same way, down to those that stand upright
    pub fn facing_groups(&self) -> Vec<Vec<Id<Face>>> {
        let mut groups: Vec<Vec<Id<Face>>> = Vec::new();
        // Many flat faces may have the same ones around them.
        let mut known: BTreeMap<Id<Face>, Vec<Vector>> = BTreeMap::new();
        for start in self.faces() {
            if self.going_on(start).is_empty() {
                continue;
            }
            let Some(step) = self.geometry.topology().faces[start].loops.first().and_then(|ring| ring.edges.first()) else { continue };
            let way = self.normal(start, self.geometry.on_edge(step.edge, self.geometry.edge_range(step.edge).low).point);
            if self.normals(start).any(|normal| dot(normal, way) < 1.0 - LEVEL) {
                continue;
            }
            let mut own = vec![start];
            let mut next = 0;
            while next < own.len() {
                let face = own[next];
                next += 1;
                for other in self.going_on(face) {
                    if own.contains(&other) {
                        continue;
                    }
                    let normals = known.entry(other).or_insert_with(|| self.normals(other).collect());
                    if normals.iter().all(|&normal| dot(normal, way) > -LEVEL) && normals.iter().any(|&normal| dot(normal, way) > LEVEL) {
                        own.push(other);
                    }
                }
            }
            own.sort_unstable();
            if own.len() > 1 && !groups.contains(&own) {
                groups.push(own);
            }
        }
        groups
    }
}
