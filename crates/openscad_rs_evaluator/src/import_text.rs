//! What the file readers share: size limits, reading a file, and numbers as C's strtod reads them.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// A small file can expand without end, by naming its own parts over and over.
pub const MAX_IMPORT_ELEMENTS: usize = 20_000_000;
pub const MAX_IMPORT_DEPTH: usize = 256;

pub fn too_large(what: &str) -> String {
    format!("{what}: expands to more than {MAX_IMPORT_ELEMENTS} elements")
}
pub fn too_deep(what: &str) -> String {
    format!("{what}: nests more than {MAX_IMPORT_DEPTH} levels deep")
}

/// The whole file, or which of "open" and "read" failed. A directory reads as an empty one.
pub(crate) fn read_file(path: &str) -> Result<Vec<u8>, &'static str> {
    if Path::new(path).is_dir() {
        return Ok(vec![]);
    }
    let mut file = File::open(path).map_err(|_| "open")?;
    let mut bytes = vec![];
    // A pipe has no end to go to, and could be read without end.
    let read = file.seek(SeekFrom::End(0)).and_then(|_| file.rewind()).and_then(|()| file.read_to_end(&mut bytes));
    read.map_or(Err("read"), |_| Ok(bytes))
}
pub fn read_bytes(path: &str) -> Result<Vec<u8>, String> {
    read_file(path).map_err(|what| format!("could not {what} '{path}'"))
}
/// Bytes that are not UTF-8 become U+FFFD.
pub fn to_text(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned())
}
pub fn read_text(path: &str) -> Result<String, String> {
    read_bytes(path).map(to_text)
}

/// Lines without their "\n" or "\r\n".
pub fn lines(text: &str) -> impl Iterator<Item = &str> {
    text.split_terminator('\n').map(|l| l.strip_suffix('\r').unwrap_or(l))
}
/// The ASCII white space of C, vertical tab included.
pub fn is_space(b: u8) -> bool {
    matches!(b, b' ' | 9..=13)
}
pub fn words(s: &str) -> impl Iterator<Item = &str> {
    s.split(|c: char| c.is_ascii() && is_space(c as u8)).filter(|w| !w.is_empty())
}

fn count(s: &[u8], f: impl Fn(&u8) -> bool) -> usize {
    s.iter().take_while(|b| f(b)).count()
}
fn sign_len(s: &[u8]) -> usize {
    usize::from(matches!(s.first(), Some(b'+' | b'-')))
}
/// The bytes of the exponent that follows a number, 0 when there is none.
fn exponent_len(s: &[u8], letter: u8) -> usize {
    if s.first().map(u8::to_ascii_lowercase) != Some(letter) {
        return 0;
    }
    let sign = sign_len(&s[1..]);
    match count(&s[1 + sign..], u8::is_ascii_digit) {
        0 => 0,
        digits => 1 + sign + digits,
    }
}

pub struct Number {
    pub value: f64,
    /// The bytes read, white space in front included; 0 when no number is there.
    pub used: usize,
    /// Too big for a double, or too small for all of its digits.
    pub out_of_range: bool,
}

/// The number `s` begins with.
pub fn strtod(s: &[u8]) -> Number {
    let spaces = count(s, |b| is_space(*b));
    let start = spaces + sign_len(&s[spaces..]);
    let body = &s[start..];
    let starts = |word: &str| body.len() >= word.len() && body[..word.len()].eq_ignore_ascii_case(word.as_bytes());
    let (value, len, out_of_range) = if starts("infinity") {
        (f64::INFINITY, 8, false)
    } else if starts("inf") {
        (f64::INFINITY, 3, false)
    } else if starts("nan") {
        let note = body[3..].strip_prefix(b"(").map(|b| (b, count(b, |c| c.is_ascii_alphanumeric() || *c == b'_')));
        (f64::NAN, 3 + note.filter(|(b, n)| b.get(*n) == Some(&b')')).map_or(0, |(_, n)| n + 2), false)
    } else if starts("0x") {
        hex(body)
    } else {
        decimal(body)
    };
    if len == 0 {
        return Number { value: 0.0, used: 0, out_of_range: false };
    }
    let negative = start > spaces && s[start - 1] == b'-';
    Number { value: if negative { -value } else { value }, used: start + len, out_of_range }
}
fn decimal(s: &[u8]) -> (f64, usize, bool) {
    let whole = count(s, u8::is_ascii_digit);
    let mut len = whole;
    let mut digits = whole;
    if s.get(whole) == Some(&b'.') {
        let part = count(&s[whole + 1..], u8::is_ascii_digit);
        len += 1 + part;
        digits += part;
    }
    if digits == 0 {
        return (0.0, 0, false);
    }
    let not_zero = s[..len].iter().any(|b| matches!(b, b'1'..=b'9'));
    len += exponent_len(&s[len..], b'e');
    let value: f64 = std::str::from_utf8(&s[..len]).ok().and_then(|t| t.parse().ok()).unwrap_or(0.0);
    (value, len, value.is_infinite() || value.is_subnormal() || value == 0.0 && not_zero)
}
/// "0x1.8p3". `s` begins with "0x"; when no digit follows, the number is that 0.
fn hex(s: &[u8]) -> (f64, usize, bool) {
    let (mut mantissa, mut exponent, mut len, mut digits, mut point) = (0u64, 0i32, 2, 0, false);
    while let Some(&b) = s.get(len) {
        if let Some(d) = (b as char).to_digit(16) {
            digits += 1;
            if mantissa >> 60 == 0 {
                mantissa = mantissa << 4 | u64::from(d);
                exponent -= if point { 4 } else { 0 };
            } else {
                mantissa |= u64::from(d != 0); // too far down for more than the rounding
                exponent = exponent.saturating_add(if point { 0 } else { 4 });
            }
        } else if b == b'.' && !point {
            point = true;
        } else {
            break;
        }
        len += 1;
    }
    if digits == 0 {
        return (0.0, 1, false);
    }
    let exp_len = exponent_len(&s[len..], b'p');
    if exp_len > 0 {
        let text = String::from_utf8_lossy(&s[len + 1..len + exp_len]);
        // Only an exponent past i32 does not parse: a double has no such number either.
        let limit = if text.starts_with('-') { i32::MIN } else { i32::MAX };
        exponent = exponent.saturating_add(text.parse().unwrap_or(limit));
    }
    let (mut value, mut left) = (mantissa as f64, exponent.clamp(-5000, 5000));
    while left != 0 {
        let step = left.clamp(-1000, 1000);
        value *= 2f64.powi(step);
        left -= step;
    }
    (value, len + exp_len, value.is_infinite() || value == 0.0 && mantissa != 0)
}

