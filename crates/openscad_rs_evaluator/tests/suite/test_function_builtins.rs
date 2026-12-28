use crate::common::*;



// -- Math: nan/inf passthrough, exact table trig -------------------------

#[test]
fn MathBuiltins__AbsSignCeilFloorRound() {
    let mut ev = Evaluator::default();
    assert_double_eq!(as_num(ev_expr("abs(-3)", &mut ev)), 3.0);
    assert_double_eq!(as_num(ev_expr("sign(-5)", &mut ev)), -1.0);
    assert_double_eq!(as_num(ev_expr("sign(0)", &mut ev)), 0.0);
    assert_double_eq!(as_num(ev_expr("ceil(1.2)", &mut ev)), 2.0);
    assert_double_eq!(as_num(ev_expr("floor(1.8)", &mut ev)), 1.0);
    assert_double_eq!(as_num(ev_expr("round(1.5)", &mut ev)), 2.0);
    assert_double_eq!(as_num(ev_expr("round(-1.5)", &mut ev)), -2.0);
    assert!(is_inf(as_num(ev_expr("ceil(1/0)", &mut ev))));
}

#[test]
fn MathBuiltins__SqrtLnLogSpecialCases() {
    let mut ev = Evaluator::default();
    assert_double_eq!(as_num(ev_expr("sqrt(4)", &mut ev)), 2.0);
    assert!(is_nan(as_num(ev_expr("sqrt(-1)", &mut ev))));
    assert!(is_inf(as_num(ev_expr("ln(0)", &mut ev))) && as_num(ev_expr("ln(0)", &mut ev)) < 0.0);
    assert!(is_nan(as_num(ev_expr("ln(-1)", &mut ev))));
    assert!(is_inf(as_num(ev_expr("log(0)", &mut ev))) && as_num(ev_expr("log(0)", &mut ev)) < 0.0);
    assert_near!(as_num(ev_expr("log(100)", &mut ev)), 2.0, 1e-12);
}

#[test]
fn MathBuiltins__TrigExactAtMultiplesOfNinety() {
    let mut ev = Evaluator::default();
    assert_double_eq!(as_num(ev_expr("sin(90)", &mut ev)), 1.0);
    assert_double_eq!(as_num(ev_expr("cos(90)", &mut ev)), 0.0);
    assert!(is_inf(as_num(ev_expr("tan(90)", &mut ev))));
    assert_near!(as_num(ev_expr("sin(30)", &mut ev)), 0.5, 1e-9);
    assert!(is_nan(as_num(ev_expr("asin(2)", &mut ev))));
    assert!(is_nan(as_num(ev_expr("acos(-2)", &mut ev))));
    assert_near!(as_num(ev_expr("atan2(1,1)", &mut ev)), 45.0, 1e-9);
}

#[test]
fn MathBuiltins__PowSpecialCases() {
    let mut ev = Evaluator::default();
    assert_double_eq!(as_num(ev_expr("pow(2,3)", &mut ev)), 8.0);
    assert!(is_inf(as_num(ev_expr("pow(0,-1)", &mut ev))) && as_num(ev_expr("pow(0,-1)", &mut ev)) > 0.0);
    assert!(is_nan(as_num(ev_expr("pow(-1,0.5)", &mut ev))));
}

#[test]
fn MathBuiltins__MaxMinVectorAndScalarForms() {
    let mut ev = Evaluator::default();
    assert_double_eq!(as_num(ev_expr("max([3,1,4,1,5])", &mut ev)), 5.0);
    assert_double_eq!(as_num(ev_expr("min(3,1,4,1,5)", &mut ev)), 1.0);
    assert_double_eq!(as_num(ev_expr("max(3)", &mut ev)), 3.0);
    assert!(is_undef(ev_expr("max(3, [1,2])", &mut ev))); // mixing scalar+vector -> undef
}

#[test]
fn MathBuiltins__NormAndCross() {
    let mut ev = Evaluator::default();
    assert_double_eq!(as_num(ev_expr("norm([3,4])", &mut ev)), 5.0);
    let c3 = ev_expr("cross([1,0,0],[0,1,0])", &mut ev);
    assert_eq!(as_list(&c3).len(), 3);
    assert_double_eq!(as_num(&as_list(c3)[2]), 1.0);
    assert_double_eq!(as_num(ev_expr("cross([1,0],[0,1])", &mut ev)), 1.0);
    assert!(is_undef(ev_expr("cross([1/0,0,0],[0,1,0])", &mut ev))); // inf component rejected
}

#[test]
fn MathBuiltins__BoolArgumentIsUndefForNumericOnlyFns() {
    // Confirmed against real OpenSCAD 2022.08.22 -- bool is a distinct type,
    // not silently treated as 0/1, unlike Python's bool-is-int.
    let mut ev = Evaluator::default();
    assert!(is_undef(ev_expr("abs(true)", &mut ev)));
    assert!(is_undef(ev_expr("max(true, 1)", &mut ev)));
    assert!(is_undef(ev_expr("norm([true, 0])", &mut ev)));
}

// Every scalar-numeric builtin rejects a non-number argument outright
// rather than coercing it through toDoubleLenient()'s 0.0. Each expected
// value below was confirmed against real OpenSCAD 2022.08.22, which warns
// ("parameter could not be converted") and yields undef. Before this,
// `cos(undef)` was 1, `ln(undef)` was -inf and `acos([1,2])` was 90 --
// a misspelled variable produced plausible geometry instead of failing.
#[test]
fn MathBuiltins__NonNumericArgumentIsUndefForScalarNumericFns() {
    let mut ev = Evaluator::default();
    for name in ["abs", "sign", "ceil", "floor", "round", "sqrt", "ln", "log", "exp",
                           "sin", "cos", "tan", "asin", "acos", "atan"] {
        assert!(is_undef(ev_expr(&format!("{name}(undef)"), &mut ev)));
        assert!(is_undef(ev_expr(&format!("{name}(\"hi\")"), &mut ev)));
        assert!(is_undef(ev_expr(&format!("{name}([1,2])"), &mut ev)));
        assert!(is_undef(ev_expr(&format!("{name}(true)"), &mut ev)));
    }
    assert!(is_undef(ev_expr("atan2(1, undef)", &mut ev)));
    assert!(is_undef(ev_expr("atan2(undef, 1)", &mut ev)));
    assert!(is_undef(ev_expr("pow(2, undef)", &mut ev)));
    assert!(is_undef(ev_expr("pow(undef, 2)", &mut ev)));
    assert!(is_undef(ev_expr("rands(undef, 1, 3, 42)", &mut ev)));
    assert!(is_undef(ev_expr("rands(0, 1, undef, 42)", &mut ev)));
    // lookup() can't use the same rule (its second argument is a table),
    // so it guards its key separately -- without that, a non-numeric key
    // became 0.0 and silently returned the table's first value.
    assert!(is_undef(ev_expr("lookup(undef, [[0,1],[10,5]])", &mut ev)));
    assert!(is_undef(ev_expr("lookup(5, undef)", &mut ev)));
    assert!(is_undef(ev_expr("lookup(5, \"hi\")", &mut ev)));
}

