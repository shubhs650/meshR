//! Reads a job file, whose words `docs/FORMAT.md` lists

use fault::{Fault, NOT_SUPPORTED, Reason, Subject};
use geom_api::vector::{Vector, length};
use io::Solver;
use mesh_core::Hold;
use pipeline::{Cells, Filling, Order};
use planner::Failed;
use section::{Profile, Section};

use crate::select::{Kind, Rule, Selection};

/// A line of a job file isn't one of those that `docs/FORMAT.md` lists.
pub const BAD_JOB: Reason = Reason("bad-job");

/// A length, or a part of the diagonal of the model's box
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Length {
    Own(f64),
    Part(f64),
}

/// What is done about solids that are in the same place
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Overlapping {
    /// One of two loses what both have, and they share faces there.
    Cut,
    /// They become one solid.
    Unite,
    /// Both stay, and each has elements of its own there.
    Keep,
    /// The same, also for solids that only touch
    KeepTouching,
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
    /// Sheets for thin solids, whose walls may taper by a part of their thickness. All solids if there is no selection
    Shells { taper: Option<f64>, selection: Option<Selection> },
    /// Wires for straight members of a frame
    Beams { selection: Option<Selection> },
    /// Cuts through solids, or through all if there is no selection
    Cut { by: Cutter, selection: Option<Selection> },
    /// The surfaces of faces go on into the material
    CutAlong(Selection),
    CutAround(Selection),
    /// Along straight lines from edges to those across a wall
    CutFrom { sides: [Selection; 2] },
    /// Cuts solids into layers square to a direction
    CutLayers { way: Vector, selection: Option<Selection> },
    /// Cuts at inner corners until everything can be swept, or as far as that goes
    CutCorners { is_partly: bool, selection: Option<Selection> },
    /// One face for two wherever solids touch, up to a tolerance
    Share { within: Option<f64>, selection: Option<Selection> },
    Unite { within: Option<f64>, selection: Option<Selection> },
    /// Where two solids are in the same place. The larger one loses that part, or the one that isn't in `kept`.
    Overlap { how: Overlapping, within: Option<f64>, selection: Option<Selection>, kept: Option<Selection> },
    /// Whatever the planner chooses for solids: beams and shells in place of some, and what joins all that touch
    Auto { within: Option<f64>, selection: Option<Selection> },
    /// Holds two sides together that touch, each of them bodies or faces
    Tie { within: Option<f64>, sides: [Selection; 2] },
}

/// What cuts all through a solid
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cutter {
    Plane { point: Vector, normal: Vector },
    Cylinder { point: Vector, axis: Vector, radius: f64 },
}

/// Ends of shells and beams that hold what they rest on
#[derive(Clone, Debug, PartialEq)]
pub struct Joint {
    /// How far from it they may be
    pub within: Option<f64>,
    /// Bodies, edges or vertices, and bodies or faces that they rest on. Without them it means all ends.
    pub sides: Option<[Selection; 2]>,
}

/// What a point with a name does
#[derive(Clone, Debug, PartialEq)]
pub enum Role {
    /// It holds faces.
    Couple(Hold, Selection),
    Mass(f64),
    /// To another point, or to the ground
    Spring([f64; 3], Option<String>),
}

/// A file to write
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kinds {
    /// An input file for a solver
    Input(Solver),
    Vtk,
    Native,
}

