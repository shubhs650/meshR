//! Reads our own format back, so that a mesh can be written for another solver later.
//!
//! Nothing here judges a mesh. `meshcheck` has to have accepted the text before, with a reader of its own.

use std::str::{FromStr, Split};

use exact::Point;
use fault::{Fault, Reason, Subject};
use mesh_core::{
    Corner, Entity, Facet, Frame, Group, Hold, Joint, Link, Measure, Mesh, PointMass, Profile, Reach, Region, SHAPES, Section, Segment, Spring, Tie,
};

use crate::native::native;

/// A text that isn't a mesh in our own format
pub const NOT_A_MESH: Reason = Reason("not-a-mesh");

struct Reader<'a> {
    lines: Split<'a, char>,
    number: usize,
    words: Vec<&'a str>,
    next: usize,
}

impl<'a> Reader<'a> {
    fn fault(&self, what: &str) -> Fault {
        Fault::new(NOT_A_MESH, Subject::Request, format!("line {}: {}", self.number, what))
    }

    fn line(&mut self) -> Result<&'a str, Fault> {
        self.number += 1;
        self.lines.next().ok_or_else(|| self.fault("the file ends here"))
    }

    /// Goes on to the next line, of which all words have to be read.
    fn open(&mut self) -> Result<(), Fault> {
        let line = self.line()?;
        self.words.clear();
        self.words.extend(line.split(' '));
        self.next = 0;
        Ok(())
    }

    fn word(&mut self) -> Result<&'a str, Fault> {
        let word = self.words.get(self.next).copied().ok_or_else(|| self.fault("a word is missing"))?;
        self.next += 1;
        Ok(word)
    }

    fn parsed<T: FromStr>(&mut self) -> Result<T, Fault> {
        let word = self.word()?;
        word.parse::<T>().ok().ok_or_else(|| self.fault("this isn't the number that has to be here"))
    }

    fn floats<const N: usize>(&mut self) -> Result<[f64; N], Fault> {
        let mut all = [0.0; N];
        for one in &mut all {
            *one = self.parsed()?;
        }
        Ok(all)
    }

    /// A number, or none for `-`
    fn side(&mut self) -> Result<Option<u32>, Fault> {
        if self.words.get(self.next) == Some(&"-") {
            self.next += 1;
            return Ok(None);
        }
        self.parsed().map(Some)
    }

    fn list(&mut self) -> Result<Vec<u32>, Fault> {
        let count: usize = self.parsed()?;
        (0..count).map(|_| self.parsed()).collect()
    }

    fn entity(&mut self) -> Result<Entity, Fault> {
        let (kind, number) = (self.word()?, self.parsed()?);
        Ok(match kind {
            "body" => Entity::Body(number),
            "face" => Entity::Face(number),
            "edge" => Entity::Edge(number),
            "vertex" => Entity::Vertex(number),
            "back" => Entity::Back(number),
            _ => return Err(self.fault("no entity has this name")),
        })
    }

    /// The line that begins a part, and how long that is
    fn part(&mut self, name: &str) -> Result<usize, Fault> {
        self.open()?;
        if self.word()? != name {
            return Err(self.fault(&format!("`{}` has to begin here", name)));
        }
        self.parsed()
    }

    fn section(&mut self) -> Result<Section, Fault> {
        self.open()?;
        Ok(match self.word()? {
            "solid" => Section::Solid,
            "shell" => { let [thickness, offset] = self.floats()?; Section::Shell { thickness, offset } }
            "truss" => Section::Truss { area: self.parsed()? },
            "plane-stress" => Section::PlaneStress { thickness: self.parsed()? },
            "plane-strain" => Section::PlaneStrain { thickness: self.parsed()? },
            "axisymmetric" => Section::Axisymmetric,
            "beam" => {
                let (direction, offset) = (self.floats()?, self.floats()?);
                let name = self.word()?;
                let count: usize = self.parsed()?;
                let sizes = (0..count).map(|_| self.parsed()).collect::<Result<Vec<f64>, Fault>>()?;
                let profile = Profile::from_sizes(name, &sizes).ok_or_else(|| self.fault("no profile has this name and these sizes"))?;
                Section::Beam { profile, direction, offset }
            }
            _ => return Err(self.fault("no section has this name")),
        })
    }

    fn elements(&mut self, mesh: &mut Mesh) -> Result<(), Fault> {
        // `facets` ends the blocks.
        while self.words.first() == Some(&"elements") {
            self.next = 1;
            let name = self.word()?;
            let shape = SHAPES.into_iter().find(|shape| shape.name() == name).ok_or_else(|| self.fault("no shape has this name"))?;
            let count: usize = self.parsed()?;
            let mut nodes = vec![0; shape.nodes()];
            for _ in 0..count {
                self.open()?;
                let region: u32 = self.parsed()?;
                for node in &mut nodes {
                    *node = self.parsed()?;
                }
                if region as usize >= mesh.regions.len() || nodes.iter().any(|&node| node as usize >= mesh.nodes().len()) {
                    return Err(self.fault("there is no such region or node"));
                }
                mesh.add_element(shape, &nodes, region);
            }
            self.open()?;
        }
        Ok(())
    }

    fn mesh(&mut self) -> Result<Mesh, Fault> {
        if self.line()? != "meshr-mesh 6" {
            return Err(self.fault("a native mesh of version 6 begins with `meshr-mesh 6`"));
        }
        self.open()?;
        if self.word()? != "frame" {
            return Err(self.fault("`frame` has to begin here"));
        }
        let (origin, step) = (self.floats()?, self.parsed()?);
        let mut mesh = Mesh::new(Frame::from_parts(origin, step).ok_or_else(|| self.fault("this isn't a frame of ours"))?);
        for _ in 0..self.part("nodes")? {
            self.open()?;
            let at = [self.parsed()?, self.parsed()?, self.parsed()?];
            mesh.add_node(Point::new(at[0], at[1], at[2]).ok_or_else(|| self.fault("this is outside of the grid"))?);
        }
        let count = self.part("materials")?;
        mesh.materials = (0..count).map(|_| self.line().map(String::from)).collect::<Result<Vec<String>, Fault>>()?;
        for _ in 0..self.part("sections")? {
            let section = self.section()?;
            mesh.sections.push(section);
        }
        for _ in 0..self.part("regions")? {
            self.open()?;
            let body = self.parsed()?;
            mesh.regions.push(Region { body, entity: self.entity()?, material: self.parsed()?, section: self.parsed()? });
        }
        self.open()?;
        self.elements(&mut mesh)?;
        // The line of `facets` is open already.
        if self.word()? != "facets" {
            return Err(self.fault("`facets` has to begin here"));
        }
        for _ in 0..self.parsed::<usize>()? {
            self.open()?;
            let (face, front, back) = (self.parsed()?, self.side()?, self.side()?);
            mesh.facets.push(match self.list()?[..] {
                [a, b, c] => Facet::triangle([a, b, c], face, front, back),
                [a, b, c, d] => Facet::quadrilateral([a, b, c, d], face, front, back),
                _ => return Err(self.fault("a facet has three or four corners")),
            });
        }
        for _ in 0..self.part("segments")? {
            self.open()?;
            mesh.segments.push(Segment { edge: self.parsed()?, nodes: [self.parsed()?, self.parsed()?] });
        }
        for _ in 0..self.part("points")? {
            self.open()?;
            mesh.corners.push(Corner { vertex: self.parsed()?, node: self.parsed()? });
        }
        for _ in 0..self.part("joints")? {
            self.open()?;
            let (edge, count): (u32, usize) = (self.parsed()?, self.parsed()?);
            let sides = (0..count).map(|_| Ok((self.parsed()?, self.word()? == "+"))).collect::<Result<Vec<(u32, bool)>, Fault>>()?;
            mesh.joints.push(Joint { edge, sides });
        }
        for _ in 0..self.part("ties")? {
            self.open()?;
            let tolerance = self.parsed()?;
            mesh.ties.push(Tie { tolerance, first: self.list()?, second: self.list()? });
        }
        for _ in 0..self.part("overlaps")? {
            self.open()?;
            mesh.overlaps.push([self.parsed()?, self.parsed()?]);
        }
        for _ in 0..self.part("links")? {
            self.open()?;
            let hold = match self.word()? {
                "rigid" => Hold::Rigid,
                "distributing" => Hold::Distributing,
                _ => return Err(self.fault("no link has this name")),
            };
            let node = self.parsed()?;
            let is_nodes = self.word()? == "nodes";
            let list = self.list()?;
            mesh.links.push(Link { hold, node, reach: if is_nodes { Reach::Nodes(list) } else { Reach::Faces(list) } });
        }
        for _ in 0..self.part("springs")? {
            self.open()?;
            mesh.springs.push(Spring { node: self.parsed()?, other: self.side()?, stiffness: self.floats()? });
        }
        for _ in 0..self.part("masses")? {
            self.open()?;
            mesh.masses.push(PointMass { node: self.parsed()?, mass: self.parsed()? });
        }
        self.open()?;
        if self.word()? != "parts" {
            return Err(self.fault("`parts` has to begin here"));
        }
        mesh.parts = self.side()?;
        for _ in 0..self.part("measures")? {
            self.open()?;
            let entity = self.entity()?;
            mesh.measures.push(Measure { entity, value: self.parsed()?, difference: self.parsed()?, allowance: self.parsed()? });
        }
        for _ in 0..self.part("groups")? {
            let name = String::from(self.line()?);
            self.open()?;
            let count: usize = self.parsed()?;
            let members = (0..count).map(|_| self.entity()).collect::<Result<Vec<Entity>, Fault>>()?;
            mesh.groups.push(Group { name, members });
        }
        Ok(mesh)
    }
}

/// The mesh in a text that `native` wrote. Written again, it gives the same text, or there is a refusal: so nothing in it was lost or misread.
pub fn read_native(text: &str) -> Result<Mesh, Fault> {
    let mut reader = Reader { lines: text.split('\n'), number: 0, words: Vec::new(), next: 0 };
    let mesh = reader.mesh()?;
    if native(&mesh) != text {
        return Err(Fault::new(NOT_A_MESH, Subject::Request, String::from("this isn't how meshR writes the mesh in this file")));
    }
    Ok(mesh)
}
