//! A string is a sequence of characters to a script: `len("aé—z")` is 4. An all-ASCII string
//! needs no scan, since byte i is character i, so every function here takes that path first.

/// One code point as UTF-8, or nothing for one that cannot be encoded (a lone surrogate).
pub fn utf8_encode(cp: u32) -> String {
    char::from_u32(cp).map(String::from).unwrap_or_default()
}
pub fn utf8_length(s: &str) -> usize {
    if s.is_ascii() { s.len() } else { s.chars().count() }
}
/// The i-th character as a string of its own; `None` past the end.
pub fn utf8_char_at(s: &str, i: usize) -> Option<&str> {
    if s.is_ascii() {
        return s.get(i..i + 1);
    }
    let (at, c) = s.char_indices().nth(i)?;
    Some(&s[at..at + c.len_utf8()])
}
pub fn utf8_chars(s: &str) -> impl Iterator<Item = &str> {
    s.char_indices().map(move |(at, c)| &s[at..at + c.len_utf8()])
}
