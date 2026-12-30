//! Does what a job file says: reads the geometry, prepares it, and meshes it. `docs/FORMAT.md` describes the file.
//!
//! Nothing here opens a file. `programs/meshr.rs` does that, and passes on the text.

mod auto;
mod hints;
mod joints;
mod list;
mod parse;
mod select;

pub use auto::another;
pub use hints::{hints, offers};
pub use joints::joints;
pub use list::{describe, sections, summary, words};
pub use parse::{BAD_JOB, Cutter, Job, Joint, Kinds, Length, Overlapping, Role, Step, read};
pub use select::{Kind, NOTHING_SELECTED, NOT_CLEAR, Rule, Selection, place_of, select};

use arena::Id;
use assembly::Side;
use checked::{Checked, Trouble, mesh_checked};
use fault::{BAD_REQUEST, Fault, Subject};
use geom_api::{Body, BodyKind, Geometry, located};
use geom_api::vector::distance;
use geom_model::Model;
use geom_shape::{Basic, Place, Surface};
use mesh_core::{Entity, Group, Mesh};
use pipeline::{Filling, Plan, Request, Steps, Tied};
use planner::Filled;
use prep::Work;
use section::Section;
use survey::Wishes;

use crate::select::{body, edge, face, name_of, vertex, within};

/// What came of a line that changes the model or names a part of it
#[derive(Clone, Debug)]
pub struct Done {
    pub line: u32,
    pub what: String,
    /// What the step couldn't do, although its rule asks for it
    pub left: Vec<Fault>,
}

/// A model that is ready to be meshed, or as far as the steps went
pub struct Prepared {
    pub work: Work,
    /// The name of the unit of length, and its size
    pub unit: String,
    pub metres: f64,
    /// How exact the file says it is
    pub uncertainty: f64,
    /// What the reader of the file changed or left out
    pub notes: Vec<Fault>,
    pub done: Vec<Done>,
    /// What `auto` links, beside the job's own lines
    pub joints: Vec<(u32, Joint)>,
    /// The names of the solids that the planner cut
    pub cut: Vec<String>,
    /// The names of those that it would have cut if that didn't lead to far more elements
    pub spared: Vec<String>,
    /// The solids of which it made shells and beams, by their numbers in the file
    pub idealised: Vec<usize>,
}

impl Prepared {
    pub fn model(&self) -> &Model {
        self.work.model()
    }

    /// The same file after other steps
    fn with(&self, work: Work) -> Prepared {
        Prepared { work, unit: self.unit.clone(), metres: self.metres, uncertainty: self.uncertainty, notes: Vec::new(), done: Vec::new(), joints: Vec::new(), cut: Vec::new(), spared: Vec::new(), idealised: Vec::new() }
    }
}

/// Reads the geometry, in a unit if there is one, and does nothing with it. Its solids may be open. Vertices may be up to `tolerance` away from
/// their edges and edges from their faces, or as far as the reader allows without being asked.
pub fn load(geometry: &[u8], unit: Option<(&str, f64)>, tolerance: f64) -> Result<Prepared, Fault> {
    let import = geom_source::read_open(geometry, unit, tolerance)?;
    let work = Work::new(import.model, import.open);
    let (unit, metres, uncertainty, notes) = (import.unit, import.metres, import.uncertainty, import.notes);
    Ok(Prepared { work, unit, metres, uncertainty, notes, done: Vec::new(), joints: Vec::new(), cut: Vec::new(), spared: Vec::new(), idealised: Vec::new() })
}

fn faults<T>(failed: Vec<(T, Fault)>) -> Vec<Fault> {
    failed.into_iter().map(|(_, fault)| fault).collect()
}

/// A length, which may be a part of the model's diagonal
fn in_model(length: Length, model: &Model) -> f64 {
    let [low, high] = model.bounds();
    match length {
        Length::Own(length) => length,
        Length::Part(part) => part * distance(low, high),
    }
}

/// The bodies that a step means, or all solids
fn solids(work: &Work, selection: Option<&Selection>) -> Result<Vec<usize>, Fault> {
    let bodies: Vec<u32> = match selection {
        Some(selection) => select(work.model(), work.groups(), selection)?,
        None => {
            let all = &work.model().topology().bodies;
            all.ids().filter(|&body| all[body].kind == BodyKind::Solid).map(|body| body.number()).collect()
        }
    };
    if bodies.is_empty() {
        return Err(Fault::new(NOTHING_SELECTED, Subject::Request, String::from("there is no solid")));
    }
    Ok(bodies.into_iter().map(|body| body as usize).collect())
}