// Too few arguments is a type error too, not a call against an implicit 0.
#[test]
fn MathBuiltins__MissingArgumentIsUndefForScalarNumericFns() {
    let mut ev = Evaluator::default();
    assert!(is_undef(ev_expr("abs()", &mut ev)));
    assert!(is_undef(ev_expr("pow(2)", &mut ev)));
    assert!(is_undef(ev_expr("atan2(1)", &mut ev)));
    assert!(is_undef(ev_expr("rands(0, 1)", &mut ev)));
}

// The guard must not disturb the functions that legitimately take lists.
#[test]
fn MathBuiltins__ListAcceptingNumericFnsStillWork() {
    let mut ev = Evaluator::default();
    assert_double_eq!(as_num(ev_expr("max([4,9,2])", &mut ev)), 9.0);
    assert_double_eq!(as_num(ev_expr("min([4,9,2])", &mut ev)), 2.0);
    assert_double_eq!(as_num(ev_expr("norm([3,4])", &mut ev)), 5.0);
    assert_double_eq!(as_num(ev_expr("lookup(5, [[0,5],[10,8],[20,2]])", &mut ev)), 6.5);
    assert!(is_undef(ev_expr("max(undef, 1)", &mut ev)));
    assert!(is_undef(ev_expr("norm(undef)", &mut ev)));
}

#[test]
fn MathBuiltins__Rands() {
    let mut ev = Evaluator::default();
    let v = ev_expr("rands(1, 2, 5, 42)", &mut ev);
    let items = as_list(v);
    assert_eq!(items.len(), 5);
    for x in items {
        assert!(as_num(&x) >= 1.0);
        assert!(as_num(x) <= 2.0);
    }
}

// -- String/list functions ------------------------------------------------

#[test]
fn StringListBuiltins__Concat() {
    let mut ev = Evaluator::default();
    let v = ev_expr("concat([1,2],3,[4])", &mut ev);
    let items = as_list(v);
    assert_eq!(items.len(), 4);
    assert_double_eq!(as_num(&items[2]), 3.0);
}

#[test]
fn StringListBuiltins__Len() {
    let mut ev = Evaluator::default();
    assert_double_eq!(as_num(ev_expr("len([1,2,3])", &mut ev)), 3.0);
    assert_double_eq!(as_num(ev_expr("len(\"abcd\")", &mut ev)), 4.0);
    assert!(is_undef(ev_expr("len(5)", &mut ev)));
}

#[test]
fn StringListBuiltins__StrFormatsNonStringArgs() {
    let mut ev = Evaluator::default();
    assert_eq!(as_str(ev_expr("str(\"x=\", 1.5, true)", &mut ev)), "x=1.5true");
}

#[test]
fn StringListBuiltins__ChrOrdRoundTrip() {
    let mut ev = Evaluator::default();
    assert_eq!(as_str(ev_expr("chr(65)", &mut ev)), "A");
    assert_double_eq!(as_num(ev_expr("ord(\"A\")", &mut ev)), 65.0);
    assert_eq!(as_str(ev_expr("chr([65, 66])", &mut ev)), "AB");
    assert_eq!(as_str(ev_expr("chr(1/0)", &mut ev)), ""); // non-finite -> "" not undef
}

#[test]
fn StringListBuiltins__ChrOrdMultiByteUtf8CodepointsRoundTrip() {
    // utf8Encode/utf8DecodeFirst's own 2-byte/3-byte/4-byte branches --
    // every other chr()/ord() test in this file uses codepoints <= 0x7F.
    let mut ev = Evaluator::default();
    assert_eq!(as_str(ev_expr("chr(233)", &mut ev)), "é"); // U+00E9 'é', 2-byte
    assert_eq!(as_str(ev_expr("chr(8364)", &mut ev)), "€"); // U+20AC '€', 3-byte
    assert_eq!(as_str(ev_expr("chr(128512)", &mut ev)), "😀"); // U+1F600, 4-byte
    assert_double_eq!(as_num(ev_expr("ord(\"é\")", &mut ev)), 233.0);
    assert_double_eq!(as_num(ev_expr("ord(\"€\")", &mut ev)), 8364.0);
    assert_double_eq!(as_num(ev_expr("ord(\"😀\")", &mut ev)), 128512.0);
}

#[test]
fn StringListBuiltins__TypeChecks() {
    let mut ev = Evaluator::default();
    assert!(as_bool(ev_expr("is_undef(undef)", &mut ev)));
    assert!(as_bool(ev_expr("is_num(3.5)", &mut ev)));
    assert!(!(as_bool(ev_expr("is_num(true)", &mut ev)))); // bool is not num
    assert!(as_bool(ev_expr("is_bool(false)", &mut ev)));
    assert!(as_bool(ev_expr("is_string(\"x\")", &mut ev)));
    assert!(as_bool(ev_expr("is_list([1,2])", &mut ev)));
}

#[test]
fn StringListBuiltins__SearchScalarMatch() {
    let mut ev = Evaluator::default();
    let v = ev_expr("search(3, [1,2,3,4,3])", &mut ev);
    let items = as_list(v);
    assert_eq!(items.len(), 1);
    assert_double_eq!(as_num(&items[0]), 2.0);
}

#[test]
fn StringListBuiltins__SearchAllMatchesWithNumReturnsZero() {
    let mut ev = Evaluator::default();
    let v = ev_expr("search(3, [1,2,3,4,3], 0)", &mut ev);
    let items = as_list(v);
    assert_eq!(items.len(), 2);
    assert_double_eq!(as_num(&items[1]), 4.0);
}

