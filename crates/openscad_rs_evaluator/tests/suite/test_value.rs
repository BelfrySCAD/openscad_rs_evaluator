use crate::common::*;
use std::borrow::Borrow;

fn list(items: impl IntoIterator<Item = Value>) -> Value {
    Value::list(items.into_iter().collect())
}
fn as_num(v: impl Borrow<Value>) -> f64 {
    v.borrow().as_num().unwrap()
}
fn obj<const N: usize>(pairs: [(&str, Value); N]) -> Value {
    Value::object(pairs.into_iter().map(|(k, v)| (k.into(), v)).collect())
}
fn osc_equal(a: impl Borrow<Value>, b: impl Borrow<Value>) -> bool {
    value::osc_equal(a.borrow(), b.borrow()).unwrap()
}
fn matmul(a: impl Borrow<Value>, b: impl Borrow<Value>) -> Value {
    value::matmul(a.borrow().as_list().unwrap(), b.borrow().as_list().unwrap()).unwrap_or_default()
}
fn unescape_string_literal(raw: &str) -> String {
    value::unescape_string_literal(raw).0
}
fn expand_iterable(v: Value) -> IterableValues {
    value::expand_iterable(&v, |_| ())
}
fn expand_counting(v: Value) -> (IterableValues, usize) {
    let mut count = 0;
    let items = value::expand_iterable(&v, |n| count = n);
    (items, count)
}

// -- oscTypeName --------------------------------------------------------

#[test]
fn OscTypeName__CoversEveryDistinguishedAlternative() {
    assert_eq!(osc_type_name(&Value::Undef), "undefined");
    assert_eq!(osc_type_name(&Value::Bool(true)), "bool");
    assert_eq!(osc_type_name(&Value::Num(1.0)), "number");
    assert_eq!(osc_type_name(&Value::from("x")), "string");
    assert_eq!(osc_type_name(&list([])), "vector");
    assert_eq!(osc_type_name(&obj([])), "object");
    assert_eq!(osc_type_name(&range(0.0, 1.0, 5.0)), "range");
}

// -- oscEqual -------------------------------------------------------------

#[test]
fn OscEqual__RangeComparesComponentwise() {
    // OscRange::operator== -- oscEqual falls through to the variant's own
    // operator== when neither side is a list/object, which for two
    // OscRange values invokes this.
    assert!(osc_equal(range(1.0, 2.0, 5.0), range(1.0, 2.0, 5.0)));
    assert!(!(osc_equal(range(1.0, 2.0, 5.0), range(1.0, 2.0, 7.0))));
    // The number of elements counts, not the end: 1, 3, 5 both. OpenSCAD 2026.11-RC1: [0:2] == [0:1:2.5].
    assert!(osc_equal(range(1.0, 2.0, 5.0), range(1.0, 2.0, 6.0)));
}

#[test]
fn OscEqual__BoolIsDistinctFromNumber() {
    assert!(!(osc_equal(Value::Bool(true), Value::Num(1.0))));
    assert!(!(osc_equal(Value::Bool(false), Value::Num(0.0))));
    assert!(osc_equal(Value::Bool(true), Value::Bool(true)));
}

#[test]
fn OscEqual__NumbersAndStrings() {
    assert!(osc_equal(num(1.0), num(1.0)));
    assert!(!(osc_equal(num(1.0), num(2.0))));
    assert!(osc_equal(Value::from("a"), Value::from("a")));
    assert!(!(osc_equal(Value::from("a"), Value::from("b"))));
}

#[test]
fn OscEqual__UndefEqualsUndef() {
    assert!(osc_equal(Value::Undef, Value::Undef));
}

#[test]
fn OscEqual__ListsRecurseElementwiseAndRejectMismatchedType() {
    assert!(osc_equal(list([num(1.0), num(2.0)]), list([num(1.0), num(2.0)])));
    assert!(!(osc_equal(list([num(1.0), num(2.0)]), list([num(1.0), num(3.0)]))));
    assert!(!(osc_equal(list([num(1.0), Value::Bool(true)]), list([num(1.0), num(1.0)]))));
    assert!(!(osc_equal(list([num(1.0)]), list([num(1.0), num(2.0)])))); // mismatched length
    assert!(!(osc_equal(list([]), num(0.0)))); // one list, one not
}

// Key order does not matter, as in OpenSCAD 2026.11 (upstream #7176).
#[test]
fn OscEqual__ObjectEqualityIgnoresKeyOrder() {
    let a = obj([("a", num(1.0)), ("b", num(2.0))]);
    let same_order = obj([("a", num(1.0)), ("b", num(2.0))]);
    let different_order = obj([("b", num(2.0)), ("a", num(1.0))]);
    assert!(osc_equal(&a, &same_order));
    assert!(osc_equal(&a, &different_order));
    let other_value = obj([("b", num(3.0)), ("a", num(1.0))]);
    let other_key = obj([("c", num(2.0)), ("a", num(1.0))]);
    assert!(!(osc_equal(&a, &other_value)));
    assert!(!(osc_equal(&a, &other_key)));
}

// -- oscComparable ----------------------------------------------------------

