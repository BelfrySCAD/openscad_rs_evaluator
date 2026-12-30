//! Path helpers that keep paths as text, with std::filesystem's results where Rust's own
//! `Path` methods tidy more than the C++ did (`./` in an absolute path, for one).

use std::io::ErrorKind;
use std::path::Path;

/// `path` against the current directory, as fs::absolute: nothing is tidied.
pub fn absolute(path: &str) -> String {
    if Path::new(path).is_absolute() {
        return path.into();
    }
    match std::env::current_dir() {
        Ok(cwd) => join(&cwd.to_string_lossy(), path),
        Err(_) => path.into(),
    }
}

pub fn join(dir: &str, file: &str) -> String {
    if dir.is_empty() || Path::new(file).has_root() {
        return file.into();
    }
    let sep = if dir.ends_with(is_sep) { "" } else { "/" };
    format!("{dir}{sep}{file}")
}

fn is_sep(c: char) -> bool {
    std::path::is_separator(c)
}

pub fn parent_path(path: &str) -> String {
    match path.rfind(is_sep) {
        None => String::new(),
        Some(i) => {
            let dir = path[..i].trim_end_matches(is_sep);
            // The root itself, or that of a drive: `C:` alone is the current directory there.
            if dir.len() == drive(path) { path[..dir.len() + 1].into() } else { dir.into() }
        }
    }
}

/// The length of the `C:` that `path` begins with, on Windows.
fn drive(path: &str) -> usize {
    let b = path.as_bytes();
    if cfg!(windows) && b.len() > 1 && b[0].is_ascii_alphabetic() && b[1] == b':' { 2 } else { 0 }
}

/// As fs::path::lexically_normal, with `/` between the parts.
pub fn lexically_normal(path: &str) -> String {
    if path.is_empty() {
        return String::new();
    }
    let (drive, path) = path.split_at(drive(path));
    let rooted = path.starts_with(is_sep);
    // `//server/share`: Windows needs both.
    let shared = cfg!(windows) && drive.is_empty() && rooted && path[1..].starts_with(is_sep);
    let mut parts: Vec<&str> = vec![];
    let mut dir = false; // the result names a directory: it ends in `/`
    for part in path.split(is_sep) {
        dir = matches!(part, "" | "." | "..");
        match part {
            "" | "." => {}
            ".." => match parts.last() {
                Some(&"..") => parts.push(".."),
                Some(_) => {
                    parts.pop();
                }
                None if rooted => {}
                None => parts.push(".."),
            },
            _ => parts.push(part),
        }
    }
    let mut out = format!("{drive}{}", if cfg!(windows) && shared { "//" } else if rooted { "/" } else { "" });
    out += &parts.join("/");
    if out.is_empty() {
        return ".".into();
    }
    if dir && !parts.is_empty() && parts.last() != Some(&"..") {
        out.push('/');
    }
    out
}

/// The variable that names the user's home.
pub const HOME_VAR: &str = if cfg!(windows) { "USERPROFILE" } else { "HOME" };

pub fn getenv(name: &str) -> Option<String> {
    std::env::var_os(name).map(|v| v.to_string_lossy().into_owned())
}

/// As fs::canonical. Windows gives Rust the long form, `\\?\C:\x`; the C++ sees `C:\x`.
pub fn canonical(path: &Path) -> std::io::Result<String> {
    let real = path.canonicalize()?.to_string_lossy().into_owned();
    if !cfg!(windows) {
        return Ok(real);
    }
    Ok(match (real.strip_prefix(r"\\?\UNC\"), real.strip_prefix(r"\\?\")) {
        (Some(share), _) => format!(r"\\{share}"),
        (None, Some(plain)) => plain.into(),
        _ => real,
    })
}

/// `path` with every symlink resolved as far as it exists, the rest tidied; unchanged when the system
/// refuses it. An empty one is the current directory.
pub fn weakly_canonical(path: &str) -> String {
    try_weakly_canonical(path).unwrap_or_else(|_| path.into())
}
/// As fs::weakly_canonical: an error when the system refuses `path`, such as one that is too long.
pub fn try_weakly_canonical(path: &str) -> std::io::Result<String> {
    let mut at = Path::new(if path.is_empty() { "." } else { path });
    let mut rest = vec![];
    loop {
        match canonical(at) {
            Ok(real) => {
                let mut real = std::path::PathBuf::from(real);
                real.extend(rest.iter().rev());
                return Ok(lexically_normal(&real.to_string_lossy()));
            }
            Err(e) if !matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => return Err(e),
            Err(_) => {}
        }
        match (at.parent(), at.file_name()) {
            (Some(up), Some(name)) => {
                rest.push(name);
                at = up;
            }
            _ => return Ok(lexically_normal(path)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn normal_paths() {
        for (a, b) in [
            ("/a/./b/../c", "/a/c"), ("/..", "/"), ("a/..", "."), ("a/b/", "a/b/"), ("/a/b/.", "/a/b/"),
            ("../x", "../x"), ("/a/b/..", "/a/"), ("a//b", "a/b"), ("", ""), ("../../x", "../../x"), ("a/../..", ".."),
        ] {
            assert_eq!(lexically_normal(a), b, "{a}");
        }
        assert_eq!(parent_path("/a/b"), "/a");
        assert_eq!(parent_path("/a"), "/");
        assert_eq!(parent_path("a"), "");
        #[cfg(windows)]
        {
            for (a, b) in [
                (r"C:\a\.\b\..\c", "C:/a/c"), (r"C:\..", "C:/"), ("C:/", "C:/"), (r"\\pc\share\x", "//pc/share/x"),
            ] {
                assert_eq!(lexically_normal(a), b, "{a}");
            }
            assert_eq!(parent_path(r"C:\a"), r"C:\");
            assert_eq!(parent_path("C:/a/b"), "C:/a");
        }
        let here = std::env::current_dir().unwrap().canonicalize().unwrap().to_string_lossy().into_owned();
        #[cfg(windows)]
        let here = here.strip_prefix(r"\\?\").unwrap().replace('\\', "/");
        assert_eq!(weakly_canonical("."), here);
        assert_eq!(weakly_canonical(""), here);
        assert_eq!(weakly_canonical("./no-such-dir/x"), here + "/no-such-dir/x");
        assert_eq!(weakly_canonical("no-such-dir/x/"), "no-such-dir/x/");
        assert!(absolute("x").ends_with("/x") && Path::new(&absolute("x")).is_absolute());
    }
}
