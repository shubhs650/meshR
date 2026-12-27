//! Reads the native format, which `docs/FORMAT.md` defines, and refuses what doesn't follow it.

use std::collections::BTreeSet;

use exact::Point;

use crate::refusal::{Refusals, one};

/// What a tag or a measure is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Body,
    Face,
    Edge,
    Vertex,
    /// The side of a shell that its normal points away from, in groups alone
    Back,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Body => "body",
            Kind::Face => "face",
            Kind::Edge => "edge",
            Kind::Vertex => "vertex",
            Kind::Back => "back",
        }
    }
}

#[derive(Clone)]
pub struct Facet {
    pub face: u32,
    /// The body on the side that the nodes turn counterclockwise for, if any
    pub front: Option<u32>,
    pub back: Option<u32>,
    pub nodes: [u32; 3],
}

impl Facet {
    pub fn is_outside(&self) -> bool {
        self.front.is_none() || self.back.is_none()
    }
}

/// What an element's cross-section adds to its nodes.
#[derive(Clone, Debug, PartialEq)]
pub enum Section {
    Solid,
    Shell { thickness: f64, offset: f64 },
    Beam { profile: String, sizes: Vec<f64>, direction: [f64; 3], offset: [f64; 2] },
    Truss { area: f64 },
    PlaneStress { thickness: f64 },
    PlaneStrain { thickness: f64 },
    Axisymmetric,
}

#[derive(Clone)]
pub struct Region {
    pub body: u32,
    pub entity: (Kind, u32),
    pub material: u32,
    pub section: u32,
}

/// A hexahedron, a wedge or a pyramid
#[derive(Clone, Copy, Debug)]
pub struct Brick {
    corners: u8,
    middles: u8,
    nodes: [u32; 20],
}

impl Brick {
    /// 5, 6 or 8
    pub fn corners(&self) -> &[u32] {
        &self.nodes[..self.corners as usize]
    }

    /// Of its edges, or nothing if it is of first order
    pub fn middles(&self) -> &[u32] {
        &self.nodes[self.corners as usize..(self.corners + self.middles) as usize]
    }

    /// Corners, and then middles
    pub fn nodes(&self) -> &[u32] {
        &self.nodes[..(self.corners + self.middles) as usize]
    }
}

/// No node has this number.
pub(crate) const NONE: u32 = u32::MAX;

/// A facet as the file has it, if the mesh has more than tetrahedra or parts that are tied. If it has four corners, the two triangles with its number and the next one in
/// `File::facets` are its halves.
#[derive(Clone, Copy, Debug)]
pub struct Outline {
    corners: [u32; 4],
    /// Its number among the triangles
    pub facet: u32,
}

impl Outline {
    pub fn corners(&self) -> &[u32] {
        if self.corners[3] == NONE { &self.corners[..3] } else { &self.corners }
    }
}

/// A triangle or a quadrilateral that is an element itself
#[derive(Clone, Copy, Debug)]
pub struct Flat {
    /// Among all elements of the file
    pub number: u32,
    pub region: u32,
    corners: u8,
    is_second_order: bool,
    nodes: [u32; 8],
}

impl Flat {
    /// They turn counterclockwise seen from the front.
    pub fn corners(&self) -> &[u32] {
        &self.nodes[..self.corners as usize]
    }

    /// From each corner to the next, or nothing if it is of first order
    pub fn middles(&self) -> &[u32] {
        let corners = self.corners as usize;
        if self.is_second_order { &self.nodes[corners..2 * corners] } else { &[] }
    }

    /// Corners, and then middles
    pub fn nodes(&self) -> &[u32] {
        &self.nodes[..self.corners as usize * if self.is_second_order { 2 } else { 1 }]
    }
}

/// An element of a beam or a truss
#[derive(Clone, Copy, Debug)]
pub struct Line {
    pub number: u32,
    pub region: u32,
    pub ends: [u32; 2],
    pub middle: Option<u32>,
}

/// The faces that meet at a CAD edge, and whether their elements run along it
#[derive(Clone)]
pub struct Joint {
    pub edge: u32,
    pub sides: Vec<(u32, bool)>,
}

/// Faces whose nodes follow others
#[derive(Clone)]
pub struct Tie {
    pub tolerance: f64,
    pub first: Vec<u32>,
    pub second: Vec<u32>,
}

