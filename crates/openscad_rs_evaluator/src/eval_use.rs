//! `use <file>`: which files a script uses, and whose names see which.

use crate::eval_error::{document_root, format_warning, loc_suffix_from, relative_to, set_document_root, EvalResult};
use crate::reassign::{merge_reassignments, Reassignment};
use crate::value::unescape_string_literal;
use openscad_rs_parser::utf8_path::{absolute, lexically_normal};
use openscad_rs_parser::*;
use std::collections::{HashMap, HashSet};
use std::ops::ControlFlow;
use std::rc::Rc;
use std::sync::Arc;

/// The top level of one file that is used or imported.
#[derive(Clone)]
pub struct UsedFileGlobals {
    pub root: ScopeId,
    pub assignments: NodeList,
    pub declarations: NodeList,
    /// The file's own statements, not those of files it uses.
    pub own: NodeList,
    pub path: String,
}
/// A script made ready to run.
pub struct ResolvedUseScopes {
    /// The files it uses, directly or not.
    pub used_file_globals: Vec<Rc<UsedFileGlobals>>,
    /// What to run: the declarations of the files it uses, then its own statements.
    pub processed_nodes: NodeList,
    /// Its own statements, without the `use` ones.
    pub own_nodes_filtered: NodeList,
    pub root_scope: Scope,
}

enum Visit<'a> {
    Node(&'a Node),
    /// A block: the statements in it are one scope.
    Block(&'a [NodeRef]),
}
type Visitor<'a> = dyn FnMut(Visit) -> ControlFlow<()> + 'a;

fn walk_all<'a>(nodes: impl IntoIterator<Item = &'a NodeRef>, visit: &mut Visitor) -> ControlFlow<()> {
    nodes.into_iter().try_for_each(|n| walk(n, visit))
}
fn walk_block(stmts: &[NodeRef], visit: &mut Visitor) -> ControlFlow<()> {
    visit(Visit::Block(stmts))?;
    walk_all(stmts, visit)
}
/// Visits `n` and everything under it, but not the names in it that are no expressions.
fn walk(n: &Node, visit: &mut Visitor) -> ControlFlow<()> {
    use NodeData as D;
    fn values(list: &Assignments) -> impl Iterator<Item = &NodeRef> {
        list.iter().map(|a| &a.expr)
    }
    fn defaults(list: &Parameters) -> impl Iterator<Item = &NodeRef> {
        list.iter().filter_map(|p| p.default_value.as_ref())
    }
    visit(Visit::Node(n))?;
    match &n.data {
        D::CommentLine(_) | D::BlankLine | D::CommentSpan(_) | D::Identifier(_) | D::StringLiteral(_)
        | D::NumberLiteral(_) | D::BooleanLiteral(_) | D::UndefinedLiteral | D::Reference(_) | D::FileStatement(_) => {
            ControlFlow::Continue(())
        }
        D::RangeLiteral(n) => walk_all([&n.start, &n.step, &n.end], visit),
        D::PositionalArgument(n) => walk(&n.expr, visit),
        D::NamedArgument(n) => walk(&n.expr, visit),
        D::ParameterDeclaration(n) => walk_all(&n.default_value, visit),
        D::Assignment(n) => walk(&n.expr, visit),
        D::CommentedExpr(n) => walk(&n.expr, visit),
        D::LetOp(n) => walk_all(values(&n.assignments).chain([&n.body]), visit),
        D::ArgsBody(n) => walk_all(n.arguments.iter().chain([&n.body]), visit),
        D::FunctionLiteral(n) => walk_all(defaults(&n.parameters).chain([&n.body]), visit),
        D::ModuleLiteral(n) => walk(n.decl.node(), visit),
        D::UnaryOp(n) => walk(&n.expr, visit),
        D::BinaryOp(n) => walk_all([&n.left, &n.right], visit),
        D::TernaryOp(n) => walk_all([&n.condition, &n.true_expr, &n.false_expr], visit),
        D::PrimaryCall(n) => walk_all([&n.left].into_iter().chain(&n.arguments), visit),
        D::PrimaryIndex(n) => walk_all([&n.left, &n.index], visit),
        D::PrimaryMember(n) => walk(&n.left, visit),
        D::RenderExpression(n) => {
            walk_all(&n.arguments, visit)?;
            walk_block(&n.children, visit)
        }
        D::ListCompLet(n) => walk_all(values(&n.assignments).chain([&n.body]), visit),
        D::ListCompEach(n) => walk(&n.body, visit),
        D::ListCompCFor(n) => {
            let head = values(&n.inits).chain([&n.condition]);
            walk_all(head.chain(values(&n.incrs)).chain([&n.body]), visit)
        }
        D::ListCompIf(n) => walk_all([&n.condition, &n.true_expr], visit),
        D::ListCompIfElse(n) => walk_all([&n.condition, &n.true_expr, &n.false_expr], visit),
        D::ListComprehension(n) => walk_all(&n.elements, visit),
        D::ModularCall(n) => {
            walk_all(n.receiver.iter().chain(&n.arguments), visit)?;
            walk_block(&n.children, visit)
        }
        D::ModularFor(n) => {
            walk_all(values(&n.assignments), visit)?;
            walk_block(&n.body, visit)
        }
        D::ModularArgs(n) => {
            walk_all(&n.arguments, visit)?;
            walk_block(&n.children, visit)
        }
        D::ModularIf(n) => {
            walk(&n.condition, visit)?;
            walk_block(&n.true_branch, visit)
        }
        D::ModularIfElse(n) => {
            walk(&n.condition, visit)?;
            walk_block(&n.true_branch, visit)?;
            walk_block(&n.false_branch, visit)
        }
        D::Modifier(n) => walk(&n.child, visit),
        D::ModuleDeclaration(n) => {
            walk_all(defaults(&n.parameters), visit)?;
            walk_block(&n.children, visit)
        }
        D::FunctionDeclaration(n) => walk_all(defaults(&n.parameters).chain([&n.expr]), visit),
    }
}

