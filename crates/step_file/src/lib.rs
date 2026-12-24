//! Reads the text of STEP files, ISO 10303-21, into entities. `docs/algorithms/step-file.md` says what is allowed.

mod reader;
mod text;

use std::collections::HashMap;

use fault::{Fault, Reason, Subject};

/// The text isn't a STEP file, or it is a broken one.
pub const SYNTAX: Reason = Reason("step-syntax");

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// `$`: left out
    Missing,
    /// `*`: follows from the others
    Derived,
    Integer(i64),
    Real(f64),
    Text(String),
    /// Without its points: `T` for `.T.`
    Name(String),
    /// The digits as they are
    Binary(String),
    Reference(u64),
    List(Vec<Value>),
    /// Such as `LENGTH_MEASURE(1.5)`
    Typed(Part),
}

/// A name and its values. A complex entity has several.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub name: String,
    pub values: Vec<Value>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entity {
    /// The number behind `#`, or 0 in the header
    pub id: u64,
    /// Where it starts, counted from 1
    pub line: u32,
    /// Never empty
    pub parts: Vec<Part>,
}

impl Entity {
    pub fn part(&self, name: &str) -> Option<&Part> {
        self.parts.iter().find(|part| part.name == name)
    }
}

#[derive(Clone, Debug, Default)]
pub struct File {
    pub header: Vec<Entity>,
    /// In the order of the file
    entities: Vec<Entity>,
    places: HashMap<u64, u32>,
}

impl File {
    pub fn read(text: &[u8]) -> Result<File, Fault> {
        reader::read(text)
    }

    pub fn entities(&self) -> &[Entity] {
        &self.entities
    }

    pub fn get(&self, id: u64) -> Option<&Entity> {
        self.places.get(&id).map(|&place| &self.entities[place as usize])
    }

    fn add(&mut self, entity: Entity) -> Result<(), Fault> {
        if self.places.insert(entity.id, self.entities.len() as u32).is_some() {
            let detail = format!("there are two entities #{}", entity.id);
            return Err(Fault::new(SYNTAX, Subject::Line(entity.line), detail));
        }
        self.entities.push(entity);
        Ok(())
    }
}
