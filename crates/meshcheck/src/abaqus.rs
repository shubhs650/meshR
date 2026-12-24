//! Reads an Abaqus input file back, and says whether it holds the mesh of a native file. `docs/algorithms/writers.md` lists what has to
//! be in it. The tables here are the checker's own.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::curved::EDGES;
use crate::faces::sorted;
use crate::file::{File, Kind};
use crate::refusal::{Refusals, one};

/// The faces 1 to 4 of a tetrahedron, as the manuals of Abaqus and CalculiX list them. Seen from outside they turn clockwise.
const FACES: [[usize; 3]; 4] = [[0, 1, 2], [0, 3, 1], [1, 3, 2], [2, 3, 0]];

/// CalculiX drops what is behind this many characters of a number.
const NUMBER: usize = 20;
const LINE: usize = 80;

const SYNTAX: &str = "input-not-understood";
const TOO_LONG: &str = "input-too-long";
const NODE: &str = "input-node-differs";
const ELEMENT: &str = "input-element-differs";
const SET: &str = "input-set-differs";
const SURFACE: &str = "input-surface-differs";

/// What the data lines after a keyword are for
enum Part {
    /// The free text of a heading
    Heading,
    Nodes,
    Elements { set: String, nodes: usize },
    /// A set of elements or nodes
    Set { is_nodes: bool, name: String },
    Surface { name: String },
}