/// Whether `n` has the identifier `name` anywhere in it.
pub fn mentions_name(n: &Node, name: &str) -> bool {
    walk(n, &mut |v| match v {
        Visit::Node(n) if n.cast::<Identifier>().is_some_and(|i| i.name == *name) => ControlFlow::Break(()),
        _ => ControlFlow::Continue(()),
    })
    .is_break()
}

pub fn normal_use_path(path: &str) -> String {
    lexically_normal(&absolute(path))
}

/// The warning for a variable assigned twice at the top level or in one block, if it deserves one.
/// A script that sets a variable of a file it includes is configuring that file, which is no
/// mistake; two included files that set the same variable are left alone as well.
fn reassignment_warning(r: &Reassignment, main: &str) -> Option<String> {
    let (first, here) = (&r.first.position, &r.here.position);
    let (first_file, here_file) = (normal_use_path(&first.origin), normal_use_path(&here.origin));
    let in_main = first_file == main && here_file == main;
    // One file included twice assigns on the same line.
    let warns = in_main || if first_file == here_file { first.line != here.line } else { first_file == main };
    if !warns {
        return None;
    }
    let of = if in_main { String::new() } else { format!(" of \"{}\"", relative_to(&first_file, &document_root())) };
    let text = format!("\"{}\" was assigned on line {}{of} but was overwritten", r.name, first.line);
    Some(format_warning(&text, Some(here), &[]))
}

