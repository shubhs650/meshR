//! Reads an Abaqus input file back, and says whether it holds the mesh of a native file. `docs/algorithms/writers.md` lists what has to
//! be in it. The tables here are the checker's own.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::abaqus_joined::{Coupling, Extra, Joints, TieOf, fronts, surfaces};
use crate::abaqus_thin::{BACK, Elements, FRONT, Stated, expected, names};
use crate::file::{File, Kind, NONE};
use crate::joined::Held;
use crate::refusal::{Refusals, one};

/// The faces of each solid element from 1 on, as the manuals of Abaqus and CalculiX list them. Seen from outside they turn clockwise.
const TET_FACES: [&[usize]; 4] = [&[0, 1, 2], &[0, 3, 1], &[1, 3, 2], &[2, 3, 0]];
const PYRAMID_FACES: [&[usize]; 5] = [&[0, 1, 2, 3], &[0, 4, 1], &[1, 4, 2], &[2, 4, 3], &[3, 4, 0]];
const WEDGE_FACES: [&[usize]; 5] = [&[0, 1, 2], &[3, 5, 4], &[0, 3, 4, 1], &[1, 4, 5, 2], &[2, 5, 3, 0]];
const HEX_FACES: [&[usize]; 6] = [&[0, 1, 2, 3], &[4, 7, 6, 5], &[0, 4, 5, 1], &[1, 5, 6, 2], &[2, 6, 7, 3], &[3, 7, 4, 0]];

/// CalculiX drops what is behind this many characters of a number.
const NUMBER: usize = 20;
/// Abaqus has these limits for an element's line and for any line. All lines but keywords and the sizes of sections keep to the shorter one.
const LINE: usize = 80;
const ANY_LINE: usize = 256;

const SYNTAX: &str = "input-not-understood";
const TOO_LONG: &str = "input-too-long";
const NODE: &str = "input-node-differs";
const ELEMENT: &str = "input-element-differs";
const SET: &str = "input-set-differs";
const SURFACE: &str = "input-surface-differs";
const SECTION: &str = "input-section-differs";

/// What the data lines after a keyword are for
enum Part {
    /// The free text of a heading
    Heading,
    Nodes,
    Elements { set: String, kind: String, nodes: usize },
    /// A set of elements or nodes
    Set { is_nodes: bool, name: String },
    Surface { name: String },
    /// The section of a set of elements
    Section { set: String },
    /// The set whose nodes are a surface
    NodeSurface { name: String },
    Tie { name: String },
    /// No line but another keyword may follow
    Nothing,
    /// The directions of the coupling with this name
    Coupling { name: String },
    Spring { set: String },
    Mass { set: String },
    Equation,
}

/// How many nodes an element has by its type
fn nodes_of(kind: &str) -> Option<usize> {
    Some(match kind {
        "MASS" | "SPRING1" => 1,
        "B31" | "T3D2" | "SPRING2" => 2,
        "S3" | "CPS3" | "CPE3" | "CAX3" | "B32" | "B32R" | "T3D3" => 3,
        "C3D4" | "S4" | "CPS4" | "CPE4" | "CAX4" => 4,
        "STRI65" | "S6" | "CPS6" | "CPE6" | "CAX6" => 6,
        "S8R" | "CPS8" | "CPE8" | "CAX8" => 8,
        "C3D5" => 5,
        "C3D6" => 6,
        "C3D8" => 8,
        "C3D10" => 10,
        "C3D15" => 15,
        "C3D20R" => 20,
        _ => return None,
    })
}

fn sorted(corners: &[u32]) -> [u32; 4] {
    let mut key = [NONE; 4];
    key[..corners.len()].copy_from_slice(corners);
    key.sort_unstable();
    key
}