impl Kinds {
    /// What a file with this name holds, by its ending. `solver` may say for whom an input file is.
    pub fn of(path: &str, solver: Option<&str>) -> Result<Kinds, Fault> {
        let kinds = [(".inp", Kinds::Input(Solver::Abaqus)), (".vtk", Kinds::Vtk), (".mesh", Kinds::Native)];
        let Some(&(_, kind)) = kinds.iter().find(|kind| path.ends_with(kind.0)) else {
            let detail = format!("`{}` ends with none of `.inp`, `.vtk` and `.mesh`", path);
            return Err(Fault::new(NOT_SUPPORTED, Subject::Request, detail));
        };
        match solver {
            None => Ok(kind),
            Some("abaqus") if kind == Kinds::Input(Solver::Abaqus) => Ok(kind),
            Some("calculix") if kind == Kinds::Input(Solver::Abaqus) => Ok(Kinds::Input(Solver::CalculiX)),
            Some(other) => Err(Fault::new(BAD_JOB, Subject::Request, format!("`{}` is where `abaqus` or `calculix` should be", other))),
        }
    }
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
    /// Sections of faces and edges, each with its line
    pub sections: Vec<(u32, Section, Selection)>,
    /// The material of everything that has no other
    pub material: Option<String>,
    /// Materials of bodies, faces and edges, each with its line
    pub materials: Vec<(u32, String, Selection)>,
    /// Each with its line, as all that follow
    pub joints: Vec<(u32, Joint)>,
    pub points: Vec<(u32, String, Vector)>,
    /// What each of them does, by its name
    pub roles: Vec<(u32, String, Role)>,
    pub order: Order,
    pub cells: Cells,
    pub filling: Filling,
    /// Whether the planner chooses what fills each solid that has nothing of its own
    pub is_auto: bool,
    /// The names of solids that it doesn't cut. No line says that: it is for another try, when their pieces couldn't be meshed.
    pub whole: Vec<String>,
    /// The names of solids whose hexahedra were poor without cuts, in the same way
    pub poor: Vec<String>,
    /// What went wrong with shells and beams of its choice in earlier tries, by the numbers of the bodies in the file
    pub failed: Vec<Failed>,
    /// The line of `elements`
    pub filled_at: u32,
    /// What single solids are filled with, each with its line
    pub fillings: Vec<(u32, Filling, Selection)>,
    /// Whether there is a shape for solids, for sheets and for wires. Without `elements` there is one for each.
    pub shaped: [bool; 3],
    pub limit: usize,
    pub outputs: Vec<(String, Kinds)>,
}

const LIMIT: usize = 5_000_000;

const UNITS: [(&str, f64); 6] = [("m", 1.0), ("cm", 1e-2), ("mm", 1e-3), ("um", 1e-6), ("in", 0.0254), ("ft", 0.3048)];

/// Shapes that a later version of the engine will make
const LATER: [&str; 1] = ["pyramid5"];