/// All of `s` as a number that a normal double can hold: 1e999 and 1e-400 are none, as in OpenSCAD
/// 2026.11-RC1. (Nor is a subnormal in hex, which OpenSCAD does read.)
pub fn parse_number(s: &str) -> Option<f64> {
    let n = strtod(s.as_bytes());
    (!s.is_empty() && n.used == s.len() && !n.out_of_range && !n.value.is_subnormal()).then_some(n.value)
}
/// Is the value of this DXF group code a number? The others are not read.
pub fn is_dxf_number(code: i64) -> bool {
    matches!(code, 10..=16 | 20..=26 | 40..=42 | 50 | 51 | 70)
}
/// The value of such a code; 70 holds an i32, in plain digits.
pub fn parse_dxf_number(code: i64, s: &str) -> Option<f64> {
    if code == 70 { s.parse::<i32>().ok().map(f64::from) } else { parse_number(s) }
}

/// The number `s` begins with and the bytes it takes, or an error worded as std::stod words it.
pub fn stod(s: &str) -> Result<(f64, usize), String> {
    let n = strtod(s.as_bytes());
    if n.used == 0 {
        Err("stod: no conversion".into())
    } else if n.out_of_range {
        Err("stod: out of range".into())
    } else {
        Ok((n.value, n.used))
    }
}
/// Like `stod`, for a whole number. `name` is the C++ function to name in the error.
fn whole_number(name: &str, s: &str) -> Result<(i64, usize), String> {
    let b = s.as_bytes();
    let spaces = count(b, |c| is_space(*c));
    let sign = sign_len(&b[spaces..]);
    let digits = count(&b[spaces + sign..], u8::is_ascii_digit);
    if digits == 0 {
        return Err(format!("{name}: no conversion"));
    }
    let end = spaces + sign + digits;
    s[spaces..end].parse().map(|v| (v, end)).map_err(|_| format!("{name}: out of range"))
}
pub fn stol(s: &str) -> Result<(i64, usize), String> {
    whole_number("stol", s)
}
pub fn stoi(s: &str) -> Result<(i32, usize), String> {
    let (v, used) = whole_number("stoi", s)?;
    i32::try_from(v).map(|v| (v, used)).map_err(|_| "stoi: out of range".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_read_as_in_c() {
        for (s, value, used, out_of_range) in [
            ("1e999", f64::INFINITY, 5, true),
            ("1e-999", 0.0, 6, true),
            ("1e-310", 1e-310, 6, true),
            ("0x10", 16.0, 4, false),
            ("0x1.8p3", 12.0, 7, false),
            ("-inf", f64::NEG_INFINITY, 4, false),
            ("+.5x", 0.5, 3, false),
            ("1.e5", 100000.0, 4, false),
            ("1e", 1.0, 1, false),
            ("1e+", 1.0, 1, false),
            (" \x0b7", 7.0, 3, false),
            ("-", 0.0, 0, false),
            (".", 0.0, 0, false),
            ("0x", 0.0, 1, false),
            ("0x.8", 0.5, 4, false),
            ("infinityx", f64::INFINITY, 8, false),
            ("0x1p-1074", 5e-324, 9, false),
            ("0x12345678901234567", 2.0988295476557332e+19, 19, false),
            ("0x.123456789012345678", 0.07111111110140983, 21, false),
            ("0x1p2000", f64::INFINITY, 8, true),
            ("0x0", 0.0, 3, false),
            ("0x1.2.3", 1.125, 5, false),
            ("0x1p99999999999", f64::INFINITY, 15, true),
        ] {
            let n = strtod(s.as_bytes());
            assert_eq!((n.value, n.used, n.out_of_range), (value, used, out_of_range), "{s}");
        }
        assert_eq!(words("é \ta ").collect::<Vec<_>>(), ["é", "a"]);
        assert_eq!(stod("1e999"), Err("stod: out of range".into()));
        assert_eq!(strtod(b"nan(12)x").used, 7);
        assert_eq!(strtod(b"nan(12").used, 3);
        assert_eq!(stoi(" -12x"), Ok((-12, 4)));
        assert_eq!(stoi("99999999999"), Err("stoi: out of range".into()));
        assert_eq!(stod("abc"), Err("stod: no conversion".into()));
    }
}
