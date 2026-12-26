//! Path helpers that keep paths as text, with std::filesystem's results where Rust's own
//! `Path` methods tidy more than the C++ did (`./` in an absolute path, for one).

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
    if dir.is_empty() || Path::new(file).is_absolute() {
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
            if dir.is_empty() { path[..1].into() } else { dir.into() }
        }
    }
}

/// As fs::path::lexically_normal, with `/` between the parts.
pub fn lexically_normal(path: &str) -> String {
    if path.is_empty() {
        return String::new();
    }
    let rooted = path.starts_with(is_sep);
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
    let mut out = String::from(if rooted { "/" } else { "" });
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

/// `path` with every symlink resolved as far as it exists, the rest tidied. An empty one is the
/// current directory.
pub fn weakly_canonical(path: &str) -> String {
    let mut at = Path::new(if path.is_empty() { "." } else { path });
    let mut rest = vec![];
    loop {
        if let Ok(mut real) = at.canonicalize() {
            real.extend(rest.iter().rev());
            return lexically_normal(&real.to_string_lossy());
        }
        match (at.parent(), at.file_name()) {
            (Some(up), Some(name)) => {
                rest.push(name);
                at = up;
            }
            _ => return lexically_normal(path),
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
            ("../x", "../x"), ("/a/b/..", "/a/"), ("a//b", "a/b"), ("", ""), ("../../x", "../../x"),
        ] {
            assert_eq!(lexically_normal(a), b, "{a}");
        }
        assert_eq!(parent_path("/a/b"), "/a");
        assert_eq!(parent_path("/a"), "/");
        assert_eq!(parent_path("a"), "");
        let here = std::env::current_dir().unwrap().canonicalize().unwrap().to_string_lossy().into_owned();
        assert_eq!(weakly_canonical("."), here);
        assert_eq!(weakly_canonical(""), here);
        assert_eq!(weakly_canonical("./no-such-dir/x"), here + "/no-such-dir/x");
        assert_eq!(weakly_canonical("no-such-dir/x/"), "no-such-dir/x/");
        assert!(absolute("x").ends_with("/x") && Path::new(&absolute("x")).is_absolute());
    }
}