#[test]
fn StringListBuiltins__SearchIndexColLooksUpWithinEachRow() {
    // findAll's own "vec[i] is itself a list, matchArg is a scalar" branch
    // (index_col) -- every other search() test in this file matches a flat
    // number list, never a list-of-rows.
    let mut ev = Evaluator::default();
    let v = ev_expr("search(3, [[1,10],[2,20],[3,30]])", &mut ev);
    let items = as_list(v);
    assert_eq!(items.len(), 1);
    assert_double_eq!(as_num(&items[0]), 2.0); // row index 2 has col0==3
}

#[test]
fn StringListBuiltins__SearchOutOfRangeIndexColMatchesNothing() {
    let mut ev = Evaluator::default();
    let v = ev_expr("search(3, [[1,10],[2,20],[3,30]], 0, 5)", &mut ev);
    assert!(as_list(v).is_empty());
}

#[test]
fn StringListBuiltins__SearchStringMatchSearchesEachCharacter() {
    // A string needle searched in a VECTOR requires every entry to itself be
    // a vector longer than index_col -- a bare string entry is "invalid" and
    // aborts the whole call with an empty result plus one warning. This test
    // used to assert [0, 2] for the bare-string table, which real OpenSCAD
    // has never returned (checked against 2026.02.01).
    let (log, mut ev) = logged_ev();
    let bare = ev_expr("search(\"ac\", [\"a\", \"b\", \"c\", \"a\"])", &mut ev);
    assert!(as_list(bare).is_empty());
    assert!(log.last().contains("Invalid entry in search vector at index 0"));
    assert!(log.last().contains("required number of values in the entry: 1"));

    // Wrapped one level, the same search does match, per character.
    let wrapped = ev_expr("search(\"ac\", [[\"a\"], [\"b\"], [\"c\"], [\"a\"]])", &mut ev);
    let items = as_list(wrapped);
    assert_eq!(items.len(), 2);
    assert_double_eq!(as_num(&items[0]), 0.0); // first 'a'
    assert_double_eq!(as_num(&items[1]), 2.0); // 'c'
}

#[test]
fn StringListBuiltins__SearchDispatchesOnWhatIsSearchedFor() {
    // Only number/string/vector needles are handled; everything else is
    // undef. And the haystack is never type-checked -- a non-vector is an
    // empty table, so searching in undef finds nothing rather than failing.
    let mut ev = Evaluator::default();
    assert!(is_undef(ev_expr("search(undef, \"abc\")", &mut ev)));
    assert!(is_undef(ev_expr("search(true, \"abc\")", &mut ev)));
    assert!(as_list(ev_expr("search(\"a\", undef)", &mut ev)).is_empty());
    assert!(as_list(ev_expr("search(5, undef)", &mut ev)).is_empty());
    assert!(as_list(ev_expr("search(5, 42)", &mut ev)).is_empty());
}

#[test]
fn StringListBuiltins__SearchListMatchSearchesEachElement() {
    // findAll's "matchArg is itself a list of scalars" branch.
    let mut ev = Evaluator::default();
    let v = ev_expr("search([2,4], [1,2,3,4,5])", &mut ev);
    let items = as_list(v);
    assert_eq!(items.len(), 2);
    assert_double_eq!(as_num(&items[0]), 1.0);
    assert_double_eq!(as_num(&items[1]), 3.0);
}

#[test]
fn StringListBuiltins__SearchStringHaystackSingleCharMatch() {
    // Regression test: builtinSearch used to reject a string "vector"
    // argument outright (returning undef unconditionally), unlike the
    // reference, where a Python string is natively iterable/indexable by
    // character -- `search("b", "abc")` is a real, common OpenSCAD idiom
    // (finding a character's position in a string) that silently produced
    // undef before this fix.
    let mut ev = Evaluator::default();
    let found = ev_expr("search(\"b\", \"abc\")", &mut ev);
    let items = as_list(found);
    assert_eq!(items.len(), 1);
    assert_double_eq!(as_num(&items[0]), 1.0);
    assert!(as_list(ev_expr("search(\"z\", \"abc\")", &mut ev)).is_empty());
}

#[test]
fn StringListBuiltins__SearchMultiCharMatchAgainstStringHaystack() {
    // Each character of `match` is searched independently against the
    // string haystack, same as against a list haystack.
    let mut ev = Evaluator::default();
    let v = ev_expr("search(\"ba\", \"abcd\")", &mut ev);
    let items = as_list(v);
    assert_eq!(items.len(), 2);
    assert_double_eq!(as_num(&items[0]), 1.0); // 'b' at index 1
    assert_double_eq!(as_num(&items[1]), 0.0); // 'a' at index 0
}

#[test]
fn StringListBuiltins__SearchStringHaystackWithNumReturnsZero() {
    let mut ev = Evaluator::default();
    let v = ev_expr("search(\"a\", \"abcdabcd\", 0)", &mut ev);
    let outer = as_list(v);
    assert_eq!(outer.len(), 1);
    let inner = as_list(&outer[0]);
    assert_eq!(inner.len(), 2);
    assert_double_eq!(as_num(&inner[0]), 0.0);
    assert_double_eq!(as_num(&inner[1]), 4.0);
}

#[test]
fn StringListBuiltins__SearchListOfListsMatchesWholeRows() {
    // findAll's own "val (an element of matchArg) is itself a list" branch
    // -- target=vec[i] directly (whole-row equality), rather than an
    // index_col lookup within each row.
    let mut ev = Evaluator::default();
    let v = ev_expr("search([[1,2],[3,4]], [[1,2],[5,6],[3,4]])", &mut ev);
    let items = as_list(v);
    assert_eq!(items.len(), 2);
    assert_double_eq!(as_num(&items[0]), 0.0);
    assert_double_eq!(as_num(&items[1]), 2.0);
}

#[test]
fn StringListBuiltins__LookupInterpolatesAndClamps() {
    let mut ev = Evaluator::default();
    assert_double_eq!(as_num(ev_expr("lookup(5, [[0,0],[10,100]])", &mut ev)), 50.0);
    assert_double_eq!(as_num(ev_expr("lookup(-5, [[0,0],[10,100]])", &mut ev)), 0.0);
    assert_double_eq!(as_num(ev_expr("lookup(50, [[0,0],[10,100]])", &mut ev)), 100.0);
}

