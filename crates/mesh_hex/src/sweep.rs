//! Finds a way in which a body can be swept. `docs/algorithms/sweep.md` has the rules.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use arena::Id;
use fault::{Fault, NOT_SUPPORTED, Reason, Subject};
use geom_api::vector::{add, cross, dot, length, scale, sub};
use geom_api::{Body, Edge, EdgeUse, Face, Geometry, Vertex, place_of};
use mesh_surface::{Outline, Side};

use crate::graft::{self, Graft};
use crate::opposite::{Line, lines};
use crate::rough::strain_of_walls;
use crate::strain::{SLANT, narrow_inside, slant_inside, strain};
use crate::turn::{Missing, Turn, beside};
use crate::view::{Angles, Ring, View};
use crate::wall::{Quarters, Wall, walls};

/// A body isn't a stack of equal layers in any direction.
pub const NOT_SWEPT: Reason = Reason("not-sweepable");

/// What counts as smooth, in degrees off a straight way. With the first one, each face may be an end of its own.
const SMOOTH: [f64; 4] = [0.0, 25.0, 50.0, 75.0];

/// The angles that an element can have between a band and an end
const LEAST: f64 = 20.0;
const MOST: f64 = 200.0;
/// The least angle across the tip of a cone that an end has. With 40 degrees, elements in fine meshes turn over there.
const TIP: f64 = 45.0;
/// Beyond this one, there is a layer around the body, and the elements in it and under it share the angle.
const FLAT: f64 = 160.0;

/// How far a side may turn on its way, in degrees. The layers above and below share the angle.
pub(crate) const BENT: f64 = 70.0;

/// Beyond this, an edge is an inner corner.
const INNER: f64 = 205.0;

/// An edge and the one across from it. A place at a part of the first one's length is across from the turned part of the other one's.
#[derive(Clone, Copy, Debug)]
pub struct Pair {
    pub edges: [Id<Edge>; 2],
    pub turn: Turn,
}

/// A face that leads from one layer to another
#[derive(Clone, Debug)]
pub struct Band {
    pub face: Id<Face>,
    /// The side nearer to the source is the first one.
    pub outline: Outline,
}

/// Bands beside each other all around the source or a hole in it, one list for each step on the way to the target
#[derive(Clone, Debug, Default)]
pub struct Rim {
    pub steps: Vec<Vec<Band>>,
}

/// A way to sweep a body
#[derive(Clone, Debug)]
pub struct Sweep {
    pub body: Id<Body>,
    /// Faces of the source with those of the target
    pub caps: Vec<[Id<Face>; 2]>,
    /// All edges of the source with those of the target
    pub pairs: Vec<Pair>,
    /// Edges across from each other on bands
    pub rungs: Vec<Pair>,
    /// None if source and target are closed, or if there are walls
    pub rims: Vec<Rim>,
    /// All sides, if their steps aren't the same all around. The pairs may lack edges at these then.
    pub walls: Vec<Wall>,
    /// How badly its elements will be shaped: up to 1 is good enough
    pub strain: f64,
    /// Whether a layer goes around it, since elements would get two sides on a smooth surface
    pub is_wrapped: bool,
    /// Outlines within its sides
    pub grafts: Vec<Graft>,
}

impl Sweep {
    /// The faces between the source and the target
    pub fn bands(&self) -> impl Iterator<Item = &Band> {
        self.rims.iter().flat_map(|rim| rim.steps.iter().flatten()).chain(self.walls.iter().flat_map(|wall| &wall.bands))
    }

    /// Whether nothing is between source and target but the wall that has them on its two sides
    pub fn is_closed(&self) -> bool {
        self.rims.is_empty() && self.walls.is_empty()
    }
}

/// Which sides a sweep may have
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Steps {
    /// Only those whose steps are the same all around
    Even,
    /// Any that are a net of rows and columns. Even ones come first.
    Any,
}

/// Source and target
type Ends = [Rc<Vec<Id<Face>>>; 2];

/// How far one attempt came, and why it ended there
struct Stuck {
    /// How many faces had found their place
    done: usize,
    fault: Fault,
    /// The vertices without which it could have gone on
    missing: Vec<Missing>,
}

/// How good a way is: first whether its elements will be shaped well enough and its source can be mapped, then how even the numbers of steps around it
/// are, how close to right angles its corners are, and how large the source is
struct Worth {
    strain: f64,
    is_wrapped: bool,
    is_mapped: bool,
    uneven: usize,
    /// In degrees off a right angle, at most
    slant: f64,
    area: f64,
}

impl Worth {
    fn is_above(&self, other: &Worth) -> bool {
        let [own, others] = [self.strain, other.strain].map(|strain| strain.max(1.0));
        if own != others {
            return own < others;
        }
        if self.is_wrapped != other.is_wrapped {
            return other.is_wrapped;
        }
        if self.is_mapped != other.is_mapped {
            return self.is_mapped;
        }
        if self.uneven != other.uneven {
            return self.uneven < other.uneven;
        }
        // Differences of rounding don't count.
        if (self.slant - other.slant).abs() > 1.0 {
            return self.slant < other.slant;
        }
        self.area > other.area * (1.0 + 1e-9)
    }
}

/// The best way to sweep a body into elements of about some size
pub fn sweep(geometry: &dyn Geometry, body: Id<Body>, size: f64, steps: Steps) -> Result<Sweep, Fault> {
    let name = &geometry.topology().bodies[body].name;
    let Some(view) = View::new(geometry, body) else {
        let detail = format!("{} has an edge that isn't between two different faces, and can't be swept", name);
        return Err(Fault::new(NOT_SUPPORTED, Subject::Body(body.number()), detail));
    };
    if let Some(fault) = blocked(&view) {
        return Err(fault);
    }
    let ends = ends(&view, true);
    let (mut best, furthest) = with_rings(&view, &ends, size);
    if best.is_none() && steps == Steps::Any {
        best = with_walls(&view, &ends, size);
    }
    if best.is_none() && steps == Steps::Any {
        best = with_grafts(&view, &ends, size);
    }
    if let Some((_, sweep)) = best {
        return Ok(sweep);
    }
    Err(refusal(&view, furthest))
}

