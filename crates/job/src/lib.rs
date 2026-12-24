//! Does what a job file says: reads the geometry, prepares it, and meshes it. `docs/FORMAT.md` describes the file.
//!
//! Nothing here opens a file. `programs/meshr.rs` does that, and passes on the text.

mod list;
mod parse;
mod select;

pub use list::{describe, summary};
pub use parse::{BAD_JOB, Job, Kinds, Length, Step, read};
pub use select::{Kind, NOTHING_SELECTED, NOT_CLEAR, Rule, Selection, place_of, select};

use checked::{Checked, Trouble, mesh_checked};
use fault::{BAD_REQUEST, Fault, Subject};
use geom_api::Geometry;
use geom_api::vector::distance;
use geom_model::Model;
use mesh_core::{Entity, Group};
use pipeline::Request;
use prep::Work;
use survey::Wishes;

use crate::select::{edge, face, name_of, vertex};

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
}

impl Prepared {
    pub fn model(&self) -> &Model {
        self.work.model()
    }
}

/// Reads the geometry, in a unit if there is one, and does nothing with it. Its solids may be open.
pub fn load(geometry: &[u8], unit: Option<(&str, f64)>) -> Result<Prepared, Fault> {
    let import = geom_source::read_open(geometry, unit)?;
    let work = Work::new(import.model, import.open);
    let (unit, metres, uncertainty, notes) = (import.unit, import.metres, import.uncertainty, import.notes);
    Ok(Prepared { work, unit, metres, uncertainty, notes, done: Vec::new() })
}

fn faults<T>(failed: Vec<(T, Fault)>) -> Vec<Fault> {
    failed.into_iter().map(|(_, fault)| fault).collect()
}

/// Does one step, and says what came of it.
fn act(work: &mut Work, step: &Step) -> Result<(String, Vec<Fault>), Fault> {
    let before = work.changes().len();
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
    };
    let changes: Vec<String> = work.changes()[before..].iter().map(|change| change.to_string()).collect();
    Ok((if changes.is_empty() { String::from("nothing to do") } else { changes.join("; ") }, left))
}

/// Reads the geometry and does all steps. If one can't be done, the fault names its line.
pub fn prepare(job: &Job, geometry: &[u8]) -> Result<Prepared, Fault> {
    let mut prepared = load(geometry, job.unit.as_ref().map(|unit| (unit.0.as_str(), unit.1)))?;
    for (line, step) in &job.steps {
        let (what, left) = act(&mut prepared.work, step).map_err(|fault| Fault { detail: format!("line {} of the job: {}", line, fault.detail), ..fault })?;
        prepared.done.push(Done { line: *line, what, left });
    }
    Ok(prepared)
}

/// What the mesh should be like, by the job's sizes for the model as it is now
pub fn request(job: &Job, prepared: &Prepared) -> Result<Request, Fault> {
    let model = prepared.model();
    let [low, high] = model.bounds();
    let length = |length: Length| match length {
        Length::Own(length) => length,
        Length::Part(part) => part * distance(low, high),
    };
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
        let found = select(model, prepared.work.groups(), selection)
            .map_err(|fault| Fault { detail: format!("line {} of the job: {}", line, fault.detail), ..fault })?;
        for number in found {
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
        _ => None,
    };
    let groups = prepared.work.groups().iter().map(|group| Group { name: group.name.clone(), members: group.members.iter().filter_map(entity).collect() });
    Ok(Request { order: job.order, limit: job.limit, groups: groups.collect(), ..Request::with(wishes) })
}

fn set<T: PartialEq>(sizes: &mut Vec<(T, f64)>, entity: T, size: f64) {
    match sizes.iter_mut().find(|known| known.0 == entity) {
        Some(known) => known.1 = size,
        None => sizes.push((entity, size)),
    }
}

/// Meshes the prepared model. Only what the checker accepts comes back.
pub fn mesh(job: &Job, prepared: &Prepared) -> Result<Checked, Trouble> {
    if let Some(open) = prepared.work.open().first() {
        return Err(Trouble::Fault(named(prepared.model(), open.clone())));
    }
    let request = request(job, prepared).map_err(Trouble::Fault)?;
    mesh_checked(prepared.model(), &request).map_err(|trouble| explained(prepared.model(), trouble))
}

/// The mesh as a VTK file
pub fn vtk(checked: &Checked) -> String {
    io::vtk(&checked.made.mesh)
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
        (_, Trouble::Fault(fault)) => Trouble::Fault(named(model, fault)),
        (_, trouble) => trouble,
    }
}

/// Whether the shape of something was in the way, and not the request
fn is_about_shape(trouble: &Trouble) -> bool {
    match trouble {
        Trouble::Refused(_) => true,
        Trouble::Fault(fault) => !matches!(fault.subject, Subject::Request) && fault.reason != fault::NOT_SUPPORTED,
    }
}
