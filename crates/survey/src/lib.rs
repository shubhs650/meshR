//! Finds out where elements have to be small. `docs/algorithms/sizes.md` has the rules.

mod beside;
mod gaps;
mod rays;
mod thin;
mod walls;

use std::f64::consts::TAU;

use arena::Id;
use fault::{Fault, Reason, Subject, TOO_MANY};
use geom_api::vector::{Vector, between, cross, distance, dot, length};
use geom_api::{Body, BodyKind, CurvePoint, Edge, Face, Geometry, SurfacePoint, Vertex, is_tip};
use mesh_core::Frame;
use mesh_surface::LOOPS_CROSS;
use size_field::{Field, Sizes, Source, Uniform};
use skin::Skin;

/// A wish isn't a sensible number.
pub const BAD_WISH: Reason = Reason("bad-wish");

/// What the elements should be like
#[derive(Clone, Debug)]
pub struct Wishes {
    /// How long edges are where no rule asks for less. A whole number has to fit on a CAD edge, so one may be a third longer.
    pub size: f64,
    /// Rules ask for less than this only where the mesh wouldn't be a valid one otherwise.
    pub smallest: f64,
    /// How much the size may grow for each unit of distance
    pub growth: f64,
    /// How far a curve or a surface may turn along an edge, in degrees, up to 60. Triangles over longer chords would no longer
    /// look along the surface.
    pub turn: f64,
    /// Elements across a wall, or 0 to leave walls alone
    pub through: f64,
    /// Elements across a gap between two loops of a face, or 0 to leave gaps alone
    pub across: f64,
    /// Entities with sizes of their own, which the rules leave alone
    pub faces: Vec<(Id<Face>, f64)>,
    pub edges: Vec<(Id<Edge>, f64)>,
    pub vertices: Vec<(Id<Vertex>, f64)>,
    /// Places with sizes of their own, from which the size grows
    pub places: Vec<(Vector, f64)>,
    /// What gets layers whose number is known anyway: faces between two ends of a sweep, and edges that lead from one end to the other. How
    /// narrow or short they are doesn't matter.
    pub layered: (Vec<Id<Face>>, Vec<Id<Edge>>),
    /// Solids that are swept. Their layers have a number of their own, so walls don't make elements smaller, and the estimate leaves them out.
    pub swept: Vec<Id<Body>>,
    /// Solids that get hexahedra in rows, which are fewer than tetrahedra, and other elements between them
    pub in_rows: Vec<Id<Body>>,
    /// No more elements than this are of any use. More are refused as soon as that is certain.
    pub limit: f64,
}

impl Wishes {
    pub fn new(size: f64) -> Wishes {
        Wishes {
            size, smallest: 0.0, growth: 0.3, turn: 30.0, through: 1.0, across: 1.0,
            faces: Vec::new(), edges: Vec::new(), vertices: Vec::new(), places: Vec::new(), layered: (Vec::new(), Vec::new()), swept: Vec::new(), in_rows: Vec::new(), limit: f64::INFINITY,
        }
    }

    fn check(&self) -> Result<(), Fault> {
        let is_size = |size: f64| size > 0.0 && size.is_finite();
        let own = self.faces.iter().map(|own| own.1).chain(self.edges.iter().map(|own| own.1));
        let bad = [
            ("size", self.size, is_size(self.size)),
            ("smallest", self.smallest, self.smallest >= 0.0 && self.smallest <= self.size),
            ("growth", self.growth, self.growth > 0.0 && self.growth.is_finite()),
            ("turn", self.turn, self.turn > 0.0 && self.turn <= 60.0),
            ("through", self.through, self.through >= 0.0 && self.through.is_finite()),
            ("across", self.across, self.across >= 0.0 && self.across.is_finite()),
        ];
        let own = own.chain(self.vertices.iter().map(|own| own.1)).chain(self.places.iter().map(|own| own.1)).map(|size| ("the size of an entity", size, is_size(size)));
        match bad.into_iter().chain(own).find(|(_, _, is_good)| !is_good) {
            Some((name, value, _)) => Err(Fault::new(BAD_WISH, Subject::Request, format!("{} is {}", name, value))),
            None => Ok(()),
        }
    }
}

/// The least thickness of material that was found
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Thinnest {
    pub thickness: f64,
    pub face: Id<Face>,
    pub at: Vector,
}

