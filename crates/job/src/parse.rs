//! Reads a job file, whose words `docs/FORMAT.md` lists

use fault::{Fault, NOT_SUPPORTED, Reason, Subject};
use geom_api::vector::{Vector, length};
use io::Solver;
use pipeline::Order;

use crate::select::{Kind, Rule, Selection};

/// A line of a job file isn't one of those that `docs/FORMAT.md` lists.
pub const BAD_JOB: Reason = Reason("bad-job");

/// A length, or a part of the diagonal of the model's box
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Length {
    Own(f64),
    Part(f64),
}

/// Something that is done with the model, in the order of the file
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    Group { name: String, selection: Selection },
    Sew(f64),
    RemoveShortEdges(f64),
    RemoveSlivers(f64),
    MergeEdges(f64),
    MergeFaces(f64),
    RemoveHoles(f64),
    RemoveBosses(f64),
    RemoveFillets(f64),
    RemoveChamfers(f64),
    RemoveFeature(Selection),
    RemoveStrips(Selection),
}

/// A file to write
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kinds {
    /// An input file for a solver
    Input(Solver),
    Vtk,
    Native,
}

/// What a job file says. Settings that it leaves out are none.
#[derive(Clone, Debug, PartialEq)]
pub struct Job {
    pub geometry: String,
    /// The name of a unit and how many metres it has
    pub unit: Option<(String, f64)>,
    /// Each with its line
    pub steps: Vec<(u32, Step)>,
    pub size: Option<Length>,
    pub smallest: Option<Length>,
    pub growth: Option<f64>,
    pub turn: Option<f64>,
    pub through: Option<f64>,
    pub across: Option<f64>,
    /// Sizes of single entities, each with its line
    pub sizes: Vec<(u32, f64, Selection)>,
    pub order: Order,
    pub limit: usize,
    pub outputs: Vec<(String, Kinds)>,
}

const LIMIT: usize = 5_000_000;

const UNITS: [(&str, f64); 6] = [("m", 1.0), ("cm", 1e-2), ("mm", 1e-3), ("um", 1e-6), ("in", 0.0254), ("ft", 0.3048)];

/// Shapes that a later version of the engine will make
const LATER: [&str; 11] = ["line2", "line3", "tri3", "tri6", "quad4", "quad8", "pyramid5", "wedge6", "wedge15", "hex8", "hex20"];

/// The words of a line. Quotes keep spaces, and `#` outside of them ends the line.
fn words(line: &str) -> Result<Vec<String>, &'static str> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut is_quoted = false;
    for c in line.chars() {
        match c {
            '"' => {
                is_quoted = !is_quoted;
                word.get_or_insert_with(String::new);
            }
            '#' if !is_quoted && word.is_none() => break,
            c if c.is_whitespace() && !is_quoted => words.extend(word.take()),
            c => word.get_or_insert_with(String::new).push(c),
        }
    }
    words.extend(word);
    if is_quoted { Err("a quotation doesn't end") } else { Ok(words) }
}

struct Line<'a> {
    number: u32,
    words: &'a [String],
    at: usize,
}

