// A script nested past the nesting limit is a ParseError, not a stack
// overflow in whatever walks the tree next (destructors first of all).
use crate::common::*;

fn sum(n: usize) -> String {
    format!("x = 1{};", "+1".repeat(n - 1))
}
fn nested(open: &str, close: &str, n: usize) -> String {
    format!("x = {}1{};", open.repeat(n), close.repeat(n))
}

#[test]
fn NestingLimit__DeepScriptsAreParseErrors() {
    for code in [
        sum(200000),
        nested("[", "]", 200000),
        nested("-", "", 200000),
        nested("f(", ")", 200000),
        nested("true?1:", "", 200000),
    ] {
        match try_parse(&code) {
            Err(Error::Parse(e)) => assert!(e.contains("levels deep")),
            _ => panic!("parsed: {}", &code[..20]),
        }
    }
}

#[test]
fn NestingLimit__JustUnderTheLimitParses() {
    parse_src(sum(4000));
    parse_src(nested("[", "]", 4000));
}
