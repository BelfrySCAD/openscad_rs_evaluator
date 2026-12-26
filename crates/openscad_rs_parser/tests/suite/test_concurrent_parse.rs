// Every thread parses its OWN source and checks it got its own tree back.
use crate::common::*;

fn source_for(thread: usize, round: usize) -> String {
    // Different identifiers and lengths per thread, so a lexer reading
    // another thread's buffer would produce a different tree.
    (0..20 + thread).map(|i| format!("v{thread}_{round}_{i} = [{i}, {thread}, \"s{round}\"];\n")).collect()
}

#[test]
fn ConcurrentParse__ThreadsParsingAtOnceEachGetTheirOwnTree() {
    std::thread::scope(|s| {
        for t in 0..8 {
            s.spawn(move || {
                for r in 0..150 {
                    let ast = parse_ast(source_for(t, r), "<string>", None).unwrap();
                    assert_eq!(ast.len(), 20 + t);
                    assert_eq!(cast!(Assignment, ast[0]).name.name, format!("v{t}_{r}_0"));
                }
            });
        }
    });
}