/// The wanted sizes everywhere
pub struct Survey<'a> {
    field: Field,
    rules: Rules<'a>,
    /// About how many elements this takes: tetrahedra for solids, triangles for sheets and beams for wires
    pub estimate: f64,
    /// The tetrahedra among them
    pub in_solids: f64,
    /// Those on sheets among them
    pub on_sheets: f64,
    /// About how many triangles each face takes, by its number
    pub on_faces: Vec<f64>,
    pub thinnest: Option<Thinnest>,
}

/// The rules that need no samples
#[derive(Clone)]
struct Rules<'a> {
    geometry: &'a dyn Geometry,
    size: f64,
    smallest: f64,
    /// In radians
    turn: f64,
    /// Own sizes, by number
    faces: Vec<Option<f64>>,
    edges: Vec<Option<f64>>,
    /// Where the rule for curvature stops, because the face has a tip
    floors: Vec<f64>,
    /// A size that is small for each face, below which bends are looked at more closely
    small: Vec<f64>,
    /// Whether a face gets quadrilaterals for hexahedra in rows
    in_rows: Vec<bool>,
}

/// The most that a curve or a surface may turn along an edge, in radians: 60 degrees
const MOST_TURN: f64 = 1.047_197_551_196_597_6;

/// A size below this part of a face's own is a small one.
const SMALL: f64 = 0.01;

impl Rules<'_> {
    fn on_bend(&self, bend: f64) -> f64 {
        (self.turn / bend).max(self.smallest.min(MOST_TURN / bend))
    }

    fn on_edge(&self, edge: Id<Edge>, at: &CurvePoint) -> f64 {
        self.edges[edge.index()].unwrap_or_else(|| self.on_bend(bend_of_curve(at))).min(self.size)
    }

    fn on_face(&self, face: Id<Face>, at: &SurfacePoint) -> f64 {
        let by_bend = || {
            let size = self.on_bend(bend_of_surface(at, self.in_rows[face.index()])).max(self.floors[face.index()]);
            let small = self.small[face.index()].min(self.size);
            if size < small { self.steady(face, at, size, small) } else { size }
        };
        self.faces[face.index()].unwrap_or_else(by_bend).min(self.size)
    }

    /// Patches of B-splines may bend without end towards a corner, over ever shorter ways, and hardly turn. So this finds the largest of
    /// some sizes up to `most` over which the surface turns no more than it may, if that is above `least`.
    fn steady(&self, face: Id<Face>, at: &SurfacePoint, least: f64, most: f64) -> f64 {
        let (e, f, g) = (dot(at.du, at.du), dot(at.du, at.dv), dot(at.dv, at.dv));
        let area = (e * g - f * f).sqrt();
        if !(area > 0.0) {
            return least;
        }
        let uv = self.geometry.project_to_face(face, at.point).uv;
        let ranges = self.geometry.face_range(face);
        let mut size = most;
        while size > 2.0 * least {
            // A step along u, and one across it
            let is_steady = (0..8).all(|k| {
                let (s, c) = (TAU * k as f64 / 8.0).sin_cos();
                let across = size * s * e.sqrt() / area;
                let to = [uv[0] + (size * c - across * f / e.sqrt()) / e.sqrt(), uv[1] + across];
                let to = [0, 1].map(|k| if ranges[k].period.is_some() { to[k] } else { to[k].max(ranges[k].low).min(ranges[k].high) });
                dot(self.geometry.on_face(face, to).normal, at.normal) > self.turn.cos()
            });
            if is_steady {
                return size;
            }
            size /= 2.0;
        }
        least
    }
}

impl Sizes for Survey<'_> {
    fn at(&self, point: Vector) -> f64 {
        self.field.at(point)
    }

    fn on_edge(&self, edge: Id<Edge>, at: &CurvePoint) -> f64 {
        self.field.at(at.point).min(self.rules.on_edge(edge, at))
    }

    fn on_face(&self, face: Id<Face>, at: &SurfacePoint) -> f64 {
        self.field.at(at.point).min(self.rules.on_face(face, at))
    }

    fn along_edge(&self, edge: Id<Edge>, at: &CurvePoint) -> f64 {
        self.rules.on_edge(edge, at)
    }
}

/// 0 where the curve has no direction
fn bend_of_curve(at: &CurvePoint) -> f64 {
    let speed = length(at.first);
    let bend = length(cross(at.first, at.second)) / (speed * speed * speed);
    if bend.is_finite() { bend } else { 0.0 }
}

