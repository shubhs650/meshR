//! Solids that are in the same place. `docs/algorithms/overlap.md` has the method.
//!
//! One of them loses what both have. The faces of each are divided where they meet those of the other one, and what is left of it has its own parts outside of the
//! other solid, and that one's parts inside of it. Both share these afterwards.

use std::collections::{BTreeMap, BTreeSet};

use arena::Id;
use assembly::{Sampled, are_beside, are_on_one_surface, around_edge, divide_by, draw_on, merge_common, same_sided, sampled, shells};
use fault::{Fault, Reason, Subject};
use geom_api::vector::{Vector, add, distance, dot, scale, sub, unit};
use geom_api::{BodyKind, Geometry};
use geom_model::{Draft, DraftBody};
use geom_shape::Surface;
use prep::{Loose, Work};
use virtual_topo::{Deviation, Region, merge_edges};

use crate::lines::{Cutter, Known, On, middle};
use crate::pieces::draw;

/// Two solids are in the same place somewhere, and it isn't clear which part of one is in the other.
pub const OVERLAP_UNCLEAR: Reason = Reason("overlap-unclear");
/// No two solids are in the same place.
pub const NOTHING_OVERLAPS: Reason = Reason("nothing-overlaps");

/// Places within a face in each direction
const PLACES: usize = 5;
/// So many faces of a part are asked on which side of the other solid they are.
const ASKED: usize = 5;
/// A place says on which side it is if it is this many tolerances away from the other solid.
const CLEAR: f64 = 10.0;
/// Edges that a vertex parts which nothing needs turn by less than this there, in degrees.
const STRAIGHT: f64 = 1e-3;

/// The parts of the tolerance with which it is tried
const PARTS: [f64; 3] = [1.0, 0.1, 0.01];

type Side = (usize, bool);
type Bounds = [Vector; 2];

fn all_around(points: impl Iterator<Item = Vector>) -> Bounds {
    points.fold([[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]], |[low, high], at| [[0, 1, 2].map(|k| low[k].min(at[k])), [0, 1, 2].map(|k| high[k].max(at[k]))])
}

fn are_apart(one: &Bounds, other: &Bounds, room: f64) -> bool {
    (0..3).any(|k| one[1][k] + room < other[0][k] || other[1][k] + room < one[0][k])
}

/// How far a place is from a box
fn to_box(at: Vector, [low, high]: &Bounds) -> f64 {
    let away = [0, 1, 2].map(|k| (low[k] - at[k]).max(at[k] - high[k]).max(0.0));
    dot(away, away).sqrt()
}

fn places_in(region: &Region) -> Vec<Vector> {
    let within = region.places(PLACES);
    if within.is_empty() { region.circles().into_iter().map(|circle| circle.1).collect() } else { within }
}

fn bounds_of(draft: &Draft, face: usize) -> Bounds {
    sampled(draft, 0, (face, true)).bounds
}

fn sides_of(draft: &Draft, body: usize) -> Vec<Side> {
    draft.bodies[body].shells.iter().flatten().copied().collect()
}

fn edges_of(draft: &Draft, faces: impl Iterator<Item = usize>) -> BTreeSet<usize> {
    faces.flat_map(|face| draft.faces[face].loops.iter().flatten()).map(|step| step.0).collect()
}

/// One side of a closed shell
struct Wall<'a> {
    side: Side,
    region: Region<'a>,
    bounds: Bounds,
    edges: Vec<(usize, Bounds)>,
}

/// What a place is nearest to, and where
enum Nearest {
    Side(Side, Vector),
    Edge(usize, Vector),
    Corner,
}

/// A closed shell that can be asked whether it has a place inside
struct Filled<'a> {
    draft: &'a Draft,
    walls: Vec<Wall<'a>>,
    /// The sides beside each edge
    beside: BTreeMap<usize, Vec<Side>>,
    around: Bounds,
}

