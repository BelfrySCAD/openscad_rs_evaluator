use crate::utf8_path::*;

/// Lower-cased where the file system ignores case, so /ETC/passwd matches too.
fn comparable(p: &str) -> String {
    let mut s = p.to_string();
    if cfg!(windows) {
        s = s.replace('\\', "/");
    }
    if cfg!(any(windows, target_os = "macos")) {
        s.make_ascii_lowercase();
    }
    while s.len() > 1 && s.ends_with('/') {
        s.pop();
    }
    s
}

/// The places a script has no business reading: system configuration and devices, credentials
/// and keys, browser profiles, and BelfrySCAD's own settings and logs. Real paths, so /etc
/// becomes /private/etc on macOS, as a file under it resolves.
fn protected_places() -> Vec<String> {
    let mut places: Vec<String> = vec![];
    let mut under = |root: Option<String>, dirs: &[&str]| {
        if let Some(root) = root.filter(|r| !r.is_empty()) {
            places.extend(dirs.iter().map(|d| join(&root, d)));
        }
    };
    let home = getenv(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
    if cfg!(windows) {
        under(Some(getenv("SystemRoot").unwrap_or("C:\\Windows".into())), &["System32/config"]);
        under(
            getenv("LOCALAPPDATA"),
            &["Google/Chrome/User Data", "Microsoft/Edge/User Data", "BraveSoftware", "BelfrySCAD/logs"],
        );
        under(getenv("APPDATA"), &["Mozilla", "Microsoft/Credentials", "Microsoft/Protect", "gcloud"]);
    } else {
        under(
            Some("/".into()),
            &["etc", "proc", "sys", "dev", "boot", "root", "var/db", "var/root", "Library/Keychains",
              "System/Library/Keychains"],
        );
    }
    under(
        home.clone(),
        &[
            // Keys and credentials.
            ".ssh", ".gnupg", ".aws", ".netrc", ".kube", ".docker", ".config/gcloud",
            // Tools and model stores.
            ".homebrew", ".npm", ".platformio", ".ollama", ".lmstudio", ".hermes",
            // macOS: keychains, browser profiles, BelfrySCAD's settings and logs.
            "Library/Keychains", "Library/Cookies", "Library/Safari",
            "Library/Application Support/Google/Chrome", "Library/Application Support/Firefox",
            "Library/Application Support/BraveSoftware", "Library/Application Support/Microsoft Edge",
            "Library/Preferences/com.belfryscad.BelfrySCAD.plist", "Library/Application Support/BelfrySCAD/logs",
            // Linux: browser profiles, BelfrySCAD's settings and logs.
            ".mozilla", ".config/google-chrome", ".config/chromium", ".config/BraveSoftware",
            ".config/microsoft-edge", ".config/BelfrySCAD", ".local/share/BelfrySCAD/logs",
        ],
    );
    let real = |p: &String| comparable(&weakly_canonical(p));
    // /root as someone's own home: only the private corners above are off limits.
    let own_home = home.filter(|h| !h.is_empty()).map(|h| real(&h));
    places.iter().map(real).filter(|p| Some(p) != own_home.as_ref()).collect()
}

/// Why a script may not read `path`, or "" if it may. Decided on the real path, so a symlink or
/// `..` cannot step around it. A path that does not exist is allowed: its read reports that.
pub fn script_read_refusal(path: &str) -> String {
    let Ok(real) = std::fs::canonicalize(path) else { return String::new() };
    // A device, FIFO or socket can hang the read or stream forever.
    if !real.is_file() && !real.is_dir() {
        return "it is not a regular file".into();
    }
    let file = comparable(&real.to_string_lossy());
    for place in protected_places() {
        if file.strip_prefix(&place).is_some_and(|rest| rest.is_empty() || rest.starts_with('/')) {
            return format!("it is in a protected location ({place})");
        }
    }
    String::new()
}
