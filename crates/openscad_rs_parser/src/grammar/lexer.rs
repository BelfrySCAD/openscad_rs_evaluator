//! The scanner, from lexer.l. It works on bytes: columns and offsets count bytes, and a file need
//! not be valid UTF-8.

use super::tables::*;
use crate::SharedString;

#[derive(Clone, Copy, Debug)]
pub struct Loc {
    pub first_line: i32,
    pub first_column: i32,
    pub first_offset: i32,
    pub last_line: i32,
    pub last_column: i32,
    pub last_offset: i32,
}
impl Default for Loc {
    fn default() -> Self {
        Loc { first_line: 1, first_column: 1, first_offset: 0, last_line: 1, last_column: 1, last_offset: 0 }
    }
}

pub enum Text {
    None,
    Str(SharedString),
    Num(f64),
}

pub struct Token {
    pub kind: i32,
    pub text: Text,
    pub loc: Loc,
}

pub struct Lexer<'a> {
    src: &'a [u8],
    at: usize,
    /// The span of the last thing matched, whitespace included: what the end of file reports.
    loc: Loc,
    want_file: bool,
}

fn text(bytes: &[u8]) -> SharedString {
    // ponytail: a string literal holding invalid UTF-8 is repaired with U+FFFD; the C++ kept raw bytes.
    String::from_utf8_lossy(bytes).as_ref().into()
}

fn run(s: &[u8], from: usize, pred: impl Fn(u8) -> bool) -> usize {
    s[from.min(s.len())..].iter().take_while(|c| pred(**c)).count()
}
fn is_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\r' | b'\n')
}
fn is_word(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

fn keyword(word: &[u8]) -> Option<i32> {
    Some(match word {
        b"module" => KW_MODULE,
        b"function" => KW_FUNCTION,
        b"let" => KW_LET,
        b"assert" => KW_ASSERT,
        b"echo" => KW_ECHO,
        b"if" => KW_IF,
        b"else" => KW_ELSE,
        b"for" => KW_FOR,
        b"intersection_for" => KW_INTERSECTION_FOR,
        b"each" => KW_EACH,
        b"render" => KW_RENDER,
        b"profile_time" => KW_PROFILE_TIME,
        b"undef" => KW_UNDEF,
        b"true" => KW_TRUE,
        b"false" => KW_FALSE,
        _ => return None,
    })
}

fn operator(s: &[u8]) -> Option<(i32, usize)> {
    let two = match s.get(..2) {
        Some(b"<=") => OP_LE,
        Some(b">=") => OP_GE,
        Some(b"==") => OP_EQ,
        Some(b"!=") => OP_NE,
        Some(b"&&") => OP_AND,
        Some(b"||") => OP_OR,
        Some(b"<<") => OP_SHL,
        Some(b">>") => OP_SHR,
        _ => 0,
    };
    if two != 0 {
        return Some((two, 2));
    }
    let one = match s[0] {
        b'(' => LPAREN,
        b')' => RPAREN,
        b'{' => LBRACE,
        b'}' => RBRACE,
        b'[' => LBRACKET,
        b']' => RBRACKET,
        b';' => SEMI,
        b',' => COMMA,
        b'=' => ASSIGNOP,
        b':' => COLON,
        b'?' => QUESTION,
        b'.' => DOT,
        b'+' => PLUS,
        b'-' => MINUS,
        b'*' => STAR,
        b'/' => SLASH,
        b'%' => PERCENT,
        b'^' => CARET,
        b'&' => AMP,
        b'|' => PIPEOP,
        b'~' => TILDE,
        b'!' => BANG,
        b'<' => LTOP,
        b'>' => GTOP,
        b'#' => HASHOP,
        _ => return None,
    };
    Some((one, 1))
}

/// The length of the number at the start of `s`, 0 if there is none.
fn number_len(s: &[u8]) -> usize {
    let digit = |c: u8| c.is_ascii_digit();
    if s[0] == b'0' && matches!(s.get(1), Some(b'x' | b'X')) {
        let hex = run(s, 2, |c| c.is_ascii_hexdigit());
        if hex > 0 {
            return 2 + hex;
        }
    }
    let int = run(s, 0, digit);
    let mut n = int;
    if s.get(n) == Some(&b'.') {
        let frac = run(s, n + 1, digit);
        if int == 0 && frac == 0 {
            return 0;
        }
        n += 1 + frac;
    }
    if n > 0 && matches!(s.get(n), Some(b'e' | b'E')) {
        let sign = matches!(s.get(n + 1), Some(b'+' | b'-')) as usize;
        let exp = run(s, n + 1 + sign, digit);
        if exp > 0 {
            n += 1 + sign + exp;
        }
    }
    n
}

fn number_value(s: &[u8]) -> f64 {
    let s = std::str::from_utf8(s).unwrap();
    let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) else {
        return s.parse().unwrap();
    };
    // 120 bits exactly, and one sticky bit for everything after: rounded once, as strtod does.
    let hex = hex.trim_start_matches('0');
    let (head, tail) = hex.split_at(hex.len().min(30));
    let mut v = u128::from_str_radix(head, 16).unwrap_or(0);
    v |= tail.bytes().any(|c| c != b'0') as u128;
    v as f64 * 16f64.powi(tail.len() as i32)
}

/// The length of the UTF-8 character at the start of `s`, 0 if it starts none.
fn char_len(s: &[u8]) -> usize {
    let n = match s[0] {
        0xc2..=0xdf => 2,
        0xe0..=0xef => 3,
        0xf0..=0xf4 => 4,
        _ => return 0,
    };
    if s.len() >= n && s[1..n].iter().all(|c| (0x80..=0xbf).contains(c)) {
        n
    } else {
        0
    }
}