impl<'a> Filled<'a> {
    fn new(draft: &'a Draft, sides: &[Side]) -> Filled<'a> {
        let mut beside: BTreeMap<usize, Vec<Side>> = BTreeMap::new();
        for &side in sides {
            draft.faces[side.0].loops.iter().flatten().for_each(|step| beside.entry(step.0).or_default().push(side));
        }
        let walls: Vec<Wall> = sides
            .iter()
            .map(|&side| {
                let own = &draft.faces[side.0];
                let edges = own.loops.iter().flatten().map(|step| (step.0, around_edge(draft, step.0, 0.0))).collect();
                Wall { side, region: Region::new(draft, &own.surface, &own.loops), bounds: bounds_of(draft, side.0), edges }
            })
            .collect();
        let around = all_around(walls.iter().flat_map(|wall| wall.bounds));
        Filled { draft, walls, beside, around }
    }

    /// The direction out of the shell on one of its sides
    fn out(&self, (face, is_out): Side, at: Vector) -> Vector {
        let surface = &self.draft.faces[face].surface;
        let normal = surface.at(surface.project(at).uv).normal;
        unit(if is_out { normal } else { scale(normal, -1.0) }).unwrap_or([0.0; 3])
    }

    /// How far a place is from the shell, and whether it is inside. None if the nearest place is a corner, which doesn't tell
    fn side_of(&self, at: Vector) -> (f64, Option<bool>) {
        let outside = to_box(at, &self.around);
        if outside > 0.0 {
            return (outside, Some(false));
        }
        let mut order: Vec<(f64, usize)> = self.walls.iter().enumerate().map(|(k, wall)| (to_box(at, &wall.bounds), k)).collect();
        order.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        let mut best = (f64::INFINITY, Nearest::Corner);
        for (least, k) in order {
            if least > best.0 {
                break;
            }
            let wall = &self.walls[k];
            let on = self.draft.faces[wall.side.0].surface.project(at);
            if on.distance < best.0 && wall.region.has(on.uv) {
                best = (on.distance, Nearest::Side(wall.side, on.point));
            }
            for (edge, bounds) in &wall.edges {
                // Most edges are further away than something else, and their boxes tell sooner.
                if to_box(at, bounds) >= best.0 {
                    continue;
                }
                let path = &self.draft.edges[*edge].path;
                let on = path.project(at);
                if on.distance * (1.0 + 1e-9) < best.0 {
                    let range = path.range();
                    let is_corner = range.period.is_none() && !(on.t > range.low && on.t < range.high);
                    best = (on.distance * (1.0 + 1e-9), if is_corner { Nearest::Corner } else { Nearest::Edge(*edge, on.point) });
                }
            }
        }
        let is_in = |point: Vector, out: Vector| Some(dot(sub(at, point), out) < 0.0);
        let side = match best.1 {
            Nearest::Side(side, point) => is_in(point, self.out(side, point)),
            // Seen from the nearest place on an edge, it is on the side of the sum of both normals.
            Nearest::Edge(edge, point) => is_in(point, self.beside[&edge].iter().map(|&side| self.out(side, point)).fold([0.0; 3], add)),
            Nearest::Corner => None,
        };
        (best.0, side)
    }
}

/// Divides the faces of two solids where they meet, so that both have the same edges there. Parts of faces that lie on each other become one face.
fn divide(draft: &mut Draft, [one, other]: [usize; 2], tolerance: f64) -> Result<Deviation, Fault> {
    let mut worst = merge_common(draft, [one, other], tolerance)?;
    let own = |draft: &Draft, body: usize, beside: usize| -> Vec<(Side, Sampled)> {
        let others: BTreeSet<usize> = sides_of(draft, beside).into_iter().map(|side| side.0).collect();
        sides_of(draft, body).into_iter().filter(|side| !others.contains(&side.0)).map(|side| (side, sampled(draft, body, side))).collect()
    };
    let (ours, theirs) = (own(draft, one, other), own(draft, other, one));
    let start = draft.clone();
    // Tracing a face with many holes takes long, and cuts through its edges don't change where it is.
    let mut regions: BTreeMap<usize, Region> = BTreeMap::new();
    // For each face of the first solid the parts of those of the other one that meet it
    let mut beside: BTreeMap<usize, BTreeSet<usize>> = BTreeMap::new();
    for ((by, _), at) in &theirs {
        let (by, bounds) = (*by, at.bounds);
        let mut uses = vec![0; draft.vertices.len()];
        for edge in &draft.edges {
            uses[edge.ends[0]] += 1;
            uses[edge.ends[1]] += usize::from(edge.ends[0] != edge.ends[1]);
        }
        draft.faces.iter().flat_map(|face| &face.inner).for_each(|&vertex| uses[vertex] += 1);
        let mut drawn: BTreeSet<usize> = BTreeSet::new();
        let mut met: Vec<usize> = Vec::new();
        for (side, around) in &ours {
            if are_apart(&bounds, &around.bounds, tolerance) || are_beside(&start, [around, at], tolerance) || are_on_one_surface(draft, [around, at], tolerance) {
                continue;
            }
            let own = &start.faces[side.0];
            let region = regions.entry(side.0).or_insert_with(|| Region::new(&start, &own.surface, &own.loops));
            let lines = lines_between(draft, *side, by, &bounds, Known { region, uses: &uses, tolerance })?;
            if !lines.is_empty() {
                drawn.extend(lines);
                met.push(side.0);
            }
        }
        if drawn.is_empty() {
            continue;
        }
        let count = draft.faces.len();
        worst = worst.or(draw_on(draft, &[by], &drawn.into_iter().collect::<Vec<usize>>(), tolerance)?);
        for face in met {
            beside.entry(face).or_default().extend(std::iter::once(by).chain(count..draft.faces.len()));
        }
    }
    for (face, parts) in beside {
        let edges: Vec<usize> = edges_of(draft, parts.into_iter()).into_iter().collect();
        divide_by(draft, face, &edges, tolerance)?;
    }
    Ok(worst)
}

/// Draws the lines where a face meets the surface of another one, as far as they are near that, and gives their edges and those of the face that lie on it.
fn lines_between(draft: &mut Draft, side: Side, by: usize, bounds: &Bounds, known: Known) -> Result<Vec<usize>, Fault> {
    let surface: Surface = draft.faces[by].surface.clone();
    let tolerance = known.tolerance;
    let cutter = Cutter::of(draft, side, &surface, known);
    let mut meeting = match cutter.meeting() {
        Ok(meeting) => meeting,
        // The surface goes on beyond its face, and what is there doesn't matter. If a line is missing for that, the faces don't close.
        Err(fault) if fault.place.is_some_and(|at| to_box(at, bounds) > tolerance) => return Ok(Vec::new()),
        Err(fault) => return Err(fault),
    };
    // What is as near to a vertex as the tolerance is there.
    for spot in &mut meeting.spots {
        if let On::Edge(edge) = spot.on {
            let near = draft.edges[edge].ends.into_iter().find(|&end| !cutter.is_ring(edge) && distance(draft.vertices[end].point, spot.at) <= tolerance);
            spot.on = near.map_or(spot.on, On::Vertex);
        }
    }
    let is_near = |points: Vec<Vector>| !are_apart(&all_around(points.into_iter()), bounds, tolerance);
    let lines: Vec<usize> = (0..meeting.lines.len()).filter(|&line| is_near(meeting.lines[line].path.points())).collect();
    let mut edges: Vec<usize> = meeting.within.iter().copied().filter(|&edge| is_near(draft.edges[edge].path.points())).collect();
    let rings: BTreeSet<usize> = cutter.edges().into_iter().filter(|&edge| cutter.is_ring(edge)).collect();
    let names = draft.faces[by].name.clone();
    edges.extend(draw(draft, &meeting, &lines, &rings, &names)?.into_values());
    Ok(edges)
}

/// Those of a solid's sides that aren't between it and the other one, by whether they are inside of that
fn sorted(draft: &Draft, sides: &[Side], cuts: &BTreeSet<usize>, other: &Filled, names: [&str; 2], clear: f64) -> Result<[Vec<Side>; 2], Fault> {
    // What hangs together without crossing the other solid's faces is on one side of them.
    let mut first: Vec<usize> = (0..sides.len()).collect();
    let mut at_edge: BTreeMap<usize, usize> = BTreeMap::new();
    for (own, side) in sides.iter().enumerate() {
        for &(edge, _) in draft.faces[side.0].loops.iter().flatten().filter(|step| !cuts.contains(&step.0)) {
            let (a, b) = (first[own], first[*at_edge.entry(edge).or_insert(own)]);
            first.iter_mut().filter(|set| **set == a.max(b)).for_each(|set| *set = a.min(b));
        }
    }
    let mut sets: BTreeMap<usize, Vec<Side>> = BTreeMap::new();
    sides.iter().zip(&first).for_each(|(&side, &set)| sets.entry(set).or_default().push(side));
    let mut found = [Vec::new(), Vec::new()];
    for part in sets.into_values() {
        let mut places: Vec<(f64, Vector, bool)> = Vec::new();
        let mut far: Option<Vector> = None;
        for &(face, _) in &part {
            let own = &draft.faces[face];
            let asked = places_in(&Region::new(draft, &own.surface, &own.loops));
            far = far.or(asked.first().copied());
            let clearest = asked.into_iter().filter_map(|at| {
                let (away, is_in) = other.side_of(at);
                is_in.filter(|_| away > clear).map(|is_in| (away, at, is_in))
            }).max_by(|a, b| a.0.total_cmp(&b.0));
            places.extend(clearest);
            if places.len() >= ASKED {
                break;
            }
        }
        let unclear = |why: &str, at: Option<Vector>| {
            let fault = Fault::new(OVERLAP_UNCLEAR, Subject::Face(part[0].0 as u32), format!("{} of {} {} {}", draft.faces[part[0].0].name, names[0], why, names[1]));
            at.map_or(fault.clone(), |at| fault.at(at))
        };
        let Some(&(.., is_in)) = places.first() else { return Err(unclear("isn't clearly on one side of the faces of", far)) };
        if let Some(place) = places.iter().find(|place| place.2 != is_in) {
            return Err(unclear("goes on both inside and outside of", Some(place.1)));
        }
        found[usize::from(is_in)].extend(part);
    }
    Ok(found)
}

/// Whether sides of faces close: at each edge as many run along it in one direction as in the other one. If not, a place where they don't
fn gap(draft: &Draft, sides: &[Side]) -> Option<Vector> {
    let mut count: BTreeMap<usize, i32> = BTreeMap::new();
    for &(face, is_out) in sides {
        for &(edge, is_forward) in draft.faces[face].loops.iter().flatten() {
            *count.entry(edge).or_default() += if is_forward == is_out { 1 } else { -1 };
        }
    }
    let open = count.into_iter().find(|own| own.1 != 0)?.0;
    let path = &draft.edges[open].path;
    Some(path.point(middle(path)))
}

/// The solids that closed shells bound: each with its outer shell first, and with its hollows
fn solids(draft: &mut Draft, sides: Vec<Side>, name: &str) -> Result<Vec<Vec<Vec<Side>>>, Fault> {
    draft.settle()?;
    let volume = |shell: &Vec<Side>| -> f64 {
        shell.iter().map(|&(face, is_out)| draft.faces[face].known.as_ref().map_or(0.0, |known| if is_out { known.share.value } else { -known.share.value })).sum()
    };
    let (outer, hollows): (Vec<Vec<Side>>, Vec<Vec<Side>>) = shells(draft, sides).into_iter().partition(|shell| volume(shell) > 0.0);
    let volumes: Vec<f64> = outer.iter().map(volume).collect();
    let mut found: Vec<Vec<Vec<Side>>> = outer.into_iter().map(|shell| vec![shell]).collect();
    if hollows.is_empty() {
        return Ok(found);
    }
    let filled: Vec<Filled> = found.iter().map(|shells| Filled::new(draft, &shells[0])).collect();
    for hollow in hollows {
        let own = &draft.faces[hollow[0].0];
        let places = places_in(&Region::new(draft, &own.surface, &own.loops));
        let around = |own: &usize| places.iter().find_map(|&at| filled[*own].side_of(at).1) == Some(true);
        let Some(owner) = (0..filled.len()).filter(around).min_by(|&a, &b| volumes[a].total_cmp(&volumes[b])) else {
            let fault = Fault::new(OVERLAP_UNCLEAR, Subject::Face(hollow[0].0 as u32), format!("it isn't clear which piece of {} has a hollow here", name));
            return Err(places.first().map_or(fault.clone(), |&at| fault.at(at)));
        };
        found[owner].push(hollow);
    }
    Ok(found)
}

/// What became of a solid that lost what another one has
struct Loss {
    draft: Draft,
    /// The numbers of what is left of it. The first one is its own, and others come last.
    left: Vec<usize>,
    /// The sides of what both had
    common: Vec<Side>,
    deviation: Deviation,
}

/// A solid that can be asked for places, and places a little inside of it all around
struct Probed<'a> {
    filled: Filled<'a>,
    places: Vec<Vector>,
}