/// A node that holds others
#[derive(Clone)]
pub struct Link {
    pub is_rigid: bool,
    pub node: u32,
    /// Whether it holds faces with all their nodes, or nodes
    pub has_faces: bool,
    pub held: Vec<u32>,
}

#[derive(Clone)]
pub struct Spring {
    pub node: u32,
    /// None is the ground.
    pub other: Option<u32>,
    pub stiffness: [f64; 3],
}

#[derive(Clone)]
pub struct Measure {
    pub kind: Kind,
    pub entity: u32,
    pub value: f64,
    /// What the mesh should have more than that
    pub difference: f64,
    pub allowance: f64,
}

/// Entities under a name
#[derive(Clone)]
pub struct Group {
    pub name: String,
    pub members: Vec<(Kind, u32)>,
}

pub struct File {
    pub origin: [f64; 3],
    pub step: f64,
    pub nodes: Vec<Point>,
    pub materials: Vec<String>,
    pub sections: Vec<Section>,
    pub regions: Vec<Region>,
    is_second_order: bool,
    /// The corners of each tetrahedron
    pub tets: Vec<[u32; 4]>,
    /// The nodes in the middle of its edges, or nothing at all if the mesh is of first order
    pub middles: Vec<[u32; 6]>,
    /// The other solid elements, whose numbers go on behind those of the tetrahedra
    pub bricks: Vec<Brick>,
    /// The region of each solid element. All others come behind these.
    pub region: Vec<u32>,
    pub flats: Vec<Flat>,
    pub lines: Vec<Line>,
    /// Triangles. Facets with four corners are cut in two here.
    pub facets: Vec<Facet>,
    /// The facets as the file has them, if the mesh has bricks or ties
    pub outlines: Vec<Outline>,
    /// CAD edges, each with a side of facets or elements that lies on it
    pub segments: Vec<(u32, [u32; 2])>,
    /// CAD vertices, each with its node
    pub points: Vec<(u32, u32)>,
    pub joints: Vec<Joint>,
    pub ties: Vec<Tie>,
    /// Pairs of bodies that may be in the same place
    pub overlaps: Vec<[u32; 2]>,
    pub links: Vec<Link>,
    pub springs: Vec<Spring>,
    /// Nodes with their masses
    pub masses: Vec<(u32, f64)>,
    /// How many parts there should be, if the file says so
    pub parts: Option<u32>,
    pub measures: Vec<Measure>,
    pub groups: Vec<Group>,
    /// Whether it is a part of a file, whose nodes aren't all in it
    is_part: bool,
}

impl File {
    pub fn is_second_order(&self) -> bool {
        self.is_second_order
    }

    /// The body of a solid element
    pub fn body(&self, element: usize) -> u32 {
        self.regions[self.region[element] as usize].body
    }

    pub fn elements(&self) -> usize {
        self.region.len() + self.flats.len() + self.lines.len()
    }

    /// The corners of a solid element
    pub fn corners(&self, element: usize) -> &[u32] {
        if element < self.tets.len() { &self.tets[element] } else { self.bricks[element - self.tets.len()].corners() }
    }

    /// A solid element that isn't a tetrahedron
    pub fn brick(&self, element: usize) -> Option<&Brick> {
        element.checked_sub(self.tets.len()).and_then(|number| self.bricks.get(number))
    }

    /// Whether all solid elements are tetrahedra, and every two that touch share nodes
    pub fn has_tets_alone(&self) -> bool {
        self.outlines.is_empty()
    }

    pub fn is_part(&self) -> bool {
        self.is_part
    }