/// The surface of a cut
fn surface_of(cutter: &Cutter) -> Result<Surface, Fault> {
    let (origin, z, kind) = match *cutter {
        Cutter::Plane { point, normal } => (point, normal, geom_shape::Kind::Plane),
        Cutter::Cylinder { point, axis, radius } => (point, axis, geom_shape::Kind::Cylinder { radius }),
    };
    // Any direction across will do.
    let x = if z[0].abs() <= z[1].abs().min(z[2].abs()) { [1.0, 0.0, 0.0] } else if z[1].abs() <= z[2].abs() { [0.0, 1.0, 0.0] } else { [0.0, 0.0, 1.0] };
    let place = Place::along(origin, z, x).ok_or_else(|| Fault::new(BAD_REQUEST, Subject::Request, String::from("the cut has no direction")))?;
    Ok(Surface::Basic(Basic { place, kind }))
}

/// Does one step, and says what came of it. `size` is that of the elements, where it matters.
fn act(work: &mut Work, step: &Step, size: Option<Length>) -> Result<(String, Vec<Fault>), Fault> {
    let before = work.changes().len();
    if !matches!(step, Step::Group { .. } | Step::Shells { .. } | Step::Beams { .. }) {
        work.can_change()?;
    }
    // The members of a group that a step takes away on purpose can't hold it up.
    let faces = |work: &mut Work, selection: &Selection| -> Result<Vec<usize>, Fault> {
        let faces = select(work.model(), work.groups(), selection)?;
        if let Rule::Group(name) = &selection.rule {
            let own = work.groups().iter().find(|group| group.name.eq_ignore_ascii_case(name)).map(|group| group.name.clone());
            work.drop_group(&own.unwrap_or_default());
        }
        Ok(faces.into_iter().map(|face| face as usize).collect())
    };
    let left = match step {
        Step::Group { name, selection } => {
            let found = select(work.model(), work.groups(), selection)?;
            let members: Vec<Subject> = found.iter().map(|&number| selection.kind.subject(number)).collect();
            work.add_to_group(name, &members)?;
            return Ok((format!("group {}: {} of the {}", name, found.len(), selection.kind.plural()), Vec::new()));
        }
        Step::Sew(tolerance) => {
            work.sew(*tolerance)?;
            Vec::new()
        }
        Step::RemoveShortEdges(length) => faults(work.remove_short_edges(*length)),
        Step::RemoveSlivers(width) => faults(work.remove_slivers(*width)),
        Step::MergeEdges(turn) => faults(work.merge_smooth_edges(*turn)),
        Step::MergeFaces(tolerance) => faults(work.merge_same_faces(*tolerance)),
        Step::RemoveHoles(diameter) => faults(work.remove_features(prep::Kind::Hole, *diameter)),
        Step::RemoveBosses(diameter) => faults(work.remove_features(prep::Kind::Boss, *diameter)),
        Step::RemoveFillets(radius) => faults(work.remove_fillets(*radius)),
        Step::RemoveChamfers(width) => faults(work.remove_chamfers(*width)),
        Step::RemoveFeature(selection) => {
            let faces = faces(work, selection)?;
            work.remove_features_of(&faces)?;
            Vec::new()
        }
        Step::RemoveStrips(selection) => {
            let faces = faces(work, selection)?;
            work.remove_strips(&faces)?;
            Vec::new()
        }
        Step::Shells { taper, selection } => {
            let mut limits = idealise::Limits::default();
            limits.taper = taper.unwrap_or(limits.taper);
            let bodies = solids(work, selection.as_ref())?;
            assembly::note_touching(work, &bodies);
            idealise::shells(work, &bodies, &limits)?;
            Vec::new()
        }
        Step::Beams { selection } => {
            let bodies = solids(work, selection.as_ref())?;
            assembly::note_touching(work, &bodies);
            idealise::beams(work, &bodies, &idealise::Limits::default())?;
            Vec::new()
        }
        Step::Cut { by, selection } => {
            let bodies = solids(work, selection.as_ref())?;
            let what = if let Cutter::Plane { .. } = by { "cut by a plane" } else { "cut by a cylinder" };
            partition::cut_through(work, &bodies, &surface_of(by)?, what)?;
            Vec::new()
        }
        Step::CutAlong(selection) => {
            let faces: Vec<usize> = select(work.model(), work.groups(), selection)?.into_iter().map(|face| face as usize).collect();
            partition::cut_along(work, &faces)?;
            Vec::new()
        }
        Step::CutAround(selection) => {
            let faces: Vec<usize> = select(work.model(), work.groups(), selection)?.into_iter().map(|face| face as usize).collect();
            let tolerance = assembly::tolerance_of(work.model());
            partition::cut_around(work, &faces, tolerance)?;
            Vec::new()
        }
        Step::CutFrom { sides } => {
            let mut edges = |selection: &Selection| -> Result<Vec<usize>, Fault> {
                Ok(select(work.model(), work.groups(), selection)?.into_iter().map(|edge| edge as usize).collect())
            };
            let [from, to] = [edges(&sides[0])?, edges(&sides[1])?];
            partition::cut_from(work, &from, &to)?;
            Vec::new()
        }
        Step::CutLayers { way, selection } => {
            let bodies = solids(work, selection.as_ref())?;
            partition::cut_layers(work, &bodies, *way)?;
            Vec::new()
        }
        Step::CutCorners { is_partly, selection } => {
            let bodies = solids(work, selection.as_ref())?;
            let size = in_model(size.unwrap_or(Length::Part(0.05)), work.model());
            cut_corners(work, &bodies, size, partition::WORK, *is_partly)?.into_iter().collect()
        }
        Step::Share { within, selection } => {
            let bodies = solids(work, selection.as_ref())?;
            assembly::share(work, &bodies, within.unwrap_or_else(|| assembly::tolerance_of(work.model())))?;
            Vec::new()
        }
        Step::Unite { within, selection } => {
            let bodies = solids(work, selection.as_ref())?;
            assembly::unite(work, &bodies, within.unwrap_or_else(|| assembly::tolerance_of(work.model())))?;
            Vec::new()
        }
        Step::Overlap { how, within, selection, kept } => {
            let mut bodies = solids(work, selection.as_ref())?;
            let kept = kept.as_ref().map_or(Ok(Vec::new()), |kept| solids(work, Some(kept)))?;
            bodies.extend(kept.iter().copied().filter(|body| !bodies.contains(body)).collect::<Vec<usize>>());
            let tolerance = within.unwrap_or_else(|| assembly::tolerance_of(work.model()));
            if matches!(how, Overlapping::Keep | Overlapping::KeepTouching) {
                let is_touching = *how == Overlapping::KeepTouching;
                let count = partition::keep_overlaps(work, &bodies, tolerance, is_touching);
                let known = match count {
                    0 => String::from("no two of which surely are in the same place"),
                    1 => String::from("two of which are in the same place somewhere"),
                    _ => format!("{} pairs of which are in the same place somewhere", count),
                };
                let what = if is_touching { "overlap keep touching" } else { "overlap keep" };
                return Ok((format!("{}: {} solids are meshed by themselves where they meet, {}", what, bodies.len(), known), Vec::new()));
            }
            let parts = partition::part_overlaps(work, &bodies, &kept, tolerance)?;
            // Where nothing was left of one, there is nothing to unite.
            let shared = work.model().topology().all_sides().into_iter().any(|sides| sides.iter().all(|body| body.is_some_and(|body| parts.contains(&body.index()))));
            if *how == Overlapping::Unite && shared {
                assembly::unite(work, &parts, tolerance)?;
            }
            Vec::new()
        }
        Step::Auto { .. } => return Err(Fault::new(BAD_REQUEST, Subject::Request, String::from("`auto` stands for other steps"))),
        Step::Tie { within, sides } => {
            let side = |selection: &Selection| -> Result<Side, Fault> {
                let found = select(work.model(), work.groups(), selection)?.into_iter().map(|number| number as usize).collect();
                Ok(if selection.kind == Kind::Body { Side { bodies: found, faces: Vec::new() } } else { Side { bodies: Vec::new(), faces: found } })
            };
            let [one, other] = [side(&sides[0])?, side(&sides[1])?];
            assembly::tie(work, [&one, &other], within.unwrap_or_else(|| assembly::tolerance_of(work.model())))?;
            Vec::new()
        }
    };
    let changes: Vec<String> = work.changes()[before..].iter().map(|change| change.to_string()).collect();
    Ok((if changes.is_empty() { String::from("nothing to do") } else { changes.join("; ") }, left))
}