impl<'a> Probed<'a> {
    fn new(draft: &'a Draft, body: usize, clear: f64) -> Probed<'a> {
        let filled = Filled::new(draft, &sides_of(draft, body));
        let places = filled.walls.iter().flat_map(|wall| places_in(&wall.region).into_iter().map(|at| add(at, scale(filled.out(wall.side, at), -2.0 * clear)))).collect();
        Probed { filled, places }
    }

    /// Whether one of its places is clearly inside of both
    fn is_within(&self, other: &Probed, clear: f64) -> bool {
        let is_in = |filled: &Filled, at: Vector| to_box(at, &filled.around) == 0.0 && matches!(filled.side_of(at), (away, Some(true)) if away > clear);
        self.places.iter().any(|&at| is_in(&other.filled, at) && is_in(&self.filled, at))
    }
}

/// Whether a place beside a face of one of two solids is clearly inside of both
fn do_overlap(draft: &Draft, bodies: [usize; 2], clear: f64) -> bool {
    let [one, other] = bodies.map(|body| Probed::new(draft, body, clear));
    one.is_within(&other, clear) || other.is_within(&one, clear)
}

/// Lets solids be where others are, with nodes of their own, and finds those that are. A pair may be missing if all that both have is small: whoever meshes them finds
/// it by the meshes. With `is_touching` they aren't joined where they only touch either.
pub fn keep_overlaps(work: &mut Work, bodies: &[usize], tolerance: f64, is_touching: bool) -> usize {
    let draft = work.model().draft();
    let own: Vec<usize> = bodies.iter().copied().filter(|&body| draft.bodies[body].kind == BodyKind::Solid).collect();
    let clear = CLEAR * tolerance;
    let probed = crew::map(own.len(), &|number| Probed::new(&draft, own[number], clear));
    let near: Vec<[usize; 2]> = (0..own.len()).flat_map(|a| (a + 1..own.len()).map(move |b| [a, b])).filter(|&[a, b]| !are_apart(&probed[a].filled.around, &probed[b].filled.around, tolerance)).collect();
    let found = crew::map(near.len(), &|number| {
        let [one, other] = near[number].map(|place| &probed[place]);
        one.is_within(other, clear) || other.is_within(one, clear)
    });
    let mut pairs: Vec<[usize; 2]> = near.iter().zip(found).filter(|pair| pair.1).map(|([a, b], _)| [own[*a].min(own[*b]), own[*a].max(own[*b])]).collect();
    // Comparing all faces takes longest, so only pairs that aren't known yet are asked, and none if nobody needs to know.
    let sided = same_sided(&draft, &own, tolerance, &|bodies| !is_touching && !pairs.contains(&[bodies[0].min(bodies[1]), bodies[0].max(bodies[1])]));
    pairs.extend(sided);
    pairs.sort_unstable();
    pairs.dedup();
    let count = pairs.len();
    let apart = if is_touching { own.clone() } else { Vec::new() };
    work.let_overlap(Loose { bodies: own, pairs, apart });
    count
}

/// The same as `lose_all`, also with parts of the tolerance. Each one that leads to closed solids is right. Edges at a tangent are apart sooner with a smaller one, and
/// those that a drawing puts almost on each other are one with a larger one.
fn lose(draft: &Draft, body: usize, by: usize, tolerance: f64) -> Result<Option<Loss>, Fault> {
    let mut first = None;
    for part in PARTS {
        match lose_all(draft, body, by, part * tolerance) {
            Err(fault) => first = first.or(Some(fault)),
            found => return found,
        }
        if part == PARTS[0] && !do_overlap(draft, [body, by], CLEAR * tolerance) {
            break;
        }
    }
    Err(first.expect("it was tried"))
}

/// Lets a solid lose what another one has as well. None if both have nothing in common
fn lose_all(before: &Draft, body: usize, by: usize, tolerance: f64) -> Result<Option<Loss>, Fault> {
    let [name, other] = [body, by].map(|body| before.bodies[body].name.clone());
    let unclear = |fault: Fault| {
        if fault.reason == OVERLAP_UNCLEAR { fault } else { Fault { reason: OVERLAP_UNCLEAR, detail: format!("{} and {}: {}: {}", name, other, fault.reason, fault.detail), ..fault } }
    };
    let mut draft = before.clone();
    let known = draft.vertices.len();
    let deviation = divide(&mut draft, [body, by], tolerance).map_err(unclear)?;
    let sides = [body, by].map(|body| sides_of(&draft, body));
    let alone = |k: usize| -> Vec<Side> { sides[k].iter().copied().filter(|side| !sides[1 - k].iter().any(|other| other.0 == side.0)).collect() };
    let edges = sides.each_ref().map(|sides| edges_of(&draft, sides.iter().map(|side| side.0)));
    let cuts: BTreeSet<usize> = edges[0].intersection(&edges[1]).copied().collect();
    let clear = CLEAR * tolerance;
    let [mut kept, lost] = sorted(&draft, &alone(0), &cuts, &Filled::new(before, &sides_of(before, by)), [&name, &other], clear)?;
    let [_, new] = sorted(&draft, &alone(1), &cuts, &Filled::new(before, &sides_of(before, body)), [&other, &name], clear)?;
    // At a face of both either one ends and the other one begins, or both end. They may have had it before, if a third solid lost a part to each of them.
    let is_same = |side: &Side| sides[1].contains(side);
    if lost.is_empty() && new.is_empty() && !sides[0].iter().any(is_same) {
        return Ok(None);
    }
    let common: Vec<Side> = lost.iter().chain(&new).chain(sides[0].iter().filter(|side| is_same(side))).copied().collect();
    kept.extend(sides[0].iter().filter(|side| sides[1].contains(&(side.0, !side.1))));
    kept.extend(new.into_iter().map(|(face, is_out)| (face, !is_out)));
    if let Some(at) = gap(&draft, &kept) {
        let detail = format!("what is left of {} without what {} has isn't closed here, so a line where their faces meet is missing", name, other);
        return Err(Fault::new(OVERLAP_UNCLEAR, Subject::Body(body as u32), detail).at(at));
    }
    draft.bodies[body].shells = vec![kept.clone()];
    // Lines go on beyond the faces that they are for, and the vertices at their ends aren't needed.
    for vertex in known..draft.vertices.len() {
        let _ = merge_edges(&mut draft, vertex, STRAIGHT);
    }
    let all = solids(&mut draft, kept, &name).map_err(unclear)?;
    let own = draft.bodies[body].clone();
    let mut left = Vec::new();
    let count = all.len();
    for (k, shells) in all.into_iter().enumerate() {
        let piece = DraftBody { name: if count > 1 { format!("{}/{}", name, k + 1) } else { name.clone() }, shells, ..own.clone() };
        left.push(if k == 0 { body } else { draft.bodies.len() });
        if k == 0 { draft.bodies[body] = piece } else { draft.bodies.push(piece) }
    }
    if left.is_empty() {
        draft.bodies.remove(body);
    }
    Ok(Some(Loss { draft, left, common, deviation }))
}

/// Parts a solid into what another one has as well and what it hasn't, and gives the numbers of all pieces. The other one, which is the last solid, is gone afterwards.
/// None if either has nothing.
pub(crate) fn part_common(before: &Draft, body: usize, by: usize, tolerance: f64) -> Result<Option<(Draft, Vec<usize>)>, Fault> {
    let Some(Loss { mut draft, left, common, .. }) = lose(before, body, by, tolerance)? else { return Ok(None) };
    if left.is_empty() || common.is_empty() {
        return Ok(None);
    }
    let own = &before.bodies[body];
    if let Some(at) = gap(&draft, &common) {
        return Err(Fault::new(OVERLAP_UNCLEAR, Subject::Body(body as u32), format!("a piece cut out of {} isn't closed here", own.name)).at(at));
    }
    let mut pieces = left;
    for (k, shells) in solids(&mut draft, common, &own.name)?.into_iter().enumerate() {
        let piece = DraftBody { shells, ..own.clone() };
        pieces.push(if k == 0 { by } else { draft.bodies.len() });
        if k == 0 { draft.bodies[by] = piece } else { draft.bodies.push(piece) }
    }
    for (k, &piece) in pieces.iter().enumerate() {
        draft.bodies[piece].name = format!("{}/{}", own.name, k + 1);
    }
    Ok(Some((draft, pieces)))
}

/// Of each two solids of a list that are in the same place somewhere, the larger one loses that part, or the one that isn't in `kept`. Both share the faces between them
/// afterwards. All of it is one step. Gives the numbers of all solids that were in such a pair. If one can't lose its part, nothing has changed.
///
/// Where it isn't clear how two solids lie to each other and no place shows that they overlap, they are left as they are. If they do, that is found once they are joined or
/// meshed.
pub fn part_overlaps(work: &mut Work, bodies: &[usize], kept: &[usize], tolerance: f64) -> Result<Vec<usize>, Fault> {
    let model = work.model();
    let all = &model.topology().bodies;
    let mut order: Vec<(bool, f64, usize)> = bodies.iter().filter(|&&body| all[Id::new(body)].kind == BodyKind::Solid).map(|&body| (kept.contains(&body), model.volume(Id::new(body)).value, body)).collect();
    // Two that are alike have the same volume up to rounding.
    let largest = order.iter().map(|own| own.1).fold(f64::MIN_POSITIVE, f64::max);
    order.iter_mut().for_each(|own| own.1 = (own.1 / largest * 1e9).round());
    // The first ones lose. Of two that are alike it is the later one.
    order.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.total_cmp(&a.1)).then(b.2.cmp(&a.2)));
    let mut draft = model.draft();
    let bounds: Vec<Bounds> = order.iter().map(|own| all_around(sides_of(&draft, own.2).into_iter().flat_map(|side| bounds_of(&draft, side.0)))).collect();
    // Most solids whose boxes meet have nothing in common. What is left of a solid has nothing in common either with one that it had nothing in common with before.
    let near: Vec<[usize; 2]> = (0..order.len()).flat_map(|a| (a + 1..order.len()).map(move |b| [a, b])).filter(|&[a, b]| !are_apart(&bounds[a], &bounds[b], tolerance)).collect();
    let is_nothing = crew::map(near.len(), &|number| matches!(lose(&draft, order[near[number][0]].2, order[near[number][1]].2, tolerance), Ok(None)));
    let todo: Vec<[usize; 2]> = near.into_iter().zip(is_nothing).filter(|pair| !pair.1).map(|pair| pair.0).collect();
    // The numbers of what is left of each
    let mut parts: Vec<Vec<usize>> = order.iter().map(|own| vec![own.2]).collect();
    let mut in_pairs = vec![false; order.len()];
    let mut unclear: Option<Fault> = None;
    let mut done: Vec<String> = Vec::new();
    let mut worst = Deviation::default();
    for [place, other] in todo {
        // What the first piece leaves behind has nothing in common with the other solid any more.
        let mut at = 0;
        for _ in 0..parts[place].len() {
            let (part, by) = (parts[place][at], parts[other][0]);
            let loss = match lose(&draft, part, by, tolerance) {
                Ok(Some(loss)) => loss,
                Ok(None) => {
                    at += 1;
                    continue;
                }
                Err(fault) if do_overlap(&draft, [part, by], CLEAR * tolerance) => return Err(fault),
                Err(fault) => {
                    unclear.get_or_insert(fault);
                    at += 1;
                    continue;
                }
            };
            (in_pairs[place], in_pairs[other]) = (true, true);
            let names = [part, by].map(|body| draft.bodies[body].name.clone());
            done.push(format!("{} loses what {} has as well{}", names[0], names[1], if loss.left.is_empty() { ", which is all of it" } else { "" }));
            worst = worst.or(loss.deviation);
            draft = loss.draft;
            if loss.left.is_empty() {
                // Those after it move up.
                parts[place].remove(at);
                parts.iter_mut().flatten().filter(|own| **own > part).for_each(|own| *own -= 1);
            } else {
                parts[place].extend(&loss.left[1..]);
                at += 1;
            }
        }
    }
    if done.is_empty() {
        let nothing = Fault::new(NOTHING_OVERLAPS, Subject::Request, String::from("no two of these solids are in the same place anywhere"));
        return Err(unclear.unwrap_or(nothing));
    }
    work.apply(&done.join("; "), &mut |own| {
        *own = draft.clone();
        Ok(worst)
    })?;
    Ok(parts.into_iter().zip(in_pairs).filter(|own| own.1).flat_map(|own| own.0).collect())
}
