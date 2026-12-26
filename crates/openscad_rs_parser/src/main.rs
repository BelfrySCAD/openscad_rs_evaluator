//! openscad-rs-parser: dumps a file's AST as JSON or YAML, or its source reformatted.

use openscad_rs_parser::serialization::{ast_to_json_string, ast_to_yaml_string};
use openscad_rs_parser::*;
use std::io::{Read, Write};
use std::process::ExitCode;

const USAGE: &str = "usage: openscad-rs-parser [-j|-y|-r] [-c|-C] [-i] [--indent N] [FILE]

Parse an OpenSCAD file and dump its AST as JSON (default), YAML, or
reformatted OpenSCAD source. Omit FILE or pass '-' to read from stdin.

  -j, --json          Output AST as JSON (default).
  -y, --yaml          Output AST as YAML.
  -r, --format        Output reformatted OpenSCAD source (comments preserved).
  -c, --no-comments   Exclude comments from the output.
  -C, --with-comments Include comments in the output.
  -i, --no-includes   Do not expand include <...> statements.
      --indent N      Indentation width in spaces (default: 4).
";

/// Remembers the flag used; a different one of the same group is an error.
fn exclusive(seen: &mut Option<&'static str>, flag: &'static str) -> Result<(), String> {
    match seen.replace(flag) {
        Some(first) if first != flag => Err(format!("error: argument {flag}: not allowed with argument {first}")),
        _ => Ok(()),
    }
}

/// Err: (exit code, message)
fn run() -> Result<String, (u8, String)> {
    let usage = |m: String| (2, m);
    let (mut output, mut comments, mut file) = (None, None, None);
    let (mut no_includes, mut indent) = (false, 4);
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-j" | "--json" => exclusive(&mut output, "-j/--json").map_err(usage)?,
            "-y" | "--yaml" => exclusive(&mut output, "-y/--yaml").map_err(usage)?,
            "-r" | "--format" => exclusive(&mut output, "-r/--format").map_err(usage)?,
            "-c" | "--no-comments" => exclusive(&mut comments, "-c/--no-comments").map_err(usage)?,
            "-C" | "--with-comments" => exclusive(&mut comments, "-C/--with-comments").map_err(usage)?,
            "-i" | "--no-includes" => no_includes = true,
            "--indent" => {
                let v = args.next().ok_or_else(|| usage("--indent requires a value".into()))?;
                indent = v.parse::<u16>().map_err(|_| usage(format!("--indent: not a number: '{v}'")))?;
            }
            "-h" | "--help" => {
                eprint!("{USAGE}");
                return Ok(String::new());
            }
            _ if file.is_none() => file = Some(arg),
            _ => return Err(usage(format!("unexpected argument '{arg}'"))),
        }
    }
    let format = output == Some("-r/--format");
    let include_comments = comments.map_or(format, |c| c == "-C/--with-comments");
    let ast = match file.as_deref() {
        None | Some("-") => {
            let mut code = vec![];
            std::io::stdin().read_to_end(&mut code).map_err(|e| (1, e.to_string()))?;
            get_ast_from_string(code, include_comments, "<string>")
        }
        Some(f) => get_ast_from_file(f, include_comments, !no_includes),
    }
    .map_err(|e| (1, e.to_string()))?;
    Ok(match output {
        Some("-r/--format") => to_openscad(&ast, indent.into()) + "\n",
        Some("-y/--yaml") => ast_to_yaml_string(&ast, true),
        _ => ast_to_json_string(&ast, true, indent.into()) + "\n",
    })
}

fn main() -> ExitCode {
    match run() {
        Ok(text) => {
            let _ = std::io::stdout().write_all(text.as_bytes()); // a closed pipe is no error
            ExitCode::SUCCESS
        }
        Err((code, msg)) => {
            eprintln!("openscad-rs-parser: {msg}");
            code.into()
        }
    }
}
