//! The command line: `meshr COMMAND ...`. `docs/FORMAT.md` describes job files.
//!
//!   meshr inspect FILE [bodies] [faces] [edges] [vertices]     what a STEP file holds and what is wrong with it, with lists of its entities
//!   meshr prepare JOB [bodies] [faces] [edges] [vertices]      do the job's steps, and say what they changed
//!   meshr plan JOB                                             and say how the job would be meshed, without doing it
//!   meshr mesh JOB                                             and mesh it, and write the outputs that the job names
//!   meshr check MESH [INPUT]                                   check a native mesh file, and an Abaqus file against it
//!   meshr convert MESH OUTPUT [SOLVER]                         check a native mesh file, and write it as an output of a job would be
//!
//! These come before the command. None of them changes what a run makes:
//!   --threads N     work on so many threads, in place of all processors
//!   --time S        end the run after so many seconds, with `out-of-time`
//!   --memory MB     end the run when it needs more, with `too-much-memory`. Without this, that is what the machine has free, less a twentieth.
//!
//! It exits with 0 if all went well, 1 if something is refused, 2 if a command or a file can't be used, and 3 if the checker refuses what the
//! engine made, which is a bug. What it prints is the same each time, and how long each part took goes to the standard error.
use std::process::ExitCode;
use std::time::Instant;

use checked::{Checked, Kept, Trouble};
use crew::Over;
use fault::{Fault, OUT_OF_TIME, Subject, TOO_MUCH_MEMORY};
use geom_api::{BodyKind, Geometry};
use geom_api::vector::distance;
use job::{Job, Kind, Kinds, Prepared};
use pipeline::{Cells, Filling, Makeup};
use planner::Filled;
use prep::{Limits, diagnose};

const USAGE: &str = "usage: meshr inspect FILE [bodies] [faces] [edges] [vertices]
       meshr prepare JOB [bodies] [faces] [edges] [vertices]
       meshr plan JOB
       meshr mesh JOB
       meshr check MESH [INPUT]
       meshr convert MESH OUTPUT [abaqus|calculix]
Before the command:
       --threads N    how many may work, in place of all processors. The result is the same.
       --time S       the most seconds. A run that needs more ends with `out-of-time`.
       --memory MB    the most memory, in place of what the machine has free. A run that needs more ends with `too-much-memory`.";

/// Why there is no result
enum Stop {
    /// Wrong use, or a file that can't be read or written
    Usage(String),
    /// The checker refuses a file that isn't of this run
    Invalid(String),
    Trouble(Trouble),
}

impl From<Fault> for Stop {
    fn from(fault: Fault) -> Stop {
        Stop::Trouble(Trouble::Fault(fault))
    }
}

fn read(path: &str) -> Result<Vec<u8>, Stop> {
    std::fs::read(path).map_err(|error| Stop::Usage(format!("{}: {}", path, error)))
}

fn write(path: &str, text: &str) -> Result<(), Stop> {
    std::fs::write(path, text).map_err(|error| Stop::Usage(format!("{}: {}", path, error)))
}

/// A path that a job names, which starts where the job file is
fn beside(job: &str, path: &str) -> String {
    match job.rsplit_once('/') {
        Some((folder, _)) if !path.starts_with('/') => format!("{}/{}", folder, path),
        _ => String::from(path),
    }
}

fn read_job(path: &str) -> Result<(Job, Vec<u8>), Stop> {
    let text = read(path)?;
    let Ok(text) = std::str::from_utf8(&text) else { return Err(Stop::Usage(format!("{} isn't text", path))) };
    let job = job::read(text)?;
    let geometry = read(&beside(path, &job.geometry))?;
    Ok((job, geometry))
}

fn kinds(words: &[String]) -> Result<Vec<Kind>, Stop> {
    let all = [Kind::Body, Kind::Face, Kind::Edge, Kind::Vertex];
    let kind = |word: &String| all.into_iter().find(|kind| kind.plural() == word).ok_or_else(|| Stop::Usage(format!("`{}` is no kind of entity", word)));
    words.iter().map(kind).collect()
}

/// The model with the sections that it will have
fn introduce(job: &Job, prepared: &Prepared) -> Result<(), Stop> {
    println!("{}", job::summary(prepared));
    job::sections(job, prepared)?.iter().for_each(|section| println!("{}", section));
    job::joints(job, prepared)?.iter().for_each(|joint| println!("{}", joint));
    Ok(())
}