/// The shapes for solids, faces, edges, and what may be beside hexahedra. Those of first order are first.
const SHAPES: [(&str, usize, Order); 12] = [
    ("tet4", 0, Order::First), ("hex8", 0, Order::First), ("tri3", 1, Order::First), ("quad4", 1, Order::First), ("line2", 2, Order::First),
    ("wedge6", 3, Order::First), ("tet10", 0, Order::Second), ("hex20", 0, Order::Second), ("tri6", 1, Order::Second), ("quad8", 1, Order::Second),
    ("line3", 2, Order::Second), ("wedge15", 3, Order::Second),
];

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
        let selection = self.one_of_several()?;
        self.end()?;
        Ok(selection)
    }

    /// A selection that may have `to` after it
    fn one_of_several(&mut self) -> Result<Selection, Fault> {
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
        Ok(Selection { kind, rule })
    }

    /// The rest of the line, with `to` in it
    fn two_sides(&mut self, statement: &str) -> Result<[Selection; 2], Fault> {
        let first = self.one_of_several()?;
        if !self.has("to") {
            return Err(self.wrong(format!("between the two sides of a `{}` there has to be `to`", statement)));
        }
        Ok([first, self.selection()?])
    }

    /// The rest of the line: bodies, and after `by` others, neither of which has to be there
    fn bodies_by_bodies(&mut self) -> Result<[Option<Selection>; 2], Fault> {
        if self.at == self.words.len() {
            return Ok([None, None]);
        }
        let first = self.one_of_several()?;
        let other = if self.has("by") { Some(self.selection()?) } else { None };
        self.end()?;
        if first.kind != Kind::Body || other.as_ref().is_some_and(|other| other.kind != Kind::Body) {
            return Err(self.wrong(String::from("`overlap` needs bodies")));
        }
        Ok([Some(first), other])
    }

    /// A name that all solvers take
    fn name(&mut self) -> Result<String, Fault> {
        let name = String::from(self.word("a name")?);
        io::check_name(&name).map_err(|fault| Fault { subject: Subject::Line(self.number), ..fault })?;
        Ok(name)
    }

    /// Whether the next word is this one, which is then taken
    fn has(&mut self, word: &str) -> bool {
        let is_next = self.words.get(self.at).is_some_and(|next| next == word);
        self.at += is_next as usize;
        is_next
    }

    /// The shapes of elements, up to a selection of bodies or the line's end
    fn shapes(&mut self) -> Result<(Order, Cells, Filling, [bool; 3]), Fault> {
        let mut found: [Option<(&str, Order)>; 4] = [None; 4];
        let mut is_alone = false;
        let mut is_mixed = false;
        while self.at < self.words.len() || found == [None; 4] {
            if found != [None; 4] && (self.words[self.at] == "bodies" || self.words[self.at] == "body") {
                break;
            }
            let word = String::from(self.word("a shape")?);
            if word == "only" && found[1].is_some_and(|shape| shape.0.starts_with("quad")) && self.at == self.words.len() {
                is_alone = true;
                continue;
            }
            let Some(&(name, family, order)) = SHAPES.iter().find(|shape| shape.0 == word) else {
                let detail = format!("`{}` is where one of {} should be", word, SHAPES.map(|shape| format!("`{}`", shape.0)).join(", "));
                return Err(if LATER.contains(&word.as_str()) { Fault::new(NOT_SUPPORTED, Subject::Line(self.number), detail) } else { self.wrong(detail) });
            };
            // Hexahedra, and tetrahedra where they don't fit
            if let (0, Some((before, before_order))) = (family, found[0]) {
                let is_pair = !is_mixed && before.starts_with("hex") != name.starts_with("hex");
                if is_pair && before_order != order {
                    return Err(self.wrong(format!("`{}` has nodes in the middle of its sides and `{}` hasn't, or the other way around", if order == Order::Second { name } else { before }, if order == Order::Second { before } else { name })));
                }
                if is_pair && order == Order::Second {
                    let detail = format!("`{}` and `{}` can't share a body: between them would be pyramids with nodes in the middle of their sides, and solvers have none. `hex8 tet4` works", before, name);
                    return Err(Fault::new(NOT_SUPPORTED, Subject::Line(self.number), detail));
                }
                if is_pair {
                    is_mixed = true;
                    found[0] = Some(("hex8", order));
                    continue;
                }
            }
            if let Some((before, _)) = found[family] {
                return Err(self.wrong(format!("`{}` and `{}` are for the same things", before, name)));
            }
            if let Some((other, _)) = found.into_iter().flatten().find(|other| other.1 != order) {
                return Err(self.wrong(format!("`{}` has nodes in the middle of its sides and `{}` hasn't, or the other way around", other, name)));
            }
            found[family] = Some((name, order));
        }
        let order = found.into_iter().flatten().next().map_or(Order::Second, |shape| shape.1);
        let has_triangles = found[1].is_some_and(|shape| shape.0.starts_with("tri"));
        let has_hexes = found[0].is_some_and(|shape| shape.0.starts_with("hex"));
        if let (Some((wedge, _)), false) = (found[3], has_hexes) {
            return Err(self.wrong(format!("`{}` is only for what hexahedra leave, so it needs `hex8` or `hex20` beside it", wedge)));
        }
        let cells = if has_triangles { Cells::Triangles } else if is_alone { Cells::Quads } else { Cells::MostlyQuads };
        let filling = match (has_hexes, found[3]) {
            _ if is_mixed => Filling::Mostly,
            (false, _) => Filling::Tets,
            (true, None) => Filling::Hexes,
            (true, Some(_)) => Filling::HexesAndWedges,
        };
        Ok((order, cells, filling, [0, 1, 2].map(|family| found[family].is_some())))
    }

    /// A selection of bodies, if the line goes on
    fn bodies(&mut self, statement: &str) -> Result<Option<Selection>, Fault> {
        let selection = if self.at < self.words.len() { Some(self.selection()?) } else { None };
        if selection.as_ref().is_some_and(|selection| selection.kind != Kind::Body) {
            return Err(self.wrong(format!("`{}` needs bodies", statement)));
        }
        Ok(selection)
    }

    fn profile(&mut self) -> Result<Profile, Fault> {
        let name = String::from(self.word("a profile")?);
        let profile = match name.as_str() {
            "circle" => Profile::Circle { radius: self.positive("a radius")? },
            "pipe" => Profile::Pipe { radius: self.positive("the outer radius")?, wall: self.positive("a thickness")? },
            "rectangle" => Profile::Rectangle { width: self.positive("a width")?, height: self.positive("a height")? },
            "box" => Profile::Box { width: self.positive("a width")?, height: self.positive("a height")?, wall: self.positive("a thickness")? },
            "i" => Profile::I {
                height: self.positive("a height")?,
                widths: [self.positive("the lower flange's width")?, self.positive("the upper flange's width")?],
                flanges: [self.positive("the lower flange's thickness")?, self.positive("the upper flange's thickness")?],
                web: self.positive("the web's thickness")?,
            },
            _ => return Err(self.wrong(format!("`{}` is none of the profiles `circle`, `pipe`, `rectangle`, `box` and `i`", name))),
        };
        let is_open = match &profile {
            Profile::Pipe { radius, wall } => wall < radius,
            Profile::Box { width, height, wall } => 2.0 * wall < width.min(*height),
            Profile::I { height, widths, flanges, web } => flanges[0] + flanges[1] < *height && *web <= widths[0].min(widths[1]),
            _ => true,
        };
        if is_open { Ok(profile) } else { Err(self.wrong(format!("the walls of this `{}` are thicker than there is room for", name))) }
    }

    /// What a line says that begins with the name of a kind of section
    fn section(&mut self, name: &str) -> Result<Section, Fault> {
        Ok(match name {
            "shell" => {
                let thickness = self.positive("a thickness")?;
                Section::Shell { thickness, offset: if self.has("offset") { self.number("an offset")? } else { 0.0 } }
            }
            "plane-stress" => Section::PlaneStress { thickness: self.positive("a thickness")? },
            "plane-strain" => Section::PlaneStrain { thickness: self.positive("a thickness")? },
            "axisymmetric" => Section::Axisymmetric,
            "truss" => Section::Truss { area: self.positive("an area")? },
            _ => {
                let profile = self.profile()?;
                if !self.has("along") {
                    return Err(self.wrong(String::from("after the profile comes `along` and the direction of its first axis")));
                }
                let direction = self.direction("a direction")?;
                let offset = if self.has("offset") { [self.number("an offset")?, self.number("an offset")?] } else { [0.0; 2] };
                Section::Beam { profile, direction, offset }
            }
        })
    }

    /// Numbers and ranges of them, up to the line's end, `to` or `by`
    fn numbers(&mut self) -> Result<Vec<[u32; 2]>, Fault> {
        let mut all = Vec::new();
        let words = &self.words[self.at..];
        for word in words.iter().take_while(|word| *word != "to" && *word != "by") {
            let (from, to) = word.split_once('-').unwrap_or((word, word));
            match (from.parse::<u32>(), to.parse::<u32>()) {
                (Ok(from), Ok(to)) if from <= to => all.push([from, to]),
                _ => return Err(self.wrong(format!("`{}` is no selection, no number and no range of them", word))),
            }
        }
        self.at += all.len();
        Ok(all)
    }

    /// How far apart things may be that touch, if the line says so
    fn within(&mut self) -> Result<Option<f64>, Fault> {
        if self.has("within") { Ok(Some(self.positive("a tolerance")?)) } else { Ok(None) }
    }
}

