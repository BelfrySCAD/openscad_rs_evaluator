//! The parse entry points: strings, files, includes, the library search, the shared file cache.

use crate::ast::*;
use crate::comments::attach_comments;
use crate::grammar::{self, SyntaxError};
use crate::read_policy::script_read_refusal;
use crate::source_map::SourceMap;
use crate::utf8_path::*;
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::SystemTime;

/// What a parse can fail with. `Parse` holds the full caret-pointing diagnostic.
#[derive(Clone, Debug, PartialEq)]
pub enum Error {
    Parse(String),
    Runtime(String),
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let (Error::Parse(m) | Error::Runtime(m)) = self;
        f.write_str(m)
    }
}
impl std::error::Error for Error {}
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// "Syntax error in {origin} at line L, column C:", the source line, a caret under the column
/// (tabs expanded to line up), and the reason.
fn format_syntax_error(e: SyntaxError, code: &[u8], origin: &str, source_map: Option<&mut SourceMap>) -> String {
    let (mut origin, mut line, mut column) = (origin.to_string(), e.line, e.column);
    let mut combined = code;
    if let Some(map) = source_map {
        let loc = map.get_location(e.offset, None);
        (origin, line, column) = (loc.origin.to_string(), loc.line, loc.column);
        combined = map.get_combined_string().as_bytes();
    }
    let mut out = format!("Syntax error in {origin} at line {line}, column {column}:");
    if let Some(text) = combined.split(|c| *c == b'\n').nth((line - 1).max(0) as usize).filter(|_| line >= 1) {
        out += &format!("\n{}", String::from_utf8_lossy(text));
        let before = &text[..((column - 1).max(0) as usize).min(text.len())];
        let caret = before.iter().fold(0, |col, c| if *c == b'\t' { (col / 8 + 1) * 8 } else { col + 1 });
        out += &format!("\n{}^", " ".repeat(caret)); // a `{:caret$}` width stops at 65535
    }
    if !e.reason.is_empty() {
        out += &format!("\n{}", e.reason);
    }
    out
}

thread_local! {
    static STRICT_COMMAS: Cell<bool> = const { Cell::new(false) };
}

/// Makes a trailing comma in a call's argument list, and in a `let`/`for` list, a syntax error
/// on this thread while it lives, as OpenSCAD 2021.01 does. Lists and parameters still take one.
pub struct StrictCommaScope(bool);
impl StrictCommaScope {
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        StrictCommaScope(STRICT_COMMAS.replace(true))
    }
}
impl Drop for StrictCommaScope {
    fn drop(&mut self) {
        STRICT_COMMAS.set(self.0);
    }
}
pub fn strict_commas_enabled() -> bool {
    STRICT_COMMAS.get()
}

/// Parses `code`, with no caching and no include-splicing. With a `source_map` (whose combined
/// text `code` is), an error names the original file and line.
pub fn parse_ast(code: impl AsRef<[u8]>, origin: &str, source_map: Option<&mut SourceMap>) -> Result<NodeList> {
    let _numbering = ParseNumberingScope::new();
    let code = code.as_ref();
    grammar::parse(code, origin, strict_commas_enabled())
        .map_err(|e| Error::Parse(format_syntax_error(e, code, origin, source_map)))
}

pub fn get_ast_from_string(code: impl AsRef<[u8]>, include_comments: bool, origin: &str) -> Result<NodeList> {
    let _numbering = ParseNumberingScope::new(); // the comment wrappers join the same tree
    let ast = parse_ast(&code, origin, None)?;
    Ok(if include_comments { attach_comments(ast, code.as_ref(), origin) } else { ast })
}

fn not_found(noun: &str, filename: &str, current_file: &str) -> Error {
    let mut msg = format!("{noun} '{filename}' not found. Searched:");
    for d in library_search_dirs(current_file) {
        msg += &format!("\n  {d}");
    }
    Error::Runtime(msg)
}

fn parse_single_file(path: &str, include_comments: bool) -> Result<NodeList> {
    let code = std::fs::read(path).map_err(|_| Error::Runtime(format!("File {path} not found")))?;
    get_ast_from_string(code, include_comments, path)
}

/// Splices each include's nodes in where its directive stood. A file goes in once per
/// resolution, keyed by its tidied path, so `include <./a.scad>` inside a.scad ends.
fn resolve_includes(
    nodes: &[NodeRef],
    current_file: &str,
    visited: &mut HashSet<String>,
    parse: &mut dyn FnMut(&str) -> Result<Arc<NodeList>>,
    out: &mut NodeList,
) -> Result<()> {
    for node in nodes {
        if node.kind() != NodeKind::IncludeStatement {
            out.push(node.clone());
            continue;
        }
        let filename = &node.as_::<FileStatement>().filepath.val;
        let Some(lib) = find_library_file(current_file, filename)? else {
            return Err(not_found("Included file", filename, current_file));
        };
        let abs = absolute(&lib);
        if visited.insert(lexically_normal(&abs)) {
            let included = parse(&abs)?;
            resolve_includes(&included, &abs, visited, parse, out)?;
        }
    }
    Ok(())
}

/// Where the user's own libraries live: OpenSCAD's userLibraryPath().
fn user_library_dir() -> Option<String> {
    // ponytail: on Windows OpenSCAD asks the system where Documents is (OneDrive may move it);
    // this assumes %USERPROFILE%\Documents. Call SHGetFolderPathW when Windows is supported.
    let (home, dir) = if cfg!(windows) {
        ("USERPROFILE", "Documents/OpenSCAD/libraries")
    } else if cfg!(target_os = "macos") {
        ("HOME", "Documents/OpenSCAD/libraries")
    } else {
        ("HOME", ".local/share/OpenSCAD/libraries")
    };
    getenv(home).map(|h| join(&h, dir))
}