#[test]
fn OscComparable__SameTypePairsOnly() {
    assert!(osc_comparable(&num(1.0), &num(2.0)));
    assert!(osc_comparable(&Value::from("a"), &Value::from("b")));
    assert!(osc_comparable(&list([]), &list([])));
    assert!(osc_comparable(&Value::Bool(true), &Value::Bool(false)));
}

#[test]
fn OscComparable__MismatchedTypesAreNotComparable() {
    assert!(!(osc_comparable(&Value::Bool(true), &num(0.0))));
    assert!(!(osc_comparable(&Value::from("a"), &num(1.0))));
    assert!(!(osc_comparable(&list([]), &num(1.0))));
    assert!(!(osc_comparable(&Value::Undef, &num(1.0))));
}

// -- scale / divScale -------------------------------------------------------

#[test]
fn Scale__MultipliesFlatAndNestedLists() {
    let v = scale(2.0, &list([num(1.0), num(2.0), num(3.0)])).unwrap();
    let items_list = v.as_list().unwrap();
    let items = items_list;
    assert_eq!(items.len(), 3);
    assert_double_eq!(as_num(&items[0]), 2.0);
    assert_double_eq!(as_num(&items[2]), 6.0);

    let nested = scale(2.0, &list([list([num(1.0), num(1.0)]), num(5.0)])).unwrap();
    let outer_list = nested.as_list().unwrap();
    let outer = outer_list;
    let inner_list = outer[0].as_list().unwrap();
    let inner = inner_list;
    assert_double_eq!(as_num(&inner[0]), 2.0);
    assert_double_eq!(as_num(&outer[1]), 10.0);
}

#[test]
fn Scale__BoolElementIsUndef() {
    let v = scale(2.0, &Value::Bool(true)).unwrap();
    assert!(v.is_undef());
}

#[test]
fn DivScale__DivisionByZeroFollowsIeee754() {
    let pos_inf = div_scale(&num(1.0), 0.0).unwrap();
    assert!(as_num(&pos_inf).is_infinite() && as_num(&pos_inf) > 0.0);

    let neg_inf = div_scale(&num(-1.0), 0.0).unwrap();
    assert!(as_num(&neg_inf).is_infinite() && as_num(&neg_inf) < 0.0);

    let nan = div_scale(&num(0.0), 0.0).unwrap();
    assert!(as_num(&nan).is_nan());
}

#[test]
fn DivScale__OrdinaryDivision() {
    let v = div_scale(&list([num(2.0), num(4.0), num(6.0)]), 2.0).unwrap();
    let items_list = v.as_list().unwrap();
    let items = items_list;
    assert_double_eq!(as_num(&items[0]), 1.0);
    assert_double_eq!(as_num(&items[2]), 3.0);
}

// -- vecAdd / vecSub ----------------------------------------------------

#[test]
fn VecAdd__ElementwiseListAdditionZipsToShorterLength() {
    let v = vec_add(&list([num(1.0), num(2.0), num(3.0)]), &list([num(10.0), num(20.0)])).unwrap();
    let items_list = v.as_list().unwrap();
    let items = items_list;
    assert_eq!(items.len(), 2);
    assert_double_eq!(as_num(&items[0]), 11.0);
    assert_double_eq!(as_num(&items[1]), 22.0);
}

#[test]
fn VecAdd__NestedListsRecurse() {
    let v = vec_add(&list([list([num(0.0), num(0.0)])]), &list([list([num(1.0), num(2.0)])])).unwrap();
    let outer_list = v.as_list().unwrap();
    let outer = outer_list;
    let inner_list = outer[0].as_list().unwrap();
    let inner = inner_list;
    assert_double_eq!(as_num(&inner[0]), 1.0);
    assert_double_eq!(as_num(&inner[1]), 2.0);
}

#[test]
fn VecAdd__RejectsStringsUnlikePythonConcatenation() {
    let v = vec_add(&Value::from("ab"), &Value::from("cd")).unwrap();
    assert!(v.is_undef());
}

#[test]
fn VecAdd__RejectsBoolOperands() {
    assert!((vec_add(&Value::Bool(true), &num(1.0)).unwrap()).is_undef());
}

#[test]
fn VecAdd__PlainNumberFallback() {
    let v = vec_add(&num(1.0), &num(2.0)).unwrap();
    assert_double_eq!(as_num(v), 3.0);
}

#[test]
fn VecSub__PlainNumberFallback() {
    let v = vec_sub(&num(5.0), &num(2.0)).unwrap();
    assert_double_eq!(as_num(v), 3.0);
}

#[test]
fn VecSub__MismatchedTypesAreUndef() {
    assert!((vec_sub(&list([num(1.0)]), &num(1.0)).unwrap()).is_undef());
}

// -- matmul -------------------------------------------------------------

#[test]
fn Matmul__VectorDotVectorIsScalar() {
    let v = matmul(list([num(1.0), num(2.0), num(3.0)]), list([num(4.0), num(5.0), num(6.0)]));
    assert_double_eq!(as_num(v), 32.0); // 1*4 + 2*5 + 3*6
}

