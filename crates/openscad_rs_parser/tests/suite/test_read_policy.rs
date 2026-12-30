use crate::common::*;

/// A scratch home holding a private key and an ordinary library, with the
/// home variable pointed at it for the test's duration.
struct ScratchHome {
    dir: TempDir,
    saved: Option<String>,
    _turn: std::sync::MutexGuard<'static, ()>,
}
impl ScratchHome {
    fn new() -> Self {
        let turn = env_lock();
        let dir = TempDir::new();
        dir.write(".ssh/id_rsa.scad", "x = 1;\n");
        dir.write("lib/ok.scad", "y = 2;\n");
        let saved = getenv(HOME_VAR);
        std::env::set_var(HOME_VAR, &dir.0);
        ScratchHome { dir, saved, _turn: turn }
    }
    fn at(&self, rel: &str) -> String {
        self.dir.at(rel)
    }
}
impl Drop for ScratchHome {
    fn drop(&mut self) {
        std::env::set_var(HOME_VAR, self.saved.as_deref().unwrap_or(""));
    }
}

#[test]
fn ReadPolicy__RefusesKeysButNotOrdinaryFiles() {
    let home = ScratchHome::new();
    assert!(script_read_refusal(&home.at(".ssh/id_rsa.scad")).contains("protected location"));
    assert_eq!(script_read_refusal(&home.at("lib/ok.scad")), "");
    assert_eq!(script_read_refusal(&home.at("lib/missing.scad")), ""); // its read reports it
    assert_eq!(script_read_refusal(&home.at("lib")), ""); // its read fails by itself
    // `..` cannot step around it.
    assert_ne!(script_read_refusal(&home.at("lib/../.ssh/id_rsa.scad")), "");
}

#[test]
fn ReadPolicy__IncludeOfAProtectedFileIsAnError() {
    let home = ScratchHome::new();
    let main = home.dir.write("lib/main.scad", &format!("include <{}>\n", home.at(".ssh/id_rsa.scad")));
    match get_ast_from_file(&main, false, true) {
        Err(e @ Error::Runtime(_)) => assert!(e.to_string().contains("Refusing to read"), "{e}"),
        _ => panic!("expected an error"),
    }
}

#[cfg(unix)]
#[test]
fn ReadPolicy__ASymlinkIsJudgedByWhereItLeads() {
    let home = ScratchHome::new();
    std::os::unix::fs::symlink(home.at(".ssh/id_rsa.scad"), home.at("lib/innocent.scad")).unwrap();
    assert_ne!(script_read_refusal(&home.at("lib/innocent.scad")), "");
    assert_ne!(script_read_refusal("/etc/hosts"), "");
    let pipe = home.at("lib/pipe.scad");
    assert!(std::process::Command::new("mkfifo").arg(&pipe).status().unwrap().success());
    assert_eq!(script_read_refusal(&pipe), "it is not a regular file");
}

#[test]
fn ReadPolicy__AHomeThatIsNoneOrEndsInASlash() {
    let home = ScratchHome::new();
    for odd in ["", "no-such-home/"] {
        std::env::set_var(HOME_VAR, odd);
        assert_eq!(script_read_refusal(&home.at("lib/ok.scad")), "");
        #[cfg(unix)] // Windows has no such file
        assert_ne!(script_read_refusal("/etc/hosts"), "");
    }
}

#[cfg(unix)]
#[test]
fn Corners__AProtectedPlaceItself() {
    assert!(script_read_refusal("/etc").contains("protected location"));
    assert_eq!(script_read_refusal("/"), "");
}
