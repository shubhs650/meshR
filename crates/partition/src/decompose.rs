//! Looks for cuts until each solid can be swept

use arena::Id;
use fault::{Fault, Reason, Subject};
use geom_api::vector::{Vector, cross, distance, dot, length, scale, sub, unit};
use geom_api::{Body, BodyKind, Geometry};
use geom_model::{Draft, Model};
use geom_shape::{Basic, Curve, Kind, Path, Place, Surface};
use prep::Work;
use virtual_topo::Deviation;

use crate::lines::{Cutter, middle};
use crate::{Cut, cut};

/// No cuts were found that make all pieces simple.
pub const NO_CUTS: Reason = Reason("no-cuts-found");

/// Says of a solid how badly its elements would be shaped, where up to 1 is good enough, or why it can't be swept.
pub type Judge<'a> = &'a dyn Fn(&Model, Id<Body>) -> Result<f64, Fault>;

/// An edge has an inner corner if there is more material around it than this, in degrees.
pub(crate) const INNER: f64 = 205.0;

/// Faces go on into each other if the angle between them is less than this off a straight one, in degrees.
const EVEN: f64 = 5.0;

/// Two faces are square if the cosine between their normals is less than this: 5 degrees.
const SQUARE: f64 = 0.087;

/// A plane nearly touches a surface if the cosine between their normals is more than this: 25 degrees.
const ALONG: f64 = 0.906;

/// Faces are on one surface if they are this close to it, as a part of the model's diagonal.
const SAME: f64 = 1e-7;

/// Edges that turn less than this at a vertex, in degrees, go straight on.
const SMOOTH: f64 = 1.0;

/// The most cuts of a model
const MOST: usize = 200;

/// A place to cut from: an edge that had an inner corner, and the surface of one of its faces or one that is square to it, or two such edges with a
/// cone between them
struct Start {
    surface: Surface,
    paths: Vec<Path>,
    /// The edge where the cut has to end, if it leads from one edge to another
    towards: Option<Path>,
    /// What the surface is, for the report
    what: String,
}

/// How far a model is from a good one: the volume of the solids that can't be swept or only badly, that of those that can't at all, and how many
/// edges with inner corners these have
#[derive(Clone, Copy, Debug)]
struct Rest {
    volume: f64,
    stuck: f64,
    corners: usize,
    /// Of all faces. Short cuts across a wall are better than long ones along it.
    area: f64,
}

impl Rest {
    fn is_less(&self, other: &Rest, whole: f64) -> bool {
        let tiny = 1e-6 * whole;
        for (own, other) in [(self.volume, other.volume), (self.stuck, other.stuck)] {
            if (own - other).abs() > tiny {
                return own < other;
            }
        }
        if self.corners != other.corners { self.corners < other.corners } else { self.area < other.area * (1.0 - 1e-6) }
    }
}

/// A face's normal at a place of one of its edges, and the direction that leads from there into the face. The loop of the face has the edge as in `step`.
fn beside(draft: &Draft, face: usize, (edge, is_forward): (usize, bool), t: f64) -> Option<(Vector, Vector)> {
    let on = draft.edges[edge].path.at(t);
    let surface = &draft.faces[face].surface;
    let normal = unit(surface.at(surface.project(on.point).uv).normal)?;
    let inward = unit(cross(normal, on.first))?;
    Some((normal, if is_forward { inward } else { scale(inward, -1.0) }))
}

/// The greatest angle of material at an edge of a solid, at some places along it
pub(crate) fn angle_at(draft: &Draft, sides: &[(usize, bool)], edge: usize) -> Option<(f64, [usize; 2])> {
    let mut faces = Vec::new();
    for &(face, is_out) in sides {
        faces.extend(draft.faces[face].loops.iter().flatten().filter(|step| step.0 == edge).map(|&step| (face, is_out, step)));
    }
    let [one, other] = faces[..] else { return None };
    let path = &draft.edges[edge].path;
    let range = path.range();
    let most = (0..5).filter_map(|k| {
        let t = range.low + (range.high - range.low) * (k as f64 + 0.5) / 5.0;
        let ((normal, a), (_, b)) = (beside(draft, one.0, one.2, t)?, beside(draft, other.0, other.2, t)?);
        let into = scale(normal, if one.1 { -1.0 } else { 1.0 });
        let angle = dot(b, into).atan2(dot(b, a)).to_degrees();
        Some(if angle < 0.0 { angle + 360.0 } else { angle })
    }).fold(0.0, f64::max);
    Some((most, [one.0, other.0]))
}