#[test]
fn Matmul__MatrixTimesVector() {
    // [[1,0],[0,1]] * [3,4] = [3,4]
    let m = list([list([num(1.0), num(0.0)]), list([num(0.0), num(1.0)])]);
    let v = matmul(m, list([num(3.0), num(4.0)]));
    let items_list = v.as_list().unwrap();
    let items = items_list;
    assert_double_eq!(as_num(&items[0]), 3.0);
    assert_double_eq!(as_num(&items[1]), 4.0);
}

#[test]
fn Matmul__VectorTimesMatrix() {
    let m = list([list([num(1.0), num(2.0)]), list([num(3.0), num(4.0)])]);
    let v = matmul(list([num(1.0), num(1.0)]), m);
    let items_list = v.as_list().unwrap();
    let items = items_list;
    assert_double_eq!(as_num(&items[0]), 4.0); // 1*1 + 1*3
    assert_double_eq!(as_num(&items[1]), 6.0); // 1*2 + 1*4
}

#[test]
fn Matmul__MatrixTimesMatrix() {
    let a = list([list([num(1.0), num(2.0)]), list([num(3.0), num(4.0)])]);
    let b = list([list([num(5.0), num(6.0)]), list([num(7.0), num(8.0)])]);
    let r = matmul(a, b);
    let rows_list = r.as_list().unwrap();
    let rows = rows_list;
    let row0_list = rows[0].as_list().unwrap();
    let row0 = row0_list;
    let row1_list = rows[1].as_list().unwrap();
    let row1 = row1_list;
    assert_double_eq!(as_num(&row0[0]), 19.0); // 1*5+2*7
    assert_double_eq!(as_num(&row0[1]), 22.0); // 1*6+2*8
    assert_double_eq!(as_num(&row1[0]), 43.0); // 3*5+4*7
    assert_double_eq!(as_num(&row1[1]), 50.0); // 3*6+4*8
}

#[test]
fn Matmul__DimensionMismatchIsUndef() {
    let v = matmul(list([num(1.0), num(2.0)]), list([num(1.0), num(2.0), num(3.0)]));
    assert!(v.is_undef());
}

// -- formatNumber ---------------------------------------------------------

#[test]
fn FormatNumber__SpecialValues() {
    assert_eq!(format_number(f64::NAN), "nan");
    assert_eq!(format_number(f64::INFINITY), "inf");
    assert_eq!(format_number(-f64::INFINITY), "-inf");
    assert_eq!(format_number(0.0), "0");
    assert_eq!(format_number(-0.0), "0");
}

#[test]
fn FormatNumber__FixedPointWithinExponentRange() {
    assert_eq!(format_number(1.0), "1");
    assert_eq!(format_number(-1.0), "-1");
    assert_eq!(format_number(0.00001), "0.00001"); // exp == -5, doc-pinned
    assert_eq!(format_number(3.14159), "3.14159");
}

#[test]
fn FormatNumber__ScientificNotationDropsLeadingExponentZero() {
    assert_eq!(format_number(1000000.0), "1e+6"); // doc-pinned, not "1e+06"
    assert_eq!(format_number(1.23456789e-7), "1.23457e-7"); // doc-pinned
}

#[test]
fn FormatNumber__MantissaRoundingCarryBumpsExponent() {
    // 9.99999999e13's mantissa rounds to exactly 10.00000 at 5-decimal
    // precision -- the carry-fixup branch (mantissa /= 10, ++exp) corrects
    // this to "1e+14" instead of the malformed "10.00000e+13".
    assert_eq!(format_number(9.99999999e13), "1e+14");
}

// formatNumber decides most numbers from std::to_chars' shortest rendering
// and falls back to the exact expansion when that rendering is a 7-digit tie
// (sixDigits, value.cpp). These sit on both sides of that fallback; the
// expected strings are the output of the exact-only implementation it
// replaced, which a fuzz of ~25M doubles found it identical to.
#[test]
fn FormatNumber__TiesAndSubnormalsRoundLikeToPrecision() {
    assert_eq!(format_number(123456.5), "123457");     // exact tie: up
    assert_eq!(format_number(1.234565), "1.23456");    // shortest is the tie; the double is just below it
    assert_eq!(format_number(1.234565f64.next_up()), "1.23457");
    assert_eq!(format_number(0.1234565), "0.123456");
    assert_eq!(format_number(1234565.0), "1.23457e+6");
    assert_eq!(format_number(999999.5), "1e+6");       // carry into a new digit
    assert_eq!(format_number(1.0000005000000001), "1");
    assert_eq!(format_number(0.1 + 0.2), "0.3");
    assert_eq!(format_number(1.0 / 3.0), "0.333333");
    assert_eq!(format_number(-1234.5678), "-1234.57");
    assert_eq!(format_number(f64::MIN_POSITIVE), "2.22507e-308");
    // Subnormals take the exact path: shortest round-trip says "5e-324".
    assert_eq!(format_number(5e-324), "4.94066e-324");
    assert_eq!(format_number(1e-310), "1e-310");
}

// -- fmtValue ---------------------------------------------------------------

#[test]
fn FmtValue__Scalars() {
    assert_eq!(fmt_value(&Value::Undef), "undef");
    assert_eq!(fmt_value(&Value::Bool(true)), "true");
    assert_eq!(fmt_value(&Value::Bool(false)), "false");
    assert_eq!(fmt_value(&Value::Num(42.0)), "42");
    assert_eq!(fmt_value(&Value::from("hi")), "\"hi\"");
}