/// What a solid lacks that can't be swept without it, as the search for cuts wants to know it
pub fn lacking(model: &Model, body: Id<Body>) -> Vec<partition::Lack> {
    pipeline::lacking(model, body).into_iter().map(|lack| match lack {
        pipeline::Lack::Vertices(list) => partition::Lack::Vertices(list.into_iter().map(|own| (own.edge, own.at)).collect()),
        pipeline::Lack::Lines(list) => partition::Lack::Lines(list.into_iter().map(|own| partition::Line { edge: own.edge, faces: own.faces, places: own.places }).collect()),
    }).collect()
}

/// The scaled Jacobian of the worst corner if solids are meshed with hexahedra and wedges of a size, or none if that can't be done
fn worst(model: &Model, size: f64) -> Option<f64> {
    let request = Request { filling: Filling::HexesAndWedges, ..Request::new(size) };
    checked::mesh_checked(model, &request).ok()?.accepted.solid.map(|solid| solid.quality.scaled_jacobian.value)
}

/// Cuts solids so that the pieces can be swept with elements of a size. With `is_partly` that may leave some that can't, and what comes back tells of these.
fn cut_corners(work: &mut Work, bodies: &[usize], size: f64, most: usize, is_partly: bool) -> Result<Option<Fault>, Fault> {
    // Sides with the same steps all around come first, since the layers between them are the better ones.
    let even = |model: &Model, body: Id<Body>| pipeline::strain(model, body, size, Steps::Even);
    let judge = |model: &Model, body: Id<Body>| pipeline::strain(model, body, size, Steps::Any);
    let names: Vec<String> = bodies.iter().map(|&body| work.model().topology().bodies[Id::new(body)].name.clone()).collect();
    let together = partition::Together { fits: &|model| pipeline::fits_together(model, size), count: &|model| pipeline::count(model, size), worst: &|model| worst(model, size) };
    partition::cut_corners_to_fit(work, bodies, &[&even, &judge], &lacking, together, most, is_partly)?;
    let model = work.model();
    let all = model.topology();
    let pieces: Vec<Id<Body>> = all.bodies.ids().filter(|&body| all.bodies[body].kind == BodyKind::Solid && names.iter().any(|name| auto::is_piece(&all.bodies[body].name, name))).collect();
    let volume = |bodies: &[Id<Body>]| -> f64 { bodies.iter().map(|&body| model.volume(body).value).sum() };
    let stuck: Vec<Id<Body>> = pieces.iter().copied().filter(|&body| judge(model, body).is_err()).collect();
    let Some(largest) = stuck.iter().copied().max_by(|&one, &other| volume(&[one]).total_cmp(&volume(&[other]))) else { return Ok(None) };
    let why = judge(model, largest).err().expect("it can't be swept");
    let detail = format!("{} of {} pieces with {:.1}% of the volume can't be swept. The largest: {}", stuck.len(), pieces.len(), 100.0 * volume(&stuck) / volume(&pieces), why.detail);
    Ok(Some(Fault { reason: partition::NO_CUTS, detail, ..why }))
}