/// The surface that goes through a circle or a line square to a plane
fn square_to(normal: Vector, path: &Path) -> Option<Surface> {
    let plain = path.plain(1e-6 * path_size(path))?;
    let at = plain.at(plain.range().low);
    match plain.curve() {
        Curve::Line { .. } => {
            let z = cross(normal, at.first);
            Some(Surface::Basic(Basic { place: Place::along(at.point, z, at.first)?, kind: Kind::Plane }))
        }
        Curve::Ellipse { place, radii: [a, b] } if a == b && dot(place.z, normal).abs() > 0.999_999 => {
            Some(Surface::Basic(Basic { place: place.clone(), kind: Kind::Cylinder { radius: *a } }))
        }
        _ => None,
    }
}

/// The plane in which a closed curve lies, unless it nearly touches one of two surfaces with these normals, or is one of them
fn plane_of(path: &Path, normals: [Vector; 2]) -> Option<Surface> {
    path.range().period?;
    let plain = path.plain(1e-6 * path_size(path))?;
    let Curve::Ellipse { place, .. } = plain.curve() else { return None };
    let is_near = normals.iter().any(|&normal| dot(place.z, normal).abs() > ALONG);
    (!is_near).then(|| Surface::Basic(Basic { place: place.clone(), kind: Kind::Plane }))
}

/// The cone through two circles around one axis, unless it nearly touches a face. Each circle comes with the directions from its middle into the two
/// faces there.
fn cone_between([one, other]: [&(Path, [Vector; 2]); 2]) -> Option<Surface> {
    let circle = |path: &Path| {
        path.range().period?;
        match path.plain(1e-6 * path_size(path))?.curve() {
            Curve::Ellipse { place, radii: [a, b] } if (a - b).abs() <= 1e-9 * a.abs() => Some((place.clone(), *a)),
            _ => None,
        }
    };
    let ((place, radius), (top, wide)) = (circle(&one.0)?, circle(&other.0)?);
    let way = sub(top.origin, place.origin);
    let high = dot(way, place.z);
    let aside = length(sub(way, scale(place.z, high)));
    let near = 1e-6 * (radius + wide);
    if dot(place.z, top.z).abs() < 0.999_999 || aside > near || high.abs() <= near || (radius - wide).abs() <= near {
        return None;
    }
    let is_near = [(one, other), (other, one)].into_iter().any(|((path, ways), (beyond, _))| {
        let at = path.at(middle(path)).point;
        unit(sub(beyond.at(beyond.project(at).t).point, at)).is_none_or(|across| ways.iter().any(|&way| dot(across, way) > ALONG))
    });
    (!is_near).then(|| Surface::Basic(Basic { place, kind: Kind::Cone { radius, slope: (wide - radius) / high } }))
}

fn path_size(path: &Path) -> f64 {
    path.parameters().windows(2).map(|pair| distance(path.at(pair[0]).point, path.at(pair[1]).point)).sum()
}

/// Whether another surface goes along paths on this one
fn is_same(surface: &Surface, other: &Surface, paths: &[Path], near: f64) -> bool {
    let normal = |surface: &Surface, at: Vector| unit(surface.at(surface.project(at).uv).normal);
    paths.iter().all(|path| path.parameters().into_iter().map(|t| path.at(t).point).all(|at| {
        other.project(at).distance <= near && matches!((normal(surface, at), normal(other, at)), (Some(a), Some(b)) if dot(a, b).abs() > 0.999_999)
    }))
}

