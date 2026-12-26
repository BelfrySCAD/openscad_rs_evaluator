//! Several sources spliced into one text, with every offset traceable to its file and line.

use crate::api::{find_library_file, Error, Result};
use crate::{Position, SharedString};

/// A run of one origin's content within the combined text.
#[derive(Clone, Debug)]
pub struct SourceSegment {
    pub origin: SharedString,
    pub start_line: i32,
    pub start_column: i32,
    pub content: String,
    pub combined_start: i32,
}
impl SourceSegment {
    fn end(&self) -> i32 {
        self.combined_start + self.content.len() as i32
    }
}

/// Where and how `SourceMap::add_origin_at` inserts.
#[derive(Clone, Copy)]
pub struct Insert {
    /// Offset in the combined text; None appends.
    pub at: Option<i32>,
    pub start_line: i32,
    pub start_column: i32,
    /// How much of the combined text to remove at `at` first.
    pub replace_length: i32,
    pub strip_trailing_newline: bool,
}
impl Default for Insert {
    fn default() -> Self {
        Insert { at: None, start_line: 1, start_column: 1, replace_length: 0, strip_trailing_newline: false }
    }
}

#[derive(Default)]
pub struct SourceMap {
    segments: Vec<SourceSegment>,
    combined: Option<String>,
}

fn newlines(s: &[u8]) -> i32 {
    s.iter().filter(|c| **c == b'\n').count() as i32
}

impl SourceMap {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_origin(&mut self, origin: &str, content: &str) -> i32 {
        self.add_origin_at(origin, content, Insert::default())
    }

    /// Returns the combined offset `content` went in at.
    pub fn add_origin_at(&mut self, origin: &str, content: &str, how: Insert) -> i32 {
        let at = how.at.unwrap_or_else(|| self.segments.iter().map(SourceSegment::end).max().unwrap_or(0).max(0));
        if how.replace_length > 0 {
            self.replace_text(at, how.replace_length, how.strip_trailing_newline);
        }
        for s in &mut self.segments {
            if s.combined_start >= at {
                s.combined_start += content.len() as i32;
            }
        }
        let index = self.segments.iter().position(|s| s.combined_start > at).unwrap_or(self.segments.len());
        self.segments.insert(
            index,
            SourceSegment {
                origin: origin.into(),
                start_line: how.start_line,
                start_column: how.start_column,
                content: content.into(),
                combined_start: at,
            },
        );
        self.combined = None;
        at
    }

    /// Cuts `length` bytes out. A segment cut in the middle becomes two.
    fn replace_text(&mut self, start: i32, length: i32, strip_trailing_newline: bool) {
        let end = start + length;
        let mut after = vec![];
        for s in &mut self.segments {
            if s.combined_start >= end || s.end() <= start {
                continue;
            }
            let from = (start - s.combined_start).max(0) as usize;
            let to = (end - s.combined_start).min(s.content.len() as i32) as usize;
            let original = std::mem::take(&mut s.content);
            s.content = original[..from].into();
            let (removed, mut rest) = original.split_at(to);
            let mut stripped = 0;
            if strip_trailing_newline && rest.starts_with('\n') {
                rest = &rest[1..];
                stripped = 1;
            }
            if rest.is_empty() {
                continue;
            }
            let lines = newlines(removed.as_bytes());
            let column = match removed.rfind('\n') {
                None if stripped == 1 => 1,
                None => s.start_column + removed.len() as i32,
                Some(nl) => (removed.len() - nl) as i32,
            };
            after.push(SourceSegment {
                origin: s.origin.clone(),
                start_line: s.start_line + lines + stripped,
                start_column: column,
                content: rest.into(),
                combined_start: start,
            });
        }
        self.segments.append(&mut after);
        self.segments.retain(|s| !s.content.is_empty());
        for s in &mut self.segments {
            if s.combined_start >= end {
                s.combined_start -= length;
            }
        }
    }

    pub fn get_combined_string(&mut self) -> &str {
        let segments = &self.segments;
        self.combined.get_or_insert_with(|| {
            let mut sorted: Vec<_> = segments.iter().collect();
            sorted.sort_by_key(|s| s.combined_start);
            let mut out = String::new();
            for s in sorted {
                // A gap between two segments is blank.
                let gap = (s.combined_start as usize).saturating_sub(out.len());
                out.extend(std::iter::repeat_n(' ', gap));
                out += &s.content;
            }
            out
        })
    }

    pub fn get_segments(&self) -> &[SourceSegment] {
        &self.segments
    }

