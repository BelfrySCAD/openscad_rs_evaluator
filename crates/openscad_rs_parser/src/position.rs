use crate::SharedString;
use std::fmt;

/// One node's full source span: 0-based start/end byte offsets, plus the 1-based line/column of
/// the start. `origin` is shared by every node of one file.
#[derive(Clone, Debug, PartialEq)]
pub struct Position {
    pub origin: SharedString,
    pub line: i32,
    pub column: i32,
    pub start_offset: i32,
    pub end_offset: i32,
}

impl Default for Position {
    fn default() -> Self {
        Position { origin: SharedString::default(), line: 1, column: 1, start_offset: 0, end_offset: 0 }
    }
}

impl Position {
    pub fn new(origin: impl Into<SharedString>, line: i32, column: i32, start_offset: i32, end_offset: i32) -> Self {
        Position { origin: origin.into(), line, column, start_offset, end_offset }
    }
}

impl fmt::Display for Position {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}:{}:{}[{}:{}]", self.origin, self.line, self.column, self.start_offset, self.end_offset)
    }
}
