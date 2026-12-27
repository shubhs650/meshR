use std::fmt;

/// One thing that is wrong. The name never changes its meaning, since tests and users match on it.
#[derive(Clone, Debug, PartialEq)]
pub struct Refusal {
    pub reason: &'static str,
    /// In the file's units
    pub place: Option<[f64; 3]>,
    pub detail: String,
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.reason)?;
        if let Some([x, y, z]) = self.place {
            write!(f, " at ({}, {}, {})", x, y, z)?;
        }
        write!(f, ": {}", self.detail)
    }
}

/// What one step found: the first few, and how many there are.
#[derive(Clone, Debug, PartialEq)]
pub struct Refusals {
    pub first: Vec<Refusal>,
    pub count: usize,
    /// The corners of each facet that can't be shown apart from another one or from itself, of all that was found
    pub facets: Vec<[u32; 3]>,
}

const KEPT: usize = 20;

impl Refusals {
    pub(crate) fn new() -> Refusals {
        Refusals { first: Vec::new(), count: 0, facets: Vec::new() }
    }

    /// `detail` runs only for those that are kept.
    pub(crate) fn add(&mut self, reason: &'static str, place: Option<[f64; 3]>, detail: impl FnOnce() -> String) {
        self.add_facets(reason, place, &[], detail);
    }

    pub(crate) fn add_facets(&mut self, reason: &'static str, place: Option<[f64; 3]>, facets: &[[u32; 3]], detail: impl FnOnce() -> String) {
        if self.count < KEPT {
            self.first.push(Refusal { reason, place, detail: detail() });
        }
        self.count += 1;
        self.facets.extend(facets);
    }

    /// Adds what the next part of the same step found.
    pub(crate) fn append(&mut self, mut more: Refusals) {
        more.first.truncate(KEPT - self.first.len());
        self.first.append(&mut more.first);
        self.facets.append(&mut more.facets);
        self.count += more.count;
    }

    /// The same with more to say about each
    pub(crate) fn told(mut self, more: impl Fn() -> String) -> Refusals {
        self.first.iter_mut().for_each(|refusal| refusal.detail += &more());
        self
    }

    /// Fails if there are any.
    pub(crate) fn finish(self) -> Result<(), Refusals> {
        if self.count == 0 { Ok(()) } else { Err(self) }
    }
}

pub(crate) fn one(reason: &'static str, detail: String) -> Refusals {
    Refusals { first: vec![Refusal { reason, place: None, detail }], count: 1, facets: Vec::new() }
}