#[test]
fn FmtValue__Range() {
    assert_eq!(fmt_value(&range(2.0, 1.0, 10.0)), "[2 : 1 : 10]");
}

#[test]
fn FmtValue__List() {
    assert_eq!(fmt_value(&list([num(1.0), num(2.0), num(3.0)])), "[1, 2, 3]");
    assert_eq!(fmt_value(&Value::List(List::default())), "[]"); // null list pointer
}

#[test]
fn FmtValue__Object() {
    let o = obj([("a", num(1.0)), ("b", num(2.0))]);
    assert_eq!(fmt_value(&o), "{ a : 1, b : 2 }");
    assert_eq!(fmt_value(&obj([])), "{ }");
}

// -- toDoubleLenient --------------------------------------------------------

#[test]
fn ToDoubleLenient__BoolAndFallback() {
    assert_double_eq!(to_double_lenient(&Value::Bool(true)), 1.0);
    assert_double_eq!(to_double_lenient(&Value::Bool(false)), 0.0);
    assert_double_eq!(to_double_lenient(&Value::from("x")), 0.0); // non-numeric fallback
}

// -- truthy -------------------------------------------------------------

#[test]
fn Truthy__RangeAndFunctionLiteralAreAlwaysTrue() {
    assert!(truthy(&range(0.0, 1.0, 5.0)));
}

// -- scale / divScale: non-numeric list-element fallbacks --------------------

#[test]
fn Scale__NonNumericListElementIsUndef() {
    let v = scale(2.0, &list([num(1.0), Value::from("x"), num(3.0)])).unwrap();
    let items_list = v.as_list().unwrap();
    let items = items_list;
    assert_double_eq!(as_num(&items[0]), 2.0);
    assert!(items[1].is_undef());
}

#[test]
fn DivScale__NonNumericListElementIsUndef() {
    let v = div_scale(&list([num(4.0), Value::from("x")]), 2.0).unwrap();
    let items_list = v.as_list().unwrap();
    let items = items_list;
    assert_double_eq!(as_num(&items[0]), 2.0);
    assert!(items[1].is_undef());
}

// -- expandIterable -----------------------------------------------------

#[test]
fn ExpandIterable__ObjectExpandsToItsKeys() {
    let o = obj([("a", num(1.0)), ("b", num(2.0))]);
    let items = expand_iterable(o);
    assert_eq!(items.size(), 2);
    assert_eq!(items.get(0).unwrap().as_str().unwrap(), "a");
    assert_eq!(items.get(1).unwrap().as_str().unwrap(), "b");
}

#[test]
fn ExpandIterable__StringExpandsToItsCharacters() {
    let items = expand_iterable(Value::from("ab"));
    assert_eq!(items.size(), 2);
    assert_eq!(items.get(0).unwrap().as_str().unwrap(), "a");
    assert_eq!(items.get(1).unwrap().as_str().unwrap(), "b");
}

#[test]
fn ExpandIterable__BareScalarWrapsToSingleElementList() {
    let items = expand_iterable(num(5.0));
    assert_eq!(items.size(), 1);
    assert_double_eq!(as_num(items.get(0).unwrap()), 5.0);
}

#[test]
fn ExpandIterable__DescendingRangeStepsDown() {
    let items = expand_iterable(range(5.0, -1.0, 2.0));
    assert_eq!(items.size(), 4);
    assert_double_eq!(as_num(items.get(0).unwrap()), 5.0);
    assert_double_eq!(as_num(items.get(3).unwrap()), 2.0);
}

#[test]
fn ExpandIterable__ZeroStepRangeIsEmpty() {
    let items = expand_iterable(range(0.0, 0.0, 10.0));
    assert_eq!(items.size(), 0);
    assert!(items.iter().next().is_none());
}

#[test]
fn ExpandIterable__FractionalStepRangeViaRangeForMatchesAccumulation() {
    // Values must match repeated `x += step` accumulation exactly (not a
    // recomputed start + i*step, which can round differently) -- ranges
    // are lazy now (see IterableValues), so this exercises that the
    // on-demand path reproduces the same sequence the old eager
    // expansion always produced.
    let items = expand_iterable(range(0.0, 0.1, 0.5));
    let mut expected = 0.0;
    let mut count = 0;
    for v in items.iter() {
        assert_double_eq!(as_num(v), expected);
        expected += 0.1;
        count += 1;
    }
    assert_eq!(count, 6); // 0.0, 0.1, 0.2, 0.3, 0.4, 0.5
}

#[test]
fn ExpandIterable__OutOfOrderIndexAccessStillReturnsCorrectValue() {
    // Nothing in this codebase reads a range's expansion out of
    // sequence (see IterableValues's own doc comment for why the
    // sequential path is what's optimized), but an out-of-order
    // operator[] call must still be CORRECT, just slower -- confirms the
    // cursor's "restart from start" fallback rather than silently
    // returning a stale/wrong value.
    let items = expand_iterable(range(0.0, 1.0, 9.0));
    assert_double_eq!(as_num(items.get(7).unwrap()), 7.0);
    assert_double_eq!(as_num(items.get(2).unwrap()), 2.0); // rewinds behind the cursor's last position
    assert_double_eq!(as_num(items.get(5).unwrap()), 5.0);
}

