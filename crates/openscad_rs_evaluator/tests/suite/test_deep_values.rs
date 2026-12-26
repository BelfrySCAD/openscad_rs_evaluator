use crate::common::*;

// A list or object a script nests far deeper than any source can (a
// recursive function adds a level per call): freeing and printing it take
// any depth, and the walks that recurse into it stop with an error past
// kMaxValueDepth, instead of overflowing the native stack.


const K_DEEP: &str = "function f(n, acc=[]) = n == 0 ? acc : f(n - 1, [acc]);\nfunction g(n, acc=object()) = n == 0 ? acc : g(n - 1, object(a=acc));\n";

fn error_of(src: &str) -> String {
    eval_error(src)
}

fn echoes_of(src: &str) -> Vec<String> {
    eval_src(src).messages()
}

#[test]
fn DeepValues__WalkingPastTheLimitIsALocatedError() {
    for op in ["y = x < [x];", "y = x == f(2000);", "y = x + x;", "y = x * 2;", "y = 2 / x;",
                           "y = x / 2;", "y = chr(x);", "y = g(2000) == g(2000);"] {
        let err = error_of(&format!("{K_DEEP}x = f(2000);
{op}
cube(1);"));
        assert!(err.contains("ERROR: a list or object nested more than 1000 levels deep in file"));
    }
}

#[test]
fn DeepValues__JustInsideTheLimitStillWorks() {
    // f(999) is 1,000 levels deep.
    assert_eq!(echoes_of(&(K_DEEP.to_owned() + "x = f(999);\necho(x == f(999), x < [x], len(chr(x)), x + x == x * 2);\ncube(1);")), ["ECHO: true, true, 0, true"]);
}

#[test]
fn DeepValues__PrintingTakesAnyDepthAndKeepsItsFormat() {
    assert_eq!(echoes_of(&(K_DEEP.to_owned() + "echo(len(str(f(100000))));\ncube(1);")), ["ECHO: 200002"]);
    assert_eq!(echoes_of("echo([1, [2, \"a\"], [], object(), object(k=[3]), object([[\"a b\", 1]]), [[]]]);\ncube(1);"), ["ECHO: [1, [2, \"a\"], [], { }, { k : [3] }, { \"a b\" : 1 }, [[]]]"]);
    assert_eq!(echoes_of(&(K_DEEP.to_owned() + "echo(g(2));\ncube(1);")), ["ECHO: { a : { a : { } } }"]);
}

#[test]
fn DeepValues__AMillionLevelsFreeOnASmallStack() {
    // Freed recursively, a level at a time, these overflowed even 8 MB.
    let job = || drop(eval_src(&(K_DEEP.to_owned() + "x = f(1000000);\ny = g(1000000);\ncube(1);")));
    std::thread::Builder::new().stack_size(256 * 1024).spawn(job).unwrap().join().unwrap();
}
