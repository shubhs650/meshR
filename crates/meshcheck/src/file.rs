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
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Body => "body",
            Kind::Face => "face",
            Kind::Edge => "edge",
            Kind::Vertex => "vertex",
        }
    }
}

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

pub struct Measure {
    pub kind: Kind,
    pub entity: u32,
    pub value: f64,
    /// What the mesh should have more than that
    pub difference: f64,
    pub allowance: f64,
}

/// Entities under a name
pub struct Group {
    pub name: String,
    pub members: Vec<(Kind, u32)>,
}

pub struct File {
    pub origin: [f64; 3],
    pub step: f64,
    pub nodes: Vec<Point>,
    /// The body of each region
    pub regions: Vec<u32>,
    /// The corners of each tetrahedron
    pub tets: Vec<[u32; 4]>,
    /// The nodes in the middle of its edges, or nothing at all if the mesh is of first order
    pub middles: Vec<[u32; 6]>,
    /// The region of each tetrahedron
    pub region: Vec<u32>,
    pub facets: Vec<Facet>,
    /// CAD edges, each with a side of facets that lies on it
    pub segments: Vec<(u32, [u32; 2])>,
    /// CAD vertices, each with its node
    pub points: Vec<(u32, u32)>,
    pub measures: Vec<Measure>,
    pub groups: Vec<Group>,
}

impl File {
    pub fn is_second_order(&self) -> bool {
        !self.middles.is_empty()
    }

    pub fn body(&self, tet: usize) -> u32 {
        self.regions[self.region[tet] as usize]
    }

    /// Each body that has a region, once
    pub fn bodies(&self) -> Vec<u32> {
        let mut bodies = self.regions.clone();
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

/// Shapes that the format has and this checker can't judge yet
const LATER: [&str; 11] = [
    "line2", "line3", "tri3", "tri6", "quad4", "quad8", "pyramid5", "wedge6", "wedge15", "hex8", "hex20",
];

pub fn read(text: &[u8]) -> Result<File, Refusals> {
    let mut from = Reader { text, at: 0 };
    if from.item() != b"meshr-mesh" {
        return Err(one("bad-header", "this is no native mesh file: it doesn't start with `meshr-mesh`".to_string()));
    }
    let version = from.item();
    if version != b"3" {
        return Err(from.wrong("bad-header", version, "version 3"));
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

    from.word("sections")?;
    let sections = from.count()?;
    for _ in 0..sections {
        let item = from.item();
        match item {
            b"solid" => {}
            b"shell" | b"beam" | b"plane-stress" | b"plane-strain" | b"axisymmetric" => {
                return Err(from.wrong("not-supported", item, "`solid`, the only section this version checks"));
            }
            _ => return Err(from.wrong("bad-structure", item, "a section")),
        }
    }

    from.word("regions")?;
    let count = from.count()?;
    let mut regions = Vec::with_capacity(count);
    for _ in 0..count {
        let body = from.tag()?;
        let (_entity, _material) = ((from.kind()?, from.tag()?), from.tag()?);
        from.index(sections, "no-such-section")?;
        regions.push(body);
    }

    let (mut tets, mut middles, mut region) = (Vec::new(), Vec::new(), Vec::new());
    let mut item = from.item();
    if item == b"elements" {
        let shape = from.item();
        if LATER.iter().any(|name| name.as_bytes() == shape) {
            return Err(from.wrong("not-supported", shape, "`tet4` or `tet10`, the only shapes this version checks"));
        }
        let is_second_order = shape == b"tet10";
        if shape != b"tet4" && !is_second_order {
            return Err(from.wrong("bad-structure", shape, "a shape"));
        }
        let count = from.count()?;
        tets.reserve(count);
        region.reserve(count);
        for _ in 0..count {
            region.push(from.index(regions.len(), "no-such-region")?);
            let mut tet = [0; 4];
            for node in tet.iter_mut() {
                *node = from.index(nodes.len(), "no-such-node")?;
            }
            tets.push(tet);
            if is_second_order {
                let mut middle = [0; 6];
                for node in middle.iter_mut() {
                    *node = from.index(nodes.len(), "no-such-node")?;
                }
                middles.push(middle);
            }
        }
        item = from.item();
    }
    if item == b"elements" {
        let shape = from.item();
        return Err(from.wrong("not-supported", shape, "the end of the elements: this version checks one shape at a time"));
    }
    if item != b"facets" {
        return Err(from.wrong("bad-structure", item, "`facets`"));
    }
    if tets.is_empty() {
        return Err(one("no-elements", "the mesh is empty".to_string()));
    }

    let count = from.count()?;
    let mut facets = Vec::with_capacity(count);
    for _ in 0..count {
        let face = from.tag()?;
        let (front, back) = (from.side()?, from.side()?);
        let corners = from.item();
        if corners != b"3" {
            return Err(from.wrong("not-supported", corners, "`3`, the only number of corners this version checks"));
        }
        let mut corners = [0; 3];
        for node in corners.iter_mut() {
            *node = from.index(nodes.len(), "no-such-node")?;
        }
        facets.push(Facet { face, front, back, nodes: corners });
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
    let bodies = known(&mut regions.iter().copied());
    let faces = known(&mut facets.iter().map(|facet| facet.face));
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
            let (kind, entity) = (from.kind()?, from.tag()?);
            let all = match kind {
                Kind::Body => &bodies,
                Kind::Face => &faces,
                Kind::Edge => &edges,
                Kind::Vertex => &vertices,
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
    Ok(File { origin: [x, y, z], step, nodes, regions, tets, middles, region, facets, segments, points, measures, groups })
}