struct Reader<'a> {
    file: &'a File,
    line: usize,
    has_node: Vec<bool>,
    has_element: Vec<bool>,
    /// Sets by name, with numbers from 0
    elements: BTreeMap<String, Vec<u32>>,
    nodes: BTreeMap<String, Vec<u32>>,
    /// Each entry is an element and one of its faces, both from 0.
    surfaces: BTreeMap<String, Vec<(u32, u8)>>,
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
        let mut take = |key: &str| parameters.remove(key).filter(|value| !value.is_empty() && value.len() <= LINE);
        let part = match word.as_str() {
            "*HEADING" => Some(Part::Heading),
            "*NODE" => Some(Part::Nodes),
            "*ELEMENT" => match (take("TYPE").as_deref(), take("ELSET")) {
                (Some("C3D4"), Some(set)) => Some(Part::Elements { set, nodes: 4 }),
                (Some("C3D10"), Some(set)) => Some(Part::Elements { set, nodes: 10 }),
                _ => None,
            },
            "*ELSET" => take("ELSET").map(|name| Part::Set { is_nodes: false, name }),
            "*NSET" => take("NSET").map(|name| Part::Set { is_nodes: true, name }),
            "*SURFACE" => match (take("NAME"), take("TYPE").as_deref()) {
                (Some(name), Some("ELEMENT")) => Some(Part::Surface { name }),
                _ => None,
            },
            _ => None,
        };
        let Some(part) = part.filter(|_| parameters.is_empty()) else {
            return Err(self.stop("isn't what this checker knows", line));
        };
        // A set that comes twice would grow in a solver.
        let is_new = match &part {
            Part::Heading | Part::Nodes => true,
            Part::Elements { set, .. } => self.elements.insert(set.clone(), Vec::new()).is_none(),
            Part::Set { is_nodes: false, name } => self.elements.insert(name.clone(), Vec::new()).is_none(),
            Part::Set { is_nodes: true, name } => self.nodes.insert(name.clone(), Vec::new()).is_none(),
            Part::Surface { name } => self.surfaces.insert(name.clone(), Vec::new()).is_none(),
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

    fn element(&mut self, items: &[&str], set: &str) -> Result<(), Refusals> {
        let element = self.index(items[0], self.file.tets.len())?;
        let mut nodes = Vec::with_capacity(10);
        for item in &items[1..] {
            nodes.push(self.index(item, self.file.nodes.len())?);
        }
        let mut should = self.file.tets[element as usize].to_vec();
        if self.file.is_second_order() {
            should.extend_from_slice(&self.file.middles[element as usize]);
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
                let element = self.index(item, self.file.tets.len())?;
                self.elements.entry(name.to_string()).or_default().push(element);
            }
        }
        Ok(())
    }

    fn side(&mut self, items: &[&str], name: &str) -> Result<(), Refusals> {
        let [element, side] = items else { return Err(self.stop("isn't an element and a face", &items.join(","))) };
        let element = self.index(element, self.file.tets.len())?;
        let side = match *side {
            "S1" => 0,
            "S2" => 1,
            "S3" => 2,
            "S4" => 3,
            other => return Err(self.stop("is no face of a tetrahedron", other)),
        };
        self.surfaces.entry(name.to_string()).or_default().push((element, side));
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

    fn check_sets(&mut self) {
        let file = self.file;
        let mut of_region: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
        let mut of_body: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
        for element in 0..file.tets.len() {
            of_region.entry(file.region[element]).or_default().push(element as u32);
            of_body.entry(file.body(element)).or_default().push(element as u32);
        }
        let mut middles: HashMap<[u32; 2], u32> = HashMap::new();
        if file.is_second_order() {
            let mut is_outer = vec![false; file.nodes.len()];
            for &node in file.facets.iter().flat_map(|facet| &facet.nodes) {
                is_outer[node as usize] = true;
            }
            for (tet, between) in file.tets.iter().zip(&file.middles) {
                for ([a, b], &middle) in EDGES.into_iter().zip(between) {
                    let (a, b) = (tet[a], tet[b]);
                    if is_outer[a as usize] && is_outer[b as usize] {
                        middles.insert([a.min(b), a.max(b)], middle);
                    }
                }
            }
        }
        let mut on_face: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
        for facet in &file.facets {
            let nodes = on_face.entry(facet.face).or_default();
            nodes.extend_from_slice(&facet.nodes);
            for (k, &a) in facet.nodes.iter().enumerate() {
                let b = facet.nodes[(k + 1) % 3];
                nodes.extend(middles.get(&[a.min(b), a.max(b)]));
            }
        }
        for (region, should) in of_region {
            self.compare(false, format!("E_REGION_{}", region), should);
        }
        for (body, should) in of_body {
            self.compare(false, format!("E_BODY_{}", body), should);
        }
        for (face, should) in &on_face {
            self.compare(true, format!("N_FACE_{}", face), should.clone());
        }
        let mut on_edge: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
        for &(edge, [a, b]) in &file.segments {
            let nodes = on_edge.entry(edge).or_default();
            nodes.extend([a, b]);
            nodes.extend(middles.get(&[a.min(b), a.max(b)]));
        }
        for group in &file.groups {
            let (mut elements, mut nodes) = (Vec::new(), Vec::new());
            for &(kind, entity) in &group.members {
                match kind {
                    Kind::Body => elements.extend((0..file.tets.len()).filter(|&element| file.body(element) == entity).map(|element| element as u32)),
                    Kind::Face => nodes.extend_from_slice(&on_face[&entity]),
                    Kind::Edge => nodes.extend_from_slice(&on_edge[&entity]),
                    Kind::Vertex => nodes.extend(file.points.iter().filter(|point| point.0 == entity).map(|point| point.1)),
                }
            }
            let has = |bodies: bool| group.members.iter().any(|member| (member.0 == Kind::Body) == bodies);
            for (is_nodes, should) in [(false, elements), (true, nodes)] {
                if has(!is_nodes) {
                    self.compare(is_nodes, group.name.to_ascii_uppercase(), should);
                }
            }
        }
        for name in self.elements.keys().chain(self.nodes.keys()) {
            self.found.add(SET, None, || format!("the mesh knows nothing of a set {}", name));
        }
    }

    /// Each facet has to be in the surface of its face and of each group of that once, by the element behind it, or in front if there is none
    /// behind.
    fn check_surfaces(&mut self) {
        let file = self.file;
        let mut facets: HashMap<[u32; 3], u32> = HashMap::with_capacity(file.facets.len());
        let mut of_face: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
        // The faces of each surface that should be there
        let mut faces_of: BTreeMap<String, BTreeSet<u32>> = BTreeMap::new();
        for (number, facet) in file.facets.iter().enumerate() {
            facets.insert(sorted(facet.nodes).0, number as u32);
            of_face.entry(facet.face).or_default().push(number as u32);
            faces_of.entry(format!("S_FACE_{}", facet.face)).or_default().insert(facet.face);
        }
        for group in &file.groups {
            let faces: BTreeSet<u32> = group.members.iter().filter(|member| member.0 == Kind::Face).map(|member| member.1).collect();
            if !faces.is_empty() && faces_of.insert(group.name.to_ascii_uppercase(), faces).is_some() {
                self.found.add(SURFACE, None, || format!("two surfaces have the name {}", group.name));
            }
        }
        // The last surface in which each facet was found
        let mut seen = vec![usize::MAX; file.facets.len()];
        for (surface, (name, faces)) in faces_of.into_iter().enumerate() {
            let Some(sides) = self.surfaces.remove(&name) else {
                self.found.add(SURFACE, None, || format!("there is no surface {}", name));
                continue;
            };
            for (element, side) in sides {
                let [a, b, c] = FACES[side as usize].map(|corner| file.tets[element as usize][corner]);
                let detail = || format!("{} has face {} of element {}", name, side + 1, element);
                let place = Some(file.middle(&[a, b, c]));
                let Some(&number) = facets.get(&sorted([a, b, c]).0) else {
                    self.found.add(SURFACE, place, || format!("{}, which is on no CAD face", detail()));
                    continue;
                };
                let facet = &file.facets[number as usize];
                // From outside of the element this face turns as c, b, a.
                let first = facet.nodes.iter().position(|&node| node == c).unwrap_or(0);
                let is_behind = facet.nodes[(first + 1) % 3] == b;
                if !faces.contains(&facet.face) {
                    self.found.add(SURFACE, place, || format!("{}, which is on CAD face {}", detail(), facet.face));
                } else if is_behind != facet.back.is_some() {
                    self.found.add(SURFACE, place, || format!("{}, from the wrong side", detail()));
                } else if std::mem::replace(&mut seen[number as usize], surface) == surface {
                    self.found.add(SURFACE, place, || format!("{}, and that twice", detail()));
                }
            }
            for &number in faces.iter().flat_map(|face| &of_face[face]).filter(|&&number| seen[number as usize] != surface) {
                let facet = &file.facets[number as usize];
                self.found.add(SURFACE, Some(file.middle(&facet.nodes)), || format!("a facet of CAD face {} isn't in {}", facet.face, name));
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
        line: 0,
        has_node: vec![false; file.nodes.len()],
        has_element: vec![false; file.tets.len()],
        elements: BTreeMap::new(),
        nodes: BTreeMap::new(),
        surfaces: BTreeMap::new(),
        found: Refusals::new(),
    };
    let Ok(text) = std::str::from_utf8(text) else { return Err(one(SYNTAX, String::from("the file isn't text"))) };
    let mut part: Option<Part> = None;
    // An element's items so far, if more lines follow. If the file ends there, the element is missing.
    let mut open: Vec<&str> = Vec::new();
    let mut items: Vec<&str> = Vec::new();
    for line in text.lines() {
        reader.line += 1;
        if line.len() > LINE && !line.starts_with("**") {
            let number = reader.line;
            reader.found.add(TOO_LONG, None, || format!("line {} has more than {} characters", number, LINE));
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
            Some(Part::Heading) => {}
            Some(Part::Nodes) => reader.node(&items)?,
            Some(Part::Elements { set, nodes }) => {
                let goes_on = items.last() == Some(&"");
                if goes_on {
                    items.pop();
                }
                open.extend_from_slice(&items);
                if goes_on == (open.len() > *nodes) || open.len() > nodes + 1 {
                    return Err(reader.stop(&format!("ends an element that doesn't have {} nodes", nodes), line));
                }
                if !goes_on {
                    let set = set.clone();
                    reader.element(&open, &set)?;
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
    reader.check_surfaces();
    reader.found.finish()
}