/// The better one of two ways
fn better(one: Option<(Worth, Sweep)>, other: Option<(Worth, Sweep)>) -> Option<(Worth, Sweep)> {
    match (one, other) {
        (Some(one), Some(other)) => Some(if other.0.is_above(&one.0) { other } else { one }),
        (one, other) => one.or(other),
    }
}

/// The best way between some ends whose sides have the same steps all around, and how far the best attempt came that failed
fn with_rings(view: &View, ends: &[Ends], size: f64) -> (Option<(Worth, Sweep)>, Option<Stuck>) {
    let mut best: Option<(Worth, Sweep)> = None;
    let mut furthest: Option<Stuck> = None;
    for [source, target] in ends {
        match Attempt::new(view, source, target).run() {
            Ok(sweep) => match judged(view, sweep, [source, target], size) {
                Ok(found) => best = better(best, Some(found)),
                Err(stuck) => furthest = Some(stuck),
            },
            Err(stuck) => {
                if furthest.as_ref().is_none_or(|last| stuck.done > last.done) {
                    furthest = Some(stuck);
                }
            }
        }
    }
    (best, furthest)
}

/// The same with sides that may have any steps
fn with_walls(view: &View, ends: &[Ends], size: f64) -> Option<(Worth, Sweep)> {
    let mut best: Option<(Worth, Sweep)> = None;
    let quarters = Quarters::new(view);
    for [source, target] in ends {
        let Some(walls) = walls(view, &quarters, source, target) else { continue };
        // Vertices that are only nearly across from each other may ask for numbers that don't fit all around, or for layers that lean.
        for is_paired in [true, false] {
            let found = Attempt::new(view, source, target).run_with_walls(walls.clone(), is_paired);
            let Some(found) = found.and_then(|sweep| judged(view, sweep, [source, target], size).ok()) else { continue };
            let is_good = found.0.strain <= 1.0;
            best = better(best, Some(found));
            if is_good {
                break;
            }
        }
    }
    best
}

/// The same with outlines within its sides, which are left out
fn with_grafts(view: &View, ends: &[Ends], size: f64) -> Option<(Worth, Sweep)> {
    let grafts = graft::find(view).0;
    // An outline within an end isn't within a side. Most ends have none, and then all are left out.
    let mut by_hidden: BTreeMap<Vec<usize>, Vec<Ends>> = BTreeMap::new();
    for [source, target] in ends {
        let is_end = |face: Id<Face>| source.contains(&face) || target.contains(&face);
        let mut hidden: Vec<usize> = (0..grafts.len()).filter(|&k| !is_end(grafts[k].host) && !grafts[k].faces().any(is_end)).collect();
        // An outline within another one comes with that.
        let within: BTreeSet<Id<Face>> = hidden.iter().flat_map(|&k| grafts[k].faces()).collect();
        hidden.retain(|&k| !within.contains(&grafts[k].host));
        if !hidden.is_empty() {
            by_hidden.entry(hidden).or_default().push([source.clone(), target.clone()]);
        }
    }
    let mut best: Option<(Worth, Sweep)> = None;
    for (hidden, ends) in by_hidden {
        let plain = view.without(hidden.into_iter().map(|k| grafts[k].clone()).collect());
        let found = with_rings(&plain, &ends, size).0.or_else(|| with_walls(&plain, &ends, size));
        best = better(best, found);
    }
    best
}

/// An element at a corner of a side has the angle of that corner. With more than this it is flat, or nearly so.
const STRAIGHT: f64 = 175.0;

/// Up to so many degrees is one side of an element off the edge that it follows.
const BEND: f64 = 30.0;

/// The widest corner between two sides of a face that leads from one layer to another, in degrees, and where it is. An element of this size has its sides across
/// the arcs there, so that they still turn where the arcs themselves go on smoothly.
fn widest(view: &View, band: &Band, size: f64) -> Option<(Id<Vertex>, f64)> {
    let Outline::Corners(sides) = &band.outline else { return None };
    let number = view.rings(band.face)[0];
    let ring = view.ring(band.face, number);
    let side = |step: &EdgeUse| sides.iter().position(|side| side.iter().any(|own| own.0 == step.edge));
    let corners = view.corners(band.face, number);
    let all = (0..ring.len()).filter_map(|k| {
        let [last, next] = [&ring[(k + ring.len() - 1) % ring.len()], &ring[k]];
        let ends = view.geometry.topology().edges[next.edge].ends?;
        if side(last) == side(next) {
            return None;
        }
        // The corner, and the way from it to the next node
        let chord = |step: &EdgeUse, is_start: bool| {
            let arc = &view.strand(step.edge).arc;
            let mut part = (size / arc.length()).min(1.0);
            let is_low = step.is_forward == is_start;
            let [at, along] = if is_low { [arc.point(0.0), arc.along(0.0)] } else { [arc.point(1.0), scale(arc.along(1.0), -1.0)] };
            loop {
                let way = sub(arc.point(if is_low { part } else { 1.0 - part }), at);
                // However large elements may be, more of them go around half a circle.
                if dot(way, along) >= BEND.to_radians().cos() * length(way) * length(along) || part < 1e-3 {
                    return (at, way);
                }
                part *= 0.5;
            }
        };
        let ((at, one), (_, other)) = (chord(last, false), chord(next, true));
        let angle = length(cross(one, other)).atan2(dot(one, other)).to_degrees();
        // Where the arcs go on smoothly, only the chords say on which side of them the face is.
        let own = corners[k]?;
        let is_inner = if (own - 180.0).abs() > 5.0 { own > 180.0 } else { dot(cross(one, other), view.normal(band.face, add(at, scale(other, 0.5)))) > 0.0 };
        Some((ends[if next.is_forward { 0 } else { 1 }], if is_inner { 360.0 - angle } else { angle }))
    });
    all.max_by(|one, other| one.1.total_cmp(&other.1))
}