/// The model with its notes, lists and findings
fn show(prepared: &Prepared, kinds: &[Kind], size: f64) {
    println!("{}", job::summary(prepared));
    let model = prepared.model();
    let all = model.topology();
    for &kind in kinds {
        let count = match kind {
            Kind::Body => all.bodies.len(),
            Kind::Face => all.faces.len(),
            Kind::Edge => all.edges.len(),
            Kind::Vertex => all.vertices.len(),
        };
        for number in 0..count as u32 {
            println!("{}", job::describe(prepared, kind, number));
        }
    }
    for note in &prepared.notes {
        println!("note: {}", note);
    }
    let found = diagnose(model, prepared.metres, prepared.work.open(), Limits::for_size(size, prepared.uncertainty));
    for finding in &found {
        println!("found {}", finding.fault);
    }
    println!("{} findings for elements of {:.6} {}", found.len(), size, prepared.unit);
}

/// Without another wish, elements a twentieth as large as the model
fn usual_size(prepared: &Prepared) -> f64 {
    let [low, high] = prepared.model().bounds();
    distance(low, high) / 20.0
}

fn prepare(job: &Job, geometry: &[u8]) -> Result<Prepared, Stop> {
    let prepared = job::prepare(job, geometry)?;
    for done in &prepared.done {
        println!("line {}: {}", done.line, done.what);
        for fault in &done.left {
            println!("line {}: left as it is: {}", done.line, fault);
        }
    }
    Ok(prepared)
}

fn plan(job: &Job, prepared: &Prepared) -> Result<(), Stop> {
    let ready = job::ready(job, prepared)?;
    let (request, filled) = (&ready.request, &ready.filled);
    filled.iter().for_each(|own| println!("{}", own));
    for way in pipeline::ways(prepared.model(), request).into_iter().filter(|way| !filled.iter().any(|own| own.body == way.body)) {
        println!("body {}: {}", way.body.number(), way.what.map_or_else(|fault| format!("can't be swept: {}", fault), |what| what.0));
    }
    let plan = ready.plan(prepared.model())?;
    let mut fillings: Vec<&str> = Vec::new();
    for body in prepared.model().topology().bodies.ids().filter(|&body| prepared.model().topology().bodies[body].kind == BodyKind::Solid) {
        let name = match request.filling_of(body) {
            Filling::Tets => "tetrahedra",
            Filling::Mostly => "hexahedra, and other elements where they don't fit",
            Filling::Hexes => "hexahedra",
            Filling::HexesAndWedges => "hexahedra, and wedges where they don't fit",
        };
        if !fillings.contains(&name) {
            fillings.push(name);
        }
    }
    let solids = fillings.join("; ");
    let thin = match request.cells {
        Cells::Triangles => "triangles on faces and lines on wires",
        Cells::MostlyQuads => "quadrilaterals on faces, triangles where none fit, and lines on wires",
        Cells::Quads => "quadrilaterals on faces and lines on wires",
    };
    let shapes = match plan.makeup {
        Makeup::Solids => solids,
        Makeup::Thin => String::from(thin),
        Makeup::Both => format!("{}; {}", solids, thin),
    };
    let order = if job.order == pipeline::Order::First { "first" } else { "second" };
    println!("size {:.6} {}, elements of {} order: {}", request.wishes.size, prepared.unit, order, shapes);
    println!("about {:.0} elements, and the limit is {}", plan.estimate, request.limit);
    if let Some(thin) = plan.thinnest {
        println!("the thinnest wall that was found measures {:.6} {}, at ({:?}), face {}", thin.thickness, prepared.unit, thin.at, thin.face.number());
    }
    for hint in job::hints(job, prepared, &plan) {
        println!("hint: {}", hint);
    }
    Ok(())
}

/// Does something with a job, and if hexahedra are refused, says what would work.
fn offering(job: &Job, geometry: &[u8], what: impl FnOnce() -> Result<(), Stop>) -> Result<(), Stop> {
    let done = what();
    if let Err(Stop::Trouble(_)) = &done {
        for offer in job::offers(job, geometry) {
            println!("hint: {}", offer);
        }
    }
    done
}