/// `//` to the newline or to U+2028, U+2029, U+0085.
fn line_comment_len(s: &[u8]) -> usize {
    let mut i = 2;
    loop {
        let ok = |k: usize, not: &[u8]| s.get(i + k).is_some_and(|c| *c != b'\n' && !not.contains(c));
        i += match s.get(i) {
            Some(0xe2) if ok(1, &[0x80]) => 2,
            Some(0xe2) if s.get(i + 1) == Some(&0x80) && ok(2, &[0xa8, 0xa9]) => 3,
            Some(0xc2) if ok(1, &[0x85]) => 2,
            Some(0xe2 | 0xc2 | b'\n') | None => return i,
            Some(_) => 1,
        };
    }
}

impl<'a> Lexer<'a> {
    pub fn new(src: &'a [u8]) -> Self {
        Lexer { src, at: 0, loc: Loc::default(), want_file: false }
    }

    /// Consumes `len` bytes and makes them the current span.
    fn take(&mut self, len: usize) -> &'a [u8] {
        let s = &self.src[self.at..self.at + len];
        let l = self.loc;
        let (mut line, mut column) = (l.last_line, l.last_column);
        for c in s {
            if *c == b'\n' {
                line += 1;
                column = 1;
            } else {
                column += 1;
            }
        }
        self.loc = Loc {
            first_line: l.last_line,
            first_column: l.last_column,
            first_offset: l.last_offset,
            last_line: line,
            last_column: column,
            last_offset: l.last_offset + len as i32,
        };
        self.at += len;
        s
    }

    fn token(&self, kind: i32, text: Text) -> Token {
        Token { kind, text, loc: self.loc }
    }

    /// `report` receives characters that belong to no token; scanning goes on after them.
    pub fn next(&mut self, mut report: impl FnMut(Loc, String)) -> Token {
        loop {
            let s = &self.src[self.at..];
            if s.is_empty() {
                return self.token(YYEOF, Text::None);
            }
            let spaces = run(s, 0, is_space);
            if spaces > 0 {
                self.take(spaces);
                continue;
            }
            if self.want_file {
                match s.iter().position(|c| *c == b'>') {
                    Some(end) => { // the keyword saw the `<`
                        self.want_file = false;
                        let path = text(&self.take(end + 1)[1..end]);
                        return self.token(USE_INCLUDE_FILE, Text::Str(path));
                    }
                    _ => {
                        self.take(1); // never closed: runs on to the end of the file
                        continue;
                    }
                }
            }
            // Whitespace too: a no-break space, a byte-order mark, a Latin-1 no-break space, and
            // the separators that also end a `//` comment but do not count as lines.
            let blank = match s {
                [0xc2, 0xa0 | 0x85, ..] => 2,
                [0xef, 0xbb, 0xbf, ..] | [0xe2, 0x80, 0xa8 | 0xa9, ..] => 3,
                [0xa0, ..] => 1,
                _ => 0,
            };
            if blank > 0 {
                self.take(blank);
                continue;
            }
            if s.starts_with(b"//") {
                self.take(line_comment_len(s));
                continue;
            }
            if s.starts_with(b"/*") {
                if let Some(end) = s[2..].windows(2).position(|w| w == b"*/") {
                    self.take(end + 4);
                    continue;
                }
            }
            if s[0] == b'"' {
                if let Some(t) = self.string() {
                    return t;
                }
                continue;
            }
            let dollar = (s[0] == b'$') as usize;
            if s.get(dollar).is_some_and(|c| is_word(*c) && !c.is_ascii_digit()) {
                let len = dollar + run(s, dollar, is_word);
                let word = self.take(len);
                // `use` and `include` are keywords only when a `<` follows.
                if matches!(word, b"use" | b"include") && s.get(len + run(s, len, is_space)) == Some(&b'<') {
                    self.want_file = true;
                    return self.token(if word == b"use" { KW_USE } else { KW_INCLUDE }, Text::None);
                }
                return match keyword(word) {
                    Some(k) => self.token(k, Text::None),
                    None => self.token(NAME, Text::Str(text(word))),
                };
            }
            let digits = number_len(s);
            if digits > 0 {
                let v = number_value(self.take(digits));
                return self.token(NUMBER, Text::Num(v));
            }
            if let Some((kind, len)) = operator(s) {
                self.take(len);
                return self.token(kind, Text::None);
            }
            let shown = match char_len(s) {
                0 => {
                    let c = self.take(1)[0];
                    if !(0x20..0x80).contains(&c) {
                        format!("\\x{c:02X}")
                    } else {
                        (c as char).to_string()
                    }
                }
                n => String::from_utf8_lossy(self.take(n)).into_owned(),
            };
            report(self.loc, format!("unexpected character '{shown}'"));
        }
    }

    /// A string literal: its text raw, its span from the opening quote. None: it never closes.
    fn string(&mut self) -> Option<Token> {
        self.take(1);
        let start = self.loc;
        let body = self.at;
        loop {
            let s = &self.src[self.at..];
            match s {
                [] => return None,
                [b'"', ..] => {
                    let val = text(&self.src[body..self.at]);
                    self.take(1);
                    // `self.loc` stays at the closing quote, where the end of file is reported.
                    let loc = Loc {
                        first_line: start.first_line,
                        first_column: start.first_column,
                        first_offset: start.first_offset,
                        ..self.loc
                    };
                    return Some(Token { kind: STRING, text: Text::Str(val), loc });
                }
                [b'\\', b'\r', b'\n', ..] => self.take(3),
                [b'\\', _, ..] => self.take(2),
                [b'\\'] => self.take(1),
                _ => self.take(run(s, 0, |c| c != b'"' && c != b'\\')),
            };
        }
    }
}
