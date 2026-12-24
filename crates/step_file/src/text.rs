//! What a string between quotes stands for

/// The characters of a string whose doubled quotes are single already, or None if a code in it is broken
pub(crate) fn decode(bytes: &[u8]) -> Option<String> {
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    // Whether bytes above 127 are UTF-8
    let is_utf8 = std::str::from_utf8(bytes).is_ok();
    let mut push = |out: &mut Vec<u8>, c: char| out.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
    let mut at = 0;
    while at < bytes.len() {
        let rest = &bytes[at..];
        match rest {
            [b'\\', b'\\', ..] => {
                out.push(b'\\');
                at += 2;
            }
            [b'\\', b'S', b'\\', c, ..] => {
                push(&mut out, char::from(c | 0x80));
                at += 4;
            }
            // The page of the alphabet that \S\ means. Only the first is common, and others would need tables.
            [b'\\', b'P', _, b'\\', ..] => at += 4,
            [b'\\', b'X', b'\\', a, b, ..] => {
                push(&mut out, char::from(hex(&[*a, *b])? as u8));
                at += 5;
            }
            [b'\\', b'X', size @ (b'2' | b'4'), b'\\', ..] => {
                let width = if *size == b'2' { 4 } else { 8 };
                at += 4;
                let mut units: Vec<u32> = Vec::new();
                while !bytes[at..].starts_with(b"\\X0\\") {
                    units.push(hex(bytes.get(at..at + width)?)?);
                    at += width;
                }
                at += 4;
                if width == 4 {
                    let halves = units.iter().map(|&unit| unit as u16);
                    for c in char::decode_utf16(halves) {
                        push(&mut out, c.unwrap_or(char::REPLACEMENT_CHARACTER));
                    }
                } else {
                    for unit in units {
                        push(&mut out, char::from_u32(unit).unwrap_or(char::REPLACEMENT_CHARACTER));
                    }
                }
            }
            // Some programs write a single backslash for itself, as in a path.
            [byte, ..] => {
                if is_utf8 || *byte < 0x80 { out.push(*byte) } else { push(&mut out, char::from(*byte)) }
                at += 1;
            }
            [] => break,
        }
    }
    String::from_utf8(out).ok()
}

fn hex(digits: &[u8]) -> Option<u32> {
    let mut value = 0;
    for &digit in digits {
        value = 16 * value + char::from(digit).to_digit(16)?;
    }
    Some(value)
}