struct Reader<'a> {
    file: &'a File,
    held: Held,
    /// Shells, beams and 2D elements
    thin: Elements<'a>,
    /// Whether the heading says that the file is for CalculiX, which wants some things in another way than Abaqus
    is_calculix: bool,
    line: usize,
    has_node: Vec<bool>,
    has_element: Vec<bool>,
    /// Sets by name, with numbers from 0
    elements: BTreeMap<String, Vec<u32>>,
    nodes: BTreeMap<String, Vec<u32>>,
    /// Each entry is an element and one of its faces, both from 0.
    surfaces: BTreeMap<String, Vec<(u32, u8)>>,
    /// By the set that each is for
    sections: BTreeMap<String, Stated>,
    joints: Joints,
    /// The numbers of elements that aren't in the mesh
    extra: BTreeSet<u32>,
    /// The coupling whose next line says what kind it is
    open: Option<String>,
    found: Refusals,
}

fn shown(text: &str) -> String {
    text.chars().take(40).collect()
}

impl Reader<'_> {
    fn stop(&self, detail: &str, text: &str) -> Refusals {
        one(SYNTAX, format!("line {}: `{}` {}", self.line, shown(text), detail))
    }

    fn number(&self, text: &str) -> Result<u32, Refusals> {
        let is_short = !text.is_empty() && text.len() <= 9 && text.bytes().all(|byte| byte.is_ascii_digit());
        match text.parse::<u32>() {
            Ok(number) if is_short => Ok(number),
            _ => Err(self.stop("is no number of at most nine digits", text)),
        }
    }

    /// A number from 1 up to `count`, less one
    fn index(&self, text: &str, count: usize) -> Result<u32, Refusals> {
        let number = self.number(text)?;
        if number == 0 || number as usize > count {
            return Err(self.stop(&format!("is none of the {} that the mesh has", count), text));
        }
        Ok(number - 1)
    }

    fn keyword(&mut self, line: &str) -> Result<Part, Refusals> {
        let mut items = line.split(',').map(|item| item.trim().to_ascii_uppercase());
        let word = items.next().unwrap_or_default();
        let mut parameters: HashMap<String, String> = HashMap::new();
        for item in items {
            let Some((key, value)) = item.split_once('=') else { return Err(self.stop("has a parameter without a value", line)) };
            if parameters.insert(key.trim().to_string(), value.trim().to_string()).is_some() {
                return Err(self.stop("has a parameter twice", line));
            }
        }
        if self.open.is_some() && word != "*KINEMATIC" && word != "*DISTRIBUTING" {
            return Err(self.stop("comes between a coupling and its kind", line));
        }
        let mut take = |key: &str| parameters.remove(key).filter(|value| !value.is_empty() && value.len() <= LINE);
        let part = match word.as_str() {
            "*HEADING" => Some(Part::Heading),
            "*NODE" => Some(Part::Nodes),
            "*ELEMENT" => match (take("TYPE"), take("ELSET")) {
                (Some(kind), Some(set)) => nodes_of(&kind).map(|nodes| Part::Elements { set, kind, nodes }),
                _ => None,
            },
            "*SOLID SECTION" | "*SHELL SECTION" | "*BEAM SECTION" => {
                let word = ["*SOLID SECTION", "*SHELL SECTION", "*BEAM SECTION"].into_iter().find(|known| *known == word).unwrap_or("");
                let mut offsets = Vec::new();
                let mut is_fine = true;
                let keys: &[&str] = match word {
                    "*SHELL SECTION" => &["OFFSET"],
                    "*BEAM SECTION" => &["OFFSET1", "OFFSET2"],
                    _ => &[],
                };
                for key in keys {
                    match take(key).map(|value| value.parse::<f64>()) {
                        Some(Ok(offset)) if offset.is_finite() => offsets.push(offset),
                        Some(_) => is_fine = false,
                        None => {}
                    }
                }
                let profile = if word == "*BEAM SECTION" { take("SECTION") } else { Some(String::new()) };
                // One offset of a beam alone would leave open which.
                is_fine &= offsets.is_empty() || offsets.len() == keys.len();
                match (take("ELSET"), take("MATERIAL"), profile) {
                    (Some(set), Some(material), Some(profile)) if is_fine => {
                        let stated = Stated { word, material, profile, offsets, numbers: Vec::new() };
                        if self.sections.insert(set.clone(), stated).is_some() {
                            return Err(self.stop("gives a set another section", line));
                        }
                        Some(Part::Section { set })
                    }
                    _ => None,
                }
            }
            "*ELSET" => take("ELSET").map(|name| Part::Set { is_nodes: false, name }),
            "*NSET" => take("NSET").map(|name| Part::Set { is_nodes: true, name }),
            "*SURFACE" => match (take("NAME"), take("TYPE").as_deref()) {
                (Some(name), Some("ELEMENT")) => Some(Part::Surface { name }),
                (Some(name), Some("NODE")) => Some(Part::NodeSurface { name }),
                _ => None,
            },
            "*TIE" => match (take("NAME"), take("POSITION TOLERANCE").map(|value| value.parse::<f64>())) {
                (Some(name), Some(Ok(tolerance))) if !self.joints.ties.contains_key(&name) => {
                    self.joints.ties.insert(name.clone(), TieOf { tolerance, sides: Vec::new() });
                    Some(Part::Tie { name })
                }
                _ => None,
            },
            "*COUPLING" => match (take("CONSTRAINT NAME"), take("REF NODE"), take("SURFACE")) {
                (Some(name), Some(node), Some(surface)) if !self.joints.couplings.contains_key(&name) => {
                    let node = self.index(&node, self.file.nodes.len())?;
                    self.joints.couplings.insert(name.clone(), Coupling { node, surface, kind: String::new(), directions: Vec::new() });
                    self.open = Some(name);
                    Some(Part::Nothing)
                }
                _ => None,
            },
            "*KINEMATIC" | "*DISTRIBUTING" => self.open.take().map(|name| {
                self.joints.couplings.entry(name.clone()).and_modify(|coupling| coupling.kind = word.clone());
                Part::Coupling { name }
            }),
            "*SPRING" => take("ELSET").filter(|set| !self.joints.springs.contains_key(set)).map(|set| {
                self.joints.springs.insert(set.clone(), (Vec::new(), 0.0));
                Part::Spring { set }
            }),
            "*MASS" => take("ELSET").filter(|set| !self.joints.masses.contains_key(set)).map(|set| Part::Mass { set }),
            "*EQUATION" => Some(Part::Equation),
            _ => None,
        };
        let Some(part) = part.filter(|_| parameters.is_empty()) else {
            return Err(self.stop("isn't what this checker knows", line));
        };
        // Any other set that comes twice would grow in a solver.
        let is_new = match &part {
            // Triangles and quadrilaterals of one region come one after the other. In a solver, too, the set gets both.
            Part::Elements { .. } => true,
            Part::Set { is_nodes: false, name } => self.elements.insert(name.clone(), Vec::new()).is_none(),
            Part::Set { is_nodes: true, name } => self.nodes.insert(name.clone(), Vec::new()).is_none(),
            Part::Surface { name } => !self.joints.node_surfaces.contains_key(name) && self.surfaces.insert(name.clone(), Vec::new()).is_none(),
            Part::NodeSurface { name } => !self.surfaces.contains_key(name) && self.joints.node_surfaces.insert(name.clone(), String::new()).is_none(),
            _ => true,
        };
        if is_new { Ok(part) } else { Err(self.stop("has a name that came before", line)) }
    }

    fn node(&mut self, items: &[&str]) -> Result<(), Refusals> {
        let [number, place @ ..] = items else { return Err(self.stop("is no node", "")) };
        let node = self.index(number, self.file.nodes.len())?;
        if place.len() != 3 {
            return Err(self.stop("starts a node without three coordinates", number));
        }
        let should = self.file.place(node);
        let mut is_near = true;
        for (text, coordinate) in place.iter().zip(should) {
            if text.len() > NUMBER {
                self.found.add(TOO_LONG, Some(should), || {
                    format!("line {}: `{}` has more than {} characters, and CalculiX drops the rest", self.line, text, NUMBER)
                });
            }
            let Some(at) = text.parse::<f64>().ok().filter(|at| at.is_finite()) else {
                return Err(self.stop("is no coordinate", text));
            };
            // So no other grid point is as near.
            is_near &= (at - coordinate).abs() <= 0.25 * self.file.step;
        }
        if !is_near {
            let detail = || format!("node {} is at ({}) in the input file", node, place.join(", "));
            self.found.add(NODE, Some(should), detail);
        }
        if std::mem::replace(&mut self.has_node[node as usize], true) {
            self.found.add(NODE, Some(should), || format!("node {} comes twice", node));
        }
        Ok(())
    }

    fn element(&mut self, items: &[&str], set: &str, kind: &str) -> Result<(), Refusals> {
        let element = self.number(items[0])?.wrapping_sub(1);
        let mut nodes = Vec::with_capacity(10);
        for item in &items[1..] {
            nodes.push(self.index(item, self.file.nodes.len())?);
        }
        if element != NONE && element as usize >= self.file.elements() {
            // Not one of the mesh
            if !self.extra.insert(element) {
                self.found.add(ELEMENT, None, || format!("element {} comes twice", element));
            }
            self.joints.extras.entry(set.to_string()).or_default().push(Extra { kind: kind.to_string(), nodes });
            return Ok(());
        }
        let element = self.index(items[0], self.file.elements())?;
        let (tet, middles) = (self.file.tets.get(element as usize), self.file.middles.get(element as usize));
        let (its_type, should): (&str, Vec<u32>) = match (tet, middles, self.file.brick(element as usize)) {
            (Some(tet), Some(middles), _) => ("C3D10", tet.iter().chain(middles).copied().collect()),
            (Some(tet), None, _) => ("C3D4", tet.to_vec()),
            (_, _, Some(brick)) => match brick.nodes() {
                // CalculiX has no pyramids. A hexahedron with the top at all upper corners is one.
                &[a, b, c, d, top] if self.is_calculix => ("C3D8", vec![a, b, c, d, top, top, top, top]),
                all => (match all.len() { 5 => "C3D5", 6 => "C3D6", 8 => "C3D8", 15 => "C3D15", _ => "C3D20R" }, all.to_vec()),
            },
            _ => self.thin.expected(element, self.is_calculix),
        };
        if kind != its_type {
            let detail = || format!("element {} has the type {} in the input file and should have {}", element, kind, its_type);
            self.found.add(ELEMENT, Some(self.file.middle(&should)), detail);
        }
        if nodes != should {
            let detail = || format!("element {} has nodes {:?} in the input file and {:?} in the mesh, from 0", element, nodes, should);
            self.found.add(ELEMENT, Some(self.file.middle(&should)), detail);
        }
        if std::mem::replace(&mut self.has_element[element as usize], true) {
            self.found.add(ELEMENT, Some(self.file.middle(&should)), || format!("element {} comes twice", element));
        }
        self.elements.entry(set.to_string()).or_default().push(element);
        Ok(())
    }

    fn members(&mut self, items: &[&str], is_nodes: bool, name: &str) -> Result<(), Refusals> {
        for item in items {
            let starts_name = item.bytes().next().is_some_and(|byte| byte.is_ascii_alphabetic());
            if is_nodes {
                let node = self.index(item, self.file.nodes.len())?;
                self.nodes.entry(name.to_string()).or_default().push(node);
            } else if starts_name {
                let Some(others) = self.elements.get(&item.to_ascii_uppercase()).cloned() else {
                    return Err(self.stop("is no set of elements that came before", item));
                };
                self.elements.entry(name.to_string()).or_default().extend(others);
            } else {
                let element = self.index(item, self.file.elements())?;
                self.elements.entry(name.to_string()).or_default().push(element);
            }
        }
        Ok(())
    }

    fn side(&mut self, items: &[&str], name: &str) -> Result<(), Refusals> {
        let [element, side] = items else { return Err(self.stop("isn't an element and a face", &items.join(","))) };
        let element = self.index(element, self.file.elements())?;
        let side = match *side {
            "SPOS" => FRONT,
            "SNEG" => BACK,
            "S1" => 0,
            "S2" => 1,
            "S3" => 2,
            "S4" => 3,
            "S5" => 4,
            "S6" => 5,
            other => return Err(self.stop("is no side of an element", other)),
        };
        self.surfaces.entry(name.to_string()).or_default().push((element, side));
        Ok(())
    }

    fn numbers(&mut self, items: &[&str], set: &str) -> Result<(), Refusals> {
        for text in items {
            let Some(number) = text.parse::<f64>().ok().filter(|number| number.is_finite()) else {
                return Err(self.stop("is no size of a section", text));
            };
            if text.len() > NUMBER {
                self.found.add(TOO_LONG, None, || format!("line {}: `{}` has more than {} characters, and CalculiX drops the rest", self.line, text, NUMBER));
            }
            self.sections.entry(set.to_string()).and_modify(|stated| stated.numbers.push(number));
        }
        Ok(())
    }

    fn one(&mut self, items: &[&str]) -> Result<f64, Refusals> {
        match items {
            [text] => match text.parse::<f64>() {
                Ok(number) if number.is_finite() && text.len() <= NUMBER => Ok(number),
                _ => Err(self.stop("is no number", text)),
            },
            _ => Err(self.stop("should be one number", &items.join(","))),
        }
    }

    fn directions(&self, items: &[&str]) -> Result<Vec<u32>, Refusals> {
        items.iter().map(|item| self.number(item)).collect()
    }

    /// The number of terms, and then a line with all of them
    fn equation(&mut self, items: &[&str]) -> Result<(), Refusals> {
        let missing = self.joints.equations.last().filter(|terms| terms.iter().any(|term| term.0 == NONE)).map(|terms| terms.len());
        match (missing, items) {
            (None, [count]) => {
                let count = self.number(count)?;
                if count == 0 || count > 4 {
                    return Err(self.stop("is no number of terms that this checker knows", items[0]));
                }
                self.joints.equations.push(vec![(NONE, 0, 0.0); count as usize]);
            }
            (Some(count), items) if items.len() == 3 * count => {
                let mut terms = Vec::with_capacity(count);
                for term in items.chunks(3) {
                    let factor = self.one(&term[2..])?;
                    terms.push((self.index(term[0], self.file.nodes.len())?, self.number(term[1])?, factor));
                }
                self.joints.equations.pop();
                self.joints.equations.push(terms);
            }
            _ => return Err(self.stop("is no part of an equation", &items.join(","))),
        }
        Ok(())
    }

    /// Compares a set with what the mesh has.
    fn compare(&mut self, is_nodes: bool, name: String, mut should: Vec<u32>) {
        should.sort_unstable();
        should.dedup();
        let (what, all) = if is_nodes { ("nodes", &mut self.nodes) } else { ("elements", &mut self.elements) };
        let Some(mut set) = all.remove(&name) else {
            self.found.add(SET, None, || format!("there is no set {} of {}", name, what));
            return;
        };
        set.sort_unstable();
        set.dedup();
        if set != should {
            self.found.add(SET, None, || format!("{} has {} {}, and not the {} of the mesh", name, set.len(), what, should.len()));
        }
    }

    /// Sets, and the sides of shells and 2D elements in surfaces
    fn check_sets(&mut self) {
        let should = names(self.file);
        for (name, elements) in should.elements {
            self.compare(false, name, elements);
        }
        for (name, nodes) in should.nodes {
            self.compare(true, name, nodes);
        }
        self.check_surfaces(should.surfaces);
    }

    /// What nothing asked for
    fn check_rest(&mut self) {
        for name in self.elements.keys().chain(self.nodes.keys()) {
            self.found.add(SET, None, || format!("the mesh knows nothing of a set {}", name));
        }
    }

    /// Each region with elements has its section, and no other set has one.
    fn check_sections(&mut self) {
        let file = self.file;
        let mut regions: BTreeSet<u32> = file.region.iter().copied().collect();
        regions.extend(file.flats.iter().map(|flat| flat.region).chain(file.lines.iter().map(|line| line.region)));
        for region in regions {
            let should = expected(file, region, self.is_calculix);
            match self.sections.remove(&format!("E_REGION_{}", region)) {
                None => self.found.add(SECTION, None, || format!("region {} has no section", region)),
                Some(stated) if !should.as_ref().is_some_and(|one| one.agrees(&stated)) => {
                    self.found.add(SECTION, None, || format!("region {} has {:?} in the input file, and should have {:?}", region, stated, should))
                }
                _ => {}
            }
        }
        let joints = std::mem::take(&mut self.joints);
        joints.check(file, &self.held, self.is_calculix, &mut self.nodes, &mut self.sections, &mut self.found);
        for set in self.sections.keys() {
            self.found.add(SECTION, None, || format!("the set {} is no region, and has a section", set));
        }
    }

    /// Each facet has to be in the surface of its face and of each group, tie and link of that once, by the element behind it, or in front if there
    /// is none behind. `thin` are the sides of shells and 2D elements that should be in surfaces.
    fn check_surfaces(&mut self, mut thin: BTreeMap<String, Vec<(u32, u8)>>) {
        let file = self.file;
        let panels = file.panels();
        let mut facets: HashMap<[u32; 4], u32> = HashMap::with_capacity(panels.len());
        let mut of_face: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
        // The faces of each surface that should be there
        let mut faces_of: BTreeMap<String, BTreeSet<u32>> = BTreeMap::new();
        for (number, (facet, corners)) in panels.iter().enumerate() {
            facets.insert(sorted(corners), number as u32);
            of_face.entry(facet.face).or_default().push(number as u32);
            faces_of.entry(format!("S_FACE_{}", facet.face)).or_default().insert(facet.face);
        }
        let mut more: Vec<(String, BTreeSet<u32>)> = Vec::new();
        for (name, faces) in surfaces(file, &self.held, self.is_calculix) {
            thin.insert(name.clone(), fronts(file, &faces));
            more.push((name, faces));
        }
        for group in &file.groups {
            more.push((group.name.to_ascii_uppercase(), group.members.iter().filter(|member| member.0 == Kind::Face).map(|member| member.1).collect()));
        }
        for (name, faces) in more {
            let faces: BTreeSet<u32> = faces.into_iter().filter(|face| of_face.contains_key(face)).collect();
            if !faces.is_empty() && faces_of.insert(name.clone(), faces).is_some() {
                self.found.add(SURFACE, None, || format!("two surfaces have the name {}", name));
            }
        }
        thin.retain(|_, sides| !sides.is_empty());
        for name in thin.keys() {
            faces_of.entry(name.clone()).or_default();
        }
        // The last surface in which each facet was found
        let mut seen = vec![usize::MAX; panels.len()];
        for (surface, (name, faces)) in faces_of.into_iter().enumerate() {
            let Some(sides) = self.surfaces.remove(&name) else {
                self.found.add(SURFACE, None, || format!("there is no surface {}", name));
                continue;
            };
            let (sides, mut others): (Vec<(u32, u8)>, Vec<(u32, u8)>) = sides.into_iter().partition(|side| (side.0 as usize) < file.region.len());
            let mut should = thin.remove(&name).unwrap_or_default();
            should.sort_unstable();
            others.sort_unstable();
            if others != should {
                self.found.add(SURFACE, None, || format!("{} has {} sides of shells or 2D elements, and not the {} of the mesh", name, others.len(), should.len()));
            }
            for (element, side) in sides {
                let nodes = file.corners(element as usize);
                // The second side of a hexahedron that is a pyramid is the point.
                let is_folded = self.is_calculix && nodes.len() == 5;
                let side = if is_folded && side > 1 { side - 1 } else if is_folded && side == 1 { u8::MAX } else { side };
                let table: &[&[usize]] = match nodes.len() {
                    4 => &TET_FACES,
                    5 => &PYRAMID_FACES,
                    6 => &WEDGE_FACES,
                    _ => &HEX_FACES,
                };
                let Some(face) = table.get(side as usize) else {
                    self.found.add(SURFACE, None, || format!("{} has a side of element {} that it doesn't have", name, element));
                    continue;
                };
                let corners: Vec<u32> = face.iter().map(|&corner| nodes[corner]).collect();
                let detail = || format!("{} has face {} of element {}", name, side as u32 + 1, element);
                let place = Some(file.middle(&corners));
                let Some(&number) = facets.get(&sorted(&corners)) else {
                    self.found.add(SURFACE, place, || format!("{}, which is on no CAD face", detail()));
                    continue;
                };
                let (facet, its_corners) = panels[number as usize];
                // From outside of the element this face turns the other way.
                let first = its_corners.iter().position(|&node| node == corners[1]).unwrap_or(0);
                let is_behind = its_corners[(first + 1) % corners.len()] == corners[0];
                if !faces.contains(&facet.face) {
                    self.found.add(SURFACE, place, || format!("{}, which is on CAD face {}", detail(), facet.face));
                } else if is_behind != facet.back.is_some() {
                    self.found.add(SURFACE, place, || format!("{}, from the wrong side", detail()));
                } else if std::mem::replace(&mut seen[number as usize], surface) == surface {
                    self.found.add(SURFACE, place, || format!("{}, and that twice", detail()));
                }
            }
            for &number in faces.iter().flat_map(|face| &of_face[face]).filter(|&&number| seen[number as usize] != surface) {
                let (facet, corners) = panels[number as usize];
                self.found.add(SURFACE, Some(file.middle(corners)), || format!("a facet of CAD face {} isn't in {}", facet.face, name));
            }
        }
        for name in self.surfaces.keys() {
            self.found.add(SURFACE, None, || format!("the mesh knows nothing of a surface {}", name));
        }
    }
}