/// Reads the geometry and does all steps. If one can't be done, the fault names its line.
pub fn prepare(job: &Job, geometry: &[u8]) -> Result<Prepared, Fault> {
    crew::begin("reading the geometry");
    // Sewing lets gaps pass that the reader wouldn't, and the reader comes before all steps.
    let tolerance = job.steps.iter().filter_map(|(_, step)| if let Step::Sew(tolerance) = step { Some(*tolerance) } else { None }).fold(0.0, f64::max);
    let mut prepared = load(geometry, job.unit.as_ref().map(|unit| (unit.0.as_str(), unit.1)), tolerance)?;
    crew::begin("the steps of the job");
    for (line, step) in &job.steps {
        let done = match step {
            Step::Auto { within, selection } => auto::choose(job, &mut prepared, *line, *within, selection.as_ref()).map(|()| Vec::new()),
            _ => act(&mut prepared.work, step, job.size).map(|(what, left)| vec![Done { line: *line, what, left }]),
        };
        prepared.done.extend(done.map_err(|fault| Fault { detail: format!("line {} of the job: {}", line, fault.detail), ..fault })?);
    }
    if job.is_auto {
        auto::cut(job, &mut prepared, &[])?;
    }
    Ok(prepared)
}

/// What the mesh should be like, by the job's sizes for the model as it is now
pub fn request(job: &Job, prepared: &Prepared) -> Result<Request, Fault> {
    let model = prepared.model();
    let length = |length: Length| in_model(length, model);
    let Some(size) = job.size else {
        return Err(Fault::new(BAD_REQUEST, Subject::Request, String::from("the job has no `size` for the elements")));
    };
    let mut wishes = Wishes::new(length(size));
    wishes.smallest = job.smallest.map_or(wishes.smallest, length);
    wishes.growth = job.growth.unwrap_or(wishes.growth);
    wishes.turn = job.turn.unwrap_or(wishes.turn);
    wishes.through = job.through.unwrap_or(wishes.through);
    wishes.across = job.across.unwrap_or(wishes.across);
    for (line, size, selection) in &job.sizes {
        for number in found(prepared, *line, selection)? {
            // The last line that names an entity counts.
            match selection.kind {
                Kind::Face => set(&mut wishes.faces, face(number), *size),
                Kind::Edge => set(&mut wishes.edges, edge(number), *size),
                Kind::Vertex => set(&mut wishes.vertices, vertex(number), *size),
                Kind::Body => return Err(Fault::new(BAD_REQUEST, Subject::Body(number), String::from("a body can't have a size of its own"))),
            }
        }
    }
    let entity = |member: &Subject| match *member {
        Subject::Body(number) => Some(Entity::Body(number)),
        Subject::Face(number) => Some(Entity::Face(number)),
        Subject::Edge(number) => Some(Entity::Edge(number)),
        Subject::Vertex(number) => Some(Entity::Vertex(number)),
        Subject::Back(number) => Some(Entity::Back(number)),
        _ => None,
    };
    let groups = prepared.work.groups().iter().map(|group| Group { name: group.name.clone(), members: group.members.iter().filter_map(entity).collect() });
    let mut request = Request { order: job.order, cells: job.cells, filling: job.filling, limit: job.limit, groups: groups.collect(), ..Request::with(wishes) };
    for (line, filling, selection) in &job.fillings {
        request.fillings.extend(found(prepared, *line, selection)?.into_iter().map(|number| (body(number), *filling)));
    }
    check_shapes(job, model, &request)?;
    let numbers = |side: &Vec<usize>| side.iter().map(|&face| face as u32).collect::<Vec<u32>>();
    request.ties = prepared.work.ties().iter().map(|tie| Tied { sides: tie.sides.each_ref().map(numbers), tolerance: tie.tolerance }).collect();
    request.loose = prepared.work.loose().bodies.iter().map(|&own| body(own as u32)).collect();
    give_sections(job, prepared, &mut request)?;
    joints::give_joints(job, prepared, &mut request)?;
    Ok(request)
}