/// The top level of a file with one assignment per variable, and what OpenSCAD's parser would warn
/// about, in its order: statement by statement, first what is inside one, then the statement itself.
fn merge_top_level(nodes: &[NodeRef], main_file: &str) -> (NodeList, Vec<String>) {
    let mut found = vec![];
    let merged = merge_reassignments(nodes, Some(&mut found)).unwrap_or_else(|| nodes.to_vec());
    let main = normal_use_path(main_file);
    let mut warnings = vec![];
    let mut found = found.iter().peekable();
    for n in nodes {
        let (mut lines, mut reassigned) = (vec![], vec![]);
        let _ = walk(n, &mut |v| {
            match v {
                Visit::Block(stmts) => {
                    merge_reassignments(stmts, Some(&mut reassigned));
                }
                Visit::Node(n) => {
                    if let Some(s) = n.cast::<StringLiteral>() {
                        for _ in 0..unescape_string_literal(&s.val).1 {
                            // Named from the current directory, unlike every other message.
                            let place = loc_suffix_from(Some(&n.position), ".");
                            let text = format!("WARNING: Undefined escape sequence{place}");
                            lines.push((n.position.start_offset, text));
                        }
                    }
                }
            }
            ControlFlow::Continue(())
        });
        for r in &reassigned {
            lines.extend(reassignment_warning(r, &main).map(|text| (r.here.position.end_offset, text)));
        }
        lines.sort_by_key(|l| l.0);
        warnings.extend(lines.into_iter().map(|l| l.1));
        while let Some(r) = found.next_if(|r| Arc::ptr_eq(&r.here, n)) {
            warnings.extend(reassignment_warning(r, &main));
        }
    }
    (merged, warnings)
}
/// What is wrong with a script before it runs: a variable assigned twice, and the like.
pub fn parse_time_warnings(nodes: &[NodeRef], main_file: &str) -> Vec<String> {
    merge_top_level(nodes, main_file).1
}

#[derive(Default)]
struct FileWarnings {
    lines: Vec<String>,
    /// The files it uses, the one used last first.
    uses: Vec<String>,
}
/// A file's warnings come before those of the files it uses, and each file's once.
fn emit_parse_warnings(
    file: &str,
    all: &HashMap<String, FileWarnings>,
    done: &mut HashSet<String>,
    log: &dyn Fn(&str),
) {
    let Some(w) = all.get(file) else { return };
    if !done.insert(file.into()) {
        return;
    }
    w.lines.iter().for_each(|l| log(l));
    for used in &w.uses {
        emit_parse_warnings(used, all, done, log);
    }
}

/// One file of the use graph. Each is loaded once per run, however many files use it.
#[derive(Default)]
struct UseFile {
    path: String,
    /// As parsed.
    ast: NodeList,
    own: NodeList,
    /// The files it uses, each once, in the order their declarations go in.
    uses: Vec<usize>,
    processed: NodeList,
    root: Option<ScopeId>,
    used: bool,
    /// An earlier import of this run has loaded it and made its scopes.
    preloaded: bool,
}

fn is_declaration(n: &&NodeRef) -> bool {
    matches!(n.kind(), NodeKind::ModuleDeclaration | NodeKind::FunctionDeclaration)
}
fn globals_of(f: UseFile) -> Rc<UsedFileGlobals> {
    Rc::new(UsedFileGlobals {
        root: f.root.expect("every file has its scopes by now"),
        assignments: f.own.iter().filter(|n| n.kind() == NodeKind::Assignment).cloned().collect(),
        declarations: f.processed.iter().filter(is_declaration).cloned().collect(),
        path: normal_use_path(&f.path),
        own: f.own,
    })
}

/// The files of a use graph while they are being loaded.
struct Loader<'a> {
    files: Vec<UseFile>,
    by_path: HashMap<String, usize>,
    preloaded: &'a [Rc<UsedFileGlobals>],
}
impl Loader<'_> {
    /// The file that `node`, a `use` in `user`, names, loaded if it is not yet. `None`: there is no such file.
    fn load(&mut self, node: &NodeRef, user: usize) -> Result<Option<usize>> {
        // The statement may have been included from another file: its path is relative to that one.
        let origin = &node.position.origin;
        let from: &str = if origin.is_empty() { &self.files[user].path } else { origin };
        let Some(path) = find_library_file(from, &node.as_::<FileStatement>().filepath.val)? else { return Ok(None) };
        let key = normal_use_path(&path);
        if let Some(i) = self.by_path.get(&key) {
            return Ok(Some(*i));
        }
        let file = match self.preloaded.iter().find(|g| g.path == key) {
            Some(g) => {
                UseFile { path, own: g.own.clone(), root: Some(g.root), preloaded: true, ..Default::default() }
            }
            None => UseFile { ast: get_ast_from_file(&path, false, true)?, path, ..Default::default() },
        };
        self.files.push(file);
        self.by_path.insert(key, self.files.len() - 1);
        Ok(Some(self.files.len() - 1))
    }
}