/// How good a way to sweep is, which is noted in it too
fn judged(view: &View, mut sweep: Sweep, [source, target]: [&[Id<Face>]; 2], size: f64) -> Result<(Worth, Sweep), Stuck> {
    let slant = slant(view, source).max(slant(view, target));
    sweep.is_wrapped = is_smooth(view, source) || is_smooth(view, target);
    let stuck = |fault: Fault| Stuck { done: usize::MAX, fault, missing: Vec::new() };
    if view.characteristic(source) != view.characteristic(target) {
        // Their outlines may still match, as those of a small disk on a ring and of all the rest of the ring's surface.
        return Err(stuck(Fault::new(NOT_SWEPT, Subject::Face(source[0].number()), String::from("the end that begins here goes around holes that the other end hasn't"))));
    }
    // Two disks on a ring leave a face with two loops as well, but it isn't one that leads from the one to the other.
    let is_plain = |band: &&Band| view.characteristic(&[band.face]) == if matches!(band.outline, Outline::Rings(_)) { 0 } else { 1 };
    if let Some(band) = sweep.bands().find(|band| !is_plain(band)) {
        return Err(stuck(Fault::new(NOT_SWEPT, Subject::Face(band.face.number()), String::from("this side goes around a hole, instead of only from one end to the other"))));
    }
    let leaves = |(edge, by): (Id<Edge>, f64)| {
        let detail = format!("the way from here to the edge across leaves the body: it is {:.0} degrees off the way straight in", by);
        stuck(Fault::new(NOT_SWEPT, Subject::Edge(edge.number()), detail))
    };
    sweep.strain = if sweep.walls.is_empty() {
        strain(view, &sweep, slant, size).map_err(leaves)?
    } else {
        let inside = slant_inside(view, &sweep).map_err(leaves)?;
        strain_of_walls(view, &sweep, size).map_err(stuck)?.max(slant.max(inside) / SLANT)
    };
    if let Some((vertex, angle)) = sweep.bands().filter_map(|band| widest(view, band, size)).max_by(|one, other| one.1.total_cmp(&other.1)).filter(|corner| corner.1 > STRAIGHT) {
        let detail = format!("a side of the sweep has a corner here, where its edges go straight on: {:.0} degrees", angle);
        return Err(stuck(Fault::new(NOT_SWEPT, Subject::Vertex(vertex.number()), detail)));
    }
    sweep.strain = sweep.strain.max(graft::strain(view, &sweep, size)).max(narrow_inside(view, &sweep));
    let steps = || sweep.rims.iter().map(|rim| rim.steps.len());
    let worth = Worth {
        strain: sweep.strain,
        is_wrapped: sweep.is_wrapped,
        is_mapped: source.iter().all(|&face| mesh_surface::outline(view.geometry, face).is_some()),
        uneven: steps().max().unwrap_or(0) - steps().min().unwrap_or(0),
        slant,
        area: source.iter().map(|&face| view.geometry.area(face).value).sum(),
    };
    Ok((worth, sweep))
}

/// The groups of faces that may be source and target: those with as many faces as each other, or else those that may be both and have different numbers of them
fn ends(view: &View, is_even: bool) -> Vec<Ends> {
    // Source and target, both of the same kind of group
    let mut ends: Vec<Ends> = Vec::new();
    let mut known: BTreeSet<Ends> = BTreeSet::new();
    // Those whose corners rule them out are tried once, to say so.
    let mut is_tried: BTreeSet<Rc<Vec<Id<Face>>>> = BTreeSet::new();
    let mut add = |groups: Vec<Vec<Id<Face>>>| {
        let groups: Vec<(bool, Rc<Vec<Id<Face>>>)> = groups.into_iter().map(|group| (may_end(view, &group), Rc::new(group))).collect();
        for (k, (may_start, one)) in groups.iter().enumerate() {
            for (j, (may_stop, other)) in groups.iter().enumerate() {
                if k == j || (one.len() == other.len()) != is_even {
                    continue;
                }
                let may_do = match (may_start, may_stop) {
                    (true, true) => true,
                    _ if !is_even => false,
                    (true, false) => is_tried.insert(other.clone()),
                    (false, _) => is_tried.insert(one.clone()),
                };
                if may_do && known.insert([one.clone(), other.clone()]) {
                    ends.push([one.clone(), other.clone()]);
                }
            }
        }
    };
    for turn in SMOOTH {
        add(view.smooth_groups(turn));
    }
    add(view.facing_groups());
    add(view.leaning_groups());
    if view.shells.len() == 2 {
        add(view.shells.iter().cloned().map(|mut shell| {
            shell.sort_unstable();
            shell
        }).collect());
    }
    ends
}

/// What a body lacks for one way to sweep it
#[derive(Clone, Debug, PartialEq)]
pub enum Lack {
    Vertices(Vec<Missing>),
    /// Edges within one end that the other one has not
    Lines(Vec<Line>),
}