/// What to ask of the pipeline
pub struct Ready {
    pub request: Request,
    /// What the planner chose to fill solids with, if the job leaves that to it
    pub filled: Vec<Filled>,
    /// If the planner made one
    plan: Option<Plan>,
}

impl Ready {
    /// What would come of it
    pub fn plan(&self, model: &Model) -> Result<Plan, Fault> {
        self.plan.clone().map_or_else(|| pipeline::plan(model, &self.request), Ok)
    }
}

/// The same, once nothing touches of which one doesn't know whether it is joined, with the planner's choices
pub fn ready(job: &Job, prepared: &Prepared) -> Result<Ready, Fault> {
    assembly::check_joined(&prepared.work)?;
    let mut request = request(job, prepared)?;
    joints::check_ends(prepared, &request)?;
    joints::check_touched(prepared, &request)?;
    let has_choice = job.is_auto || request.filling == pipeline::Filling::Mostly || request.fillings.iter().any(|own| own.1 == pipeline::Filling::Mostly);
    let (mut filled, mut plan) = if has_choice { planner::fill(prepared.model(), &mut request, job.is_auto)? } else { (Vec::new(), None) };
    let poor: Vec<Id<Body>> = filled.iter().filter(|own| job.poor.contains(&own.name)).map(|own| own.body).collect();
    if !poor.is_empty() {
        planner::lower(prepared.model(), &mut request, &mut filled, &poor, "its hexahedra were measured in an earlier try, and lean too much or are too narrow");
        plan = None;
    }
    Ok(Ready { request, filled, plan })
}