/// The larger bend of a surface. With squares it is that along their diagonals, which are longer than their sides: where both bends are the same, the middle of a square is
/// twice as deep below the surface as the middle of a side.
fn bend_of_surface(at: &SurfacePoint, is_in_rows: bool) -> f64 {
    at.bends().map_or(0.0, |[a, b]| if is_in_rows { a.hypot(b) } else { a.abs().max(b.abs()) })
}

/// The longest edge over something that bends by `bend`, beside something else at a distance of `room`
fn chord(room: f64, bend: f64) -> f64 {
    (CHORD * room / bend).sqrt()
}

/// An edge of length h leaves a curve by h^2 / 8 for each unit of its bend, and may use up a fifth of the room.
const CHORD: f64 = 1.6;

/// The rough skin has at least this many segments along the model's diagonal.
const ROUGH: f64 = 20.0;

/// Looks at the whole model.
pub fn survey<'a>(geometry: &'a dyn Geometry, wishes: &Wishes) -> Result<Survey<'a>, Fault> {
    wishes.check()?;
    let topology = geometry.topology();
    let mut rules = Rules {
        geometry,
        size: wishes.size,
        smallest: wishes.smallest,
        turn: wishes.turn.to_radians(),
        faces: vec![None; topology.faces.len()],
        edges: vec![None; topology.edges.len()],
        floors: vec![0.0; topology.faces.len()],
        small: topology.faces.ids().map(|face| SMALL * geometry.area(face).value.sqrt()).collect(),
        in_rows: vec![false; topology.faces.len()],
    };
    for &shell in wishes.in_rows.iter().flat_map(|&body| &topology.bodies[body].shells) {
        topology.shells[shell].faces.iter().for_each(|side| rules.in_rows[side.face.index()] = true);
    }
    for &(face, size) in &wishes.faces {
        rules.faces[face.index()] = Some(size);
    }
    for &(edge, size) in &wishes.edges {
        rules.edges[edge.index()] = Some(size);
    }
    for face in topology.faces.ids() {
        let has_no_normal = |vertex: Id<Vertex>| {
            let uv = geometry.project_to_face(face, topology.vertices[vertex].point).uv;
            is_tip(geometry, face, uv, geometry.face_range(face).map(|range| 1e-7 * (range.high - range.low)))
        };
        let mut ends = topology.faces[face].loops.iter().flat_map(|ring| &ring.edges).filter_map(|step| topology.edges[step.edge].ends);
        if !topology.faces[face].points.is_empty() || ends.any(|ends| has_no_normal(ends[0])) {
            rules.floors[face.index()] = floor_at_tip(geometry, face, &rules);
        }
    }

    // The rough skin only has to follow the shape, however fine the mesh will be.
    let [low, high] = geometry.bounds();
    let rough_size = wishes.size.max(distance(low, high) / ROUGH);
    let rough_rules = Rules {
        size: rough_size, faces: vec![None; topology.faces.len()], edges: vec![None; topology.edges.len()], ..rules.clone()
    };
    check_bends(geometry, wishes, &rough_rules)?;
    let field = |sources: Vec<Source>, size: f64| Field::new(sources, wishes.growth, 0.0, size);
    let mut gaps = gaps::find(geometry, wishes, &rough_rules)?;
    check_gaps(geometry, wishes, &gaps)?;
    gaps.append(&mut beside::find(geometry, &rough_rules));
    let rough_field = field(gaps.iter().map(|gap| Source { size: gap.rough, ..gap.source }).collect(), rough_size);
    let rough = Survey { field: rough_field, rules: rough_rules, estimate: 0.0, in_solids: 0.0, on_sheets: 0.0, on_faces: Vec::new(), thinnest: None };
    let mut skin = Skin::new(Frame::around(low, high)?);
    mesh_line::mesh_edges(geometry, &rough, &mut skin)?;
    mesh_surface::mesh_faces(geometry, &rough, &mut skin)?;

    let vertices = wishes.vertices.iter().map(|&(vertex, size)| (topology.vertices[vertex].point, size));
    let mut sources: Vec<Source> = vertices.chain(wishes.places.iter().copied()).map(|(point, size)| Source { point, radius: 0.0, size }).collect();
    sources.extend(gaps.iter().filter(|gap| rules.edges[gap.edge.index()].is_none() && !gap.is_layered).map(|gap| gap.source));
    for segment in &skin.segments {
        let [a, b] = segment.nodes.map(|node| skin.position(node));
        let on = geometry.on_edge(segment.edge, geometry.project_to_edge(segment.edge, between(a, b, 0.5)).t);
        if rules.edges[segment.edge.index()].is_none() {
            sources.push(Source { point: on.point, radius: distance(a, b) / 2.0, size: rules.on_edge(segment.edge, &on) });
        }
    }
    for &(edge, size) in &wishes.edges {
        let cuts = mesh_line::cut(geometry, &Uniform(size), edge)?;
        sources.extend(cuts.iter().map(|&t| Source { point: geometry.on_edge(edge, t).point, radius: size / 2.0, size }));
    }
    let samples = walls::samples(geometry, wishes, &rules, &skin);
    let thinnest = walls::add_sources(geometry, wishes, &rules, &samples, &mut sources);
    let mut survey = Survey { field: field(sources, wishes.size), rules, estimate: 0.0, in_solids: 0.0, on_sheets: 0.0, on_faces: Vec::new(), thinnest };
    let on_faces = thin::on_faces(geometry, &samples, &skin, &survey);
    let [triangles, beams] = thin::estimate(geometry, &skin, &survey, &on_faces[1]);
    survey.in_solids = walls::estimate(geometry, wishes, &samples, &survey) + thin::beside_short_edges(geometry, wishes, &samples, &survey, &on_faces);
    survey.estimate = survey.in_solids + triangles + beams;
    survey.on_sheets = triangles;
    let [_, with_edges] = on_faces;
    survey.on_faces = with_edges;
    Ok(survey)
}