/// All places to cut from in some solids
fn starts(draft: &Draft, bodies: &[usize]) -> Vec<Start> {
    let mut starts: Vec<Start> = Vec::new();
    for &body in bodies {
        let sides: Vec<(usize, bool)> = draft.bodies[body].shells.iter().flatten().copied().collect();
        // Any surface will do to learn about edges and sizes.
        let Some(first) = sides.first() else { continue };
        let cutter = Cutter::new(draft, body, &draft.faces[first.0].surface);
        let mut inner: Vec<(usize, (Path, [Vector; 2]))> = Vec::new();
        for edge in cutter.edges() {
            let Some((angle, faces)) = angle_at(draft, &sides, edge) else { continue };
            // Where a head begins at a shell, nothing may be across from the edge.
            let is_smooth = (angle - 180.0).abs() < EVEN;
            if angle < INNER && !is_smooth {
                continue;
            }
            let path = &draft.edges[edge].path;
            let at = path.at(middle(path)).point;
            let normals = faces.map(|face| unit(draft.faces[face].surface.at(draft.faces[face].surface.project(at).uv).normal).unwrap_or([0.0; 3]));
            if !is_smooth {
                let way = |face: usize| {
                    let step = draft.faces[face].loops.iter().flatten().find(|step| step.0 == edge)?;
                    beside(draft, face, *step, middle(path)).map(|found| found.1)
                };
                if let [Some(a), Some(b)] = faces.map(way) {
                    inner.push((edge, (path.clone(), [a, b])));
                }
            }
            let is_square = dot(normals[0], normals[1]).abs() < SQUARE;
            let is_plane = |face: usize| matches!(&draft.faces[face].surface, Surface::Basic(Basic { kind: Kind::Plane, .. }));
            let mut found: Vec<(Surface, String)> = Vec::new();
            for side in (0..2).filter(|_| !is_smooth) {
                let (own, other) = (faces[side], faces[1 - side]);
                // A slope that goes on under a flat face makes sharp elements there. One that is square to it doesn't.
                let square = if !is_square && is_plane(other) && !is_plane(own) { square_to(normals[1 - side], path) } else { None };
                let what = match &square {
                    Some(_) => format!("square to {} at {}", draft.faces[other].name, draft.edges[edge].name),
                    None => format!("along {}", draft.faces[own].name),
                };
                found.push((square.unwrap_or_else(|| draft.faces[own].surface.clone()), what));
            }
            if let Some(plane) = plane_of(path, normals) {
                found.push((plane, format!("in the plane of {}", draft.edges[edge].name)));
            }
            for (surface, what) in found {
                let is_known = |start: &&mut Start| is_same(&surface, &start.surface, std::slice::from_ref(path), cutter.near) && is_same(&start.surface, &surface, &start.paths[..1], cutter.near);
                match starts.iter_mut().find(is_known) {
                    Some(start) => start.paths.push(path.clone()),
                    None => starts.push(Start { surface, paths: vec![path.clone()], towards: None, what }),
                }
            }
        }
        for (k, (edge, one)) in inner.iter().enumerate() {
            for (beyond, other) in &inner[k + 1..] {
                if let Some(surface) = cone_between([one, other]) {
                    let what = format!("on a cone from {} to {}", draft.edges[*edge].name, draft.edges[*beyond].name);
                    starts.push(Start { surface, paths: vec![one.0.clone()], towards: Some(other.0.clone()), what });
                }
            }
        }
    }
    starts
}

/// A model with what is left to do in each solid
struct Judged {
    draft: Draft,
    /// None if a solid can't be swept, or how badly its elements would be shaped
    strain: Vec<Option<f64>>,
    volumes: Vec<f64>,
    rest: Rest,
}

fn judged(mut draft: Draft, bodies: &dyn Fn(&str) -> bool, judge: Judge) -> Option<Judged> {
    draft.settle().ok()?;
    // The draft goes on knowing what everything stands for in the model before all cuts.
    let finished = draft.clone().finish().ok()?;
    if !finished.open.is_empty() {
        return None;
    }
    let model = finished.model;
    let mut all = Judged { draft, strain: Vec::new(), volumes: Vec::new(), rest: Rest { volume: 0.0, stuck: 0.0, corners: 0, area: 0.0 } };
    let topology = model.topology();
    all.rest.area = topology.faces.ids().map(|face| model.area(face).value).sum();
    for body in topology.bodies.ids() {
        let volume = model.volume(body).value;
        let is_mine = topology.bodies[body].kind == BodyKind::Solid && bodies(&topology.bodies[body].name);
        let strain = if is_mine { judge(&model, body).ok() } else { Some(0.0) };
        if strain.is_none_or(|strain| strain > 1.0) {
            all.rest.volume += volume;
        }
        match strain {
            None => {
                all.rest.stuck += volume;
                let sides: Vec<(usize, bool)> = all.draft.bodies[body.index()].shells.iter().flatten().copied().collect();
                let mut edges: Vec<usize> = sides.iter().flat_map(|side| all.draft.faces[side.0].loops.iter().flatten()).map(|step| step.0).collect();
                edges.sort();
                edges.dedup();
                all.rest.corners += edges.into_iter().filter(|&edge| angle_at(&all.draft, &sides, edge).is_some_and(|found| found.0 >= INNER)).count();
            }
            Some(_) => {}
        }
        all.strain.push(strain);
        all.volumes.push(volume);
    }
    Some(all)
}

