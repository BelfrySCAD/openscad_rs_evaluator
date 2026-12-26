use crate::common::*;

fn with_comments(code: &str) -> NodeList {
    get_ast_from_string(code, true, "<string>").unwrap()
}
fn kinds(ast: &[NodeRef]) -> Vec<NodeKind> {
    ast.iter().map(|n| n.kind()).collect()
}

#[test]
fn Comments__StandaloneCommentInjectedAtTopLevel() {
    let ast = with_comments("// header comment\nx = 1;\n");
    assert_eq!(kinds(&ast), [NodeKind::CommentLine, NodeKind::Assignment]);
}

#[test]
fn Comments__BlankLinePreservedBetweenComments() {
    let ast = with_comments("// first\n\n// second\nx = 1;\n");
    use NodeKind::*;
    assert_eq!(kinds(&ast), [CommentLine, BlankLine, CommentLine, Assignment]);
}

#[test]
fn Comments__NoCommentsWithoutFlag() {
    assert_eq!(kinds(&parse_src("// header comment\nx = 1;\n")), [NodeKind::Assignment]);
}

#[test]
fn Comments__StringLiteralCommentMarkersNotTreatedAsComments() {
    let ast = with_comments("x = \"// not a comment\";\n");
    assert_eq!(ast.len(), 1);
    let a = cast!(Assignment, ast[0]);
    assert_eq!(cast!(StringLiteral, a.expr).val, "// not a comment");
}

fn ast_of(file: &str) -> NodeList {
    get_ast_from_file(file, false, true).unwrap()
}

#[test]
fn FileApi__GetASTFromFileParsesSimpleFile() {
    let dir = TempDir::new();
    let file = dir.write("model.scad", "cube([1,2,3]);\n");
    assert_eq!(kinds(&ast_of(&file)), [NodeKind::ModularCall]);
}

#[test]
fn FileApi__GetASTFromFileThrowsOnMissingFile() {
    let r = get_ast_from_file("/nonexistent/path/does_not_exist.scad", false, true);
    assert!(matches!(r, Err(Error::Runtime(_))));
}

#[test]
fn FileApi__IncludeStatementIsSplicedIn() {
    let dir = TempDir::new();
    dir.write("lib.scad", "module helper() { cube(1); }\n");
    let main = dir.write("main.scad", "include <lib.scad>\nhelper();\n");
    // The IncludeStatement is replaced by lib.scad's own top-level nodes.
    assert_eq!(kinds(&ast_of(&main)), [NodeKind::ModuleDeclaration, NodeKind::ModularCall]);
}

#[test]
fn FileApi__UseStatementIsNotResolved() {
    let dir = TempDir::new();
    dir.write("lib.scad", "module helper() { cube(1); }\n");
    let main = dir.write("main.scad", "use <lib.scad>\nhelper();\n");
    assert_eq!(kinds(&ast_of(&main)), [NodeKind::UseStatement, NodeKind::ModularCall]);
}

#[test]
fn FileApi__IncludeCycleDoesNotInfiniteLoop() {
    let dir = TempDir::new();
    let a = dir.write("a.scad", "include <b.scad>\nx = 1;\n");
    dir.write("b.scad", "include <a.scad>\ny = 2;\n");
    // a's own include of b is followed once; b's include of a is a
    // revisit and skipped, so we get b's y=2 then a's x=1.
    assert_eq!(ast_of(&a).len(), 2);
}

#[test]
fn FileApi__FindLibraryFileSearchesCurrentFileDirectory() {
    let dir = TempDir::new();
    let lib = dir.write("helper.scad", "x = 1;\n");
    let main = dir.write("main.scad", "x = 1;\n");
    assert_eq!(find_library_file(&main, "helper.scad").unwrap(), Some(lib));
}

#[test]
fn FileApi__FindLibraryFileReturnsNulloptWhenMissing() {
    assert_eq!(find_library_file("", "definitely_missing_file_xyz.scad").unwrap(), None);
}

/// OPENSCADPATH for one test, put back after it.
struct ScopedOpenscadPath(Option<String>);
impl ScopedOpenscadPath {
    fn new(value: &TempDir) -> Self {
        let saved = getenv("OPENSCADPATH");
        std::env::set_var("OPENSCADPATH", &value.0);
        ScopedOpenscadPath(saved)
    }
}
impl Drop for ScopedOpenscadPath {
    fn drop(&mut self) {
        match &self.0 {
            Some(v) => std::env::set_var("OPENSCADPATH", v),
            None => std::env::remove_var("OPENSCADPATH"),
        }
    }
}

#[test]
fn FileApi__OpenscadPathAddsToTheBuiltInDirsRatherThanReplacingThem() {
    // BelfrySCAD #503: setting OPENSCADPATH for one library once hid every
    // library in the default folder.
    let _turn = env_lock();
    let without = library_search_dirs("");
    let dir = TempDir::new();
    let _scoped = ScopedOpenscadPath::new(&dir);
    let with = library_search_dirs("");
    assert_eq!(with.len(), without.len() + 1);
    assert_eq!(with[0], dir.0.to_str().unwrap()); // and it is searched FIRST
    for d in without {
        assert!(with.contains(&d), "{d}");
    }
}

#[test]
fn FileApi__FindLibraryFileSearchesOpenscadPath() {
    let _turn = env_lock();
    let libs = TempDir::new();
    let lib = libs.write("MYLIB/std.scad", "x = 1;\n");
    let docs = TempDir::new();
    let main = docs.write("main.scad", "x = 1;\n");
    let _scoped = ScopedOpenscadPath::new(&libs);
    assert_eq!(find_library_file(&main, "MYLIB/std.scad").unwrap(), Some(lib));
}

#[test]
fn FileApi__MissingIncludeErrorNamesEveryDirectorySearched() {
    let _turn = env_lock();
    let dir = TempDir::new();
    let main = dir.write("main.scad", "include <NOPE/std.scad>\n");
    let Err(Error::Runtime(msg)) = get_ast_from_file(&main, false, true) else {
        panic!("expected a missing-include error");
    };
    assert!(msg.contains("NOPE/std.scad"), "{msg}");
    for d in library_search_dirs(&main) {
        assert!(msg.contains(&d), "{msg}");
    }
}
