//! Fast text for integers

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