/// Whether `text` holds the same mesh as a file that was found to be valid
pub(crate) fn compare(file: &File, text: &[u8]) -> Result<(), Refusals> {
    let mut reader = Reader {
        file,
        held: Held::of(file),
        thin: Elements::of(file),
        is_calculix: false,
        line: 0,
        has_node: vec![false; file.nodes.len()],
        has_element: vec![false; file.elements()],
        elements: BTreeMap::new(),
        nodes: BTreeMap::new(),
        surfaces: BTreeMap::new(),
        sections: BTreeMap::new(),
        joints: Joints::default(),
        extra: BTreeSet::new(),
        open: None,
        found: Refusals::new(),
    };
    let Ok(text) = std::str::from_utf8(text) else { return Err(one(SYNTAX, String::from("the file isn't text"))) };
    let mut part: Option<Part> = None;
    // An element's items so far, if more lines follow. If the file ends there, the element is missing.
    let mut open: Vec<&str> = Vec::new();
    let mut items: Vec<&str> = Vec::new();
    for line in text.lines() {
        reader.line += 1;
        let longest = if line.starts_with('*') || matches!(part, Some(Part::Section { .. } | Part::Equation)) { ANY_LINE } else { LINE };
        if line.len() > longest && !line.starts_with("**") {
            let number = reader.line;
            reader.found.add(TOO_LONG, None, || format!("line {} has more than {} characters", number, longest));
        }
        if line.starts_with("**") {
            continue;
        }
        if line.starts_with('*') {
            if !open.is_empty() {
                return Err(reader.stop("comes in the middle of an element", line));
            }
            part = Some(reader.keyword(line)?);
            continue;
        }
        items.clear();
        items.extend(line.split(',').map(|item| item.trim()));
        match &part {
            None => return Err(reader.stop("comes before any keyword", line)),
            Some(Part::Heading) => reader.is_calculix |= line.starts_with("meshR for CalculiX"),
            Some(Part::Nodes) => reader.node(&items)?,
            Some(Part::Elements { set, kind, nodes }) => {
                let goes_on = items.last() == Some(&"");
                if goes_on {
                    items.pop();
                }
                open.extend_from_slice(&items);
                if goes_on == (open.len() > *nodes) || open.len() > nodes + 1 {
                    return Err(reader.stop(&format!("ends an element that doesn't have {} nodes", nodes), line));
                }
                if !goes_on {
                    let (set, kind) = (set.clone(), kind.clone());
                    reader.element(&open, &set, &kind)?;
                    open.clear();
                }
            }
            Some(Part::Set { is_nodes, name }) => {
                let (is_nodes, name) = (*is_nodes, name.clone());
                reader.members(&items, is_nodes, &name)?
            }
            Some(Part::Surface { name }) => {
                let name = name.clone();
                reader.side(&items, &name)?
            }
            Some(Part::Section { set }) => {
                let set = set.clone();
                reader.numbers(&items, &set)?
            }
            Some(Part::Nothing) => return Err(reader.stop("comes between a coupling and its kind", line)),
            Some(Part::NodeSurface { name }) => {
                let name = name.clone();
                match items[..] {
                    [set] if reader.joints.node_surfaces.get(&name).is_some_and(|known| known.is_empty()) => {
                        reader.joints.node_surfaces.insert(name, set.to_ascii_uppercase());
                    }
                    _ => return Err(reader.stop("isn't the one set of a surface", line)),
                }
            }
            Some(Part::Tie { name }) => {
                if let Some(tie) = reader.joints.ties.get_mut(name) {
                    tie.sides.extend(items.iter().map(|item| item.to_ascii_uppercase()));
                }
            }
            Some(Part::Coupling { name }) => {
                let directions = reader.directions(&items)?;
                if let Some(coupling) = reader.joints.couplings.get_mut(name) {
                    coupling.directions.extend(directions);
                }
            }
            Some(Part::Spring { set }) => {
                let is_first = reader.joints.springs.get(set).is_some_and(|spring| spring.0.is_empty());
                if is_first {
                    let directions = reader.directions(&items)?;
                    reader.joints.springs.insert(set.clone(), (directions, 0.0));
                } else {
                    let stiffness = reader.one(&items)?;
                    match reader.joints.springs.get_mut(set) {
                        Some(spring) if spring.1 == 0.0 => spring.1 = stiffness,
                        _ => return Err(reader.stop("is more than a spring needs", line)),
                    }
                }
            }
            Some(Part::Mass { set }) => {
                let mass = reader.one(&items)?;
                if reader.joints.masses.insert(set.clone(), mass).is_some() {
                    return Err(reader.stop("is more than a mass needs", line));
                }
            }
            Some(Part::Equation) => reader.equation(&items)?,
        }
    }
    for (what, reason, has) in [("node", NODE, &reader.has_node), ("element", ELEMENT, &reader.has_element)] {
        for (number, _) in has.iter().enumerate().filter(|(_, is_there)| !**is_there) {
            reader.found.add(reason, None, || format!("{} {} is missing", what, number));
        }
    }
    if reader.found.count > 0 {
        return reader.found.finish();
    }
    reader.check_sets();
    reader.check_sections();
    reader.check_rest();
    reader.found.finish()
}
