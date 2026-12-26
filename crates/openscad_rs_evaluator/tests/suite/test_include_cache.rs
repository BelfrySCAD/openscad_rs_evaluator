//! Parsed files are shared between scripts, and each script has scopes of its own over them.

use crate::common::*;
use crate::test_use::{Dir, FileRun};
use openscad_rs_parser::{ast_cache_size, get_program_from_file, Assignment};
use std::time::Duration;

fn echoes_of(path: &str) -> Vec<String> {
    let program = get_program_from_file(path, false).unwrap();
    let mut run = FileRun::new(&program.nodes, path, EvalOptions::default());
    run.run(false);
    let log = run.log.borrow();
    log.clone()
}

/// Runs the calling test once more in a process where no other test uses the cache. True in there.
pub fn alone() -> bool {
    if std::env::var_os("ALONE").is_some() {
        return true;
    }
    let test = std::thread::current().name().unwrap().to_string();
    let exe = std::env::current_exe().unwrap();
    let out = std::process::Command::new(exe).args(["--exact", &test]).env("ALONE", "1").output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stdout));
    false
}

#[test]
fn IncludeCache__SameFileIncludedTwiceContributesItsStatementsOnce() {
    let dir = Dir::new();
    dir.write("base.scad", "BASE = 1;\n");
    dir.write("mid.scad", "include <base.scad>\nMID = 2;\n");
    let top = dir.write("top.scad", "include <base.scad>\ninclude <mid.scad>\necho(BASE + MID);\n");
    let program = get_program_from_file(&top, false).unwrap();
    let is_base = |n: &&NodeRef| n.cast::<Assignment>().is_some_and(|a| a.name.name == "BASE");
    assert_eq!(program.nodes.iter().filter(is_base).count(), 1);
    assert_eq!(echoes_of(&top), ["ECHO: 3"]);
}

#[test]
fn IncludeCache__TwoProgramsShareTheSameParsedNodes() {
    let dir = Dir::new();
    dir.write("lib.scad", "LIB = 7;\nfunction libf(x) = x * 2;\n");
    let a = dir.write("a.scad", "include <lib.scad>\necho(libf(LIB));\n");
    let b = dir.write("b.scad", "include <lib.scad>\necho(libf(LIB) + 1);\n");
    let pa = get_program_from_file(&a, false).unwrap();
    let pb = get_program_from_file(&b, false).unwrap();
    assert!(Arc::ptr_eq(&pa.nodes[0], &pb.nodes[0]));
    assert_eq!(echoes_of(&a), ["ECHO: 14"]);
    assert_eq!(echoes_of(&b), ["ECHO: 15"]);
}

#[test]
fn IncludeCache__EditingAnIncludedFileReplacesItsEntryRatherThanAddingOne() {
    if !alone() {
        return;
    }
    let dir = Dir::new();
    let lib = dir.write("edited.scad", "V = 1;\n");
    let top = dir.write("edtop.scad", "include <edited.scad>\necho(V);\n");
    let shift = |seconds| {
        let file = std::fs::File::options().write(true).open(&lib).unwrap();
        file.set_modified(file.metadata().unwrap().modified().unwrap() + Duration::from_secs(seconds)).unwrap();
    };
    assert_eq!(echoes_of(&top), ["ECHO: 1"]);
    let entries_before = ast_cache_size();

    shift(2);
    std::fs::write(&lib, "V = 99;\n").unwrap();
    shift(4);
    assert_eq!(echoes_of(&top), ["ECHO: 99"]);

    let again = get_program_from_file(&top, false).unwrap();
    assert_eq!(again.nodes[0].kind(), NodeKind::Assignment);
    assert_eq!(ast_cache_size(), entries_before, "editing a file must replace its entry, not add one");
}

#[test]
fn IncludeCache__ADerivedContextKeepsTheScopeTable() {
    // Without the table a module calling the builtin of its own name would find itself, for ever.
    let dir = Dir::new();
    let top = dir.write("derived.scad", "module _mycube(s) cube(s);\nmodule wrap(s) _mycube(s);\nwrap(2);\n");
    let program = get_program_from_file(&top, false).unwrap();
    let mut run = FileRun::new(&program.nodes, &top, EvalOptions::default());
    let ctx = run.ctx.clone();
    assert!(ctx.scope_of(&program.nodes[0]).is_some());
    assert!(Rc::ptr_eq(&ctx.with_scope(ctx.scope).scopes, &ctx.scopes));
    assert!(Rc::ptr_eq(&ctx.child_ctx(CtxOverrides::default()).scopes, &ctx.scopes));
    assert!(Rc::ptr_eq(&ctx.call_ctx(CtxOverrides::default()).scopes, &ctx.scopes));
    assert!(Rc::ptr_eq(&ctx.let_child_ctx().scopes, &ctx.scopes));

    run.run(false);
    for m in run.log.borrow().iter() {
        assert!(!m.contains("Recursion"), "{m}");
    }
}

#[test]
fn IncludeCache__NestedUseKeepsItsScopesInTheSharedTable() {
    let dir = Dir::new();
    dir.write("inner.scad", "inner_val = 100;\nfunction get_inner() = inner_val;\n");
    dir.write("lib2.scad", "use <inner.scad>\nlib2_val = 7;\nfunction combo() = get_inner() + lib2_val;\n");
    let main2 = dir.write("main2.scad", "use <lib2.scad>\necho(combo());\necho(is_undef(inner_val));\n");
    let echoes = echoes_of(&main2);
    assert_eq!(echoes.len(), 2);
    assert_eq!(echoes[0], "ECHO: 107");
    assert_eq!(echoes[1], "ECHO: true");
}