/// Cuts solids until each one can be swept, by one step of the work, and says what it did. Solids whose names begin with that of one of `bodies` are
/// its pieces. What can be swept already stays as it is.
pub fn decompose(work: &mut Work, bodies: &[usize], judge: Judge) -> Result<Vec<String>, Fault> {
    let is_simple = |work: &Work| bodies.iter().all(|&body| judge(work.model(), Id::new(body)).is_ok_and(|strain| strain <= 1.0));
    if is_simple(work) {
        return Ok(Vec::new());
    }
    // Files often have edges on surfaces and vertices on curves that go straight on there. Nothing is across from them.
    let [low, high] = work.model().bounds();
    work.merge_same_faces(SAME * distance(low, high));
    work.merge_smooth_edges(SMOOTH);
    if is_simple(work) {
        return Ok(Vec::new());
    }
    let draft = work.model().draft();
    let names: Vec<String> = bodies.iter().map(|&body| draft.bodies[body].name.clone()).collect();
    let is_mine = |name: &str| names.iter().any(|own| name.strip_prefix(own.as_str()).is_some_and(|rest| rest.is_empty() || rest.starts_with('/')));
    let starts = starts(&draft, bodies);
    let mut now = judged(draft, &is_mine, judge).ok_or_else(|| Fault::new(NO_CUTS, Subject::Request, String::from("the model isn't closed")))?;
    let whole: f64 = now.volumes.iter().sum();
    let mut done: Vec<String> = Vec::new();
    // Solids whose elements will be shaped badly, and no cut helps
    let mut given_up: Vec<String> = Vec::new();
    while now.rest.volume > 0.0 && done.len() < MOST {
        let mut best: Option<(Judged, String)> = None;
        // One solid after the other, since a cut hardly matters to those beside it
        let is_open = |body: &usize| now.strain[*body].is_none_or(|strain| strain > 1.0) && !given_up.contains(&now.draft.bodies[*body].name);
        let Some(body) = (0..now.strain.len()).find(is_open) else { break };
        let is_stuck = now.strain[body].is_none();
        for start in &starts {
            let cutter = Cutter::new(&now.draft, body, &start.surface);
            let on = |from: &Path, edge: usize| {
                let path = &now.draft.edges[edge].path;
                let places = [0.2, 0.5, 0.8].map(|part| path.at(path.range().low + part * (path.range().high - path.range().low)).point);
                places.iter().all(|&at| from.project(at).distance <= cutter.near)
            };
            let edges: Vec<usize> = cutter.edges().into_iter().filter(|&edge| start.paths.iter().any(|from| on(from, edge))).collect();
            let towards: Vec<usize> = start.towards.iter().flat_map(|to| cutter.edges().into_iter().filter(|&edge| on(to, edge))).collect();
            if start.towards.is_some() && towards.is_empty() {
                continue;
            }
            // Or from where it ended, on what a cut before this one parted from it
            let is_end = |vertex: &usize| {
                let at = now.draft.vertices[*vertex].point;
                let ends = start.paths.iter().filter(|path| path.range().period.is_none()).flat_map(|path| [path.range().low, path.range().high].map(|t| path.at(t).point));
                ends.into_iter().any(|end| distance(end, at) <= cutter.near)
            };
            let mut vertices: Vec<usize> = if edges.is_empty() { cutter.edges().into_iter().flat_map(|edge| now.draft.edges[edge].ends).filter(is_end).collect() } else { Vec::new() };
            vertices.sort();
            vertices.dedup();
            if edges.is_empty() && vertices.is_empty() {
                continue;
            }
            let mut draft = now.draft.clone();
            if cut(&mut draft, body, &Cut { surface: start.surface.clone(), edges, vertices, towards }).is_err() {
                continue;
            }
            let Some(next) = judged(draft, &is_mine, judge) else { continue };
            let is_better = match &best {
                Some((best, _)) => next.rest.is_less(&best.rest, whole),
                // A body that can't be swept may need several cuts before that shows.
                None => is_stuck || next.rest.is_less(&now.rest, whole),
            };
            if is_better {
                best = Some((next, start.what.clone()));
            }
        }
        let Some((next, what)) = best else {
            if is_stuck {
                break;
            }
            given_up.push(now.draft.bodies[body].name.clone());
            continue;
        };
        now = next;
        done.push(what);
    }
    if now.rest.stuck > 0.0 {
        let body = now.strain.iter().position(|strain| strain.is_none()).expect("one can't be swept");
        let finished = now.draft.clone().finish()?;
        let fault = judge(&finished.model, Id::new(body)).err().expect("it can't be swept");
        let detail = format!("{} cuts at inner corners leave a piece that can't be swept: {}", done.len(), fault.detail);
        return Err(Fault { reason: NO_CUTS, detail, ..fault });
    }
    if !done.is_empty() {
        let mut result = Some(now.draft);
        work.apply("cut-corners", &mut |draft| {
            *draft = result.take().expect("it runs once");
            Ok(Deviation::default())
        })?;
    }
    Ok(done)
}
