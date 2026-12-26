//! The parser's `script_read_refusal` in import(), surface() and dxf_dim(): a script cannot read a
//! key, a browser profile or a device.

use crate::common::*;
use crate::test_include_cache::alone;
use crate::test_use::Dir;

const HOME_VAR: &str = if cfg!(windows) { "USERPROFILE" } else { "HOME" };

fn error_of(code: &str) -> String {
    try_eval_src(code, EvalOptions::default()).1.map_or_else(|e| e.to_string(), |()| String::new())
}

#[test]
fn ReadPolicy__ImportSurfaceAndDxfDimRefuseAProtectedFile() {
    if !alone() {
        return;
    }
    // A home with a "key" that is also a valid STL file or height map, and an ordinary file.
    let home = Dir::new();
    std::env::set_var(HOME_VAR, home.path());
    for dir in [".ssh", "work"] {
        std::fs::create_dir(format!("{}/{dir}", home.path())).unwrap();
    }
    let stl = "solid t\nfacet normal 0 0 1\nouter loop\nvertex 0 0 0\nvertex 1 0 0\nvertex 0 1 0\nendloop\nendfacet\n\
               endsolid t\n";
    let key_stl = home.write(".ssh/key.stl", stl);
    let key_dat = home.write(".ssh/key.dat", "1 2\n3 4\n");
    let ok_dat = home.write("work/ok.dat", "1 2\n3 4\n");

    assert!(error_of(&format!("import(\"{key_stl}\");")).contains("Refusing to read"));
    assert!(error_of(&format!("x = import(\"{key_stl}\");")).contains("Refusing to read"));
    assert!(error_of(&format!("surface(\"{key_dat}\");")).contains("protected location"));
    assert!(error_of(&format!("x = dxf_dim(file=\"{key_dat}\");")).contains("Refusing to read"));
    assert_eq!(error_of(&format!("surface(\"{ok_dat}\");")), ""); // an ordinary file reads as before
    #[cfg(unix)]
    {
        // A FIFO would hang the read.
        let pipe = format!("{}/work/pipe.dat", home.path());
        assert!(std::process::Command::new("mkfifo").arg(&pipe).status().unwrap().success());
        assert!(error_of(&format!("surface(\"{pipe}\");")).contains("not a regular file"));
    }
}