#[test]
fn ExpandIterable__LargeRangePartialIterationStaysLazy() {
    // A huge (but under the 1,000,000-element "too many" limit -- see the
    // TooManyElements tests below) range must not eagerly materialize a
    // vector: constructing expandIterable() and reading only the first few
    // elements has to stay instant regardless of the range's nominal size
    // (999,999 elements here, the largest value that doesn't trigger
    // rejection). If this regresses to eager expansion, this test times
    // out/OOMs instead of merely failing an assertion.
    let items = expand_iterable(range(0.0, 1.0, 999_998.0));
    let mut it = items.iter();
    assert_double_eq!(as_num(it.next().unwrap()), 0.0);
    assert_double_eq!(as_num(it.next().unwrap()), 1.0);
    assert_double_eq!(as_num(it.next().unwrap()), 2.0);
}

#[test]
fn ExpandIterable__RangeUnderOneMillionElementsIteratesNormally() {
    // 999,999 elements (indices 0..999998) -- the largest range that must
    // NOT be rejected. Verified against real OpenSCAD.app: this exact size
    // iterates fine, one more element does not (see the next two tests).
        let (items, warned) = expand_counting(range(0.0, 1.0, 999_998.0));
    assert_eq!(warned, 0);
    assert_eq!(items.size(), 999_999);
}

#[test]
fn ExpandIterable__RangeOfExactlyOneMillionElementsIsRejected() {
    // 1,000,000 elements (indices 0..999999) -- real OpenSCAD.app rejects
    // the whole range at exactly this size (WARNING + zero iterations, not
    // a truncation to 999,999) -- a different mechanism from the C-style
    // for loop's own _MAX_CFOR_ITERATIONS, which instead ALLOWS exactly
    // 1,000,000 iterations and only errors past it. Verified empirically:
    // these are genuinely different thresholds in real OpenSCAD, not a
    // copy-paste of the same constant.
    let (items, warned_count) = expand_counting(range(0.0, 1.0, 999_999.0));
    assert_eq!(warned_count, 1_000_000);
    assert_eq!(items.size(), 0);
}

#[test]
fn ExpandIterable__HugeRangeIsRejectedInConstantTime() {
    // The rejection check itself must be O(1) (closed-form), not a lazy
    // walk to find out the count -- a billion-element range must reject
    // instantly, not time out. This is exactly the case
    // LargeRangePartialIterationStaysLazy used to (wrongly) exercise as
    // "still iterable"; real OpenSCAD.app rejects it outright.
    let (items, warned_count) = expand_counting(range(0.0, 1.0, 1_000_000_000.0));
    assert_eq!(warned_count, 1_000_000_001);
    assert_eq!(items.size(), 0);
}

#[test]
fn ExpandIterable__NegativeStepRangeTooManyElementsIsRejectedToo() {
    // Verified against real OpenSCAD.app: the too-many-elements check
    // applies symmetrically to a descending range, with the correct count.
    let (items, warned_count) = expand_counting(range(1_099_999.0, -1.0, 0.0));
    assert_eq!(warned_count, 1_100_000);
    assert_eq!(items.size(), 0);
}

#[test]
fn ExpandIterable__ZeroStepRangeIsTooManyAsInOpenSCAD() {
    // A zero step never reaches its end: the reference counts it as its
    // uint32 ceiling and warns "too many elements (4294967295)".
    let (items, warned) = expand_counting(range(0.0, 0.0, 10.0));
    assert_eq!(warned, 4294967295);
    assert_eq!(items.size(), 0);
}

// -- String literal escapes ----------------------------------------------