#[test]
fn StringListBuiltins__HasKey() {
    let mut ev = Evaluator::default();
    assert!(as_bool(ev_expr("has_key(object(a=1,b=2), \"a\")", &mut ev)));
    assert!(!(as_bool(ev_expr("has_key(object(a=1), \"z\")", &mut ev))));
}

#[test]
fn StringListBuiltins__HasKeyOnNonObjectIsUndef() {
    let mut ev = Evaluator::default();
    assert!(is_undef(ev_expr("has_key(5, \"a\")", &mut ev)));
    assert!(is_undef(ev_expr("has_key([1,2], \"a\")", &mut ev)));
    assert!(is_undef(ev_expr("has_key(\"str\", \"a\")", &mut ev)));
    assert!(is_undef(ev_expr("has_key(undef, \"a\")", &mut ev)));
}

#[test]
fn StringListBuiltins__HasKeyOnEmptyObjectIsFalse() {
    let mut ev = Evaluator::default();
    assert!(!(as_bool(ev_expr("has_key(object(), \"a\")", &mut ev))));
}

#[test]
fn StringListBuiltins__LenOfObjectCountsKeys() {
    let mut ev = Evaluator::default();
    assert_double_eq!(as_num(ev_expr("len(object(a=1,b=2,c=3))", &mut ev)), 3.0);
}

#[test]
fn StringListBuiltins__ObjectPlusObjectIsUndef() {
    let mut ev = Evaluator::default();
    assert!(is_undef(ev_expr("object(a=1) + object(b=2)", &mut ev)));
}

#[test]
fn StringListBuiltins__StrFormatsNestedObject() {
    let mut ev = Evaluator::default();
    assert_eq!(as_str(ev_expr("str(object(a=1, nested=object(x=10,y=20)))", &mut ev)), "{ a : 1, nested : { x : 10, y : 20 } }");
}

#[test]
fn StringListBuiltins__ForLoopOverObjectIteratesKeysInInsertionOrder() {
    let echoed = eval_src("for (k = object(z=1,a=2,m=3)) echo(k);").messages();
    assert_eq!(echoed.len(), 3);
    assert_eq!(echoed[0], "ECHO: \"z\"");
    assert_eq!(echoed[1], "ECHO: \"a\"");
    assert_eq!(echoed[2], "ECHO: \"m\"");
}

#[test]
fn StringListBuiltins__FunctionValuedObjectMemberIsCallable() {
    let mut ev = Evaluator::default();
    assert_double_eq!(as_num(ev_expr("object(fn=function(x) x*2).fn(5)", &mut ev)), 10.0);
}

#[test]
fn StringListBuiltins__VersionBuiltins() {
    let mut ev = Evaluator::default();
    assert_double_eq!(as_num(ev_expr("version_num()", &mut ev)), 20260101.0);
}

// version_num() also takes the optional vector the reference's own
// builtin_version_num does -- it folds whatever y/m/d it is handed, not just
// this build's release.
#[test]
fn StringListBuiltins__VersionNumFoldsAGivenVersionVector() {
    let mut ev = Evaluator::default();
    assert_double_eq!(as_num(ev_expr("version_num([2019, 5, 0])", &mut ev)), 20190500.0);
    assert_double_eq!(as_num(ev_expr("version_num([2021, 1, 0])", &mut ev)), 20210100.0);
    // A 2-element vector defaults the day to 0 (getVec3's own defaultval).
    assert_double_eq!(as_num(ev_expr("version_num([2019, 5])", &mut ev)), 20190500.0);
}

#[test]
fn StringListBuiltins__VersionNumRejectsAnythingButA2Or3NumberVector() {
    let mut ev = Evaluator::default();
    assert!(is_undef(ev_expr("version_num(5)", &mut ev)));
    assert!(is_undef(ev_expr("version_num(undef)", &mut ev)));
    assert!(is_undef(ev_expr("version_num([2019])", &mut ev)));
    assert!(is_undef(ev_expr("version_num([2019, 5, 0, 7])", &mut ev)));
    assert!(is_undef(ev_expr("version_num([\"a\", \"b\"])", &mut ev)));
    assert!(is_undef(ev_expr("version_num([\"a\", \"b\", \"c\"])", &mut ev)));
}

#[test]
fn StringListBuiltins__VersionReturnsThreeElementList() {
    let mut ev = Evaluator::default();
    let v = ev_expr("version()", &mut ev);
    let items = as_list(v);
    assert_eq!(items.len(), 3);
    // Pinned to the same release version_num() reports above -- the reference
    // derives one from the other (y * 10000 + m * 100 + d, see
    // builtin_version_num), so the two must not drift apart here either.
    assert_double_eq!(as_num(&items[0]), 2026.0);
    assert_double_eq!(as_num(&items[1]), 1.0);
    assert_double_eq!(as_num(&items[2]), 1.0);
}

#[test]
fn StringListBuiltins__IsFunctionAndIsObject() {
    let mut ev = Evaluator::default();
    assert!(as_bool(ev_expr("is_function(function(x) x)", &mut ev)));
    assert!(!(as_bool(ev_expr("is_function(5)", &mut ev))));
    assert!(as_bool(ev_expr("is_object(object(a=1))", &mut ev)));
    assert!(!(as_bool(ev_expr("is_object(5)", &mut ev))));
}

#[test]
fn StringListBuiltins__CrossDimensionMismatchIsUndef() {
    let mut ev = Evaluator::default();
    assert!(is_undef(ev_expr("cross([1,2,3], [1,2])", &mut ev)));
}

// -- object(): call-site interleaved positional/named merge order --------

#[test]
fn ObjectBuiltin__PositionalAfterNamedOverridesInCallSiteOrder() {
    // "a" is set by the named argument first, then overridden by the
    // positional [key,value]-list merge that comes after it at the call
    // site -- only correct if positional/named merges interleave in true
    // call-site order rather than (incorrectly) applying every positional
    // merge before any named override.
    let mut ev = Evaluator::default();
    let v = ev_expr("object(a=1, [[\"a\", 2]])", &mut ev);
    let obj = v.as_object().unwrap();
    assert_eq!(obj.items().len(), 1);
    assert_eq!(&*obj.items()[0].0, "a");
    assert_double_eq!(obj.items()[0].1.as_num().unwrap(), 2.0);
}