impl Line<'_> {
    fn wrong(&self, detail: String) -> Fault {
        Fault::new(BAD_JOB, Subject::Line(self.number), detail)
    }

    fn word(&mut self, what: &str) -> Result<&str, Fault> {
        self.at += 1;
        match self.words.get(self.at - 1) {
            Some(word) => Ok(word),
            None => Err(self.wrong(format!("the line ends where {} should be", what))),
        }
    }

    fn number(&mut self, what: &str) -> Result<f64, Fault> {
        let word = String::from(self.word(what)?);
        match word.parse::<f64>() {
            Ok(number) if number.is_finite() => Ok(number),
            _ => Err(self.wrong(format!("`{}` is where {} should be", word, what))),
        }
    }

    fn positive(&mut self, what: &str) -> Result<f64, Fault> {
        let number = self.number(what)?;
        if number > 0.0 { Ok(number) } else { Err(self.wrong(format!("{} is {}, and has to be above 0", what, number))) }
    }

    fn vector(&mut self, what: &str) -> Result<Vector, Fault> {
        Ok([self.number(what)?, self.number(what)?, self.number(what)?])
    }

    fn direction(&mut self, what: &str) -> Result<Vector, Fault> {
        let way = self.vector(what)?;
        if length(way) > 0.0 { Ok(way) } else { Err(self.wrong(format!("{} is 0", what))) }
    }

    fn length(&mut self, what: &str) -> Result<Length, Fault> {
        let part = self.words.get(self.at).and_then(|word| word.strip_prefix("1/")).map(String::from);
        match part {
            None => Ok(Length::Own(self.positive(what)?)),
            Some(part) => {
                self.at += 1;
                match part.parse::<f64>() {
                    Ok(number) if number.is_finite() && number >= 1.0 => Ok(Length::Part(1.0 / number)),
                    _ => Err(self.wrong(format!("`1/{}` is no part of a length", part))),
                }
            }
        }
    }

    fn end(&self) -> Result<(), Fault> {
        match self.words.get(self.at) {
            None => Ok(()),
            Some(word) => Err(self.wrong(format!("`{}` is more than the line needs", word))),
        }
    }

    /// The rest of the line
    fn selection(&mut self) -> Result<Selection, Fault> {
        let word = String::from(self.word("a selection")?);
        let kinds = [
            ("bodies", "body", Kind::Body), ("faces", "face", Kind::Face), ("edges", "edge", Kind::Edge), ("vertices", "vertex", Kind::Vertex),
        ];
        let Some(&(.., kind)) = kinds.iter().find(|kind| kind.0 == word || kind.1 == word) else {
            return Err(self.wrong(format!("`{}` is where `bodies`, `faces`, `edges` or `vertices` should be", word)));
        };
        let rule = String::from(self.word("what to select")?);
        let rule = match rule.as_str() {
            "all" => Rule::All,
            "named" => Rule::Named(String::from(self.word("a name")?)),
            "at" => Rule::At(self.vector("a point")?),
            "in" => match self.word("`box` or `group`")? {
                "box" => {
                    let corners = [self.vector("a corner")?, self.vector("a corner")?];
                    Rule::Box([0, 1].map(|end| [0, 1, 2].map(|k| if end == 0 { corners[0][k].min(corners[1][k]) } else { corners[0][k].max(corners[1][k]) })))
                }
                "group" => Rule::Group(String::from(self.word("a group's name")?)),
                other => {
                    let detail = format!("`{}` is where `box` or `group` should be", other);
                    return Err(self.wrong(detail));
                }
            },
            "on" => match self.word("`plane`, `cylinder` or `sphere`")? {
                "plane" => Rule::Plane { point: self.vector("a point")?, normal: self.direction("a normal")? },
                "cylinder" => {
                    let (point, axis) = (self.vector("a point")?, self.direction("an axis")?);
                    Rule::Cylinder { point, axis, radius: self.positive("a radius")? }
                }
                "sphere" => Rule::Sphere { centre: self.vector("a point")?, radius: self.positive("a radius")? },
                other => {
                    let detail = format!("`{}` is where `plane`, `cylinder` or `sphere` should be", other);
                    return Err(self.wrong(detail));
                }
            },
            _ => {
                self.at -= 1;
                Rule::Numbers(self.numbers()?)
            }
        };
        self.end()?;
        Ok(Selection { kind, rule })
    }

    /// Numbers and ranges of them, up to the line's end
    fn numbers(&mut self) -> Result<Vec<[u32; 2]>, Fault> {
        let mut all = Vec::new();
        for word in &self.words[self.at..] {
            let (from, to) = word.split_once('-').unwrap_or((word, word));
            match (from.parse::<u32>(), to.parse::<u32>()) {
                (Ok(from), Ok(to)) if from <= to => all.push([from, to]),
                _ => return Err(self.wrong(format!("`{}` is no selection, no number and no range of them", word))),
            }
        }
        self.at = self.words.len();
        Ok(all)
    }
}