// The parser hands back a literal's source text with its backslashes
// intact, so that a StringLiteral still reproduces the source and
// pretty-printing round-trips. Nothing resolved them, so every escape
// reached scripts raw: "a\nb" was four characters, a backslash and an 'n'
// among them.
#[test]
fn StringEscapes__EachSequenceResolvesToTheCharacterItNames() {
    let cases = [
        (r"a\\b", "a\\b", "backslash"),
        (r"a\nb", "a\nb", "newline"),
        (r"a\tb", "a\tb", "tab"),
        (r"a\rb", "a\rb", "carriage return"),
        (r#"a\"b"#, "a\"b", "quote"),
        (r"a\qb", "aqb", "unknown escape keeps the character, drops the backslash"),
        ("plain", "plain", "no escape at all"),
        ("", "", "empty"),
        (r"\\", "\\", "nothing but an escape"),
        ("a\\", "a\\", "trailing lone backslash stands for itself"),
    ];
    for (raw, want, what) in cases {
        assert_eq!(unescape_string_literal(raw), want, "{what}");
    }
}

// A backslash escaping the end of a line continues the string with no
// break in it -- the newline contributes nothing.
#[test]
fn StringEscapes__BackslashNewlineContributesNothing() {
    assert_eq!(unescape_string_literal("a \\\nb"), "a b");
    assert_eq!(unescape_string_literal("a \\\r\nb"), "a b");
    // Deliberately unlike the reference implementation, which drops only
    // the LF and leaves the CR in the value -- a stray control character
    // in any string continued in a file written on Windows.
    assert_eq!(unescape_string_literal("a \\\rb"), "a b");
}

// Every expectation below was read off OpenSCAD 2026.02.01 rather than a
// spec, because the rules are narrow and not guessable:
//
//   \xNN     two hex digits, ASCII ONLY -- \x80..\xff are REFUSED, since a
//            raw high byte is not valid UTF-8 and the rest of the string is
//   \uXXXX   exactly four hex digits; there is no \u{...} form
//   an unencodable code point (zero, or a lone surrogate) becomes a SPACE
//   anything else after a backslash is an "undefined escape": the
//   backslash is dropped and the rest stands for itself
//
// The reference also emits "WARNING: Undefined escape sequence" for that
// last case, at PARSE time (once per literal, not once per evaluation --
// checked with a literal inside a for loop). This port has no parse-time
// warning channel, so it produces the same STRING without the warning.
#[test]
fn StringEscapes__DecodesFourDigitUnicodeEscapes() {
    assert_eq!(unescape_string_literal("\\u03a9"), "Ω");   // len() of this is 1, not 5
    assert_eq!(unescape_string_literal("a\\u03a9b"), "aΩb");
    assert_eq!(unescape_string_literal("\\u0041"), "A");
    assert_eq!(unescape_string_literal("\\u00a9"), "©");
    assert_eq!(unescape_string_literal("\\uffff"), "￿");
    assert_eq!(unescape_string_literal("\\uFFFF"), "￿");   // hex digits are case-insensitive
}

#[test]
fn StringEscapes__DecodesAsciiHexEscapesOnly() {
    assert_eq!(unescape_string_literal("\\x41"), "A");
    assert_eq!(unescape_string_literal("\\x7e"), "~");
    assert_eq!(unescape_string_literal("\\x7f"), "\x7f");
    // Above 0x7F the reference refuses and the text stands for itself.
    assert_eq!(unescape_string_literal("\\x80"), "x80");
    assert_eq!(unescape_string_literal("\\xa9"), "xa9");
    assert_eq!(unescape_string_literal("\\xff"), "xff");
}

#[test]
fn StringEscapes__AnUnencodableCodePointBecomesASpace() {
    // Confirmed by equality on the reference, since the bytes are hard to
    // read back: " " == " ", "\ud83d" == " " and "\x00" == " "
    // are all true there. chr() does NOT agree -- chr(55357) is the empty
    // string -- so the two paths differ deliberately.
    assert_eq!(unescape_string_literal("\\u0000"), " ");
    assert_eq!(unescape_string_literal("\\x00"), " ");
    assert_eq!(unescape_string_literal("\\ud83d"), " ");   // lone high surrogate
    assert_eq!(unescape_string_literal("\\udfff"), " ");   // lone low surrogate
}

#[test]
fn StringEscapes__AnUndefinedEscapeDropsOnlyItsBackslash() {
    assert_eq!(unescape_string_literal("\\q"), "q");
    assert_eq!(unescape_string_literal("\\u12"), "u12");       // too few digits
    assert_eq!(unescape_string_literal("\\uZZZZ"), "uZZZZ");   // not hex
    assert_eq!(unescape_string_literal("\\u{41}"), "u{41}");   // no brace form
    assert_eq!(unescape_string_literal("\\x4"), "x4");
    assert_eq!(unescape_string_literal("\\xg1"), "xg1");
}

#[test]
fn StringEscapes__LeavesTheAlreadyHandledEscapesAlone() {
    assert_eq!(unescape_string_literal("\\n"), "\n");
    assert_eq!(unescape_string_literal("\\t"), "\t");
    assert_eq!(unescape_string_literal("\\r"), "\r");
    assert_eq!(unescape_string_literal("\\\\"), "\\");
    assert_eq!(unescape_string_literal("\\\""), "\"");
    assert_eq!(unescape_string_literal("plain"), "plain");
}

#[test]
fn StringEscapes__ATruncatedEscapeDoesNotReadPastTheEnd() {
    // \u and \x look ahead four and two characters; one cut short at the
    // end of the literal must stop rather than run off the buffer.
    assert_eq!(unescape_string_literal("\\u"), "u");
    assert_eq!(unescape_string_literal("\\u0"), "u0");
    assert_eq!(unescape_string_literal("\\u03a"), "u03a");
    assert_eq!(unescape_string_literal("\\x"), "x");
    assert_eq!(unescape_string_literal("\\x4"), "x4");
    assert_eq!(unescape_string_literal("\\"), "\\");
}

#[test]
fn StringEscapes__ARawNewlineInsideALiteralContributesNothing() {
    // Writing a string across two source lines joins them, keeping the
    // second line's indentation -- this is how OpenSCAD lets a long string
    // be wrapped, and it is NOT a backslash continuation.
    //
    //     s = "abcd
    //         efgh";       // -> "abcd    efgh", 12 characters
    assert_eq!(unescape_string_literal("abcd\n    efgh"), "abcd    efgh");
    assert_eq!(unescape_string_literal("x\ny"), "xy");
    assert_eq!(unescape_string_literal("x\n\ny"), "xy");
    assert_eq!(unescape_string_literal("x\n  \n  y"), "x    y");
}

#[test]
fn StringEscapes__ARawCarriageReturnIsALineEndingToo() {
    // The reference treats only the LF as special, so a string wrapped in
    // a CRLF file keeps a stray CR there ("x<CR><LF>y" is three characters
    // on 2026.02.01). Deliberately not reproduced: a raw CR in source is a
    // line ending in every real file -- CRLF on Windows, a lone CR on a
    // pre-OSX Mac -- and a script wanting a real CR writes \r.
    assert_eq!(unescape_string_literal("x\r\ny"), "xy");
    assert_eq!(unescape_string_literal("x\ry"), "xy");
    assert_eq!(unescape_string_literal("x\r\n  y"), "x  y");
    assert_eq!(unescape_string_literal("x\\ry"), "x\ry");
}

#[test]
fn StringEscapes__ABackslashBeforeANewlineTakesTheWholeLineEnding() {
    // The reference has no line-continuation escape at all: it calls the
    // backslash an undefined escape, drops only it, then applies the
    // ordinary newline rules -- so "x\\<CR><LF>y" is 3 characters there,
    // the CR surviving. This port takes the whole line ending instead, on
    // purpose, so a string wrapped in a Windows-line-ending file does not
    // pick up a stray CR. Same reasoning as
    // BackslashNewlineContributesNothing above.
    assert_eq!(unescape_string_literal("x\\\ny"), "xy");
    assert_eq!(unescape_string_literal("x\\\r\ny"), "xy");   // reference keeps the CR
    assert_eq!(unescape_string_literal("x\\\ry"), "xy");
}

// --- append: lists that are prefixes of one another share a buffer ---

fn nums_list(xs: &[f64]) -> List {
    xs.iter().copied().map(Value::Num).collect()
}
fn nums(l: &List) -> Vec<f64> {
    l.iter().map(as_num).collect()
}
fn one(x: f64) -> Vec<Value> {
    vec![Value::Num(x)]
}

#[test]
fn ListAppend__LeavesTheBaseListAsItWas() {
    let base = nums_list(&[1.0, 2.0]);
    let longer = base.append(one(3.0));
    assert_eq!(nums(&base), [1.0, 2.0]);
    assert_eq!(nums(&longer), [1.0, 2.0, 3.0]);
}

#[test]
fn ListAppend__AnAccumulatorCopiesOnlyLogarithmicallyOften() {
    // Appends extend the same storage in place, copying only when it fills
    // and then into half again the room: 10,000 appends, about
    // log1.5(10000) = 23 copies -- where copying every time (the old
    // concat) made the loop quadratic.
    let mut acc = nums_list(&[0.0]);
    let mut copies = 0;
    for i in 1..10000 {
        let next = acc.append(one(i as f64));
        if next.as_ptr() != acc.as_ptr() {
            copies += 1;
        }
        acc = next; // the previous list is still alive here, as in a call chain
    }
    assert!(copies <= 26, "{copies}");
    assert_eq!(acc.len(), 10000);
    for i in 0..10000 {
        assert_eq!(as_num(&acc[i]), i as f64);
    }
}

#[test]
fn ListAppend__TwoBranchesFromOnePrefixStayApart() {
    // Only the list ending at the buffer's frontier may extend it; a second
    // extension of the same prefix must copy rather than overwrite the
    // first one's element.
    let base = nums_list(&[0.0]).append(one(1.0)).append(one(2.0)); // has spare capacity
    let a = base.append(one(10.0));
    let b = base.append(one(20.0));
    assert_eq!(nums(&a), [0.0, 1.0, 2.0, 10.0]);
    assert_eq!(nums(&b), [0.0, 1.0, 2.0, 20.0]);
    assert_eq!(nums(&base), [0.0, 1.0, 2.0]);
    // ...and each branch can go on growing independently.
    assert_eq!(nums(&a.append(one(11.0))), [0.0, 1.0, 2.0, 10.0, 11.0]);
    assert_eq!(nums(&b.append(one(21.0))), [0.0, 1.0, 2.0, 20.0, 21.0]);
}

#[test]
fn ListAppend__AOneOffConcatIsAllocatedExactly() {
    // Only a list that has been appended to grows geometrically, so a plain
    // concat(a, b) costs no spare memory.
    let r = nums_list(&[1.0, 2.0, 3.0]).append(one(4.0));
    assert_eq!(r.len(), 4);
    assert_eq!(nums(&r), [1.0, 2.0, 3.0, 4.0]);
}

#[test]
fn ListAppend__EmptyExtraAndNullBase() {
    let base = nums_list(&[1.0]);
    assert!(base.append(vec![]).same(&base));
    assert_eq!(nums(&List::default().append(one(5.0))), [5.0]);
}

// -- append / prepend ---------------------------------------------

/// How many of `steps` extensions of a list, one element at a time, reused
/// the previous list's buffer rather than copying it.
fn in_place_steps(steps: usize, extend: impl Fn(&List, f64) -> List) -> usize {
    let mut acc = List::default();
    let mut in_place = 0;
    for i in 0..steps {
        let next = extend(&acc, i as f64);
        if !acc.is_empty() && (next.as_ptr() == acc.as_ptr() || next.as_ptr().wrapping_add(1) == acc.as_ptr()) {
            in_place += 1;
        }
        acc = next;
    }
    in_place
}

#[test]
fn ListGrowth__RepeatedPrependReusesTheBufferAsAppendDoes() {
    let app = in_place_steps(1000, |acc, i| acc.append(one(i)));
    let pre = in_place_steps(1000, |acc, i| acc.prepend(one(i)));
    // Copies happen only when the room runs out: O(log n) of them.
    assert!(app > 970, "{app}");
    assert!(pre > 970, "{pre}");
}

#[test]
fn ListGrowth__PrependedListsKeepTheirOwnElementsAndBranchSafely() {
    let mut acc = List::default();
    let mut history = vec![];
    for i in 0..50 {
        acc = acc.prepend(one(i as f64));
        history.push(acc.clone());
    }
    // Two lists prepended to the same list: the second cannot claim the
    // slot the first took, so it copies, and neither sees the other.
    let b = acc.prepend(one(100.0));
    let c = acc.prepend(one(200.0));
    assert_eq!(as_num(&b[0]), 100.0);
    assert_eq!(as_num(&c[0]), 200.0);
    assert_eq!(b.len(), 51);
    assert_eq!(c.len(), 51);
    for i in 0..50 {
        assert_eq!(as_num(&b[i + 1]), 49.0 - i as f64);
        assert_eq!(as_num(&c[i + 1]), 49.0 - i as f64);
    }
    // Every earlier list still holds exactly what it held.
    for (j, l) in history.iter().enumerate() {
        assert_eq!(l.len(), j + 1);
        for i in 0..=j {
            assert_eq!(as_num(&l[i]), (j - i) as f64);
        }
    }
    // And a prepend-grown list can still be appended to.
    let d = acc.append(one(-1.0));
    assert_eq!(d.len(), 51);
    assert_eq!(as_num(&d[0]), 49.0);
    assert_eq!(as_num(&d[50]), -1.0);
    assert_eq!(acc.len(), 50);
}

// -- SharedString ----------------------------------------------------------

#[test]
fn SharedStringValue__CopiesShareOneBuffer() {
    let a = Value::from("x".repeat(100));
    let b = a.clone();
    let l = list([a.clone(), b.clone()]);
    let sa = a.as_str().unwrap();
    assert_eq!(sa.as_ptr(), b.as_str().unwrap().as_ptr());
    assert_eq!(sa.as_ptr(), l.as_list().unwrap()[1].as_str().unwrap().as_ptr());
    assert!(osc_equal(&a, Value::from("x".repeat(100))));
}

// -- ValueObject::find -------------------------------------------------------

fn object_with_keys(n: usize) -> ValueObject {
    ValueObject::new((0..n).map(|i| (format!("key_{i}").into(), num(i as f64))).collect())
}

#[test]
fn ObjectFind__FindsEveryKeyAndNoOtherAtEverySize() {
    // Either side of the threshold, and sizes whose tables fill unevenly.
    for n in [0, 1, 7, 8, 9, 33, 1000] {
        let o = object_with_keys(n);
        for i in 0..n {
            let v = o.find(&format!("key_{i}"));
            assert!(v.is_some(), "{n} {i}");
            assert_eq!(as_num(v.unwrap()), i as f64);
        }
        assert!(o.find(&format!("key_{n}")).is_none(), "{n}");
        assert!(o.find("").is_none(), "{n}");
        assert!(o.find("key_").is_none(), "{n}");
    }
}

#[test]
fn ObjectFind__ACopyBuildsItsOwnIndex() {
    let o = object_with_keys(50);
    assert!(o.find("key_3").is_some()); // builds o's index
    let copy = ValueObject::new(o.items().to_vec());
    let v = copy.find("key_49");
    assert!(v.is_some());
    assert!(std::ptr::eq(v.unwrap(), &copy.items()[49].1)); // into the copy, not the original
}

/// A C++ object may be read from several threads at once, and this test does so there. Here a value
/// belongs to one thread, and the compiler refuses to share it, so each thread has its own object.
#[test]
fn ObjectFind__ConcurrentFirstLookupsAgree() {
    for _round in 0..50 {
        let threads: Vec<_> = (0..4)
            .map(|t| {
                std::thread::spawn(move || {
                    let o = object_with_keys(200);
                    (t..200).step_by(3).filter(|i| o.find(&format!("key_{i}")).map(as_num) != Some(*i as f64)).count()
                })
            })
            .collect();
        let wrong: usize = threads.into_iter().map(|th| th.join().unwrap()).sum();
        assert_eq!(wrong, 0);
    }
}

// Both evaluation paths build the Value, and only one of them was reached
// by a first attempt at this.
#[test]
fn StringEscapes__BothEvaluationPathsCookTheLiteral() {
    // Tree-walking path: a literal at top level.
    // Tree-walking path: a literal at top level.
    assert_eq!(echoes("echo(len(\"a\\nb\"));"), ["ECHO: 3"]);
    // Compiled path: inside a function body, which is what gets compiled
    // to bytecode.
    assert_eq!(echoes("function f() = len(\"a\\nb\");\necho(f());"), ["ECHO: 3"]);
    assert_eq!(echoes("function g() = len(\"a \\\nb\");\necho(g());"), ["ECHO: 3"]);
}