/// The file this code was linked into: the CLI, or the Python extension in its package.
#[cfg(unix)]
fn own_binary() -> Option<String> {
    let mut info: libc::Dl_info = unsafe { std::mem::zeroed() };
    // SAFETY: the address is this function's own, and `info` outlives the call. dladdr's name
    // points into the loader's tables, valid while this image is loaded.
    unsafe {
        if libc::dladdr(own_binary as *const libc::c_void, &mut info) == 0 || info.dli_fname.is_null() {
            return None;
        }
        Some(std::ffi::CStr::from_ptr(info.dli_fname).to_string_lossy().into_owned())
    }
}
#[cfg(not(unix))]
fn own_binary() -> Option<String> {
    Some(std::env::current_exe().ok()?.to_string_lossy().into_owned())
}

/// OpenSCAD's library search path: the directory of `curr_file`, each OPENSCADPATH entry, the
/// user's libraries folder, the libraries beside this binary.
pub fn library_search_dirs(curr_file: &str) -> Vec<String> {
    let mut dirs = vec![];
    if !curr_file.is_empty() {
        dirs.push(parent_path(&absolute(curr_file)));
    }
    if let Some(env) = getenv("OPENSCADPATH") {
        dirs.extend(env.split(if cfg!(windows) { ';' } else { ':' }).filter(|d| !d.is_empty()).map(String::from));
    }
    dirs.extend(user_library_dir());
    dirs.extend(own_binary().map(|b| join(&parent_path(&absolute(&b)), "libraries")));
    dirs
}

/// The first search directory's `lib_file`. An error if it is one a script may not read.
pub fn find_library_file(curr_file: &str, lib_file: &str) -> Result<Option<String>> {
    for d in library_search_dirs(curr_file) {
        let found = join(&d, lib_file);
        if std::path::Path::new(&found).is_file() {
            let refusal = script_read_refusal(&found);
            if !refusal.is_empty() {
                return Err(Error::Runtime(format!("Refusing to read '{found}': {refusal}")));
            }
            return Ok(Some(found));
        }
    }
    Ok(None)
}

/// Parses a file, with its includes spliced in unless `process_includes` is false. Nothing is
/// shared or cached: see `get_program_from_file`.
pub fn get_ast_from_file(file: &str, include_comments: bool, process_includes: bool) -> Result<NodeList> {
    let abs = absolute(file);
    if !std::path::Path::new(&abs).exists() {
        return Err(Error::Runtime(format!("File {file} not found")));
    }
    let ast = parse_single_file(&abs, include_comments)?;
    if !process_includes {
        return Ok(ast);
    }
    let mut out = vec![];
    let mut visited = HashSet::from([lexically_normal(&abs)]);
    let mut parse = |p: &str| parse_single_file(p, include_comments).map(Arc::new);
    resolve_includes(&ast, &abs, &mut visited, &mut parse, &mut out)?;
    Ok(out)
}

pub struct LibraryFileResult {
    pub ast: NodeList,
    pub resolved_path: String,
}

pub fn get_ast_from_library_file(
    curr_file: &str,
    lib_file: &str,
    include_comments: bool,
    process_includes: bool,
) -> Result<LibraryFileResult> {
    let Some(found) = find_library_file(curr_file, lib_file)? else {
        return Err(not_found("Library file", lib_file, curr_file));
    };
    let ast = get_ast_from_file(&found, include_comments, process_includes)?;
    Ok(LibraryFileResult { ast, resolved_path: found })
}

/// One entry per (path, comments, strict commas), with the file's stamp beside the tree: an
/// edited file replaces its entry.
type CacheKey = (String, bool, bool);
type Stamp = (u64, Option<SystemTime>);
static AST_CACHE: LazyLock<Mutex<HashMap<CacheKey, (Stamp, Arc<NodeList>)>>> = LazyLock::new(Default::default);

fn parse_file_shared(path: &str, include_comments: bool) -> Result<Arc<NodeList>> {
    let stamp = std::fs::metadata(path).map_or((0, None), |m| (m.len(), m.modified().ok()));
    let key = (path.to_string(), include_comments, strict_commas_enabled());
    if let Some((s, ast)) = AST_CACHE.lock().unwrap().get(&key) {
        if *s == stamp {
            return Ok(ast.clone());
        }
    }
    // Parsed outside the lock. Two threads racing on one file each parse it; the last one stays.
    let ast = Arc::new(parse_single_file(path, include_comments)?);
    AST_CACHE.lock().unwrap().insert(key, (stamp, ast.clone()));
    Ok(ast)
}

/// A file's statements with its includes resolved. Each file's nodes are shared with every
/// other program that includes it.
#[derive(Clone, Default)]
pub struct ParsedProgram {
    pub nodes: NodeList,
}

pub fn get_program_from_file(file: &str, include_comments: bool) -> Result<ParsedProgram> {
    let abs = absolute(file);
    let mut out = ParsedProgram::default();
    let mut visited = HashSet::from([lexically_normal(&abs)]);
    let own = parse_file_shared(&abs, include_comments)?;
    let mut parse = |p: &str| parse_file_shared(p, include_comments);
    resolve_includes(&own, &abs, &mut visited, &mut parse, &mut out.nodes)?;
    Ok(out)
}

/// Forgets every cached file. Programs already handed out keep their nodes.
pub fn clear_ast_cache() {
    AST_CACHE.lock().unwrap().clear();
}
pub fn ast_cache_size() -> usize {
    AST_CACHE.lock().unwrap().len()
}