/// Whether `elements` has a shape for every body. Another one in its place would be a surprise.
fn check_shapes(job: &Job, model: &Model, request: &Request) -> Result<(), Fault> {
    let bodies = &model.topology().bodies;
    let shapes = |kind: BodyKind| match kind {
        BodyKind::Solid => (0, "a solid", "`tet4`, `tet10`, `hex8` or `hex20`"),
        BodyKind::Sheet => (1, "a sheet", "`tri3`, `tri6`, `quad4` or `quad8`"),
        BodyKind::Wire => (2, "a wire", "`line2` or `line3`"),
    };
    let has_own = |body: Id<Body>| request.fillings.iter().any(|own| own.0 == body);
    let Some(body) = bodies.ids().find(|&body| !job.shaped[shapes(bodies[body].kind).0] && !has_own(body)) else { return Ok(()) };
    let (_, what, shapes) = shapes(bodies[body].kind);
    let detail = format!("{} is {}, and `elements` has no shape for it. Those are {}", bodies[body].name, what, shapes);
    Err(located(model, Fault::new(BAD_REQUEST, Subject::Body(body.number()), detail)))
}

/// What a line of the job selects of the model as it is after all steps
fn found(prepared: &Prepared, line: u32, selection: &Selection) -> Result<Vec<u32>, Fault> {
    select(prepared.model(), prepared.work.groups(), selection)
        .map_err(|fault| Fault { detail: format!("line {} of the job: {}", line, fault.detail), ..fault })
}

/// Thicknesses, profiles and materials: those that a step found, and in their place those that lines of the job give
fn give_sections(job: &Job, prepared: &Prepared, request: &mut Request) -> Result<(), Fault> {
    let model = prepared.model();
    let all = model.topology();
    let mut faces: Vec<(Option<Section>, u32)> = (0..all.faces.len()).map(|face| (prepared.work.section_of_face(face).cloned(), 0)).collect();
    let mut edges: Vec<(Option<Section>, u32)> = (0..all.edges.len()).map(|edge| (prepared.work.section_of_edge(edge).cloned(), 0)).collect();
    // A line that names a body means the faces of a sheet or the edges of a wire.
    let parts = |kind: Kind, number: u32, wanted: Kind| -> Vec<u32> {
        let is_other = |body: BodyKind| if wanted == Kind::Edge { body != BodyKind::Wire } else { body != BodyKind::Sheet };
        if kind == Kind::Body && is_other(all.bodies[body(number)].kind) { Vec::new() } else { within(model, (kind, number), wanted) }
    };
    for (line, section, selection) in &job.sections {
        let is_beam = matches!(section, Section::Beam { .. } | Section::Truss { .. });
        let (wanted, list) = if is_beam { (Kind::Edge, &mut edges) } else { (Kind::Face, &mut faces) };
        for number in found(prepared, *line, selection)? {
            let own = parts(selection.kind, number, wanted);
            if own.is_empty() {
                let detail = format!("line {} of the job: {} has no {} for this", line, all.bodies[body(number)].name, wanted.plural());
                return Err(Fault::new(BAD_REQUEST, Subject::Body(number), detail));
            }
            own.into_iter().for_each(|part| list[part as usize].0 = Some(section.clone()));
        }
    }
    if let Some(name) = &job.material {
        request.materials = vec![name.clone()];
    }
    for (line, name, selection) in &job.materials {
        let material = request.materials.iter().position(|other| other == name).unwrap_or_else(|| {
            request.materials.push(name.clone());
            request.materials.len() - 1
        }) as u32;
        for number in found(prepared, *line, selection)? {
            // The material of a part of a solid would be lost without a word.
            let has_section = match selection.kind {
                Kind::Face => faces[number as usize].0.is_some(),
                Kind::Edge => edges[number as usize].0.is_some(),
                _ => true,
            };
            if !has_section {
                let detail = format!("line {} of the job: it has no section, and so no material of its own", line);
                return Err(Fault::new(BAD_REQUEST, selection.kind.subject(number), detail));
            }
            if selection.kind == Kind::Body {
                request.bodies.push((body(number), material));
            }
            if selection.kind != Kind::Edge {
                parts(selection.kind, number, Kind::Face).into_iter().for_each(|face| faces[face as usize].1 = material);
            }
            if selection.kind != Kind::Face {
                parts(selection.kind, number, Kind::Edge).into_iter().for_each(|edge| edges[edge as usize].1 = material);
            }
        }
    }
    request.faces = faces.into_iter().enumerate().filter_map(|(number, (section, material))| Some((face(number as u32), section?, material))).collect();
    request.edges = edges.into_iter().enumerate().filter_map(|(number, (section, material))| Some((edge(number as u32), section?, material))).collect();
    Ok(())
}