    /// A combined offset (and the end of a span) as a place in its own file. Past the end, the
    /// end of the last segment.
    pub fn get_location(&self, position: i32, end: Option<i32>) -> Position {
        let position = position.max(0);
        let inside = self.segments.iter().find(|s| s.combined_start <= position && position < s.end());
        // The first of the furthest-reaching ones, as the C++ scan picks.
        let Some(s) = inside.or_else(|| self.segments.iter().rev().max_by_key(|s| s.end())) else {
            return Position::default();
        };
        let offset = (position - s.combined_start).min(s.content.len() as i32);
        let before = &s.content.as_bytes()[..offset as usize];
        let column = match before.iter().rposition(|c| *c == b'\n') {
            None => s.start_column + offset,
            Some(nl) => offset - nl as i32,
        };
        Position {
            origin: s.origin.clone(),
            line: s.start_line + newlines(before),
            column,
            start_offset: offset,
            end_offset: end.map_or(offset, |e| e - s.combined_start),
        }
    }
}

/// A map of (origin, content) pairs, appended in order or placed at the given offsets.
pub fn create_source_map_from_origins(origins: &[(&str, &str)], insert_positions: Option<&[i32]>) -> Result<SourceMap> {
    if insert_positions.is_some_and(|p| p.len() != origins.len()) {
        return Err(Error::Runtime("insertPositions must have same length as origins".into()));
    }
    let mut map = SourceMap::new();
    for (i, (origin, content)) in origins.iter().enumerate() {
        map.add_origin_at(origin, content, Insert { at: insert_positions.map(|p| p[i]), ..Default::default() });
    }
    Ok(map)
}

/// Finds `include <file>` directives, skipping strings and comments: (offset, length, name).
fn find_valid_includes(code: &str) -> Vec<(i32, i32, String)> {
    let c = code.as_bytes();
    let n = c.len();
    let mut found = vec![];
    let (mut in_string, mut in_line, mut in_block) = (None, false, false);
    let mut i = 0;
    while i < n {
        let ch = c[i];
        let next = c.get(i + 1).copied();
        if !in_line && !in_block {
            if ch == b'"' || ch == b'\'' {
                match in_string {
                    None => in_string = Some(ch),
                    Some(q) if q == ch && i > 0 && c[i - 1] != b'\\' => in_string = None,
                    _ => {}
                }
            } else if in_string.is_some() && ch == b'\\' && next == in_string {
                i += 1;
            }
        }
        if in_string.is_none() && !in_block {
            if ch == b'/' && next == Some(b'/') {
                in_line = true;
                i += 1;
            } else if in_line && ch == b'\n' {
                in_line = false;
            }
        }
        if in_string.is_none() && !in_line {
            if ch == b'/' && next == Some(b'*') {
                in_block = true;
                i += 1;
            } else if in_block && ch == b'*' && next == Some(b'/') {
                in_block = false;
                i += 1;
            }
        }
        let word_before = i > 0 && i <= n && (c[i - 1].is_ascii_alphanumeric() || c[i - 1] == b'_');
        if in_string.is_none() && !in_line && !in_block && ch == b'i' && i + 8 < n && c[i..].starts_with(b"include") && !word_before {
            let open = i + 7 + c[i + 7..].iter().take_while(|c| matches!(c, b' ' | b'\t' | b'\n' | b'\r')).count();
            if c.get(open) == Some(&b'<') {
                let close = c[open + 1..].iter().position(|c| matches!(c, b'>' | b'\n')).map(|k| open + 1 + k);
                if let Some(close) = close.filter(|k| c[*k] == b'>') {
                    let name = code[open + 1..close].trim_matches(|c: char| c.is_ascii_whitespace() || c == '\x0b');
                    if !name.is_empty() {
                        found.push((i as i32, (close + 1 - i) as i32, name.to_string()));
                        i = close + 1;
                        continue;
                    }
                }
            }
        }
        i += 1;
    }
    found
}

/// Replaces every `include <file>` in the combined text by that file, until none is left.
pub fn process_includes(map: &mut SourceMap, current_file: &str, max_iterations: i32) -> Result<()> {
    let mut current = current_file.to_string();
    for _ in 0..max_iterations {
        let includes = find_valid_includes(map.get_combined_string());
        if includes.is_empty() {
            return Ok(());
        }
        // Last first, so the offsets before it stay right.
        for (at, length, filename) in includes.into_iter().rev() {
            let Some(lib) = find_library_file(&current, &filename)? else {
                let from = if current.is_empty() { "current directory" } else { &current };
                return Err(Error::Runtime(format!(
                    "Included file '{filename}' not found. Searched relative to: {from}"
                )));
            };
            let content = std::fs::read(&lib)
                .map_err(|_| Error::Runtime(format!("Error reading included file '{lib}'")))?;
            let how = Insert { at: Some(at), replace_length: length, strip_trailing_newline: true, ..Default::default() };
            map.add_origin_at(&lib, &String::from_utf8_lossy(&content), how);
            current = lib;
        }
    }
    Err(Error::Runtime(format!(
        "Maximum iterations ({max_iterations}) exceeded while processing includes. This may indicate circular \
         includes or a very deep include chain."
    )))
}