    /// The solid elements and all others, if there are both, each with what belongs to them
    pub fn split(&self) -> Option<[File; 2]> {
        if self.region.is_empty() || self.region.len() == self.elements() {
            return None;
        }
        let edges: BTreeSet<u32> = self.joints.iter().map(|joint| joint.edge).collect();
        let faces: BTreeSet<u32> = self.facets.iter().map(|facet| facet.face).collect();
        let mut is_solid = vec![false; self.nodes.len()];
        (0..self.region.len()).flat_map(|element| self.corners(element)).for_each(|&node| is_solid[node as usize] = true);
        let mut is_thin = vec![false; self.nodes.len()];
        self.flats.iter().flat_map(|flat| flat.corners()).chain(self.lines.iter().flat_map(|line| &line.ends)).for_each(|&node| is_thin[node as usize] = true);
        let part = |of_solids: bool| {
            let segments = self.segments.iter().filter(|segment| edges.contains(&segment.0) != of_solids).copied().collect();
            // Those in no element at all are with the solids or with nobody.
            let points = self.points.iter().filter(|point| if of_solids { is_solid[point.1 as usize] } else { is_thin[point.1 as usize] }).copied().collect();
            let belongs = |measure: &&Measure| {
                of_solids == match measure.kind {
                    Kind::Body => true,
                    Kind::Edge => false,
                    _ => faces.contains(&measure.entity),
                }
            };
            File {
                origin: self.origin, step: self.step, nodes: self.nodes.clone(), materials: self.materials.clone(), sections: self.sections.clone(),
                regions: self.regions.clone(), is_second_order: self.is_second_order, segments, points,
                measures: self.measures.iter().filter(belongs).cloned().collect(),
                parts: None, groups: Vec::new(), springs: Vec::new(), masses: Vec::new(), links: Vec::new(), is_part: true,
                tets: if of_solids { self.tets.clone() } else { Vec::new() },
                middles: if of_solids { self.middles.clone() } else { Vec::new() },
                bricks: if of_solids { self.bricks.clone() } else { Vec::new() },
                region: if of_solids { self.region.clone() } else { Vec::new() },
                facets: if of_solids { self.facets.clone() } else { Vec::new() },
                outlines: if of_solids { self.outlines.clone() } else { Vec::new() },
                ties: if of_solids { self.ties.clone() } else { Vec::new() },
                overlaps: if of_solids { self.overlaps.clone() } else { Vec::new() },
                flats: if of_solids { Vec::new() } else { self.flats.clone() },
                lines: if of_solids { Vec::new() } else { self.lines.clone() },
                joints: if of_solids { Vec::new() } else { self.joints.clone() },
            }
        };
        Some([part(true), part(false)])
    }

    /// The solid elements of some bodies, with what belongs to them, as if there were no others. All nodes keep their numbers.
    pub fn with_bodies(&self, bodies: &BTreeSet<u32>) -> File {
        let is_kept: Vec<bool> = (0..self.region.len()).map(|element| bodies.contains(&self.body(element))).collect();
        let (of_tets, of_bricks) = is_kept.split_at(self.tets.len());
        fn kept<T: Clone>(all: &[T], is_kept: &[bool]) -> Vec<T> {
            all.iter().zip(is_kept).filter(|own| *own.1).map(|own| own.0.clone()).collect()
        }
        let side = |body: Option<u32>| body.filter(|body| bodies.contains(body));
        let of_facets: Vec<bool> = self.facets.iter().map(|facet| side(facet.front).or(side(facet.back)).is_some()).collect();
        let facets: Vec<Facet> = kept(&self.facets, &of_facets).into_iter().map(|facet| Facet { front: side(facet.front), back: side(facet.back), ..facet }).collect();
        let mut place = vec![0; self.facets.len()];
        let mut count = 0;
        for (number, _) in of_facets.iter().enumerate().filter(|own| *own.1) {
            place[number] = count;
            count += 1;
        }
        let outlines = self.outlines.iter().filter(|outline| of_facets[outline.facet as usize]).map(|outline| Outline { corners: outline.corners, facet: place[outline.facet as usize] }).collect();
        let faces: BTreeSet<u32> = facets.iter().map(|facet| facet.face).collect();
        let outer: BTreeSet<u32> = facets.iter().filter(|facet| facet.is_outside()).map(|facet| facet.face).collect();
        let mut sides: BTreeSet<[u32; 2]> = BTreeSet::new();
        let mut is_on = vec![false; self.nodes.len()];
        for (_, corners) in self.panels().into_iter().filter(|(facet, _)| faces.contains(&facet.face)) {
            for (k, &a) in corners.iter().enumerate() {
                let b = corners[(k + 1) % corners.len()];
                sides.insert([a.min(b), a.max(b)]);
                is_on[a as usize] = true;
            }
        }
        // A tie holds what is left of its sides, if there is anything on both.
        let tied = self.ties.iter().map(|tie| {
            let own = |faces: &[u32]| faces.iter().copied().filter(|face| outer.contains(face)).collect::<Vec<u32>>();
            Tie { tolerance: tie.tolerance, first: own(&tie.first), second: own(&tie.second) }
        });
        let ties: Vec<Tie> = tied.filter(|tie| !tie.first.is_empty() && !tie.second.is_empty()).collect();
        let bricks = kept(&self.bricks, of_bricks);
        File {
            origin: self.origin, step: self.step, nodes: self.nodes.clone(), materials: self.materials.clone(), sections: self.sections.clone(),
            regions: self.regions.clone(), is_second_order: self.is_second_order, tets: kept(&self.tets, of_tets), middles: kept(&self.middles, of_tets),
            region: kept(&self.region, &is_kept), flats: Vec::new(), lines: Vec::new(), facets,
            outlines: if bricks.is_empty() && ties.is_empty() { Vec::new() } else { outlines },
            segments: self.segments.iter().filter(|(_, [a, b])| sides.contains(&[*a.min(b), *a.max(b)])).copied().collect(),
            points: self.points.iter().filter(|point| is_on[point.1 as usize]).copied().collect(),
            joints: Vec::new(), ties, overlaps: Vec::new(), links: Vec::new(), springs: Vec::new(), masses: Vec::new(), parts: None,
            measures: self.measures.iter().filter(|measure| if measure.kind == Kind::Body { bodies.contains(&measure.entity) } else { faces.contains(&measure.entity) }).cloned().collect(),
            groups: Vec::new(), is_part: true, bricks,
        }
    }

