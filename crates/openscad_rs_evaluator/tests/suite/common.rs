pub use openscad_rs_evaluator::eval_context::*;
pub use openscad_rs_evaluator::scope_trail::*;
pub use openscad_rs_evaluator::value::{self, *};
pub use openscad_rs_parser::{build_scopes, get_ast_from_string, NodeList};
pub use std::rc::Rc;

/// Equal to within 4 units in the last place, like gtest's EXPECT_DOUBLE_EQ.
pub fn double_eq(a: f64, b: f64) -> bool {
    let key = |x: f64| if x.is_sign_negative() { -((x.to_bits() << 1 >> 1) as i128) } else { x.to_bits() as i128 };
    !a.is_nan() && !b.is_nan() && (key(a) - key(b)).abs() <= 4
}
pub fn float_eq(a: f32, b: f32) -> bool {
    let key = |x: f32| if x.is_sign_negative() { -((x.to_bits() << 1 >> 1) as i64) } else { x.to_bits() as i64 };
    !a.is_nan() && !b.is_nan() && (key(a) - key(b)).abs() <= 4
}
macro_rules! assert_double_eq {
    ($a:expr, $b:expr $(,)?) => {{
        let (a, b) = ($a as f64, $b as f64);
        assert!($crate::common::double_eq(a, b), "{a} is not {b}");
    }};
}
#[allow(unused_macros)]
macro_rules! assert_float_eq {
    ($a:expr, $b:expr $(,)?) => {{
        let (a, b) = ($a as f32, $b as f32);
        assert!($crate::common::float_eq(a, b), "{a} is not {b}");
    }};
}
#[allow(unused_macros)]
macro_rules! assert_near {
    ($a:expr, $b:expr, $tol:expr $(,)?) => {{
        let (a, b, tol) = ($a as f64, $b as f64, $tol as f64);
        assert!((a - b).abs() <= tol, "{a} is not within {tol} of {b}");
    }};
}

pub fn num(x: f64) -> Value {
    Value::Num(x)
}
pub fn range(start: f64, step: f64, end: f64) -> Value {
    Value::Range(OscRange { start, step, end })
}
pub fn parse_src(code: &str) -> NodeList {
    get_ast_from_string(code, false, "<string>").unwrap_or_else(|e| panic!("{e}"))
}