#[test]
fn ObjectBuiltin__NamedAfterPositionalOverridesInCallSiteOrder() {
    let mut ev = Evaluator::default();
    let v = ev_expr("object([[\"a\", 1]], a=2)", &mut ev);
    let obj = v.as_object().unwrap();
    assert_eq!(obj.items().len(), 1);
    assert_double_eq!(obj.items()[0].1.as_num().unwrap(), 2.0);
}

#[test]
fn ObjectBuiltin__ArgumentsEvaluatedExactlyOnce() {
    // object() merges its already-evaluated arguments in call-site order
    // (mergeObjectArgs); this guards against evaluating each argument
    // expression twice, which would double any side effect
    // (echo, rands()) an argument expression has.
    let (log, mut ev) = logged_ev();
    let v = ev_expr("object(a=1, echo(\"fired\") [[\"a\", 2]])", &mut ev);
    let obj = v.as_object().unwrap();
    assert_eq!(obj.items().len(), 1);
    assert_double_eq!(obj.items()[0].1.as_num().unwrap(), 2.0);
    assert_eq!(log.all().len(), 1);
}

#[test]
fn ObjectBuiltin__PreservesInsertionOrderAcrossInterleavedMerges() {
    let mut ev = Evaluator::default();
    let v = ev_expr("object(a=1, [[\"b\", 2]], c=3)", &mut ev);
    let obj = v.as_object().unwrap();
    assert_eq!(obj.items().len(), 3);
    assert_eq!(&*obj.items()[0].0, "a");
    assert_eq!(&*obj.items()[1].0, "b");
    assert_eq!(&*obj.items()[2].0, "c");
}

#[test]
fn ObjectBuiltin__PositionalListWithNonPairEntryIsUndef() {
    // A positional list argument whose entries aren't all valid
    // [string-key, value] pairs -- the whole object() call is undef, not
    // just that one entry.
    let mut ev = Evaluator::default();
    assert!(is_undef(ev_expr("object([1, 2, 3])", &mut ev)));
}

#[test]
fn ObjectBuiltin__PositionalNonObjectNonListArgumentIsUndef() {
    let mut ev = Evaluator::default();
    assert!(is_undef(ev_expr("object(5)", &mut ev)));
}

// -- Precedence: a user function SHADOWS a same-named builtin ------------
//
// Same rule as modules, which always got this right. It used to be
// backwards for functions: the builtin won, because the port copied the old
// Python evaluator's _eval_function_call order rather than OpenSCAD's.
//
// Read off OpenSCAD 2026.02.01:
//   function abs(x) = 999;  echo(abs(-3));            -> 999
//   function is_undef(x) = "mine"; echo(is_undef(q)); -> "mine", and it
//       WARNS about the unknown variable q, because a user function
//       evaluates its arguments normally -- only the builtin probe is
//       silent.
//
// The VM decides builtin-vs-user at COMPILE time (bytecode_compiler.cpp).

fn echoes_of(src: &str) -> Vec<String> {
    let out = eval_src(src).messages();
    return out;
}

#[test]
fn FunctionBuiltinPrecedence__UserFunctionShadowsSameNamedBuiltin() {
    let e = echoes_of("function abs(x) = 999;\necho(abs(-3));");
    assert_eq!(e.len(), 1);
    assert!(e[0].contains("999"));
}

#[test]
fn FunctionBuiltinPrecedence__TheBuiltinStillWinsWhenNobodyRedefinesIt() {
    let e = echoes_of("echo(abs(-3));");
    assert_eq!(e.len(), 1);
    assert!(e[0].contains("3"));
    assert!(!e[0].contains("999"));
}

#[test]
fn FunctionBuiltinPrecedence__ShadowingHoldsInsideAUserFunctionBody() {
    // The call is inside another function, so it is reached through a
    // compiled function chunk.
    let e =
        echoes_of("function abs(x) = 999;\nfunction outer() = abs(-3);\necho(outer());");
    assert_eq!(e.len(), 1);
    assert!(e[0].contains("999"));
}

#[test]
fn FunctionBuiltinPrecedence__AUserDefinedIsUndefShadowsTheProbe() {
    // is_undef() is the one builtin with argument handling of its own (it
    // must not warn about the name it is probing). A user's own is_undef
    // takes over completely, arguments evaluated the ordinary way -- so the
    // unknown-variable warning the probe suppresses DOES appear, exactly as
    // upstream.
    let msgs = eval_src("function is_undef(x) = \"mine\";\necho(is_undef(nothing));").messages();
    let (mut saw_mine, mut saw_warning) = (false, false);
    for m in msgs {
        if m.contains("mine") { saw_mine = true; }
        if m.contains("nothing") { saw_warning = true; }
    }
    assert!(saw_mine);
    assert!(saw_warning);
}

#[test]
fn FunctionBuiltinPrecedence__TheIsUndefProbeIsStillSilentWhenNotRedefined() {
    let e = echoes_of("echo(is_undef(nothing));");
    assert_eq!(e.len(), 1);
    assert!(e[0].contains("true"));
}

// -- Builtin argument diagnostics (reference parity) ---------------------
//
// Real OpenSCAD warns in two fixed shapes before returning undef, and we
// used to emit neither -- the undef came out silently, so a misspelled
// variable reaching abs()/ord()/len() said nothing at all. Every message
// below was read off OpenSCAD 2026.02.01.


#[test]
fn BuiltinArgDiagnostics__ConversionWarningNamesArgumentExpectedAndFound() {
    assert_eq!(expr_warnings("ord(undef)"), [
                  "WARNING: ord() parameter could not be converted: argument 0: expected string, found undefined (undef)"]);
    assert_eq!(expr_warnings("abs(\"a\")"), [
                  "WARNING: abs() parameter could not be converted: argument 0: expected number, found string (\"a\")"]);
    assert_eq!(expr_warnings("atan2(1, true)"), [
                  "WARNING: atan2() parameter could not be converted: argument 1: expected number, found bool (true)"]);
    // len() takes a vector happily but still calls the expected type "string".
    assert_eq!(expr_warnings("len(5)"), [
                  "WARNING: len() parameter could not be converted: argument 0: expected string, found number (5)"]);
    assert_eq!(expr_warnings("norm(undef)"), [
                  "WARNING: norm() parameter could not be converted: argument 0: expected vector, found undefined (undef)"]);
    assert!(expr_warnings("abs(-1)").is_empty());
    assert!(expr_warnings("len([1,2])").is_empty());
}