/// Reads the text of a job file.
pub fn read(text: &str) -> Result<Job, Fault> {
    let mut job = Job {
        geometry: String::new(), unit: None, steps: Vec::new(), size: None, smallest: None, growth: None, turn: None, through: None, across: None,
        sizes: Vec::new(), order: Order::Second, limit: LIMIT, outputs: Vec::new(),
    };
    // Settings that may come once, with their lines
    let mut seen: Vec<(String, u32)> = Vec::new();
    let mut is_started = false;
    for (number, line) in text.lines().enumerate() {
        let number = number as u32 + 1;
        let words = words(line).map_err(|detail| Fault::new(BAD_JOB, Subject::Line(number), String::from(detail)))?;
        if words.is_empty() {
            continue;
        }
        let mut line = Line { number, words: &words, at: 0 };
        if !is_started {
            if words != ["meshr-job", "1"] {
                return Err(line.wrong(String::from("a job file starts with `meshr-job 1`")));
            }
            is_started = true;
            continue;
        }
        let word = String::from(line.word("a statement")?);
        let is_setting = match word.as_str() {
            "geometry" | "unit" | "smallest" | "growth" | "turn" | "through" | "across" | "elements" | "limit" => true,
            "size" => words.len() == 2,
            _ => false,
        };
        if is_setting {
            if let Some((_, before)) = seen.iter().find(|before| before.0 == word) {
                return Err(line.wrong(format!("`{}` is in line {} already", word, before)));
            }
            seen.push((word.clone(), number));
        }
        let mut step = None;
        match word.as_str() {
            "geometry" => job.geometry = String::from(line.word("a file's name")?),
            "unit" => {
                let name = line.word("a unit")?;
                let Some(&(name, metres)) = UNITS.iter().find(|unit| unit.0 == name) else {
                    let detail = format!("`{}` is none of the units m, cm, mm, um, in and ft", name);
                    return Err(line.wrong(detail));
                };
                job.unit = Some((String::from(name), metres));
            }
            "size" => {
                let size = line.length("a size")?;
                if is_setting {
                    job.size = Some(size);
                } else {
                    let Length::Own(size) = size else {
                        return Err(line.wrong(String::from("the size of single entities has to be a length")));
                    };
                    let selection = line.selection()?;
                    if selection.kind == Kind::Body {
                        return Err(line.wrong(String::from("a body can't have a size of its own, and its faces can")));
                    }
                    job.sizes.push((number, size, selection));
                }
            }
            "smallest" => job.smallest = Some(line.length("a size")?),
            "growth" => job.growth = Some(line.positive("the growth")?),
            "turn" => job.turn = Some(line.positive("an angle")?),
            "through" => job.through = Some(line.number("a number of elements")?),
            "across" => job.across = Some(line.number("a number of elements")?),
            "elements" => {
                job.order = match line.word("a shape")? {
                    "tet4" => Order::First,
                    "tet10" => Order::Second,
                    shape => {
                        let is_later = LATER.contains(&shape);
                        let detail = format!("`{}` is where `tet4` or `tet10` should be", shape);
                        return Err(if is_later { Fault::new(NOT_SUPPORTED, Subject::Line(number), detail) } else { line.wrong(detail) });
                    }
                }
            }
            "limit" => {
                let limit = line.number("a number of elements")?;
                if !(1.0..=1e9).contains(&limit) || limit.fract() != 0.0 {
                    return Err(line.wrong(format!("{} is no number of elements up to 10^9", limit)));
                }
                job.limit = limit as usize;
            }
            "output" => {
                let path = String::from(line.word("a file's name")?);
                let kinds = [(".inp", Kinds::Input(Solver::Abaqus)), (".vtk", Kinds::Vtk), (".mesh", Kinds::Native)];
                let Some(&(_, mut kind)) = kinds.iter().find(|kind| path.ends_with(kind.0)) else {
                    let detail = format!("`{}` ends with none of `.inp`, `.vtk` and `.mesh`", path);
                    return Err(Fault::new(NOT_SUPPORTED, Subject::Line(number), detail));
                };
                if matches!(kind, Kinds::Input(_)) && line.at < line.words.len() {
                    kind = match line.word("a solver")? {
                        "abaqus" => Kinds::Input(Solver::Abaqus),
                        "calculix" => Kinds::Input(Solver::CalculiX),
                        other => {
                            let detail = format!("`{}` is where `abaqus` or `calculix` should be", other);
                            return Err(line.wrong(detail));
                        }
                    };
                }
                if job.outputs.iter().any(|output| output.0 == path) {
                    return Err(line.wrong(format!("`{}` is an output already", path)));
                }
                job.outputs.push((path, kind));
            }
            "group" => {
                let name = String::from(line.word("a name")?);
                io::check_name(&name).map_err(|fault| Fault { subject: Subject::Line(number), ..fault })?;
                step = Some(Step::Group { name, selection: line.selection()? });
            }
            "sew" => step = Some(Step::Sew(line.positive("a tolerance")?)),
            "remove-short-edges" => step = Some(Step::RemoveShortEdges(line.positive("a length")?)),
            "remove-slivers" => step = Some(Step::RemoveSlivers(line.positive("a width")?)),
            "merge-edges" => {
                let turn = line.positive("an angle")?;
                if turn > 60.0 {
                    return Err(line.wrong(format!("edges with a corner of {} degrees are more than one", turn)));
                }
                step = Some(Step::MergeEdges(turn));
            }
            "merge-faces" => step = Some(Step::MergeFaces(line.positive("a tolerance")?)),
            "remove-holes" => step = Some(Step::RemoveHoles(line.positive("a diameter")?)),
            "remove-bosses" => step = Some(Step::RemoveBosses(line.positive("a diameter")?)),
            "remove-fillets" => step = Some(Step::RemoveFillets(line.positive("a radius")?)),
            "remove-chamfers" => step = Some(Step::RemoveChamfers(line.positive("a width")?)),
            "remove-feature" | "remove-strips" => {
                let selection = line.selection()?;
                if selection.kind != Kind::Face {
                    return Err(line.wrong(format!("`{}` needs faces", word)));
                }
                step = Some(if word == "remove-feature" { Step::RemoveFeature(selection) } else { Step::RemoveStrips(selection) });
            }
            _ => return Err(line.wrong(format!("`{}` is no statement", word))),
        }
        line.end()?;
        job.steps.extend(step.map(|step| (number, step)));
    }
    let missing = |detail: &str| Err(Fault::new(BAD_JOB, Subject::Request, String::from(detail)));
    if !is_started {
        return missing("the file is empty, and a job file starts with `meshr-job 1`");
    }
    if job.geometry.is_empty() {
        return missing("there is no line with `geometry`");
    }
    // A solver takes two names that differ in capitals only for one.
    let names: Vec<&String> = job.steps.iter().filter_map(|(_, step)| if let Step::Group { name, .. } = step { Some(name) } else { None }).collect();
    for (k, name) in names.iter().enumerate() {
        if let Some(other) = names[..k].iter().find(|other| **other != *name && other.eq_ignore_ascii_case(name)) {
            let detail = format!("the groups `{}` and `{}` have the same name for a solver", other, name);
            return Err(Fault::new(io::BAD_NAME, Subject::Request, detail));
        }
    }
    Ok(job)
}
