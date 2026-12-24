//! Fast text for integers

/// Numbers in a line. With nine digits and a comma each, that stays within 80 characters.
const IN_LINE: usize = 8;

/// Appends an integer. Most of a file goes through here, and `write!` takes several times as long.
pub(crate) fn digits(out: &mut String, number: i64) {
    let mut digits = [0u8; 20];
    let mut place = digits.len();
    let mut left = number.unsigned_abs();
    loop {
        place -= 1;
        digits[place] = b'0' + (left % 10) as u8;
        left /= 10;
        if left == 0 {
            break;
        }
    }
    if number < 0 {
        out.push('-');
    }
    for &digit in &digits[place..] {
        out.push(digit as char);
    }
}

/// Integers, eight in a line. A comma at a line's end says that the record goes on.
pub(crate) fn list(out: &mut String, numbers: impl Iterator<Item = u32>, goes_on: bool) {
    let mut count = 0;
    for number in numbers {
        if count > 0 {
            if count % IN_LINE != 0 || goes_on {
                out.push(',');
            }
            if count % IN_LINE == 0 {
                out.push('\n');
            }
        }
        digits(out, number as i64);
        count += 1;
    }
    out.push('\n');
}