    /// The facets as the file has them, with their corners
    pub fn panels(&self) -> Vec<(&Facet, &[u32])> {
        if self.outlines.is_empty() {
            return self.facets.iter().map(|facet| (facet, &facet.nodes[..])).collect();
        }
        self.outlines.iter().map(|outline| (&self.facets[outline.facet as usize], outline.corners())).collect()
    }

    /// Whether it is a mesh of shells, beams or 2D elements
    pub fn is_thin(&self) -> bool {
        self.region.is_empty()
    }

    /// The CAD entity and the section of a region
    pub fn tags(&self, region: u32) -> (u32, &Section) {
        let region = &self.regions[region as usize];
        (region.entity.1, &self.sections[region.section as usize])
    }

    /// Each body that has a region, once, or in a part of a file each one that has solid elements
    pub fn bodies(&self) -> Vec<u32> {
        let mut is_used = vec![!self.is_part; self.regions.len()];
        self.region.iter().for_each(|&region| is_used[region as usize] = true);
        let mut bodies: Vec<u32> = self.regions.iter().zip(is_used).filter(|(_, is_used)| *is_used).map(|(region, _)| region.body).collect();
        bodies.sort_unstable();
        bodies.dedup();
        bodies
    }

    pub fn place(&self, node: u32) -> [f64; 3] {
        let node = self.nodes[node as usize];
        let steps = [node.x(), node.y(), node.z()];
        [0, 1, 2].map(|k| self.origin[k] + self.step * steps[k] as f64)
    }

    /// The middle of some nodes
    pub fn middle(&self, nodes: &[u32]) -> [f64; 3] {
        let mut sum = [0.0; 3];
        for &node in nodes {
            let at = self.place(node);
            for k in 0..3 {
                sum[k] += at[k] / nodes.len() as f64;
            }
        }
        sum
    }
}

