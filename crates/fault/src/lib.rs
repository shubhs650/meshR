//! How every part of the engine refuses: with a name that never changes, a place and a sentence.
//!
//! The engine returns a mesh that passed the checker or a `Fault`. A name is part of the interface, since job files,
//! tests and users match on it, so a name is never reused for something else.

use std::fmt;

/// The name of a kind of fault, such as `flat-element`. Each crate declares its own as constants.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Reason(pub &'static str);

/// The request is understood, but nobody has written that part. It is never replaced by something else in silence.
pub const NOT_SUPPORTED: Reason = Reason("not-supported");
/// A number or a choice in the request can't be used.
pub const BAD_REQUEST: Reason = Reason("bad-request");
/// The engine broke one of its own rules. Always a bug here, and never the user's fault.
pub const INTERNAL: Reason = Reason("internal");
/// More elements would be needed than the caller allows.
pub const TOO_MANY: Reason = Reason("too-many-elements");
/// Two bodies have material in the same place.
pub const BODIES_OVERLAP: Reason = Reason("bodies-overlap");
/// The run took longer than the caller allows.
pub const OUT_OF_TIME: Reason = Reason("out-of-time");
/// The run needs more memory than the caller allows, or than the machine has.
pub const TOO_MUCH_MEMORY: Reason = Reason("too-much-memory");

impl fmt::Display for Reason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

impl fmt::Debug for Reason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

/// What the fault is about.
#[derive(Clone, Debug, PartialEq)]
pub enum Subject {
    /// The request as a whole
    Request,
    Body(u32),
    Face(u32),
    Edge(u32),
    Vertex(u32),
    /// The side of a face of a sheet that its normal points away from. `Face` may be the other side alone.
    Back(u32),
    Node(u32),
    Element(u32),
    /// A line of a file, counted from 1
    Line(u32),
}

impl fmt::Display for Subject {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Subject::Request => f.write_str("request"),
            Subject::Body(id) => write!(f, "body {}", id),
            Subject::Face(id) => write!(f, "face {}", id),
            Subject::Edge(id) => write!(f, "edge {}", id),
            Subject::Vertex(id) => write!(f, "vertex {}", id),
            Subject::Back(id) => write!(f, "back of face {}", id),
            Subject::Node(id) => write!(f, "node {}", id),
            Subject::Element(id) => write!(f, "element {}", id),
            Subject::Line(line) => write!(f, "line {}", line),
        }
    }
}

#[derive(Clone, PartialEq)]
pub struct Fault {
    pub reason: Reason,
    pub subject: Subject,
    /// Where it is in the model's own coordinates, if it is anywhere
    pub place: Option<[f64; 3]>,
    /// What is wrong, with the numbers, and what the user can do
    pub detail: String,
}

impl Fault {
    pub fn new(reason: Reason, subject: Subject, detail: String) -> Fault {
        Fault { reason, subject, place: None, detail }
    }

    pub fn at(mut self, place: [f64; 3]) -> Fault {
        self.place = Some(place);
        self
    }

    pub fn not_supported(what: &str) -> Fault {
        Fault::new(NOT_SUPPORTED, Subject::Request, String::from(what))
    }
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.reason, self.subject)?;
        if let Some([x, y, z]) = self.place {
            write!(f, " at ({}, {}, {})", x, y, z)?;
        }
        write!(f, ": {}", self.detail)
    }
}

impl fmt::Debug for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self)
    }
}

impl std::error::Error for Fault {}
