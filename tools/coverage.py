#!/usr/bin/env python3
"""Branch coverage of the crates by their own tests (not of the Python and WebAssembly modules).

    tools/coverage.py [PATH_PART...] [--no-run] [--cargo "ARGS"]

Prints every branch outcome no test takes, for the files whose path contains a PATH_PART (all
files by default), then the total. Exits 1 if a test fails or an outcome is missed. --no-run reports
on the last run again; --cargo replaces the packages to test, as in --cargo "-p openscad_rs_parser".

Not asked for: a condition marked with always(), never() or always_some() (always.rs of the parser),
the else of a `let` that is unreachable!(), a line with cfg!(), and tests inside src/.

Needs LLVM's llvm-profdata and llvm-cov: `rustup component add llvm-tools`, or any LLVM as new as Rust's.
"""
import argparse, bisect, collections, glob, json, os, pathlib, re, shlex, shutil, subprocess, sys

ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
ap.add_argument("parts", nargs="*")
ap.add_argument("--no-run", action="store_true")
ap.add_argument("--cargo", default="--workspace --exclude openscad_rs_evaluator_py --exclude openscad_rs_evaluator_wasm")
args = ap.parse_args()

root = pathlib.Path(__file__).resolve().parent.parent
work = root / "target" / "coverage"
work.mkdir(parents=True, exist_ok=True)
log = work / "test.log"


def llvm(tool):
    sysroot = subprocess.run(["rustc", "--print", "sysroot"], check=True, capture_output=True, text=True).stdout.strip()
    own = glob.glob(f"{sysroot}/lib/rustlib/*/bin/{tool}*") + [f"/opt/homebrew/opt/llvm/bin/{tool}", shutil.which(tool)]
    return next(p for p in own if p and os.path.exists(p))


failed = False
if not args.no_run:
    for old in work.glob("*.profraw"):
        old.unlink()
    # For the crates of the workspace alone. No shell script: dash drops variables with a `-` in the name,
    # as in CARGO_BIN_EXE_openscad-rs-parser.
    wrap = work / "rustc.py"
    wrap.write_text(f"#!{sys.executable}\nimport os, sys\n"
                    "os.execvp(sys.argv[1], [*sys.argv[1:], '-Cinstrument-coverage', '-Zcoverage-options=branch'])\n")
    wrap.chmod(0o755)
    env = dict(os.environ, RUSTC_BOOTSTRAP="1", RUSTC_WORKSPACE_WRAPPER=str(wrap), CARGO_TARGET_DIR=str(work),
               LLVM_PROFILE_FILE=str(work / "%p-%4m.profraw"))
    with open(log, "w") as out:
        failed = subprocess.run(["cargo", "test", "--no-fail-fast", *shlex.split(args.cargo)], cwd=root, env=env,
                                stdout=out, stderr=out).returncode != 0
text = log.read_text(errors="replace")
if failed:
    print("".join(l + "\n" for l in text.split("\n") if re.search(r"FAILED|panicked|^error", l)), "see", log)
if not list(work.glob("*.profraw")):
    sys.exit(1)

prof = work / "all.profdata"
subprocess.run([llvm("llvm-profdata"), "merge", "-sparse", "-o", prof, *work.glob("*.profraw")], check=True)
exes = re.findall(r"Running .*\((.*)\)", text)
exes += [str(p) for p in (work / "debug").iterdir() if p.is_file() and os.access(p, os.X_OK) and p.suffix != ".so"]
objects = [a for e in exes for a in ("-object", str(root / e))]
out = subprocess.run([llvm("llvm-cov"), "export", f"-instr-profile={prof}", *objects[1:]], check=True, capture_output=True).stdout


class Source:
    def __init__(self, path):
        self.text = open(path, encoding="utf-8").read()
        self.lines = self.text.split("\n")
        self.starts = [0]
        for l in self.lines:
            self.starts.append(self.starts[-1] + len(l) + 1)
        tests = re.search(r"^#\[cfg\(test\)\]\n(#.*\n)*mod ", self.text, re.M)
        self.end = tests.start() if tests else len(self.text)
        self.marks = []
        for m in re.finditer(r"\b(always|never|always_some)\(", self.text):
            depth, i = 1, m.end()
            while depth and i < len(self.text):
                depth += {"(": 1, ")": -1}.get(self.text[i], 0)
                i += 1
            self.marks.append((m.start(), i))

    def at(self, line, column):  # a column counts bytes
        return self.starts[line - 1] + len(self.lines[line - 1].encode()[: column - 1].decode(errors="ignore"))

    def is_marked(self, a, b):
        after = self.text[b : b + 600]
        return (a >= self.end
                or any(s <= a and b <= e for s, e in self.marks)
                or re.match(r"\s*=\s*always_some\(", after)
                or re.match(r"\s*=[^;]*?\belse\s*\{\s*unreachable!\(", after)
                or "cfg!(" in self.lines[bisect.bisect_right(self.starts, a) - 1])


total = missed = 0
for f in json.loads(out)["data"][0]["files"]:
    name = os.path.relpath(f["filename"], root)
    if not re.match(r"crates/[^/]*/src/", name) or name.endswith("/always.rs"):
        continue
    if args.parts and not any(p in name for p in args.parts):
        continue
    # One entry per condition: a generic function has a copy per type.
    seen = collections.defaultdict(lambda: [0, 0])
    for r in f["branches"]:
        seen[tuple(r[:4])][0] += r[4]
        seen[tuple(r[:4])][1] += r[5]
    src = Source(f["filename"])
    lines, count = [], 0
    for (l, c, l2, c2), (t, fl) in sorted(seen.items()):
        a, b = src.at(l, c), src.at(l2, c2)
        if src.is_marked(a, b):
            continue
        count += 2
        if not (t and fl):
            what = "reached" if not t and not fl else "false" if t else "true"
            lines.append((1 if t or fl else 2, f"{l}:{c} never {what}: {' '.join(src.text[a:b].split())[:110]}"))
    total += count
    if lines:
        m = sum(n for n, _ in lines)
        missed += m
        print(f"## {name}: {m} of {count} missed", *(x for _, x in lines), sep="\n")
print(f"branches: {total - missed} of {total} = {100 * (total - missed) / max(total, 1):.2f}%")
sys.exit(bool(failed or missed))