/// Reads the text of a job file.
pub fn read(text: &str) -> Result<Job, Fault> {
    let mut job = Job {
        geometry: String::new(), unit: None, steps: Vec::new(), size: None, smallest: None, growth: None, turn: None, through: None, across: None,
        sizes: Vec::new(), sections: Vec::new(), material: None, materials: Vec::new(), joints: Vec::new(), points: Vec::new(), roles: Vec::new(), order: Order::Second, cells: Cells::MostlyQuads, filling: Filling::Tets, is_auto: false, whole: Vec::new(), poor: Vec::new(), failed: Vec::new(), filled_at: 0,
        fillings: Vec::new(), shaped: [true; 3], limit: LIMIT, outputs: Vec::new(),
    };
    // Settings that may come once, with their lines
    let mut seen: Vec<(String, u32)> = Vec::new();
    // Whether there are middle nodes, by each line that says so
    let mut orders: Vec<(Order, u32)> = Vec::new();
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
            "geometry" | "unit" | "smallest" | "growth" | "turn" | "through" | "across" | "limit" => true,
            "size" | "material" => words.len() == 2,
            "elements" => !words.iter().any(|word| word == "bodies" || word == "body"),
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
                let is_auto = line.has("auto");
                let (order, cells, filling, shaped) = if is_auto {
                    if !is_setting {
                        return Err(line.wrong(String::from("`auto` is for all bodies that no other line has shapes for, and so it needs no selection")));
                    }
                    (if line.has("first-order") { Order::First } else { Order::Second }, Cells::MostlyQuads, Filling::Tets, [true; 3])
                } else {
                    line.shapes()?
                };
                match orders.iter().find(|other| other.0 != order) {
                    Some(other) => return Err(line.wrong(format!("all elements of a model have nodes in the middle of their sides, or none has, and line {} says the other", other.1))),
                    None => orders.push((order, number)),
                }
                job.order = order;
                if is_setting {
                    (job.cells, job.filling, job.shaped, job.is_auto, job.filled_at) = (cells, filling, shaped, is_auto, number);
                } else if shaped != [true, false, false] {
                    return Err(line.wrong(String::from("only shapes for solids can be for some bodies alone: `tet4`, `tet10`, `hex8`, `hex20`, and wedges beside hexahedra")));
                } else {
                    let selection = line.selection()?;
                    job.fillings.push((number, filling, selection));
                }
            }
            "shell" | "plane-stress" | "plane-strain" | "axisymmetric" | "beam" | "truss" => {
                let section = line.section(&word)?;
                let selection = line.selection()?;
                let kind = if let Section::Beam { .. } | Section::Truss { .. } = section { Kind::Edge } else { Kind::Face };
                if selection.kind != kind && selection.kind != Kind::Body {
                    return Err(line.wrong(format!("`{}` needs {} or bodies", word, kind.plural())));
                }
                job.sections.push((number, section, selection));
            }
            "material" => {
                let name = line.name()?;
                if is_setting {
                    job.material = Some(name);
                } else {
                    let selection = line.selection()?;
                    if selection.kind == Kind::Vertex {
                        return Err(line.wrong(String::from("a vertex has no material")));
                    }
                    job.materials.push((number, name, selection));
                }
            }
            "idealise" => {
                let is_beams = match line.word("`shells` or `beams`")? {
                    "shells" => false,
                    "beams" => true,
                    other => {
                        let detail = format!("`{}` is where `shells` or `beams` should be", other);
                        return Err(line.wrong(detail));
                    }
                };
                let taper = if !is_beams && line.has("taper") { Some(line.positive("a part of the thickness")?) } else { None };
                let selection = line.bodies("idealise")?;
                step = Some(if is_beams { Step::Beams { selection } } else { Step::Shells { taper, selection } });
            }
            "cut" => {
                let way = String::from(line.word("`plane`, `cylinder`, `along`, `around`, `from`, `layers` or `corners`")?);
                step = Some(match way.as_str() {
                    "plane" => {
                        let (point, normal) = (line.vector("a point of the plane")?, line.direction("the plane's normal")?);
                        Step::Cut { by: Cutter::Plane { point, normal }, selection: line.bodies("cut")? }
                    }
                    "cylinder" => {
                        let (point, axis) = (line.vector("a point on the axis")?, line.direction("the axis")?);
                        let radius = line.positive("a radius")?;
                        Step::Cut { by: Cutter::Cylinder { point, axis, radius }, selection: line.bodies("cut")? }
                    }
                    "along" => {
                        let selection = line.selection()?;
                        if selection.kind != Kind::Face {
                            return Err(line.wrong(String::from("`cut along` needs faces")));
                        }
                        Step::CutAlong(selection)
                    }
                    "around" => {
                        let selection = line.selection()?;
                        if selection.kind != Kind::Face {
                            return Err(line.wrong(String::from("`cut around` needs faces")));
                        }
                        Step::CutAround(selection)
                    }
                    "from" => {
                        let sides = line.two_sides("cut from")?;
                        if sides.iter().any(|side| side.kind != Kind::Edge) {
                            return Err(line.wrong(String::from("`cut from` needs edges on both sides of `to`")));
                        }
                        Step::CutFrom { sides }
                    }
                    "layers" => Step::CutLayers { way: line.direction("the direction from layer to layer")?, selection: line.bodies("cut layers")? },
                    "corners" => Step::CutCorners { is_partly: line.has("partly"), selection: line.bodies("cut corners")? },
                    other => {
                        let detail = format!("`{}` is where `plane`, `cylinder`, `along`, `around`, `from`, `layers` or `corners` should be", other);
                        return Err(line.wrong(detail));
                    }
                });
            }
            "share" => step = Some(Step::Share { within: line.within()?, selection: line.bodies("share")? }),
            "auto" => step = Some(Step::Auto { within: line.within()?, selection: line.bodies("auto")? }),
            "unite" => step = Some(Step::Unite { within: line.within()?, selection: line.bodies("unite")? }),
            "overlap" => {
                let how = match line.word("`cut`, `unite` or `keep`")? {
                    "cut" => Overlapping::Cut,
                    "unite" => Overlapping::Unite,
                    "keep" => Overlapping::Keep,
                    other => {
                        let detail = format!("`{}` is where `cut`, `unite` or `keep` should be", other);
                        return Err(line.wrong(detail));
                    }
                };
                let how = if how == Overlapping::Keep && line.has("touching") { Overlapping::KeepTouching } else { how };
                let within = line.within()?;
                let [selection, kept] = line.bodies_by_bodies()?;
                if how != Overlapping::Cut && kept.is_some() {
                    return Err(line.wrong(String::from("`by` belongs to `overlap cut`")));
                }
                step = Some(Step::Overlap { how, within, selection, kept });
            }
            "tie" => {
                let within = line.within()?;
                let sides = line.two_sides("tie")?;
                if sides.iter().any(|side| !matches!(side.kind, Kind::Body | Kind::Face)) {
                    return Err(line.wrong(String::from("`tie` needs bodies or faces on both sides")));
                }
                step = Some(Step::Tie { within, sides });
            }
            "link" => {
                let within = line.within()?;
                let sides = if line.at < line.words.len() {
                    let sides = line.two_sides("link")?;
                    if !matches!(sides[1].kind, Kind::Body | Kind::Face) || sides[0].kind == Kind::Face {
                        return Err(line.wrong(String::from("`link` needs bodies, edges or vertices, and after `to` bodies or faces")));
                    }
                    Some(sides)
                } else {
                    None
                };
                job.joints.push((number, Joint { within, sides }));
            }
            "point" => {
                let name = line.name()?;
                job.points.push((number, name, line.vector("a place")?));
            }
            "couple" => {
                let hold = match line.word("`rigid` or `distributing`")? {
                    "rigid" => Hold::Rigid,
                    "distributing" => Hold::Distributing,
                    other => {
                        let detail = format!("`{}` is where `rigid` or `distributing` should be", other);
                        return Err(line.wrong(detail));
                    }
                };
                let name = line.name()?;
                if !line.has("to") {
                    return Err(line.wrong(String::from("between the point and what it holds there has to be `to`")));
                }
                let selection = line.selection()?;
                if selection.kind != Kind::Face {
                    return Err(line.wrong(String::from("a point can hold faces and nothing else")));
                }
                job.roles.push((number, name, Role::Couple(hold, selection)));
            }
            "mass" => {
                let mass = line.positive("a mass")?;
                job.roles.push((number, line.name()?, Role::Mass(mass)));
            }
            "spring" => {
                let stiffness = line.vector("a stiffness")?;
                if stiffness.iter().any(|&one| one < 0.0) || stiffness == [0.0; 3] {
                    return Err(line.wrong(String::from("a stiffness is below 0, or all are 0")));
                }
                let name = line.name()?;
                let other = if line.has("to") { Some(line.name()?) } else { None };
                job.roles.push((number, name, Role::Spring(stiffness, other)));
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
                let is_input = matches!(Kinds::of(&path, None), Ok(Kinds::Input(_)));
                let solver = if is_input && line.at < line.words.len() { Some(line.word("a solver")?) } else { None };
                let kind = Kinds::of(&path, solver).map_err(|fault| Fault { subject: Subject::Line(number), ..fault })?;
                if job.outputs.iter().any(|output| output.0 == path) {
                    return Err(line.wrong(format!("`{}` is an output already", path)));
                }
                job.outputs.push((path, kind));
            }
            "group" => {
                let name = line.name()?;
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
    let mut names: Vec<&String> = job.steps.iter().filter_map(|(_, step)| if let Step::Group { name, .. } = step { Some(name) } else { None }).collect();
    for (line, name, _) in &job.points {
        if names.iter().any(|other| other.eq_ignore_ascii_case(name)) {
            return Err(Fault::new(io::BAD_NAME, Subject::Line(*line), format!("another point or group has the name `{}`", name)));
        }
        names.push(name);
    }
    for (k, name) in names.iter().enumerate() {
        if let Some(other) = names[..k].iter().find(|other| **other != *name && other.eq_ignore_ascii_case(name)) {
            let detail = format!("the groups `{}` and `{}` have the same name for a solver", other, name);
            return Err(Fault::new(io::BAD_NAME, Subject::Request, detail));
        }
    }
    let mut names: Vec<&String> = job.materials.iter().map(|material| &material.1).collect();
    names.extend(&job.material);
    for (k, name) in names.iter().enumerate() {
        if let Some(other) = names[..k].iter().find(|other| **other != *name && other.eq_ignore_ascii_case(name)) {
            let detail = format!("the materials `{}` and `{}` have the same name for a solver", other, name);
            return Err(Fault::new(io::BAD_NAME, Subject::Request, detail));
        }
    }
    Ok(job)
}
