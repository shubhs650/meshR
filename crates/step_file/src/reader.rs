//! From characters to entities

use fault::{Fault, Subject};

use crate::text::decode;
use crate::{Entity, File, Part, SYNTAX, Value};

/// Lists in lists, at most
const DEPTH: usize = 100;

struct Reader<'a> {
    text: &'a [u8],
    at: usize,
    /// The line of `counted`, which is a place that was passed already
    line: u32,
    counted: usize,
}

pub(crate) fn read(text: &[u8]) -> Result<File, Fault> {
    let text = text.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(text);
    let mut from = Reader { text, at: 0, line: 1, counted: 0 };
    from.expect("ISO-10303-21")?;
    from.expect(";")?;
    let mut file = File::default();
    let mut has_data = false;
    loop {
        from.skip();
        // The end mark isn't always there, and what follows doesn't matter.
        if from.at == text.len() || from.takes("END-ISO-10303-21") {
            break;
        }
        let section = from.word()?;
        match section.as_str() {
            "HEADER" => {
                from.expect(";")?;
                while !from.takes("ENDSEC") {
                    let line = from.line();
                    let part = from.part(0)?;
                    from.expect(";")?;
                    file.header.push(Entity { id: 0, line, parts: vec![part] });
                }
                from.expect(";")?;
            }
            "DATA" => {
                has_data = true;
                if from.peek() == b'(' {
                    from.list(0)?;
                }
                from.expect(";")?;
                while !from.takes("ENDSEC") {
                    let entity = from.entity()?;
                    file.add(entity)?;
                }
                from.expect(";")?;
            }
            "ANCHOR" | "REFERENCE" | "SIGNATURE" => from.pass_section()?,
            _ => return Err(from.fault(&format!("`{}` starts no section", section))),
        }
    }
    if !has_data {
        return Err(from.fault("the file has no data"));
    }
    Ok(file)
}

