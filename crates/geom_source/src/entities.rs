//! Entities by number, and their values as what they should be

use fault::{Fault, Reason, Subject};
use step_file::{Entity, File, Value};

/// An entity is missing, or it isn't what its place asks for.
pub const CONTENT: Reason = Reason("step-content");

/// A part of an entity, for messages with its line
#[derive(Clone, Copy)]
pub(crate) struct Part<'a> {
    pub entity: &'a Entity,
    pub name: &'a str,
    values: &'a [Value],
}

pub(crate) fn content(entity: &Entity, detail: String) -> Fault {
    Fault::new(CONTENT, Subject::Line(entity.line), format!("#{}: {}", entity.id, detail))
}

pub(crate) fn not_supported(entity: &Entity, what: &str) -> Fault {
    Fault::new(fault::NOT_SUPPORTED, Subject::Line(entity.line), format!("#{}: {}", entity.id, what))
}

/// The entity that another one refers to
pub(crate) fn get<'a>(file: &'a File, id: u64) -> Result<&'a Entity, Fault> {
    file.get(id).ok_or_else(|| Fault::new(CONTENT, Subject::Request, format!("there is no entity #{}", id)))
}

/// The entity's only part, or the last one of the names that it has
pub(crate) fn part<'a>(entity: &'a Entity, names: &[&str]) -> Option<Part<'a>> {
    let part = names.iter().rev().find_map(|name| entity.part(name))?;
    Some(Part { entity, name: &part.name, values: &part.values })
}

pub(crate) fn expect<'a>(file: &'a File, id: u64, name: &str) -> Result<Part<'a>, Fault> {
    let entity = get(file, id)?;
    part(entity, &[name]).ok_or_else(|| content(entity, format!("it is a {}, and a {} is needed", entity.parts[0].name, name)))
}

impl<'a> Part<'a> {
    pub fn len(&self) -> usize {
        self.values.len()
    }

    fn wrong(&self, place: usize, wanted: &str) -> Fault {
        content(self.entity, format!("value {} of its {} should be {}", place + 1, self.name, wanted))
    }

    pub fn value(&self, place: usize) -> Result<&'a Value, Fault> {
        self.values.get(place).ok_or_else(|| self.wrong(place, "there"))
    }

    pub fn is_missing(&self, place: usize) -> bool {
        matches!(self.values.get(place), None | Some(Value::Missing | Value::Derived))
    }

    pub fn reference(&self, place: usize) -> Result<u64, Fault> {
        reference(self.value(place)?).ok_or_else(|| self.wrong(place, "a reference"))
    }

    pub fn real(&self, place: usize) -> Result<f64, Fault> {
        real(self.value(place)?).ok_or_else(|| self.wrong(place, NUMBER))
    }

    pub fn integer(&self, place: usize) -> Result<i64, Fault> {
        if let Value::Integer(value) = self.value(place)? { Ok(*value) } else { Err(self.wrong(place, "a whole number")) }
    }

    /// `.T.` or `.F.`
    pub fn flag(&self, place: usize) -> Result<bool, Fault> {
        match self.value(place)? {
            Value::Name(name) if name == "T" => Ok(true),
            Value::Name(name) if name == "F" => Ok(false),
            _ => Err(self.wrong(place, ".T. or .F.")),
        }
    }

    pub fn text(&self, place: usize) -> &'a str {
        if let Some(Value::Text(text)) = self.values.get(place) { text } else { "" }
    }

    pub fn list(&self, place: usize) -> Result<&'a [Value], Fault> {
        if let Value::List(values) = self.value(place)? { Ok(values) } else { Err(self.wrong(place, "a list")) }
    }

    fn list_of<T>(&self, place: usize, wanted: &str, read: impl Fn(&Value) -> Option<T>) -> Result<Vec<T>, Fault> {
        self.list(place)?.iter().map(|value| read(value).ok_or_else(|| self.wrong(place, wanted))).collect()
    }

    pub fn references(&self, place: usize) -> Result<Vec<u64>, Fault> {
        self.list_of(place, "a list of references", reference)
    }

    pub fn reals(&self, place: usize) -> Result<Vec<f64>, Fault> {
        self.list_of(place, NUMBERS, real)
    }

    pub fn counts(&self, place: usize) -> Result<Vec<usize>, Fault> {
        let count = |value: &Value| if let Value::Integer(count @ 0..=1_000_000) = value { Some(*count as usize) } else { None };
        self.list_of(place, "a list of counts", count)
    }

    /// Lists in a list
    pub fn rows<T>(&self, place: usize, wanted: &str, read: impl Fn(&Value) -> Option<T>) -> Result<Vec<Vec<T>>, Fault> {
        let row = |value: &Value| if let Value::List(row) = value { row.iter().map(&read).collect() } else { None };
        self.list_of(place, wanted, row)
    }
}

pub(crate) fn reference(value: &Value) -> Option<u64> {
    if let Value::Reference(id) = value { Some(*id) } else { None }
}

/// The largest number that means anything: 1e15 mm reaches beyond Jupiter. With 1e300 the squares of lengths run over, and no comparison finds
/// anything wrong any more.
const LARGEST: f64 = 1e15;
const NUMBER: &str = "a number of at most 1e15";
const NUMBERS: &str = "a list of numbers of at most 1e15";

/// Also a whole number, and one with its kind of measure in front
pub(crate) fn real(value: &Value) -> Option<f64> {
    match value {
        Value::Real(value) => Some(*value).filter(|value| value.abs() <= LARGEST),
        Value::Integer(value) => Some(*value as f64).filter(|value| value.abs() <= LARGEST),
        Value::Typed(part) if part.values.len() == 1 => real(&part.values[0]),
        _ => None,
    }
}