/// The vertices or lines that a body lacks, if that is all that keeps it from being swept as far as anyone can see: one of these for each way to sweep it, and the way that came
/// furthest first. A body may lack more of them once it has these.
pub fn missing(geometry: &dyn Geometry, body: Id<Body>) -> Vec<Lack> {
    let Some(view) = View::new(geometry, body).filter(|view| blocked(view).is_none()) else { return Vec::new() };
    let all = [true, false].into_iter().flat_map(|is_even| ends(&view, is_even));
    let mut found: Vec<(usize, usize, Lack)> = all.filter_map(|[source, target]| Attempt::new(&view, &source, &target).lack()).collect();
    // Each two groups come in both orders, and the first one stays.
    found.sort_by_key(|own| (std::cmp::Reverse(own.0), own.1));
    let mut lists: Vec<Lack> = Vec::new();
    for (_, _, list) in found {
        if !lists.contains(&list) {
            lists.push(list);
        }
    }
    let within = graft::find(&view).1;
    if !within.is_empty() {
        lists.push(Lack::Vertices(within));
    }
    lists
}

/// An inner corner that goes all around can't run up along a sweep, and a sharp one can't lie across it either. Only an end that is a whole shell may
/// hold one. This is quick to see, and most bodies that need cuts have such an edge.
fn blocked(view: &View) -> Option<Fault> {
    let topology = view.geometry.topology();
    if view.shells.len() == 2 {
        return None;
    }
    let sharp = 180.0 + BENT.max(SMOOTH[SMOOTH.len() - 1]);
    let is_blocked = |edge: &Id<Edge>| topology.edges[*edge].ends.is_none() && view.beside(*edge).is_some_and(|beside| beside.angles.most > sharp);
    let edge = topology.edges.ids().find(is_blocked)?;
    let detail = String::from("a sharp inner corner that goes all around can't be within a stack of layers");
    Some(refusal(view, Some(Stuck { done: 0, fault: Fault::new(NOT_SWEPT, Subject::Edge(edge.number()), detail), missing: Vec::new() })))
}

/// Whether the angles around some faces let them be an end of a sweep, whatever is at the other one
fn may_end(view: &View, faces: &[Id<Face>]) -> bool {
    let own: BTreeSet<Id<Face>> = faces.iter().copied().collect();
    faces.iter().all(|&face| view.steps(face).into_iter().all(|step| {
        let is_inside = view.across(step.edge, face).is_none_or(|other| own.contains(&other));
        is_inside || view.beside(step.edge).is_none_or(|beside| is_corner(beside.angles))
    }))
}

/// Whether elements fit into the angle between an end and a side
pub(crate) fn is_corner(angles: Angles) -> bool {
    angles.least >= LEAST && angles.most <= MOST
}

/// Whether a side goes on smoothly from some faces
fn is_smooth(view: &View, faces: &[Id<Face>]) -> bool {
    faces.iter().any(|&face| view.steps(face).into_iter().any(|step| {
        let is_inside = view.across(step.edge, face).is_none_or(|other| faces.contains(&other));
        !is_inside && view.beside(step.edge).is_some_and(|beside| beside.angles.most > FLAT)
    }))
}

/// By how many degrees the corners around some faces are off right ones, at most
fn slant(view: &View, faces: &[Id<Face>]) -> f64 {
    let mut most = 0.0f64;
    for &face in faces {
        for step in view.steps(face) {
            if let (Some(beside), Some(other)) = (view.beside(step.edge), view.across(step.edge, face)) {
                if !faces.contains(&other) {
                    let half = |angle: f64| if angle > FLAT { angle / 2.0 } else { angle };
                    most = most.max((half(beside.angles.least) - 90.0).abs()).max((half(beside.angles.most) - 90.0).abs());
                }
            }
        }
    }
    most
}