impl Reader<'_> {
    fn line(&mut self) -> u32 {
        self.line += self.text[self.counted..self.at].iter().filter(|&&byte| byte == b'\n').count() as u32;
        self.counted = self.at;
        self.line
    }

    fn fault(&mut self, detail: &str) -> Fault {
        let line = self.line();
        Fault::new(SYNTAX, Subject::Line(line), String::from(detail))
    }

    /// What is wrong is the text that comes next.
    fn unexpected(&mut self, wanted: &str) -> Fault {
        let rest = &self.text[self.at..];
        let end = rest.iter().take(24).position(|byte| *byte == b'\n').unwrap_or(rest.len().min(24));
        let detail = if rest.is_empty() {
            format!("the file ends where {} should be", wanted)
        } else {
            format!("`{}` stands where {} should be", String::from_utf8_lossy(&rest[..end]), wanted)
        };
        self.fault(&detail)
    }

    /// Passes blanks and comments.
    fn skip(&mut self) {
        loop {
            while self.at < self.text.len() && self.text[self.at].is_ascii_whitespace() {
                self.at += 1;
            }
            let rest = &self.text[self.at..];
            if !rest.starts_with(b"/*") {
                return;
            }
            // A comment that doesn't end takes the rest.
            self.at += rest.windows(2).skip(2).position(|pair| pair == b"*/").map_or(rest.len(), |end| end + 4);
        }
    }

    /// The next character that means something, or 0 at the end
    fn peek(&mut self) -> u8 {
        self.skip();
        self.text.get(self.at).copied().unwrap_or(0)
    }

    /// Passes this text if it comes next.
    fn takes(&mut self, wanted: &str) -> bool {
        self.skip();
        let is_next = self.text[self.at..].starts_with(wanted.as_bytes());
        if is_next {
            self.at += wanted.len();
        }
        is_next
    }

    fn expect(&mut self, wanted: &str) -> Result<(), Fault> {
        if self.takes(wanted) { Ok(()) } else { Err(self.unexpected(&format!("`{}`", wanted))) }
    }

    fn while_true(&mut self, is_in: impl Fn(u8) -> bool) -> &[u8] {
        let start = self.at;
        while self.at < self.text.len() && is_in(self.text[self.at]) {
            self.at += 1;
        }
        &self.text[start..self.at]
    }

    /// The name of an entity, a type or a section. A name of the user's own starts with `!`.
    fn word(&mut self) -> Result<String, Fault> {
        let first = self.peek();
        if !(first.is_ascii_alphabetic() || first == b'_' || first == b'!') {
            return Err(self.unexpected("a name"));
        }
        self.at += 1;
        let start = self.at - 1;
        self.while_true(|byte| byte.is_ascii_alphanumeric() || byte == b'_');
        let name = String::from_utf8_lossy(&self.text[start..self.at]).to_ascii_uppercase();
        Ok(name)
    }

    fn id(&mut self) -> Result<u64, Fault> {
        self.expect("#")?;
        let digits = String::from_utf8_lossy(self.while_true(|byte| byte.is_ascii_digit())).into_owned();
        digits.parse().map_err(|_| self.fault(&format!("`#{}` is no number of an entity", digits)))
    }

    fn entity(&mut self) -> Result<Entity, Fault> {
        self.skip();
        let line = self.line();
        let id = self.id()?;
        self.expect("=")?;
        let mut parts = Vec::with_capacity(1);
        if self.takes("(") {
            while !self.takes(")") {
                parts.push(self.part(0)?);
            }
            if parts.is_empty() {
                return Err(self.fault(&format!("#{} is empty", id)));
            }
        } else {
            parts.push(self.part(0)?);
        }
        self.expect(";")?;
        Ok(Entity { id, line, parts })
    }

    fn part(&mut self, depth: usize) -> Result<Part, Fault> {
        let name = self.word()?;
        let values = self.list(depth + 1)?;
        Ok(Part { name, values })
    }

    fn list(&mut self, depth: usize) -> Result<Vec<Value>, Fault> {
        if depth > DEPTH {
            return Err(self.fault("lists are nested too deep"));
        }
        self.expect("(")?;
        let mut values = Vec::new();
        if self.takes(")") {
            return Ok(values);
        }
        loop {
            values.push(self.value(depth)?);
            if self.takes(")") {
                return Ok(values);
            }
            if !self.takes(",") {
                return Err(self.unexpected("`,` or `)`"));
            }
        }
    }

    fn value(&mut self, depth: usize) -> Result<Value, Fault> {
        match self.peek() {
            b'$' => {
                self.at += 1;
                Ok(Value::Missing)
            }
            b'*' => {
                self.at += 1;
                Ok(Value::Derived)
            }
            b'#' => Ok(Value::Reference(self.id()?)),
            b'(' => Ok(Value::List(self.list(depth + 1)?)),
            b'\'' => self.text_value(),
            b'.' => {
                self.at += 1;
                let name = String::from_utf8_lossy(self.while_true(|byte| byte.is_ascii_alphanumeric() || byte == b'_')).to_ascii_uppercase();
                if name.is_empty() {
                    return Err(self.unexpected("a name"));
                }
                self.expect(".")?;
                Ok(Value::Name(name))
            }
            b'"' => {
                self.at += 1;
                let digits = String::from_utf8_lossy(self.while_true(|byte| byte.is_ascii_hexdigit())).into_owned();
                self.expect("\"")?;
                Ok(Value::Binary(digits))
            }
            b'0'..=b'9' | b'-' | b'+' => self.number(),
            byte if byte.is_ascii_alphabetic() || byte == b'_' || byte == b'!' => Ok(Value::Typed(self.part(depth)?)),
            _ => Err(self.unexpected("a value")),
        }
    }

    fn number(&mut self) -> Result<Value, Fault> {
        let start = self.at;
        self.at += 1;
        // A sign counts only behind the E of an exponent.
        while let Some(&byte) = self.text.get(self.at) {
            let is_exponent = matches!(self.text[self.at - 1], b'E' | b'e');
            if !(byte.is_ascii_digit() || matches!(byte, b'.' | b'E' | b'e') || is_exponent && matches!(byte, b'+' | b'-')) {
                break;
            }
            self.at += 1;
        }
        let text = String::from_utf8_lossy(&self.text[start..self.at]).into_owned();
        let digits = text.strip_prefix('+').unwrap_or(&text);
        let value = if digits.contains(['.', 'E', 'e']) {
            digits.parse().ok().filter(|value: &f64| value.is_finite()).map(Value::Real)
        } else {
            digits.parse().ok().map(Value::Integer)
        };
        value.ok_or_else(|| self.fault(&format!("`{}` is no number that fits", text)))
    }

    fn text_value(&mut self) -> Result<Value, Fault> {
        let start = self.at;
        self.at += 1;
        let mut bytes = Vec::new();
        loop {
            match self.text[self.at..] {
                [b'\'', b'\'', ..] => {
                    bytes.push(b'\'');
                    self.at += 2;
                }
                [b'\'', ..] => {
                    self.at += 1;
                    break;
                }
                // A string may go on in the next line, and the line's end isn't a part of it.
                [b'\n' | b'\r', ..] => self.at += 1,
                [byte, ..] => {
                    bytes.push(byte);
                    self.at += 1;
                }
                [] => {
                    self.at = start;
                    return Err(self.fault("a string has no end"));
                }
            }
        }
        match decode(&bytes) {
            Some(text) => Ok(Value::Text(text)),
            None => Err(self.fault("a string has a broken code")),
        }
    }

    /// Goes behind the section's end, past strings that may have one in them.
    fn pass_section(&mut self) -> Result<(), Fault> {
        self.expect(";")?;
        loop {
            match self.peek() {
                0 => return Err(self.unexpected("`ENDSEC`")),
                b'\'' => {
                    self.text_value()?;
                }
                _ if self.takes("ENDSEC") => return self.expect(";"),
                _ => self.at += 1,
            }
        }
    }
}