#[test]
fn BuiltinArgDiagnostics__ArityWarningUsesEachBuiltinsOwnWording() {
    assert_eq!(expr_warnings("abs()"), [
                  "WARNING: abs() number of parameters does not match: expected 1, found 0"]);
    assert_eq!(expr_warnings("abs(1, 2)"), [
                  "WARNING: abs() number of parameters does not match: expected 1, found 2"]);
    assert_eq!(expr_warnings("rands(0, 1)"), [
                  "WARNING: rands() number of parameters does not match: expected 3 or 4, found 2"]);
    assert_eq!(expr_warnings("search(1)"), ["WARNING: search() number of parameters does not match: expected between 2 and 4, found 1"]);
    assert_eq!(expr_warnings("is_num(1, 2)"), [
                  "WARNING: is_num() number of parameters does not match: expected 1, found 2"]);
    // ...and the value is undef, not the answer for the first argument.
    let mut ev = Evaluator::default();
    assert!(is_undef(ev_expr("abs(1, 2)", &mut ev)));
    assert!(is_undef(ev_expr("is_num(1, 2)", &mut ev)));
}

#[test]
fn BuiltinArgDiagnostics__MaxMinDistinguishVectorElementFromArgument() {
    assert_eq!(expr_warnings("max([1, undef])"), ["WARNING: max() parameter could not be converted: vector element 1: expected number, found undefined (undef)"]);
    assert_eq!(expr_warnings("min(1, \"a\")"), ["WARNING: min() parameter could not be converted: argument 1: expected number, found string (\"a\")"]);
    assert_eq!(expr_warnings("max()"), [
                  "WARNING: max() number of parameters does not match: expected at least 1, found 0"]);
    // An empty vector gets its own arity wording rather than a conversion error.
    assert_eq!(expr_warnings("max([])"), ["WARNING: max() number of parameters does not match: expected at least 1 vector element, found 0"]);
}

#[test]
fn BuiltinArgDiagnostics__NormAndCrossHaveTheirOwnMessages() {
    // A non-numeric ELEMENT is terser than the usual conversion complaint.
    assert_eq!(expr_warnings("norm([1, undef])"), ["WARNING: Incorrect arguments to norm()"]);
    assert_eq!(expr_warnings("cross([1,2],[1,2,3])"), ["WARNING: Invalid vector size of parameter for cross()"]);
    assert_eq!(expr_warnings("cross([1,2,3,4],[1,2,3,4])"), ["WARNING: Invalid vector size of parameter for cross()"]);
    // Size is checked before element values.
    assert_eq!(expr_warnings("cross([1,undef,3],[1,2,3])"), ["WARNING: Invalid value in parameter vector for cross()"]);
    assert!(expr_warnings("cross([1,2],[3,4])").is_empty());
}

#[test]
fn BuiltinArgDiagnostics__HasKeyCountsItsArguments() {
    for (args, found) in [("", 0), ("object(a=1)", 1), ("object(a=1), \"a\", \"b\"", 3)] {
        let call = format!("has_key({args})");
        let want = format!("WARNING: has_key() number of parameters does not match: expected 2, found {found}");
        assert_eq!(expr_warnings(&call), [want]);
        assert!(is_undef(ev_expr(&call, &mut Evaluator::default())));
    }
}

#[test]
fn BuiltinArgDiagnostics__HasKeyRejectsANonStringKeyAsUndef() {
    // This answered `false` before, which reads as "the key isn't there"
    // rather than "that isn't a key".
    let mut ev = Evaluator::default();
    assert!(is_undef(ev_expr("has_key(object(a=1), undef)", &mut ev)));
    assert!(is_undef(ev_expr("has_key(undef, \"a\")", &mut ev)));
    assert!(as_bool(ev_expr("has_key(object(a=1), \"a\")", &mut ev)));
    assert!(!(as_bool(ev_expr("has_key(object(a=1), \"b\")", &mut ev))));
}

#[test]
fn StringListBuiltins__ChrIsVariadicAndRangeChecked() {
    let mut ev = Evaluator::default();
    assert_eq!(as_str(ev_expr("chr(65, 66)", &mut ev)), "AB"); // every argument contributes
    assert_eq!(as_str(ev_expr("chr([65, 66])", &mut ev)), "AB");
    assert_eq!(as_str(ev_expr("chr([65:66])", &mut ev)), "AB");
    // Out-of-range codepoints contribute nothing rather than emitting raw
    // invalid UTF-8, which used to escape and break the caller's decoding.
    assert_eq!(as_str(ev_expr("chr(-1)", &mut ev)), "");
    assert_eq!(as_str(ev_expr("chr(0)", &mut ev)), "");
    assert_eq!(as_str(ev_expr("chr(1e9)", &mut ev)), "");
    assert_eq!(as_str(ev_expr("chr(55296)", &mut ev)), ""); // 0xD800, a surrogate
    assert_eq!(as_str(ev_expr("chr(1114112)", &mut ev)), ""); // 0x110000, one past the top
}

// -- linear_solve(A, b) --------------------------------------------------
//
// One pivoted LU, three answers: x, det, singular. Oracle is BOSL2 plus
// arithmetic -- OpenSCAD has no equivalent, so there is no reference
// binary to compare against.
//
// Measured against BOSL2 through the CLI, same matrices, identical
// determinants: n=10  3.17s -> 0.33s, n=11  31.49s -> 0.33s. BOSL2's
// determinant() is a cofactor expansion, growing x10 per step; this is
// O(n^3).

#[test]
fn LinearSolve__SolvesASquareSystem() {
    let mut ev = Evaluator::default();
    // asList() returns a reference INTO v, so v has to outlive it -- taking
    // asList(evalSrc(...)) directly dangles the moment the temporary dies.
    let v = ev_expr("linear_solve([[2,1],[1,3]], [5,10]).x", &mut ev);
    let x = as_list(v);
    assert_eq!(x.len(), 2);
    assert_near!(as_num(&x[0]), 1.0, 1e-12);
    assert_near!(as_num(&x[1]), 3.0, 1e-12);
}