/// Meshes, and writes the files. If a choice of the planner didn't work out, it tries again without that.
fn mesh(path: &str, mut job: Job, geometry: &[u8]) -> Result<(), Stop> {
    loop {
        let prepared = prepare(&job, geometry)?;
        introduce(&job, &prepared)?;
        let meshed = job::mesh_and_tell(&job, &prepared);
        if let Some((next, what)) = job::another(&job, &prepared, &meshed) {
            println!("{}", what);
            job = next;
            continue;
        }
        return tell(path, &job, &prepared, &meshed.map_err(Stop::Trouble)?);
    }
}

/// Says what the mesh is like, and writes the files
fn tell(path: &str, job: &Job, prepared: &Prepared, (checked, filled, changed): &(Checked, Vec<Filled>, Vec<Filled>)) -> Result<(), Stop> {
    filled.iter().for_each(|own| println!("{}", own));
    changed.iter().for_each(|own| println!("another choice for {}", own));
    let made = &checked.made;
    println!("volume of the geometry {:?} {}^3", prepared.work.volume(), prepared.unit);
    println!("{:.3} of the elements that were expected", made.mesh.element_count() as f64 / made.estimate);
    if let Some(furthest) = made.furthest {
        println!("surface nodes are up to {:.3e} {} away from the geometry", furthest.distance, prepared.unit);
    }
    if let Some(curved) = made.curved.as_ref().filter(|curved| !curved.given.is_empty()) {
        let furthest = curved.given.iter().map(|given| given.distance).fold(0.0, f64::max);
        println!("{} middle nodes are up to {:.3e} {} off the surface, so that no element folds", curved.given.len(), furthest, prepared.unit);
    }
    let name = |body: u32| &prepared.model().topology().bodies.items()[body as usize].name;
    for overlap in &made.overlaps {
        let [one, other] = overlap.bodies.map(name);
        // Flat elements on both sides of one round face go into each other a little.
        let is_known = prepared.work.loose().pairs.contains(&overlap.bodies.map(|body| body as usize));
        let much = match overlap.volume {
            volume if volume > 0.0 && is_known => format!("have about {:.3e} {}^3 in common", volume, prepared.unit),
            volume if volume > 0.0 => format!("touch or cross, with up to about {:.3e} {}^3 in common by the mesh,", volume, prepared.unit),
            _ => String::from("touch or cross"),
        };
        println!("{} and {} {} around ({:.6?}), and nothing joins them there", one, other, much, overlap.at);
    }
    print!("{}", checked.accepted);
    // All files are made before the first one is written.
    let mut files = Vec::new();
    for (output, kind) in &job.outputs {
        let text = match kind {
            Kinds::Input(solver) => checked.abaqus(*solver).map_err(Stop::Trouble)?,
            Kinds::Vtk => job::vtk(&checked.made.mesh),
            Kinds::Native => checked.text.clone(),
        };
        files.push((output, text));
    }
    crew::finish();
    for (output, text) in files {
        write(&beside(path, output), &text)?;
        println!("wrote {}", output);
    }
    println!("meshed");
    for (step, seconds) in &made.steps {
        eprintln!("{} {:.2} s", step, seconds);
    }
    Ok(())
}

