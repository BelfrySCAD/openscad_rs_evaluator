//! Marks for a condition that no input can turn the other way, as OSCAD_ALWAYS and OSCAD_NEVER in the
//! C++ evaluator: the check stays, for what it guards against, and `tools/coverage.py` does not ask
//! for the outcome. A build with debug assertions, `cargo test` among them, panics if it comes
//! after all. Say beside each mark why it cannot be.

#[inline]
#[track_caller]
pub fn always(x: bool) -> bool {
    debug_assert!(x);
    x
}
#[inline]
#[track_caller]
pub fn never(x: bool) -> bool {
    debug_assert!(!x);
    x
}
#[inline]
#[track_caller]
pub fn always_some<T>(x: Option<T>) -> Option<T> {
    debug_assert!(x.is_some());
    x
}
