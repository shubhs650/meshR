//! What an Abaqus input file has to say about sets, sections, and shells, beams and 2D elements. `docs/algorithms/writers.md` has the names.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::bricks;
use crate::curved::EDGES;
use crate::file::{File, Flat, Kind, Line, Section};

/// The sides of a shell in a surface, beside 0 to 3 for the faces of a solid or 2D element
pub(crate) const FRONT: u8 = 10;
pub(crate) const BACK: u8 = 11;

/// The shells, beams and 2D elements of a file, by their number
pub(crate) struct Elements<'a> {
    file: &'a File,
    /// The number of the first one
    first: u32,
    /// Each as a place in the flat ones, or among the lines behind them
    place: Vec<u32>,
}

pub(crate) enum Element<'a> {
    Flat(&'a Flat),
    Line(&'a Line),
}

impl<'a> Elements<'a> {
    pub fn of(file: &'a File) -> Elements<'a> {
        let first = file.region.len() as u32;
        let mut place = vec![0; file.flats.len() + file.lines.len()];
        file.flats.iter().enumerate().for_each(|(k, flat)| place[(flat.number - first) as usize] = k as u32);
        file.lines.iter().enumerate().for_each(|(k, line)| place[(line.number - first) as usize] = (file.flats.len() + k) as u32);
        Elements { file, first, place }
    }

    fn get(&self, number: u32) -> Element<'a> {
        let place = self.place[(number - self.first) as usize] as usize;
        let flats = self.file.flats.len();
        if place < flats { Element::Flat(&self.file.flats[place]) } else { Element::Line(&self.file.lines[place - flats]) }
    }

    /// The type that an element should have, and its nodes in their order
    pub fn expected(&self, number: u32, is_calculix: bool) -> (&'static str, Vec<u32>) {
        match self.get(number) {
            Element::Flat(flat) => {
                let places = usize::from(flat.corners().len() == 4) + if flat.middles().is_empty() { 0 } else { 2 };
                let types = match self.file.tags(flat.region).1 {
                    Section::PlaneStress { .. } => ["CPS3", "CPS4", "CPS6", "CPS8"],
                    Section::PlaneStrain { .. } => ["CPE3", "CPE4", "CPE6", "CPE8"],
                    Section::Axisymmetric => ["CAX3", "CAX4", "CAX6", "CAX8"],
                    _ if is_calculix => ["S3", "S4", "S6", "S8R"],
                    _ => ["S3", "S4", "STRI65", "S8R"],
                };
                (types[places], flat.nodes().to_vec())
            }
            Element::Line(line) => {
                let section = self.file.tags(line.region).1;
                let is_truss = matches!(section, Section::Truss { .. });
                // CalculiX wants another type for these.
                let is_hollow = matches!(section, Section::Beam { profile, .. } if profile == "pipe" || profile == "box");
                let [a, b] = line.ends;
                match line.middle {
                    // The middle node comes between the others.
                    Some(middle) => (if is_truss { "T3D3" } else if is_calculix && is_hollow { "B32R" } else { "B32" }, vec![a, middle, b]),
                    None => (if is_truss { "T3D2" } else { "B31" }, vec![a, b]),
                }
            }
        }
    }
}

/// Sets of elements, sets of nodes, and surfaces, by name
#[derive(Default)]
pub(crate) struct Names {
    pub elements: BTreeMap<String, Vec<u32>>,
    pub nodes: BTreeMap<String, Vec<u32>>,
    /// Without the sides of solids
    pub surfaces: BTreeMap<String, Vec<(u32, u8)>>,
}

pub(crate) fn names(file: &File) -> Names {
    let mut names = Names::default();
    let mut on_side: HashMap<[u32; 2], Vec<(&Flat, usize)>> = HashMap::new();
    let mut middles: HashMap<[u32; 2], u32> = HashMap::new();
    let side = |a: u32, b: u32| [a.min(b), a.max(b)];
    // By kind and entity
    let mut elements: BTreeMap<(Kind, u32), Vec<u32>> = BTreeMap::new();
    let mut nodes: BTreeMap<(Kind, u32), Vec<u32>> = BTreeMap::new();
    let mut surfaces: BTreeMap<(Kind, u32), Vec<(u32, u8)>> = BTreeMap::new();
    let mut regions: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for flat in &file.flats {
        let (face, section) = file.tags(flat.region);
        regions.entry(flat.region).or_default().push(flat.number);
        elements.entry((Kind::Body, file.regions[flat.region as usize].body)).or_default().push(flat.number);
        elements.entry((Kind::Face, face)).or_default().push(flat.number);
        nodes.entry((Kind::Face, face)).or_default().extend_from_slice(flat.nodes());
        if matches!(section, Section::Shell { .. }) {
            surfaces.entry((Kind::Face, face)).or_default().push((flat.number, FRONT));
            surfaces.entry((Kind::Back, face)).or_default().push((flat.number, BACK));
        }
        let corners = flat.corners();
        for (k, &a) in corners.iter().enumerate() {
            let side = side(a, corners[(k + 1) % corners.len()]);
            on_side.entry(side).or_default().push((flat, k));
            if let Some(&middle) = flat.middles().get(k) {
                middles.insert(side, middle);
            }
        }
    }
    for line in &file.lines {
        let edge = file.tags(line.region).0;
        regions.entry(line.region).or_default().push(line.number);
        elements.entry((Kind::Body, file.regions[line.region as usize].body)).or_default().push(line.number);
        elements.entry((Kind::Edge, edge)).or_default().push(line.number);
        if let Some(middle) = line.middle {
            middles.insert(side(line.ends[0], line.ends[1]), middle);
        }
    }
    let mut is_thin = vec![false; file.nodes.len()];
    file.flats.iter().flat_map(|flat| flat.nodes()).chain(file.lines.iter().flat_map(|line| &line.ends)).for_each(|&node| is_thin[node as usize] = true);
    // Middles are looked up between nodes that lie on something.
    let mut is_outer = vec![false; file.nodes.len()];
    let outer = file.facets.iter().flat_map(|facet| &facet.nodes).chain(file.outlines.iter().flat_map(|outline| outline.corners()));
    outer.chain(file.segments.iter().flat_map(|segment| &segment.1)).for_each(|&node| is_outer[node as usize] = true);
    for element in 0..file.region.len() {
        regions.entry(file.region[element]).or_default().push(element as u32);
        elements.entry((Kind::Body, file.body(element))).or_default().push(element as u32);
        let corners = file.corners(element);
        let (edges, between): (&[[usize; 2]], &[u32]) = match (file.brick(element), file.middles.get(element)) {
            (Some(brick), _) => (bricks::edges_of(brick), brick.middles()),
            (None, Some(middles)) => (&EDGES, middles),
            _ => (&[], &[]),
        };
        for (&[a, b], &middle) in edges.iter().zip(between).filter(|(ends, _)| ends.iter().all(|&k| is_outer[corners[k] as usize])) {
            middles.insert(side(corners[a], corners[b]), middle);
        }
    }
    for (facet, corners) in file.panels() {
        let on_face = nodes.entry((Kind::Face, facet.face)).or_default();
        on_face.extend_from_slice(corners);
        on_face.extend((0..corners.len()).filter_map(|k| middles.get(&side(corners[k], corners[(k + 1) % corners.len()]))));
    }
    // Edges of solids alone have no names of their own.
    let named: BTreeSet<u32> = file.segments.iter().filter(|(_, ends)| ends.iter().all(|&node| is_thin[node as usize])).map(|segment| segment.0).collect();
    for &(edge, [a, b]) in &file.segments {
        let on_edge = nodes.entry((Kind::Edge, edge)).or_default();
        on_edge.extend([a, b]);
        on_edge.extend(middles.get(&side(a, b)));
        for (flat, k) in on_side.get(&side(a, b)).into_iter().flatten() {
            if !matches!(file.tags(flat.region).1, Section::Shell { .. }) {
                surfaces.entry((Kind::Edge, edge)).or_default().push((flat.number, *k as u8));
            }
        }
    }
    for &(vertex, node) in &file.points {
        nodes.entry((Kind::Vertex, vertex)).or_default().push(node);
    }

    for (region, all) in regions {
        names.elements.insert(format!("E_REGION_{}", region), all);
    }
    for (&(kind, entity), all) in &elements {
        names.elements.insert(format!("E_{}_{}", kind.name().to_ascii_uppercase(), entity), all.clone());
    }
    for (&(kind, entity), all) in nodes.iter().filter(|((kind, entity), _)| *kind == Kind::Face || (*kind == Kind::Edge && named.contains(entity))) {
        names.nodes.insert(format!("N_{}_{}", kind.name().to_ascii_uppercase(), entity), all.clone());
    }
    for (&(kind, entity), all) in &surfaces {
        names.surfaces.insert(format!("S_{}_{}", kind.name().to_ascii_uppercase(), entity), all.clone());
    }
    for group in &file.groups {
        let name = group.name.to_ascii_uppercase();
        let members: BTreeSet<(Kind, u32)> = group.members.iter().copied().collect();
        // The back of a face has the elements and nodes of the face.
        let faces = members.iter().map(|&(kind, entity)| (if kind == Kind::Back { Kind::Face } else { kind }, entity)).collect::<BTreeSet<_>>();
        let of_elements: Vec<u32> = faces.iter().flat_map(|member| elements.get(member)).flatten().copied().collect();
        let of_nodes: Vec<u32> = faces.iter().flat_map(|member| nodes.get(member)).flatten().copied().collect();
        let sides: Vec<(u32, u8)> = members.iter().flat_map(|member| surfaces.get(member)).flatten().copied().collect();
        if !of_elements.is_empty() {
            names.elements.insert(name.clone(), of_elements);
        }
        if !of_nodes.is_empty() {
            names.nodes.insert(name.clone(), of_nodes);
        }
        if !sides.is_empty() {
            names.surfaces.insert(name, sides);
        }
    }
    names
}

/// A keyword that gives a set of elements a section, with its other parameters and all numbers behind it
#[derive(Debug, PartialEq)]
pub(crate) struct Stated {
    pub word: &'static str,
    pub material: String,
    pub profile: String,
    /// OFFSET, or OFFSET1 and OFFSET2
    pub offsets: Vec<f64>,
    pub numbers: Vec<f64>,
}

/// What has to be said of a region, or none if the solver can't have its section. For CalculiX the offset of a beam is in parameters, and says
/// where the line is, seen from the middle. For Abaqus it is in the sizes of two profiles.
pub(crate) fn expected(file: &File, region: u32, is_calculix: bool) -> Option<Stated> {
    let material = file.materials[file.regions[region as usize].material as usize].to_ascii_uppercase();
    let stated = |word, profile: &str, offsets: Vec<f64>, numbers: Vec<f64>| Stated { word, material: material.clone(), profile: profile.to_string(), offsets, numbers };
    match file.tags(region).1 {
        Section::Solid | Section::Axisymmetric => Some(stated("*SOLID SECTION", "", vec![], vec![])),
        Section::PlaneStress { thickness: size } | Section::PlaneStrain { thickness: size } | Section::Truss { area: size } => {
            Some(stated("*SOLID SECTION", "", vec![], vec![*size]))
        }
        Section::Shell { thickness, offset } => Some(stated("*SHELL SECTION", "", vec![*offset], vec![*thickness])),
        Section::Beam { profile, sizes, direction, offset: [x, y] } => {
            // The outline of the section, and its sizes as solvers want them
            let (name, outline, numbers) = match (profile.as_str(), &sizes[..]) {
                // An ellipse by its diameters for CalculiX, and a circle by its radius for Abaqus
                ("circle", &[r]) => ("CIRC", [2.0 * r; 2], if is_calculix { vec![2.0 * r; 2] } else { vec![r] }),
                ("pipe", &[r, _]) => ("PIPE", [2.0 * r; 2], sizes.clone()),
                ("rectangle", &[w, h]) => ("RECT", [w, h], sizes.clone()),
                ("box", &[w, h, t]) => ("BOX", [w, h], vec![w, h, t, t, t, t]),
                ("i", &[h, b1, b2, t1, t2, web]) if !is_calculix => {
                    let areas = [(b1 * t1, t1 / 2.0), ((h - t1 - t2) * web, (h + t1 - t2) / 2.0), (b2 * t2, h - t2 / 2.0)];
                    let middle = areas.iter().map(|(area, at)| area * at).sum::<f64>() / areas.iter().map(|(area, _)| area).sum::<f64>();
                    let numbers = [middle - y, h, b1, b2, t1, t2, web].into_iter().chain(*direction).collect();
                    // It can move along the web only.
                    return (*x == 0.0).then(|| stated("*BEAM SECTION", "I", vec![], numbers));
                }
                ("path", _) if !is_calculix => {
                    let mut numbers = vec![((sizes.len() - 2) / 3) as f64, sizes[0] + x, sizes[1] + y];
                    for wall in sizes[2..].chunks(3) {
                        numbers.extend([wall[0] + x, wall[1] + y, wall[2]]);
                    }
                    numbers.extend(direction);
                    return Some(stated("*BEAM SECTION", "ARBITRARY", vec![], numbers));
                }
                _ => return None,
            };
            let is_centred = [*x, *y] == [0.0; 2];
            let offsets = if is_centred { vec![] } else { vec![-x / outline[0], -y / outline[1]] };
            (is_centred || is_calculix).then(|| stated("*BEAM SECTION", name, offsets, numbers.into_iter().chain(*direction).collect()))
        }
    }
}

impl Stated {
    /// Up to what is lost when a number is cut to 20 characters
    pub fn agrees(&self, other: &Stated) -> bool {
        let near = |p: &[f64], q: &[f64]| p.len() == q.len() && p.iter().zip(q).all(|(p, q)| (p - q).abs() <= 1e-11 * (p.abs() + q.abs()) + 1e-300);
        // No offset is the same as one of 0.
        let offsets = |of: &Stated| if of.offsets.iter().all(|&offset| offset == 0.0) { Vec::new() } else { of.offsets.clone() };
        self.word == other.word && self.material == other.material && self.profile == other.profile
            && near(&offsets(self), &offsets(other)) && near(&self.numbers, &other.numbers)
    }
}