/// Loads every file that `nodes` reaches, then makes each one's scopes, of its own statements and
/// the declarations of the files it uses directly. All files are loaded before any scope is made,
/// so two files can use each other. The main file comes first.
fn resolve_use_graph(
    nodes: &[NodeRef],
    main_file: &str,
    table: &mut ScopeTable,
    preloaded: &[Rc<UsedFileGlobals>],
    log: &dyn Fn(&str),
) -> Vec<UseFile> {
    let main = UseFile { path: main_file.into(), ast: nodes.to_vec(), ..Default::default() };
    let main_key = normal_use_path(main_file);
    let mut loader =
        Loader { files: vec![main], by_path: HashMap::from([(main_key.clone(), 0)]), preloaded };
    let mut warnings: HashMap<String, FileWarnings> = HashMap::new();

    let mut i = 0;
    while i < loader.files.len() {
        if loader.files[i].preloaded {
            i += 1;
            continue;
        }
        let (merged, lines) = merge_top_level(&loader.files[i].ast, main_file);
        let mut file_warnings = FileWarnings { lines, uses: vec![] };
        for n in merged {
            if n.kind() != NodeKind::UseStatement {
                loader.files[i].own.push(n);
                continue;
            }
            let j = match loader.load(&n, i) {
                Ok(Some(j)) => j,
                Ok(None) => continue, // OpenSCAD says nothing of a missing file
                Err(e) => {
                    let text = e.to_string();
                    if !text.contains("not found") && !text.contains("No such file") {
                        log(&format!("use error: {text}"));
                    }
                    continue;
                }
            };
            let used = &loader.files[j];
            let used_path = normal_use_path(&used.path);
            file_warnings.uses.retain(|p| *p != used_path);
            file_warnings.uses.insert(0, used_path);
            let empty = j != 0 && used.ast.is_empty() && !used.preloaded;
            if j == i || empty {
                continue;
            }
            // Its last use decides whose definition of a name wins.
            let uses = &mut loader.files[i].uses;
            uses.retain(|u| *u != j);
            uses.push(j);
        }
        warnings.insert(normal_use_path(&loader.files[i].path), file_warnings);
        i += 1;
    }

    let mut files = loader.files;
    for i in 0..files.len() {
        for j in files[i].uses.clone() {
            let declarations: NodeList = files[j].own.iter().filter(is_declaration).cloned().collect();
            files[i].processed.extend(declarations);
            files[j].used = true;
        }
        let f = &mut files[i];
        if !f.preloaded {
            f.processed.extend_from_slice(&f.own);
            f.root = Some(build_scopes_into(&f.processed, table));
        }
    }
    // Each declaration now sits in the scope of some file that uses it: put it back in its own.
    for f in files.iter().filter(|f| f.used) {
        for n in f.own.iter().filter(is_declaration) {
            table.build_scope(n, f.root.expect("made above"));
        }
    }
    emit_parse_warnings(&main_key, &warnings, &mut HashSet::new(), log);
    files
}

/// Makes the script `own_nodes` of `current_file` ready to run, and says what its parse warns about.
pub fn resolve_use_scopes(
    own_nodes: &[NodeRef],
    current_file: &str,
    log: &dyn Fn(&str),
) -> EvalResult<ResolvedUseScopes> {
    set_document_root(current_file);
    let mut table = ScopeTable::new();
    let mut files = resolve_use_graph(own_nodes, current_file, &mut table, &[], log).into_iter();
    let main = files.next().expect("the main file");
    Ok(ResolvedUseScopes {
        used_file_globals: files.map(globals_of).collect(),
        processed_nodes: main.processed,
        own_nodes_filtered: main.own,
        root_scope: Scope { table: Arc::new(table), id: main.root.expect("the main file is scoped") },
    })
}

/// The files that `nodes` brings in, the file itself last. Those in `preloaded` are used as they are.
pub fn resolve_library_scopes(
    nodes: &[NodeRef],
    path: &str,
    table: &mut ScopeTable,
    preloaded: &[Rc<UsedFileGlobals>],
    log: &dyn Fn(&str),
) -> EvalResult<Vec<Rc<UsedFileGlobals>>> {
    let mut files = resolve_use_graph(nodes, path, table, preloaded, log);
    files.rotate_left(1);
    Ok(files.into_iter().filter(|f| !f.preloaded).map(globals_of).collect())
}