struct Reader<'a> {
    text: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    /// The next item, or an empty one at the end of the text
    fn item(&mut self) -> &'a [u8] {
        let text = self.text;
        while self.at < text.len() && (text[self.at] == b' ' || text[self.at] == b'\n') {
            self.at += 1;
        }
        let start = self.at;
        while self.at < text.len() && text[self.at] != b' ' && text[self.at] != b'\n' {
            self.at += 1;
        }
        &text[start..self.at]
    }

    /// The rest of the line
    fn line(&mut self) -> Result<&'a [u8], Refusals> {
        let start = self.at;
        while self.at < self.text.len() && self.text[self.at] != b'\n' {
            self.at += 1;
        }
        if self.at == self.text.len() {
            return Err(self.ended());
        }
        let line = &self.text[start..self.at];
        self.at += 1;
        Ok(line)
    }

    fn line_number(&self) -> usize {
        1 + self.text[..self.at].iter().filter(|&&byte| byte == b'\n').count()
    }

    fn ended(&self) -> Refusals {
        one("truncated", format!("the file ends on line {}, before its `end`", self.line_number()))
    }

    /// `expected` says what should have been there.
    fn wrong(&self, reason: &'static str, item: &[u8], expected: &str) -> Refusals {
        if item.is_empty() {
            return self.ended();
        }
        let shown = String::from_utf8_lossy(&item[..item.len().min(40)]);
        one(reason, format!("line {} has `{}` instead of {}", self.line_number(), shown, expected))
    }

    fn word(&mut self, word: &str) -> Result<(), Refusals> {
        let item = self.item();
        if item == word.as_bytes() { Ok(()) } else { Err(self.wrong("bad-structure", item, &format!("`{}`", word))) }
    }

    fn integer(&mut self) -> Result<i64, Refusals> {
        let item = self.item();
        let (is_negative, digits) = match item {
            [b'-', rest @ ..] => (true, rest),
            _ => (false, item),
        };
        let has_one_spelling = digits != b"0" || !is_negative;
        let is_short = !digits.is_empty() && digits.len() <= 18 && (digits[0] != b'0' || digits.len() == 1);
        if !has_one_spelling || !is_short || !digits.iter().all(|digit| digit.is_ascii_digit()) {
            return Err(self.wrong("bad-number", item, "an integer"));
        }
        let mut size = 0i64;
        for &digit in digits {
            size = 10 * size + (digit - b'0') as i64;
        }
        Ok(if is_negative { -size } else { size })
    }

    fn tag(&mut self) -> Result<u32, Refusals> {
        let number = self.integer()?;
        u32::try_from(number).map_err(|_| one("bad-number", format!("line {}: {} is no tag", self.line_number(), number)))
    }

    /// A number below `count`, or else `reason`
    fn index(&mut self, count: usize, reason: &'static str) -> Result<u32, Refusals> {
        let number = self.integer()?;
        if number < 0 || number as usize >= count {
            let line = self.line_number();
            return Err(one(reason, format!("line {} names number {} of {}, counted from 0", line, number, count)));
        }
        Ok(number as u32)
    }

    fn float(&mut self) -> Result<f64, Refusals> {
        let item = self.item();
        let number = std::str::from_utf8(item).ok().and_then(|text| text.parse::<f64>().ok());
        match number {
            Some(number) if number.is_finite() => Ok(number),
            _ => Err(self.wrong("bad-number", item, "a finite number")),
        }
    }

    fn floats<const N: usize>(&mut self) -> Result<[f64; N], Refusals> {
        let mut all = [0.0; N];
        for number in all.iter_mut() {
            *number = self.float()?;
        }
        Ok(all)
    }

    /// The count after a part's name. A wrong one can't make us reserve more than the file could fill.
    fn count(&mut self) -> Result<usize, Refusals> {
        let count = self.integer()?;
        if count < 0 || count >= u32::MAX as i64 {
            return Err(one("bad-number", format!("line {}: {} is no count", self.line_number(), count)));
        }
        if count as usize > self.text.len() - self.at {
            let line = self.line_number();
            return Err(one("truncated", format!("line {} announces {} entries, more than the file holds", line, count)));
        }
        Ok(count as usize)
    }

    fn kind(&mut self) -> Result<Kind, Refusals> {
        let item = self.item();
        for kind in [Kind::Body, Kind::Face, Kind::Edge, Kind::Vertex] {
            if item == kind.name().as_bytes() {
                return Ok(kind);
            }
        }
        Err(self.wrong("bad-structure", item, "`body`, `face`, `edge` or `vertex`"))
    }

    fn side(&mut self) -> Result<Option<u32>, Refusals> {
        let start = self.at;
        if self.item() == b"-" {
            return Ok(None);
        }
        self.at = start;
        Ok(Some(self.tag()?))
    }
}

fn section(from: &mut Reader) -> Result<Section, Refusals> {
    let item = from.item();
    Ok(match item {
        b"solid" => Section::Solid,
        b"axisymmetric" => Section::Axisymmetric,
        b"plane-stress" => Section::PlaneStress { thickness: from.float()? },
        b"plane-strain" => Section::PlaneStrain { thickness: from.float()? },
        b"truss" => Section::Truss { area: from.float()? },
        b"shell" => Section::Shell { thickness: from.float()?, offset: from.float()? },
        b"beam" => {
            let (direction, offset) = (from.floats::<3>()?, from.floats::<2>()?);
            let profile = String::from_utf8_lossy(from.item()).into_owned();
            let mut sizes = Vec::new();
            for _ in 0..from.count()? {
                sizes.push(from.float()?);
            }
            Section::Beam { profile, sizes, direction, offset }
        }
        _ => return Err(from.wrong("bad-structure", item, "a section")),
    })
}