#[test]
fn LinearSolve__DeterminantComesFreeFromTheSameFactorisation() {
    let mut ev = Evaluator::default();
    assert_near!(as_num(ev_expr("linear_solve([[2,1],[1,3]]).det", &mut ev)), 5.0, 1e-12);
    assert_near!(as_num(ev_expr("linear_solve([[1,0,0],[0,1,0],[0,0,1]]).det", &mut ev)), 1.0, 1e-12);
    // Sign follows the row swaps, not just the magnitude.
    assert_near!(as_num(ev_expr("linear_solve([[0,1],[1,0]]).det", &mut ev)), -1.0, 1e-12);
}

#[test]
fn LinearSolve__WithNoRightHandSideThereIsNoSolution() {
    let mut ev = Evaluator::default();
    assert!(is_undef(ev_expr("linear_solve([[2,1],[1,3]]).x", &mut ev)));
}

#[test]
fn LinearSolve__ASingularMatrixAnswersRatherThanWarning() {
    // "Is this matrix singular?" is a fair question to ask, so it is
    // reported, not warned about: det 0, singular true, no solution.
    let mut ev = Evaluator::default();
    assert!(as_bool(ev_expr("linear_solve([[1,2],[2,4]], [1,2]).singular", &mut ev)));
    assert_near!(as_num(ev_expr("linear_solve([[1,2],[2,4]], [1,2]).det", &mut ev)), 0.0, 1e-12);
    assert!(is_undef(ev_expr("linear_solve([[1,2],[2,4]], [1,2]).x", &mut ev)));
}

#[test]
fn LinearSolve__SingularityIsRelativeToTheMatrixNotAbsolute() {
    // 2*I scaled by 1e-10 is perfectly conditioned, and BOSL2's
    // linear_solve calls it singular -- its test is a fixed absolute 1e-9
    // on R's diagonal with no scaling by the size of the matrix. Verified
    // through the CLI: BOSL2 says SINGULAR at 1e-10 and 1e-12 where this
    // solves correctly.
    let mut ev = Evaluator::default();
    assert!(!(as_bool(ev_expr("linear_solve([[2e-10,0],[0,2e-10]], [1e-10,1e-10]).singular", &mut ev))));
    let v = ev_expr("linear_solve([[2e-10,0],[0,2e-10]], [1e-10,1e-10]).x", &mut ev);
    let x = as_list(v);
    assert_eq!(x.len(), 2);
    assert_near!(as_num(&x[0]), 0.5, 1e-9);
}

#[test]
fn LinearSolve__AMatrixRightHandSideSolvesEveryColumn() {
    let mut ev = Evaluator::default();
    // Solving against the identity is the inverse; [[2,1],[1,3]] has
    // det 5, so the inverse is [[0.6,-0.2],[-0.2,0.4]].
    let v = ev_expr("linear_solve([[2,1],[1,3]], [[1,0],[0,1]]).x", &mut ev);
    let rows = as_list(v);
    assert_eq!(rows.len(), 2);
    let r0 = as_list(&rows[0]);
    assert_eq!(r0.len(), 2);
    assert_near!(as_num(&r0[0]), 0.6, 1e-12);
    assert_near!(as_num(&r0[1]), -0.2, 1e-12);
}

#[test]
fn LinearSolve__RejectsWhatItCannotFactor() {
    let mut ev = Evaluator::default();
    assert!(is_undef(ev_expr("linear_solve([[1,2],[3,\"x\"]], [1,2])", &mut ev)));   // not numeric
    assert!(is_undef(ev_expr("linear_solve([[1,2],[3,4]], [1,2,3])", &mut ev)));     // wrong rhs length
    assert!(is_undef(ev_expr("linear_solve([[1,2],[3,4,5]], [1,2])", &mut ev)));     // ragged
}

// -- non-square: QR ------------------------------------------------------
//
// m > n is least squares, m < n is minimum norm -- the same two answers
// BOSL2's linear_solve gives, and cross-checked against it.

#[test]
fn LinearSolve__OverdeterminedGivesTheLeastSquaresFit() {
    // Fit y = a + b*x to (0,1) (1,3) (2,5) (3,7): exactly on the line
    // y = 1 + 2x, so the residual is zero and a=1, b=2.
    let mut ev = Evaluator::default();
    let v = ev_expr("linear_solve([[1,0],[1,1],[1,2],[1,3]], [1,3,5,7]).x", &mut ev);
    let x = as_list(v);
    assert_eq!(x.len(), 2);
    assert_near!(as_num(&x[0]), 1.0, 1e-10);
    assert_near!(as_num(&x[1]), 2.0, 1e-10);
}

#[test]
fn LinearSolve__OverdeterminedWithNoExactSolutionMinimisesTheResidual() {
    // (0,0) (1,1) (2,2) (3,10): no line fits. The normal equations put the
    // least-squares line at y = -1.4 + 3.1x -- computed independently, not
    // read off this implementation.
    let mut ev = Evaluator::default();
    let v = ev_expr("linear_solve([[1,0],[1,1],[1,2],[1,3]], [0,1,2,10]).x", &mut ev);
    let x = as_list(v);
    assert_eq!(x.len(), 2);
    assert_near!(as_num(&x[0]), -1.4, 1e-9);
    assert_near!(as_num(&x[1]), 3.1, 1e-9);
}

#[test]
fn LinearSolve__UnderdeterminedGivesTheMinimUmNormSolution() {
    // x + y = 2 has infinitely many solutions; the smallest is [1,1].
    // Anything satisfying the equation passes a residual check, so this
    // asserts the NORM -- that is the whole claim of a minimum-norm solve.
    let mut ev = Evaluator::default();
    let v = ev_expr("linear_solve([[1,1]], [2]).x", &mut ev);
    let x = as_list(v);
    assert_eq!(x.len(), 2);
    assert_near!(as_num(&x[0]), 1.0, 1e-12);
    assert_near!(as_num(&x[1]), 1.0, 1e-12);
}

#[test]
fn LinearSolve__UnderdeterminedSatisfiesEveryEquation() {
    // 2 x 3: the plane_intersection shape BOSL2 relies on.
    let mut ev = Evaluator::default();
    let v = ev_expr("linear_solve([[1,0,1],[0,1,1]], [3,5]).x", &mut ev);
    let x = as_list(v);
    assert_eq!(x.len(), 3);
    let (a, b, c) = (as_num(&x[0]), as_num(&x[1]), as_num(&x[2]));
    assert_near!(a + c, 3.0, 1e-12);
    assert_near!(b + c, 5.0, 1e-12);
    // minimum norm: the component along the null direction [1,1,-1] is zero
    assert_near!(a + b - c, 0.0, 1e-9);
}

