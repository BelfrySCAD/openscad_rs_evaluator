mod driver;
mod lexer;
#[allow(non_upper_case_globals, dead_code)]
#[rustfmt::skip]
mod tables;

pub(crate) use driver::{parse, SyntaxError};