fn run(words: &[String]) -> Result<(), Stop> {
    let (command, words) = words.split_first().ok_or_else(|| Stop::Usage(String::from(USAGE)))?;
    match (command.as_str(), words) {
        ("inspect", [path, lists @ ..]) => {
            let prepared = job::load(&read(path)?, None, 0.0)?;
            show(&prepared, &kinds(lists)?, usual_size(&prepared));
        }
        ("prepare", [path, lists @ ..]) => {
            let (job, geometry) = read_job(path)?;
            let kinds = kinds(lists)?;
            let prepared = prepare(&job, &geometry)?;
            let size = if job.size.is_some() { job::request(&job, &prepared)?.wishes.size } else { usual_size(&prepared) };
            show(&prepared, &kinds, size);
            job::sections(&job, &prepared)?.iter().for_each(|section| println!("{}", section));
            job::joints(&job, &prepared)?.iter().for_each(|joint| println!("{}", joint));
        }
        ("plan", [path]) => {
            let (job, geometry) = read_job(path)?;
            offering(&job, &geometry, || {
                let prepared = prepare(&job, &geometry)?;
                introduce(&job, &prepared)?;
                plan(&job, &prepared)
            })?;
        }
        ("mesh", [path]) => {
            let (job, geometry) = read_job(path)?;
            offering(&job, &geometry, || mesh(path, job.clone(), &geometry))?;
        }
        ("check", [path, input @ ..]) if input.len() < 2 => {
            let text = read(path)?;
            let found = match input {
                [] => meshcheck::check(&text),
                [input, ..] => meshcheck::check_with_abaqus(&text, &read(input)?),
            };
            // Here a refusal is the answer, and says nothing about the engine.
            match found {
                Ok(accepted) => print!("{}valid\n", accepted),
                Err(found) => {
                    for refusal in &found.first {
                        println!("{}", refusal);
                    }
                    return Err(Stop::Invalid(format!("{} isn't valid, and {} things are wrong", path, found.count)));
                }
            }
        }
        ("convert", [path, output, solver @ ..]) if solver.len() < 2 => {
            let kind = Kinds::of(output, solver.first().map(String::as_str))?;
            let Ok(text) = String::from_utf8(read(path)?) else { return Err(Stop::Usage(format!("{} isn't text", path))) };
            // Here too, a refusal says nothing about the engine.
            let kept = match Kept::read(text) {
                Err(Trouble::Refused(found)) => return Err(Stop::Invalid(format!("{}\n{} isn't valid, and {} things are wrong", found.first[0], path, found.count))),
                kept => kept.map_err(Stop::Trouble)?,
            };
            let text = match kind {
                Kinds::Input(solver) => kept.abaqus(solver).map_err(Stop::Trouble)?,
                Kinds::Vtk => job::vtk(&kept.mesh),
                Kinds::Native => return Err(Stop::Usage(String::from("the mesh is in our own format already"))),
            };
            crew::finish();
            write(output, &text)?;
            println!("wrote {}", output);
        }
        _ => return Err(Stop::Usage(String::from(USAGE))),
    }
    Ok(())
}

/// What stands before the command: the number of threads and the limits
fn options(words: &mut Vec<String>) -> Option<(usize, crew::Limits)> {
    let mut threads = crew::processors();
    let mut limits = crew::Limits { seconds: None, megabytes: crew::free().map(|free| 0.95 * free) };
    while words.first().is_some_and(|word| word.starts_with("--")) {
        let value = words.get(1)?;
        match words[0].as_str() {
            "--threads" => threads = value.parse().ok().filter(|&count| count > 0)?,
            "--time" => limits.seconds = Some(value.parse().ok().filter(|&most: &f64| most > 0.0)?),
            "--memory" => limits.megabytes = Some(value.parse().ok().filter(|&most: &f64| most > 0.0)?),
            _ => return None,
        }
        words.drain(..2);
    }
    Some((threads, limits))
}

fn ended(over: Over) -> Fault {
    let (reason, detail) = match over {
        Over::Time(most, stage) => (OUT_OF_TIME, format!("the run had {} s, and they were over at {}", most, stage)),
        Over::Memory(most, stage) => (TOO_MUCH_MEMORY, format!("the run had {:.0} MB, and they were used up at {}. Larger elements need less", most, stage)),
    };
    Fault::new(reason, Subject::Request, detail)
}

/// Does what the words after the program's name say.
pub fn meshr(mut words: Vec<String>) -> ExitCode {
    let start = Instant::now();
    // The result never depends on these, so they are no part of the job.
    let found = if let Some((threads, limits)) = options(&mut words) {
        crew::use_threads(threads);
        meshcheck::use_threads(threads);
        crew::watched(limits, move || run(&words)).unwrap_or_else(|over| Err(Stop::from(ended(over))))
    } else {
        Err(Stop::Usage(String::from(USAGE)))
    };
    eprintln!("{:.2} s", start.elapsed().as_secs_f64());
    match found {
        Ok(()) => ExitCode::SUCCESS,
        Err(Stop::Usage(text)) => {
            eprintln!("{}", text);
            ExitCode::from(2)
        }
        Err(Stop::Invalid(text)) => {
            println!("{}", text);
            ExitCode::from(1)
        }
        Err(Stop::Trouble(trouble)) => {
            println!("refused: {}", trouble);
            ExitCode::from(if let Trouble::Refused(_) = trouble { 3 } else { 1 })
        }
    }
}