/// At least so many tetrahedra lie around each step along a narrow gap, or triangles of a sheet. The rule for growth gives about 50 and 8.
const AROUND_GAP: [f64; 2] = [20.0, 2.0];

/// Two edges touch if they are closer than this part of the model's diagonal. No file is as exact.
const TOUCH: f64 = 1e-10;

/// Refuses a model with faces so narrow that following them takes too many elements, before any time goes into counting them.
fn check_gaps(geometry: &dyn Geometry, wishes: &Wishes, gaps: &[gaps::Narrow]) -> Result<(), Fault> {
    let topology = geometry.topology();
    let mut is_of_solid = vec![false; topology.edges.len()];
    for body in topology.bodies.ids().filter(|&body| topology.bodies[body].kind == BodyKind::Solid && !wishes.swept.contains(&body)) {
        for face in topology.bodies[body].shells.iter().flat_map(|&shell| &topology.shells[shell].faces).map(|side| side.face) {
            topology.faces[face].loops.iter().flat_map(|ring| &ring.edges).for_each(|step| is_of_solid[step.edge.index()] = true);
        }
    }
    let counting = || gaps.iter().filter(|gap| !gap.is_layered && !wishes.edges.iter().any(|own| own.0 == gap.edge));
    let least: f64 = counting().map(|gap| gap.long / gap.source.size * AROUND_GAP[if is_of_solid[gap.edge.index()] { 0 } else { 1 }]).sum();
    if least <= wishes.limit {
        return Ok(());
    }
    // Where edges touch, no size is small enough, and the usual advice doesn't help.
    let [low, high] = geometry.bounds();
    if let Some(gap) = counting().find(|gap| gap.width < TOUCH * distance(low, high)) {
        let detail = format!("another edge of the same face touches it here, or is only {:.1e} away: nothing is between them that elements could fill", gap.width);
        return Err(Fault::new(LOOPS_CROSS, Subject::Edge(gap.edge.number()), detail).at(gap.source.point));
    }
    let narrowest = counting().filter(|gap| gap.long > 0.0).fold(None, |best: Option<&gaps::Narrow>, gap| {
        if best.is_some_and(|best| best.source.size <= gap.source.size) { best } else { Some(gap) }
    });
    let Some(gap) = narrowest else { return Ok(()) };
    let detail = format!(
        "more than {:.1e} elements would be needed to follow narrow faces, and one beside this edge asks for a size of {:.2e}: `remove-slivers` takes \
         such faces out, and `smallest` stops sizes from following them", least, gap.source.size
    );
    Err(Fault::new(TOO_MANY, Subject::Edge(gap.edge.number()), detail).at(gap.source.point))
}

/// A face is looked at in so many places along each of its parameters. The few that ask for the most don't count, since the surface may have no proper bend there.
const PLACES: usize = 24;
const DOUBTFUL: usize = 4;
const PIECES: usize = 16;
/// A face has to need this many times what the caller could use. It is a rough count.
const FAR: f64 = 5.0;