/// Names the inner corners, which a cut takes away, or else what was in the way of the attempt that came furthest
fn refusal(view: &View, furthest: Option<Stuck>) -> Fault {
    let topology = view.geometry.topology();
    let name = &topology.bodies[view.body].name;
    let inner: Vec<Id<Edge>> = topology.edges.ids().filter(|&edge| view.beside(edge).is_some_and(|beside| beside.angles.most > INNER)).collect();
    let place = furthest.as_ref().and_then(|stuck| place_of(view.geometry, &stuck.fault.subject));
    let why = furthest.map_or(String::from("no two of its sides can be the ends"), |stuck| format!("the best try ended at {}: {}", stuck.fault.subject, stuck.fault.detail));
    let Some(&edge) = inner.first() else {
        let detail = format!("{} isn't a stack of equal layers in any direction; {}", name, why);
        return Fault { place, ..Fault::new(NOT_SWEPT, Subject::Body(view.body.number()), detail) };
    };
    let range = view.geometry.edge_range(edge);
    let detail = format!(
        "{} isn't a stack of equal layers in any direction. It has {} edge(s) with an inner corner, this one with {:.0} degrees of material, and a cut from there \
         into the material may help; {}",
        name, inner.len(), view.beside(edge).map_or(0.0, |beside| beside.angles.most), why
    );
    Fault::new(NOT_SWEPT, Subject::Edge(edge.number()), detail).at(view.geometry.on_edge(edge, (range.low + range.high) / 2.0).point)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Role {
    Source,
    Band(usize),
    Target,
}

struct Attempt<'v, 'g> {
    view: &'v View<'g>,
    source: &'v [Id<Face>],
    target: &'v [Id<Face>],
    roles: BTreeMap<Id<Face>, Role>,
    /// Edges of the source and of bands with the ones above them
    above: BTreeMap<Id<Edge>, Pair>,
    /// All pairs across bands
    rungs: Vec<Pair>,
    bands: Vec<Vec<Band>>,
    /// The other face of each face of the source, and the other way round
    partners: BTreeMap<Id<Face>, Id<Face>>,
    pairs: BTreeMap<Id<Edge>, Pair>,
}

impl<'v, 'g> Attempt<'v, 'g> {
    fn new(view: &'v View<'g>, source: &'v [Id<Face>], target: &'v [Id<Face>]) -> Attempt<'v, 'g> {
        let roles = source.iter().map(|&face| (face, Role::Source)).chain(target.iter().map(|&face| (face, Role::Target)));
        Attempt {
            view, source, target, roles: roles.collect(), above: BTreeMap::new(), rungs: Vec::new(),
            bands: Vec::new(), partners: BTreeMap::new(), pairs: BTreeMap::new(),
        }
    }

    fn stuck(&self, subject: Subject, detail: String) -> Stuck {
        Stuck { done: self.roles.len() - self.target.len() + self.partners.len(), fault: Fault::new(NOT_SWEPT, subject, detail), missing: Vec::new() }
    }

    fn run(mut self) -> Result<Sweep, Stuck> {
        self.check_tips()?;
        self.find_bands()?;
        self.pair_ends()?;
        let bands = std::mem::take(&mut self.bands);
        Ok(Sweep {
            body: self.view.body,
            caps: self.source.iter().map(|face| [*face, self.partners[face]]).collect(),
            rims: self.rims(bands),
            walls: Vec::new(),
            pairs: self.pairs.into_values().collect(),
            rungs: self.rungs,
            strain: 0.0,
            is_wrapped: false,
            grafts: self.view.hidden.clone(),
        })
    }

    /// How far this way to sweep comes, and what it lacks to go on, with the number of these
    fn lack(mut self) -> Option<(usize, usize, Lack)> {
        self.check_tips().ok()?;
        let vertices = |stuck: Stuck| (!stuck.missing.is_empty()).then(|| (stuck.done, stuck.missing.len(), Lack::Vertices(stuck.missing)));
        if let Err(stuck) = self.find_bands() {
            return vertices(stuck);
        }
        let border = self.border(self.source, |face| !self.source.contains(&face));
        let tops: Vec<Pair> = border.iter().filter_map(|(_, step)| self.top(step.edge)).collect();
        let lines = lines(self.view, [self.source, self.target], &tops)?;
        if !lines.is_empty() {
            return Some((self.roles.len(), lines.len(), Lack::Lines(lines)));
        }
        self.pair_ends().err().and_then(vertices)
    }

    /// The same with sides whose steps may be different ones all around. `is_paired` is whether edges one after the other belong to those across from them if the
    /// vertices between them are about across from each other.
    fn run_with_walls(mut self, walls: Vec<Wall>, is_paired: bool) -> Option<Sweep> {
        self.check_tips().ok()?;
        for band in walls.iter().flat_map(|wall| &wall.bands) {
            match &band.outline {
                Outline::Corners([low, right, high, left]) => {
                    let up = self.paired([low, high], is_paired);
                    self.above.extend(up.iter().map(|pair| (pair.edges[0], *pair)));
                    self.rungs.extend(up);
                    let across = self.paired([right, left], is_paired);
                    self.rungs.extend(across);
                }
                Outline::Rings([low, high]) => {
                    let up = self.view.turned(band.face, low, high).ok()?;
                    self.above.extend(up.iter().map(|pair| (pair.edges[0], *pair)));
                    self.rungs.extend(up);
                }
            }
        }
        let tops: BTreeSet<Id<Edge>> = self.border(self.target, |face| !self.target.contains(&face)).into_iter().map(|own| own.1.edge).collect();
        let lows: Vec<Id<Edge>> = walls.iter().flat_map(|wall| &wall.low).map(|step| step.0).collect();
        let pairs: Vec<Pair> = lows.iter().filter_map(|&edge| self.top(edge)).filter(|pair| tops.contains(&pair.edges[1])).collect();
        if pairs.len() == lows.len() {
            self.pair_ends().ok()?;
        } else if let (&[from], &[to]) = (self.source, self.target) {
            // All loops of both are at walls.
            self.partners.insert(from, to);
            self.pairs = pairs.into_iter().map(|pair| (pair.edges[0], pair)).collect();
        } else {
            return None;
        }
        Some(Sweep {
            body: self.view.body,
            caps: self.source.iter().map(|face| [*face, self.partners[face]]).collect(),
            rims: Vec::new(),
            walls,
            pairs: self.pairs.into_values().collect(),
            rungs: self.rungs,
            strain: 0.0,
            is_wrapped: false,
            grafts: self.view.hidden.clone(),
        })
    }

    /// The edges of two opposite sides of a face, if all vertices between them are across from each other. If not, there are none. `with_more` is whether sides of
    /// more than one edge are paired at all.
    fn paired(&self, [one, other]: [&Side; 2], with_more: bool) -> Vec<Pair> {
        let is_even = one.len() == other.len() && (one.len() == 1 || with_more && beside(self.view, [one, other]).is_some_and(|missing| missing.is_empty()));
        if is_even { one.iter().zip(other.iter().rev()).map(|(a, b)| Pair { edges: [a.0, b.0], turn: Turn::plain(a.1 != b.1) }).collect() } else { Vec::new() }
    }

    fn has_role(&self, face: Id<Face>, wanted: impl Fn(Role) -> bool) -> bool {
        self.roles.get(&face).is_some_and(|&role| wanted(role))
    }

    /// The edges between a set of faces and others, as those faces pass them
    fn border(&self, faces: &[Id<Face>], is_beyond: impl Fn(Id<Face>) -> bool) -> Vec<(Id<Face>, EdgeUse)> {
        let mut border = Vec::new();
        for &face in faces {
            for step in self.view.steps(face) {
                if self.view.across(step.edge, face).is_some_and(&is_beyond) {
                    border.push((face, step));
                }
            }
        }
        border
    }

    fn check_corner(&self, edge: Id<Edge>) -> Result<(), Stuck> {
        let angles = self.view.beside(edge).expect("the edge belongs to the body").angles;
        if is_corner(angles) {
            return Ok(());
        }
        let wrong = if angles.least < LEAST { angles.least } else { angles.most };
        let detail = format!("there are {:.0} degrees between an end and a side, and elements there need {} to {}", wrong, LEAST, MOST);
        Err(self.stuck(Subject::Edge(edge.number()), detail))
    }

    /// The elements around the tip of a cone have its angle.
    fn check_tips(&self) -> Result<(), Stuck> {
        for &face in self.source.iter().chain(self.target) {
            if let Some(angle) = self.view.across_tip(face).filter(|&angle| angle < TIP) {
                let detail = format!("there are {:.0} degrees across a tip here, and elements there need {}", angle, TIP);
                return Err(self.stuck(Subject::Face(face.number()), detail));
            }
        }
        Ok(())
    }

    /// Follows bands from the source to the target. Holes may need different numbers of steps.
    fn find_bands(&mut self) -> Result<(), Stuck> {
        let mut front = self.border(self.source, |face| !self.source.contains(&face));
        for level in 0.. {
            let mut faces: Vec<Id<Face>> = Vec::new();
            for &(face, step) in &front {
                let other = self.view.across(step.edge, face).expect("the edge belongs to the body");
                match self.roles.get(&other) {
                    Some(Role::Target) if level == 0 => {
                        return Err(self.stuck(Subject::Edge(step.edge.number()), String::from("the source and the target touch at this edge")));
                    }
                    Some(Role::Target) => self.check_corner(step.edge)?,
                    _ => {
                        let turn = self.view.beside(step.edge).expect("the edge belongs to the body").angles.turn();
                        if level > 0 && turn > BENT {
                            let detail = format!("the way from the source to the target turns by {:.0} degrees here, and {} are possible", turn, BENT);
                            return Err(self.stuck(Subject::Edge(step.edge.number()), detail));
                        }
                        faces.push(other);
                    }
                }
                if level == 0 {
                    self.check_corner(step.edge)?;
                }
            }
            faces.sort_unstable();
            faces.dedup();
            if faces.is_empty() {
                break;
            }
            for &face in &faces {
                self.roles.insert(face, Role::Band(level));
            }
            let mut bands = Vec::new();
            // Vertices that are missing all around come together, unless something else is in the way.
            let mut lacking: Option<Stuck> = None;
            for &face in &faces {
                match (self.band(face, level), &mut lacking) {
                    (Ok(band), _) => bands.push(band),
                    (Err(stuck), _) if stuck.missing.is_empty() => return Err(stuck),
                    (Err(stuck), Some(first)) => first.missing.extend(stuck.missing),
                    (Err(stuck), None) => lacking = Some(stuck),
                }
            }
            if let Some(stuck) = lacking {
                return Err(stuck);
            }
            self.bands.push(bands);
            front = self.border(&faces, |face| self.roles.get(&face).is_none_or(|&role| role == Role::Target));
        }
        match self.view.faces().find(|face| !self.roles.contains_key(face)) {
            Some(face) => Err(self.stuck(Subject::Face(face.number()), String::from("nothing leads from the source to this face"))),
            None => Ok(()),
        }
    }

    /// The sides of a face that leads upwards, and the pairs that they make
    fn band(&mut self, face: Id<Face>, level: usize) -> Result<Band, Stuck> {
        let topology = self.view.geometry.topology();
        let own = &topology.faces[face];
        if !own.points.is_empty() {
            return Err(self.stuck(Subject::Face(face.number()), String::from("a face at the side has a tip")));
        }
        let kind = |step: &EdgeUse| {
            let other = self.view.across(step.edge, face).expect("the edge belongs to the body");
            // 0 below, 1 beside and 2 above
            match self.roles.get(&other) {
                Some(Role::Band(own)) if *own == level => 1,
                Some(Role::Target) | None => 2,
                Some(_) => 0,
            }
        };
        let wrong = |attempt: &Attempt, detail: &str| Err(attempt.stuck(Subject::Face(face.number()), String::from(detail)));
        let loops: Vec<&geom_api::Loop> = self.view.rings(face).into_iter().map(|ring| &own.loops[ring]).collect();
        let outline = match loops[..] {
            [ring] => {
                let steps = &ring.edges;
                let kinds: Vec<u8> = steps.iter().map(kind).collect();
                let count = steps.len();
                let starts: Vec<usize> = (0..count).filter(|&k| kinds[k] != kinds[(k + count - 1) % count]).collect();
                let Some(low) = starts.iter().position(|&k| kinds[k] == 0) else { return wrong(self, "a side touches the layer below all around") };
                let order: Vec<u8> = (0..starts.len()).map(|k| kinds[starts[(low + k) % starts.len()]]).collect();
                if order != [0, 1, 2, 1] {
                    return wrong(self, "a face at the side doesn't lead from the source to the target between two others");
                }
                let side = |k: usize| {
                    let (from, to) = (starts[(low + k) % 4], starts[(low + k + 1) % 4]);
                    (0..(to + count - from) % count).map(|j| (steps[(from + j) % count].edge, steps[(from + j) % count].is_forward)).collect::<Vec<_>>()
                };
                Outline::Corners([side(0), side(1), side(2), side(3)])
            }
            [one, other] => {
                let is_all = |ring: &geom_api::Loop, wanted: u8| ring.edges.iter().all(|step| kind(step) == wanted);
                let side = |ring: &geom_api::Loop| ring.edges.iter().map(|step| (step.edge, step.is_forward)).collect::<Vec<_>>();
                if is_all(one, 0) && is_all(other, 2) {
                    Outline::Rings([side(one), side(other)])
                } else if is_all(other, 0) && is_all(one, 2) {
                    Outline::Rings([side(other), side(one)])
                } else {
                    return wrong(self, "a face with two loops at the side doesn't lead from the source to the target");
                }
            }
            _ => return wrong(self, &format!("a face at the side has {} loops, and one or two are possible", loops.len())),
        };
        let pairs = match &outline {
            Outline::Corners([low, right, high, left]) => {
                for (one, other, what) in [(low, high, "below and above"), (right, left, "on its left and right")] {
                    if one.len() != other.len() {
                        let detail = format!("a face at the side has {} and {} edges {}, which can't be paired", one.len(), other.len(), what);
                        let missing = beside(self.view, [one, other]).unwrap_or_default();
                        return Err(Stuck { missing, ..self.stuck(Subject::Face(face.number()), detail) });
                    }
                }
                let across = |one: &Vec<(Id<Edge>, bool)>, other: &Vec<(Id<Edge>, bool)>| -> Vec<Pair> {
                    one.iter().zip(other.iter().rev()).map(|(a, b)| Pair { edges: [a.0, b.0], turn: Turn::plain(a.1 != b.1) }).collect()
                };
                self.rungs.extend(across(right, left));
                across(low, high)
            }
            Outline::Rings([low, high]) => {
                self.view.turned(face, low, high).map_err(|missing| {
                    let detail = String::from("the two loops of a face at the side have vertices that aren't across from each other");
                    Stuck { missing, ..self.stuck(Subject::Face(face.number()), detail) }
                })?
            }
        };
        for pair in &pairs {
            self.above.insert(pair.edges[0], *pair);
        }
        self.rungs.extend(pairs);
        Ok(Band { face, outline })
    }

    /// The edge of the target above one of the source
    fn top(&self, edge: Id<Edge>) -> Option<Pair> {
        let mut pair = *self.above.get(&edge)?;
        while let Some(next) = self.above.get(&pair.edges[1]) {
            pair = Pair { edges: [edge, next.edges[1]], turn: pair.turn.then(next.turn) };
        }
        Some(pair)
    }

    /// Pairs all faces and edges of the source and the target, beginning at the bands.
    fn pair_ends(&mut self) -> Result<(), Stuck> {
        let border = self.border(self.source, |face| !self.source.contains(&face));
        let mut queue: Vec<(Id<Face>, Id<Face>, Pair)> = Vec::new();
        for (face, step) in border {
            let above = self.top(step.edge).and_then(|pair| {
                let faces = self.view.beside(pair.edges[1])?.faces.map(|side| side.0);
                Some((faces.into_iter().find(|&face| self.has_role(face, |role| role == Role::Target))?, pair))
            });
            let Some((other, pair)) = above else {
                return Err(self.stuck(Subject::Edge(step.edge.number()), String::from("the sides above this edge don't lead to the target")));
            };
            queue.push((face, other, pair));
        }
        let mut open: Vec<(Ring, Ring)> = Vec::new();
        loop {
            while let Some((face, other, pair)) = queue.pop() {
                self.pair_rings(face, other, pair, &mut queue)?;
            }
            // Loops inside that nothing has reached
            open.clear();
            for &face in self.source {
                let others: Vec<Id<Face>> = match self.partners.get(&face) {
                    Some(&other) => vec![other],
                    None if self.partners.is_empty() => self.target.to_vec(),
                    None => continue,
                };
                let is_free = |face: Id<Face>, ring: usize| self.view.ring(face, ring).iter().all(|step| !self.pairs.contains_key(&step.edge));
                let taken: Vec<Id<Edge>> = self.pairs.values().map(|pair| pair.edges[1]).collect();
                for ring in self.view.rings(face).into_iter().filter(|&ring| is_free(face, ring)) {
                    for &other in &others {
                        let free = self.view.rings(other).into_iter().filter(|&ring| self.view.ring(other, ring).iter().all(|step| !taken.contains(&step.edge)));
                        open.extend(free.map(|own| ((face, ring), (other, own))));
                    }
                }
            }
            let mut best: Option<(f64, Id<Face>, Id<Face>, Vec<Pair>)> = None;
            for &((face, ring), (other, own)) in &open {
                if let Some((far, pairs)) = self.view.matched((face, ring), (other, own)) {
                    if best.as_ref().is_none_or(|last| far < last.0) {
                        best = Some((far, face, other, pairs));
                    }
                }
            }
            match best {
                Some((_, face, other, pairs)) => queue.push((face, other, pairs[0])),
                None if open.is_empty() => break,
                None => {
                    let ((face, _), (other, _)) = open[0];
                    let detail = format!("one of its loops has no loop like it in face {}, which is across from it", other.number());
                    return Err(self.stuck(Subject::Face(face.number()), detail));
                }
            }
        }
        // Whole surfaces with no edge
        if let (true, &[face]) = (self.partners.is_empty(), self.source) {
            if self.view.rings(self.target[0]).is_empty() && self.view.rings(face).is_empty() {
                self.partners.insert(face, self.target[0]);
            }
        }
        for &face in self.source {
            if !self.partners.contains_key(&face) {
                return Err(self.stuck(Subject::Face(face.number()), String::from("no face is across from it")));
            }
        }
        Ok(())
    }

    /// Pairs two loops, which are known to have one pair of edges, and their faces. Neighbours follow in the queue.
    fn pair_rings(&mut self, face: Id<Face>, other: Id<Face>, first: Pair, queue: &mut Vec<(Id<Face>, Id<Face>, Pair)>) -> Result<(), Stuck> {
        let subject = Subject::Face(face.number());
        let differ = |attempt: &Attempt, detail: String| Err(attempt.stuck(subject.clone(), detail));
        let known = self.partners.get(&face).copied();
        if known.is_some_and(|known| known != other) || known.is_none() && self.partners.values().any(|&taken| taken == other) {
            return differ(self, format!("more than one face is across from it or from face {}", other.number()));
        }
        self.partners.insert(face, other);
        let place = |edge: Id<Edge>, face: Id<Face>| {
            let rings = self.view.rings(face).into_iter().map(|ring| self.view.ring(face, ring));
            rings.enumerate().find_map(|(_, steps)| Some((steps.iter().position(|step| step.edge == edge)?, steps)))
        };
        let (Some((from, one)), Some((to, two))) = (place(first.edges[0], face), place(first.edges[1], other)) else {
            return differ(self, format!("its loops and those of face {} across from it don't fit", other.number()));
        };
        let count = one.len();
        if two.len() != count {
            let detail = format!("it has a loop with {} edge(s), and the one across from it on face {} has {}", count, other.number(), two.len());
            let missing = self.lacking([&one, &two], [from, to]).unwrap_or_default();
            return Err(Stuck { missing, ..self.stuck(subject, detail) });
        }
        for k in 0..count {
            let (a, b) = (one[(from + k) % count], two[(to + count - k) % count]);
            let is_same_way = a.is_forward != b.is_forward;
            let pair = if k == 0 { first } else { self.top(a.edge).unwrap_or(Pair { edges: [a.edge, b.edge], turn: Turn::plain(is_same_way) }) };
            if pair.edges != [a.edge, b.edge] || pair.turn.is_back == is_same_way {
                return differ(self, format!("its loop and the one across from it on face {} don't fit at edge {}", other.number(), a.edge.number()));
            }
            if let Some(known) = self.pairs.get(&a.edge) {
                if known.edges != pair.edges || known.turn.is_back != pair.turn.is_back {
                    return differ(self, format!("two edges are across from its edge {}", a.edge.number()));
                }
                continue;
            }
            if self.pairs.values().any(|known| known.edges[1] == b.edge) {
                return differ(self, format!("two edges are across from edge {} of face {}", b.edge.number(), other.number()));
            }
            self.pairs.insert(a.edge, pair);
            let (next, beyond) = (self.view.across(a.edge, face), self.view.across(b.edge, other));
            let (next, beyond) = (next.expect("the edge belongs to the body"), beyond.expect("the edge belongs to the body"));
            match (self.has_role(next, |role| role == Role::Source), self.has_role(beyond, |role| role == Role::Target)) {
                (true, true) => queue.push((next, beyond, pair)),
                (false, false) => {}
                _ => return differ(self, format!("edge {} is inside the source or the target, but not in both", a.edge.number())),
            }
        }
        Ok(())
    }

    /// The vertices that two loops lack at opposite ends, both as seen from outside, whose edges at `at` are a pair. Edges with bands between them are pairs as well, and
    /// what is between two pairs has to have as many edges on both sides.
    fn lacking(&self, loops: [&[EdgeUse]; 2], at: [usize; 2]) -> Option<Vec<Missing>> {
        let counts = loops.map(<[EdgeUse]>::len);
        // The second loop runs the other way.
        let mut pairs = vec![[0, 0]];
        for k in 1..counts[0] {
            let Some(pair) = self.top(loops[0][(at[0] + k) % counts[0]].edge) else { continue };
            let there = loops[1].iter().position(|step| step.edge == pair.edges[1])?;
            pairs.push([k, (at[1] + counts[1] - there) % counts[1]]);
        }
        pairs.push(counts);
        let mut found = Vec::new();
        for pair in pairs.windows(2) {
            let ([a, b], [c, d]) = (pair[0], pair[1]);
            if d <= b {
                return None;
            }
            let one: Vec<(Id<Edge>, bool)> = (a + 1..c).map(|k| loops[0][(at[0] + k) % counts[0]]).map(|step| (step.edge, step.is_forward)).collect();
            let two: Vec<(Id<Edge>, bool)> = (b + 1..d).rev().map(|k| loops[1][(at[1] + counts[1] - k) % counts[1]]).map(|step| (step.edge, step.is_forward)).collect();
            if one.len() != two.len() {
                if one.is_empty() || two.is_empty() {
                    return None;
                }
                found.extend(beside(self.view, [&one, &two])?);
            }
        }
        Some(found)
    }

    /// Bands that touch belong to one rim.
    fn rims(&self, bands: Vec<Vec<Band>>) -> Vec<Rim> {
        let mut rim_of: BTreeMap<Id<Face>, usize> = BTreeMap::new();
        let mut count = 0;
        for start in bands.iter().flatten().map(|band| band.face) {
            if rim_of.contains_key(&start) {
                continue;
            }
            let mut own = vec![start];
            rim_of.insert(start, count);
            while let Some(face) = own.pop() {
                for step in self.view.steps(face) {
                    let other = self.view.across(step.edge, face).expect("the edge belongs to the body");
                    if self.has_role(other, |role| matches!(role, Role::Band(_))) && !rim_of.contains_key(&other) {
                        rim_of.insert(other, count);
                        own.push(other);
                    }
                }
            }
            count += 1;
        }
        let mut rims = vec![Rim { steps: vec![Vec::new(); bands.len()] }; count];
        for (level, bands) in bands.into_iter().enumerate() {
            for band in bands {
                rims[rim_of[&band.face]].steps[level].push(band);
            }
        }
        rims.iter_mut().for_each(|rim| rim.steps.retain(|bands| !bands.is_empty()));
        rims
    }
}