/// What a file has in this order
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Family {
    Tet,
    Brick,
    Thin,
}

/// All shapes, with the numbers of corners and of middles
const KNOWN: [(&str, Family, usize, usize); 13] = [
    ("tet4", Family::Tet, 4, 0),
    ("tet10", Family::Tet, 4, 6),
    ("pyramid5", Family::Brick, 5, 0),
    ("wedge6", Family::Brick, 6, 0),
    ("wedge15", Family::Brick, 6, 9),
    ("hex8", Family::Brick, 8, 0),
    ("hex20", Family::Brick, 8, 12),
    ("tri3", Family::Thin, 3, 0),
    ("tri6", Family::Thin, 3, 3),
    ("quad4", Family::Thin, 4, 0),
    ("quad8", Family::Thin, 4, 4),
    ("line2", Family::Thin, 2, 0),
    ("line3", Family::Thin, 2, 1),
];

pub fn read(text: &[u8]) -> Result<File, Refusals> {
    let mut from = Reader { text, at: 0 };
    if from.item() != b"meshr-mesh" {
        return Err(one("bad-header", "this is no native mesh file: it doesn't start with `meshr-mesh`".to_string()));
    }
    let version = from.item();
    if version != b"6" {
        return Err(from.wrong("bad-header", version, "version 6"));
    }

    from.word("frame")?;
    let [x, y, z, step] = from.floats::<4>()?;
    // Then every coordinate is an exact multiple of the step, and the checks hold for what a solver will read.
    if !(step > 0.0 && step.is_normal() && step.to_bits() << 12 == 0) {
        return Err(one("bad-frame", format!("the step {:e} is no positive power of two", step)));
    }

    from.word("nodes")?;
    let count = from.count()?;
    let mut nodes = Vec::with_capacity(count);
    for number in 0..count {
        let (x, y, z) = (from.integer()?, from.integer()?, from.integer()?);
        let Some(node) = Point::new(x, y, z) else {
            return Err(one("node-off-grid", format!("node {} is ({}, {}, {}), and the limit is 2^40", number, x, y, z)));
        };
        nodes.push(node);
    }

    from.word("materials")?;
    let count = from.count()?;
    from.line()?;
    let mut materials: Vec<String> = Vec::with_capacity(count);
    for _ in 0..count {
        let name = String::from_utf8_lossy(from.line()?).into_owned();
        if name.is_empty() || materials.contains(&name) {
            return Err(one("bad-material", format!("line {}: a material has the name `{}` of another one, or none", from.line_number() - 1, name)));
        }
        materials.push(name);
    }

    from.word("sections")?;
    let count = from.count()?;
    let mut sections = Vec::with_capacity(count);
    for _ in 0..count {
        sections.push(section(&mut from)?);
    }

    from.word("regions")?;
    let count = from.count()?;
    let mut regions = Vec::with_capacity(count);
    for _ in 0..count {
        let (body, entity) = (from.tag()?, (from.kind()?, from.tag()?));
        let material = from.index(materials.len(), "no-such-material")?;
        let section = from.index(sections.len(), "no-such-section")?;
        regions.push(Region { body, entity, material, section });
    }

    let (mut tets, mut middles, mut region) = (Vec::new(), Vec::new(), Vec::new());
    let (mut bricks, mut flats, mut lines) = (Vec::new(), Vec::new(), Vec::new());
    let mut number = 0;
    let mut seen: Vec<(&str, Family, bool)> = Vec::new();
    let mut item = from.item();
    while item == b"elements" {
        let shape = from.item();
        let Some(&(name, family, corners, between)) = KNOWN.iter().find(|known| known.0.as_bytes() == shape) else {
            return Err(from.wrong("bad-structure", shape, "a shape"));
        };
        if seen.iter().any(|before| before.0 == name) {
            return Err(from.wrong("bad-structure", shape, "a shape that didn't come before"));
        }
        let is_second_order = between > 0;
        if seen.iter().any(|before| before.1 > family) {
            return Err(from.wrong("bad-structure", shape, "a shape that comes after those before: tetrahedra, other solids, and then the rest"));
        }
        // A pyramid has no middle nodes in any solver.
        if seen.iter().any(|before| before.2 != is_second_order) {
            return Err(from.wrong("not-supported", shape, "a shape of the same order as those before"));
        }
        seen.push((name, family, is_second_order));
        for _ in 0..from.count()? {
            let its_region = from.index(regions.len(), "no-such-region")?;
            let mut all = [NONE; 20];
            for node in all[..corners + between].iter_mut() {
                *node = from.index(nodes.len(), "no-such-node")?;
            }
            let [a, b, c, d, e, f, g, h, i, j, ..] = all;
            match family {
                Family::Tet => {
                    region.push(its_region);
                    tets.push([a, b, c, d]);
                    if is_second_order {
                        middles.push([e, f, g, h, i, j]);
                    }
                }
                Family::Brick => {
                    region.push(its_region);
                    bricks.push(Brick { corners: corners as u8, middles: between as u8, nodes: all });
                }
                Family::Thin if corners == 2 => {
                    lines.push(Line { number, region: its_region, ends: [a, b], middle: is_second_order.then_some(c) })
                }
                Family::Thin => {
                    flats.push(Flat { number, region: its_region, corners: corners as u8, is_second_order, nodes: [a, b, c, d, e, f, g, h] })
                }
            }
            number += 1;
        }
        item = from.item();
    }
    if item != b"facets" {
        return Err(from.wrong("bad-structure", item, "`facets`"));
    }
    if number == 0 {
        return Err(one("no-elements", "the mesh is empty".to_string()));
    }

    let count = from.count()?;
    let mut facets = Vec::with_capacity(count);
    let mut outlines = Vec::new();
    for _ in 0..count {
        let face = from.tag()?;
        let (front, back) = (from.side()?, from.side()?);
        let item = from.item();
        let is_quad = item == b"4" && !bricks.is_empty();
        if item != b"3" && !is_quad {
            let known = if bricks.is_empty() { "`3`, the only number of corners that facets have here" } else { "`3` or `4` corners" };
            return Err(from.wrong("not-supported", item, known));
        }
        let mut corners = [NONE; 4];
        for node in corners[..if is_quad { 4 } else { 3 }].iter_mut() {
            *node = from.index(nodes.len(), "no-such-node")?;
        }
        let [a, b, c, d] = corners;
        outlines.push(Outline { corners, facet: facets.len() as u32 });
        facets.push(Facet { face, front, back, nodes: [a, b, c] });
        if is_quad {
            facets.push(Facet { face, front, back, nodes: [c, d, a] });
        }
    }

    from.word("segments")?;
    let count = from.count()?;
    let mut segments = Vec::with_capacity(count);
    for _ in 0..count {
        let edge = from.tag()?;
        segments.push((edge, [from.index(nodes.len(), "no-such-node")?, from.index(nodes.len(), "no-such-node")?]));
    }
    from.word("points")?;
    let count = from.count()?;
    let mut points = Vec::with_capacity(count);
    for _ in 0..count {
        let vertex = from.tag()?;
        points.push((vertex, from.index(nodes.len(), "no-such-node")?));
    }

    from.word("joints")?;
    let count = from.count()?;
    let mut joints: Vec<Joint> = Vec::with_capacity(count);
    for _ in 0..count {
        let edge = from.tag()?;
        let mut sides = Vec::new();
        for _ in 0..from.count()? {
            let face = from.tag()?;
            let item = from.item();
            sides.push((face, match item {
                b"+" => true,
                b"-" => false,
                _ => return Err(from.wrong("bad-structure", item, "`+` or `-`")),
            }));
        }
        joints.push(Joint { edge, sides });
    }

    from.word("ties")?;
    let count = from.count()?;
    let faces = |from: &mut Reader| -> Result<Vec<u32>, Refusals> { (0..from.count()?).map(|_| from.tag()).collect() };
    let mut ties = Vec::with_capacity(count);
    for _ in 0..count {
        ties.push(Tie { tolerance: from.float()?, first: faces(&mut from)?, second: faces(&mut from)? });
    }
    if bricks.is_empty() && ties.is_empty() {
        outlines = Vec::new();
    }
    from.word("overlaps")?;
    let count = from.count()?;
    let mut overlaps = Vec::with_capacity(count);
    for _ in 0..count {
        overlaps.push([from.tag()?, from.tag()?]);
    }
    from.word("links")?;
    let count = from.count()?;
    let mut links = Vec::with_capacity(count);
    for _ in 0..count {
        let item = from.item();
        if item != b"rigid" && item != b"distributing" {
            return Err(from.wrong("bad-structure", item, "`rigid` or `distributing`"));
        }
        let node = from.index(nodes.len(), "no-such-node")?;
        let what = from.item();
        let held = match what {
            b"faces" => faces(&mut from)?,
            b"nodes" => (0..from.count()?).map(|_| from.index(nodes.len(), "no-such-node")).collect::<Result<_, _>>()?,
            _ => return Err(from.wrong("bad-structure", what, "`faces` or `nodes`")),
        };
        links.push(Link { is_rigid: item == b"rigid", node, has_faces: what == b"faces", held });
    }
    from.word("springs")?;
    let count = from.count()?;
    let mut springs = Vec::with_capacity(count);
    for _ in 0..count {
        let node = from.index(nodes.len(), "no-such-node")?;
        let start = from.at;
        let other = if from.item() == b"-" {
            None
        } else {
            from.at = start;
            Some(from.index(nodes.len(), "no-such-node")?)
        };
        springs.push(Spring { node, other, stiffness: from.floats::<3>()? });
    }
    from.word("masses")?;
    let count = from.count()?;
    let mut masses = Vec::with_capacity(count);
    for _ in 0..count {
        masses.push((from.index(nodes.len(), "no-such-node")?, from.float()?));
    }
    from.word("parts")?;
    let parts = from.side()?;

    from.word("measures")?;
    let count = from.count()?;
    let mut measures = Vec::with_capacity(count);
    for _ in 0..count {
        let (kind, entity) = (from.kind()?, from.tag()?);
        let [value, difference, allowance] = from.floats::<3>()?;
        if value <= 0.0 || value + difference <= 0.0 || allowance < 0.0 {
            let stated = format!("{:+} for flat elements, give or take {}", difference, allowance);
            let detail = format!("{} {} is said to measure {} {}", kind.name(), entity, value, stated);
            return Err(one("bad-measure", detail));
        }
        measures.push(Measure { kind, entity, value, difference, allowance });
    }

    from.word("groups")?;
    let count = from.count()?;
    from.line()?;
    let known = |all: &mut dyn Iterator<Item = u32>| all.collect::<BTreeSet<u32>>();
    let bodies = known(&mut regions.iter().map(|region| region.body));
    let sheets = known(&mut flats.iter().map(|flat: &Flat| regions[flat.region as usize].entity.1));
    let faces = known(&mut facets.iter().map(|facet| facet.face).chain(sheets.iter().copied()));
    let edges = known(&mut segments.iter().map(|segment| segment.0));
    let vertices = known(&mut points.iter().map(|point| point.0));
    let mut groups: Vec<Group> = Vec::with_capacity(count);
    for _ in 0..count {
        let name = String::from_utf8_lossy(from.line()?).into_owned();
        if name.is_empty() || groups.iter().any(|group| group.name == name) {
            return Err(one("bad-group", format!("line {}: a group has the name `{}` of another one, or none", from.line_number(), name)));
        }
        let mut members = Vec::new();
        for _ in 0..from.count()? {
            let start = from.at;
            let kind = if from.item() == b"back" {
                Kind::Back
            } else {
                from.at = start;
                from.kind()?
            };
            let entity = from.tag()?;
            let all = match kind {
                Kind::Body => &bodies,
                Kind::Face => &faces,
                Kind::Edge => &edges,
                Kind::Vertex => &vertices,
                Kind::Back => &sheets,
            };
            if !all.contains(&entity) {
                let detail = format!("line {}: the mesh has no {} {}", from.line_number(), kind.name(), entity);
                return Err(one("no-such-entity", detail));
            }
            members.push((kind, entity));
        }
        from.line()?;
        groups.push(Group { name, members });
    }
    from.word("end")?;
    let rest = from.item();
    if !rest.is_empty() {
        return Err(from.wrong("trailing-data", rest, "the end of the file"));
    }
    let is_second_order = seen.iter().any(|shape| shape.2);
    Ok(File {
        origin: [x, y, z], step, nodes, materials, sections, regions, is_second_order, tets, middles, bricks, region, flats, lines, facets, outlines,
        segments, points, joints, ties, overlaps, links, springs, masses, parts, measures, groups, is_part: false,
    })
}