/// Refuses a model with a face that bends so wildly that following it takes far too many triangles, as one of a damaged file does. Even the rough skin would take minutes there. Surfaces with a
/// period bend evenly, or aren't looked at.
fn check_bends(geometry: &dyn Geometry, wishes: &Wishes, rules: &Rules) -> Result<(), Fault> {
    for face in geometry.topology().faces.ids() {
        let ranges = geometry.face_range(face);
        if ranges.iter().any(|range| range.period.is_some()) {
            continue;
        }
        let step = ranges.map(|range| (range.high - range.low) / PLACES as f64);
        let place = |i: usize, j: usize| [ranges[0].low + step[0] * (i as f64 + 0.5), ranges[1].low + step[1] * (j as f64 + 0.5)];
        // Triangles with equal sides, by the largest size that the bend here allows, or by the one that the rough skin would have
        let needed = |uv: [f64; 2], is_exact: bool| {
            let at = geometry.on_face(face, uv);
            let size = if is_exact { rules.on_face(face, &at) } else { rules.on_bend(bend_of_surface(&at, false)).min(rules.size) };
            4.0 / 3f64.sqrt() * length(cross(at.du, at.dv)) * step[0] * step[1] / (size * size)
        };
        let all = || (0..PLACES * PLACES).map(|k| place(k / PLACES, k % PLACES));
        let most = FAR * wishes.limit;
        if !(all().map(|uv| needed(uv, false)).sum::<f64>() > most) {
            continue;
        }
        let ring = outline(geometry, face);
        // The edges are only taken for polylines, so places near them may be beside the face.
        let is_inside = |uv: [f64; 2]| [[0.0, 0.0], [0.5, 0.0], [-0.5, 0.0], [0.0, 0.5], [0.0, -0.5]].iter().all(|by| is_within(&ring, [uv[0] + by[0] * step[0], uv[1] + by[1] * step[1]]));
        let mut counts: Vec<(f64, [f64; 2])> = all().filter(|&uv| is_inside(uv)).map(|uv| (needed(uv, true), uv)).collect();
        counts.sort_by(|a, b| b.0.total_cmp(&a.0));
        let sure = &counts[DOUBTFUL.min(counts.len())..];
        let count: f64 = sure.iter().map(|own| own.0).sum();
        if count > most {
            let at = geometry.on_face(face, sure[0].1);
            let detail = format!("about {:.0e} triangles would be needed to follow the bends of this surface, which asks for a size of {:.2e} here. No part bends like that, so the file may be damaged", count, rules.on_face(face, &at));
            return Err(Fault::new(TOO_MANY, Subject::Face(face.number()), detail).at(at.point));
        }
    }
    Ok(())
}

/// The edges of a face as short straight pieces in its parameters
fn outline(geometry: &dyn Geometry, face: Id<Face>) -> Vec<[[f64; 2]; 2]> {
    let mut pieces = Vec::new();
    for step in geometry.topology().faces[face].loops.iter().flat_map(|ring| &ring.edges) {
        let range = geometry.edge_range(step.edge);
        let at = |k: usize| geometry.project_to_face(face, geometry.on_edge(step.edge, range.low + (range.high - range.low) * k as f64 / PIECES as f64).point).uv;
        let points: Vec<[f64; 2]> = (0..=PIECES).map(at).collect();
        pieces.extend(points.windows(2).map(|ends| [ends[0], ends[1]]));
    }
    pieces
}

/// Whether a ray from a place leaves an outline more often than it comes in. Without an outline, the face is all of its surface.
fn is_within(outline: &[[[f64; 2]; 2]], at: [f64; 2]) -> bool {
    let crossings = outline.iter().filter(|[a, b]| (a[1] > at[1]) != (b[1] > at[1]) && at[0] < a[0] + (at[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0])).count();
    outline.is_empty() || crossings % 2 == 1
}

/// A fifth of the largest size that curvature asks for on a face. Of the parts tried, this gives curved elements the most room.
fn floor_at_tip(geometry: &dyn Geometry, face: Id<Face>, rules: &Rules) -> f64 {
    let ranges = geometry.face_range(face);
    let mut largest = 0.0f64;
    for i in 0..=4 {
        for j in 0..=4 {
            let uv = [(ranges[0], i), (ranges[1], j)].map(|(range, k)| range.low + (range.high - range.low) * k as f64 / 4.0);
            // At the tip itself, the parameters end in a point.
            if let Some([a, b]) = geometry.on_face(face, uv).bends() {
                largest = largest.max(rules.turn / a.abs().max(b.abs()));
            }
        }
    }
    0.2 * largest.min(rules.size)
}