fn set<T: PartialEq>(sizes: &mut Vec<(T, f64)>, entity: T, size: f64) {
    match sizes.iter_mut().find(|known| known.0 == entity) {
        Some(known) => known.1 = size,
        None => sizes.push((entity, size)),
    }
}

/// Meshes the prepared model. Only what the checker accepts comes back.
pub fn mesh(job: &Job, prepared: &Prepared) -> Result<Checked, Trouble> {
    mesh_and_tell(job, prepared).map(|made| made.0)
}

/// The same, with what the planner chose to fill solids with, and those of its choices that had to change because the first one couldn't be meshed
pub fn mesh_and_tell(job: &Job, prepared: &Prepared) -> Result<(Checked, Vec<Filled>, Vec<Filled>), Trouble> {
    let model = prepared.model();
    let Ready { mut request, mut filled, .. } = ready(job, prepared).map_err(Trouble::Fault)?;
    let first = filled.clone();
    loop {
        let trouble = match mesh_checked(model, &request) {
            Ok(checked) => {
                if planner::fill_poor(model, &mut request, &mut filled, &checked.made.mesh) {
                    continue;
                }
                let changed = filled.into_iter().filter(|own| !first.contains(own)).collect();
                return Ok((checked, first, changed));
            }
            Err(trouble) => explained(model, trouble),
        };
        let fault = if let Trouble::Fault(fault) = &trouble { Some(fault) } else { None };
        let has_other = planner::fill_again(model, &mut request, &mut filled, fault, &trouble.to_string());
        if !has_other {
            return Err(trouble);
        }
    }
}

/// The mesh as a VTK file
pub fn vtk(mesh: &Mesh) -> String {
    io::vtk(mesh)
}

/// With the name in the file, by which a user finds the entity
fn named(model: &Model, fault: Fault) -> Fault {
    let (kind, number) = match fault.subject {
        Subject::Body(number) => (Kind::Body, number),
        Subject::Face(number) => (Kind::Face, number),
        Subject::Edge(number) => (Kind::Edge, number),
        _ => return fault,
    };
    let name = String::from(name_of(model, kind, number));
    if fault.detail.contains(&name) { fault } else { Fault { detail: format!("{}: {}", name, fault.detail), ..fault } }
}

/// If a surface folds back over itself, no mesh of it can be right, and that is what a user has to know. How meshing ended says less.
fn explained(model: &Model, trouble: Trouble) -> Trouble {
    let all = model.topology();
    let creased = all.faces.ids().find_map(|face| prep::crease(model, face).map(|at| (face, at)));
    match (creased, trouble) {
        (Some((face, at)), trouble) if is_about_shape(&trouble) => {
            let detail = format!("the surface of {} folds back over itself here, and meshing ended with: {}", all.faces[face].name, trouble);
            Trouble::Fault(Fault::new(prep::CREASED_SURFACE, Subject::Face(face.number()), detail).at(at))
        }
        (_, Trouble::Fault(fault)) => Trouble::Fault(ridged(model, &fault).unwrap_or_else(|| named(model, fault))),
        (_, trouble) => trouble,
    }
}

/// A ridge that turns by this many degrees can't be within a triangle.
const RIDGE: f64 = 40.0;

/// What is wrong with the face of a fault, if it has a sharp ridge where its file should have an edge
fn ridged(model: &Model, fault: &Fault) -> Option<Fault> {
    let face = model.topology().faces.ids().find(|face| fault.subject == Subject::Face(face.number()))?;
    let (at, turn) = prep::ridge(model, face).filter(|ridge| ridge.1 > RIDGE)?;
    let detail = format!(
        "the surface of {} turns by {:.0} degrees at once here, where the file should have an edge between two faces, and meshing ended with: {}",
        model.topology().faces[face].name, turn, fault
    );
    Some(Fault::new(prep::CREASED_SURFACE, fault.subject.clone(), detail).at(at))
}

/// Whether the shape of something was in the way, and not the request
fn is_about_shape(trouble: &Trouble) -> bool {
    match trouble {
        Trouble::Refused(_) => true,
        Trouble::Fault(fault) => !matches!(fault.subject, Subject::Request) && fault.reason != fault::NOT_SUPPORTED,
    }
}