#[test]
fn LinearSolve__NonSquareHasNoDeterminant() {
    let mut ev = Evaluator::default();
    assert!(is_undef(ev_expr("linear_solve([[1,0],[1,1],[1,2]], [1,2,3]).det", &mut ev)));
    assert!(!(as_bool(ev_expr("linear_solve([[1,0],[1,1],[1,2]], [1,2,3]).singular", &mut ev))));
}

#[test]
fn LinearSolve__RankDeficientNonSquareIsReportedNotWrong() {
    // Two identical columns: rank 1, not 2.
    let mut ev = Evaluator::default();
    assert!(as_bool(ev_expr("linear_solve([[1,1],[2,2],[3,3]], [1,2,3]).singular", &mut ev)));
    assert!(is_undef(ev_expr("linear_solve([[1,1],[2,2],[3,3]], [1,2,3]).x", &mut ev)));
}

#[test]
fn LinearSolve__WorksUnderBothEngines() {
    let e =
        echoes_of("r = linear_solve([[2,1],[1,3]], [5,10]);\necho(r.x, r.det, r.singular);");
    assert_eq!(e.len(), 1);
    assert!(e[0].contains("[1, 3]"));
    assert!(e[0].contains("5"));
    assert!(e[0].contains("false"));
}

#[test]
fn LinearSolve__AnExplicitlyUndefRightHandSideCountsAsAbsent() {
    // BOSL2's builtins.scad pattern is a wrapper with a fixed signature:
    //   function _linear_solve(A, b) = linear_solve(A, b);
    // so a determinant()-style caller that passes no right-hand side still
    // forwards b as undef. Treating that as a BAD argument would warn on
    // every such call. Passing undef is idiomatically the same as not
    // passing in OpenSCAD -- BOSL2 threads optional arguments through
    // wrappers that way throughout.
    let mut ev = Evaluator::default();
    assert_near!(as_num(ev_expr("linear_solve([[2,1],[1,3]], undef).det", &mut ev)), 5.0, 1e-12);
    assert!(is_undef(ev_expr("linear_solve([[2,1],[1,3]], undef).x", &mut ev)));
    assert!(expr_warnings("linear_solve([[2,1],[1,3]], undef)").is_empty());
}

// -- degree trig is bit-exact, not merely close ---------------------------
//
// A direct port of real OpenSCAD's src/utils/degree_trig.cc, and these
// identities are the reason. `std::sin(x * pi / 180)` gets them wrong by an
// ULP, and that is enough to break real libraries: BOSL2's
// rect(rounding=...) filters corner intersections with an exact `!=`
// comparison, so one ULP of drift makes it find two corner points instead
// of one and die on its own "Cannot find corner point to anchor" assert.
//
// Every expectation below was read off OpenSCAD 2026.02.01.

#[test]
fn DegreeTrig__SinAndCosAgreeExactlyAt45() {
    let mut ev = Evaluator::default();
    assert_eq!(as_num(ev_expr("sin(45) - cos(45)", &mut ev)), 0.0);
}

#[test]
fn DegreeTrig__ExactAtThirtyAndSixty() {
    let mut ev = Evaluator::default();
    assert_eq!(as_num(ev_expr("sin(30)", &mut ev)), 0.5);
    assert_eq!(as_num(ev_expr("cos(60)", &mut ev)), 0.5);
    // cos(30) == sqrt(3)/2 exactly, and sin(60) likewise.
    assert_eq!(as_num(ev_expr("cos(30) - sqrt(3)/2", &mut ev)), 0.0);
    assert_eq!(as_num(ev_expr("sin(60) - sqrt(3)/2", &mut ev)), 0.0);
}

#[test]
fn DegreeTrig__ScalingKeepsTheIdentity() {
    // The exact form the BOSL2 failure took: polar_to_xy(10, 45).
    let mut ev = Evaluator::default();
    assert_eq!(as_num(ev_expr("10*cos(45) - 10*sin(45)", &mut ev)), 0.0);
}

#[test]
fn DegreeTrig__ExactAtMultiplesOfNinety() {
    let mut ev = Evaluator::default();
    assert_eq!(as_num(ev_expr("sin(90)", &mut ev)), 1.0);
    assert_eq!(as_num(ev_expr("cos(90)", &mut ev)), 0.0);
    assert_eq!(as_num(ev_expr("sin(180)", &mut ev)), 0.0);
    assert_eq!(as_num(ev_expr("cos(180)", &mut ev)), -1.0);
    assert_eq!(as_num(ev_expr("sin(-90)", &mut ev)), -1.0);
}

#[test]
fn DegreeTrig__TanExactValues() {
    let mut ev = Evaluator::default();
    assert_eq!(as_num(ev_expr("tan(45)", &mut ev)), 1.0);
    assert_eq!(as_num(ev_expr("tan(0)", &mut ev)), 0.0);
    assert!(is_inf(as_num(ev_expr("tan(90)", &mut ev))));
}

#[test]
fn DegreeTrig__InversesSnapToWholeDegrees() {
    // asin/acos/atan return a whole number of degrees whenever the forward
    // function reproduces the input exactly -- so this is 30, not
    // 29.999999999999996.
    let mut ev = Evaluator::default();
    assert_eq!(as_num(ev_expr("asin(sin(30))", &mut ev)), 30.0);
    assert_eq!(as_num(ev_expr("acos(cos(60))", &mut ev)), 60.0);
    assert_eq!(as_num(ev_expr("atan(tan(45))", &mut ev)), 45.0);
    assert_eq!(as_num(ev_expr("atan2(1, 1)", &mut ev)), 45.0);
    assert_eq!(as_num(ev_expr("atan2(1, 0)", &mut ev)), 90.0);
}

#[test]
fn DegreeTrig__HugeAnglesAreNaNNotMeaningless() {
    // Beyond a 52-bit mantissa's reduction range OpenSCAD returns NaN
    // rather than a meaningless answer; matched deliberately.
    let mut ev = Evaluator::default();
    assert!(is_nan(as_num(ev_expr("sin(1e30)", &mut ev))));
    assert!(is_nan(as_num(ev_expr("cos(1e30)", &mut ev))));
}
