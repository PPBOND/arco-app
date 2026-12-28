"""Turns a Makepad checkout into the one Arco's Android package is built from.

    python3 android/prepare.py <makepad checkout> [<cargo vendor directory>]

The checkout has to be at the pinned revision, without other changes. The packager is built from
it afterwards. The second argument also updates the vendored platform and widget crates, which is
what the app itself compiles: the Java and the Rust half of the activity only fit together.
"""

import hashlib
import json
import shutil
import subprocess
import sys
from pathlib import Path

REVISION = "1aa19396cc42763865deecbe8b5de2b5ddabc67a"
HERE = Path(__file__).resolve().parent
JAVA = "tools/cargo_makepad/src/android/java/dev/makepad/android"
CRATES = {"platform": "makepad-platform", "widgets": "makepad-widgets"}


def git(checkout, *args):
    done = subprocess.run(["git", "-C", str(checkout), *args], capture_output=True, text=True)
    if done.returncode:
        sys.exit(f"git {' '.join(args)}: {done.stderr.strip()}")
    return done.stdout


def with_lf(path):
    """Makepad's .gitattributes gives Windows checkouts CRLF, which the patches do not match."""
    data = path.read_bytes()
    if b"\r\n" in data:
        path.write_bytes(data.replace(b"\r\n", b"\n"))


def patch(checkout, name, *options):
    file = HERE / name
    for line in file.read_text(encoding="utf8").splitlines():
        if line.startswith("--- a/"):
            with_lf(checkout / line[6:])
    git(checkout, "apply", *options, str(file))
    print("applied", name)


def update_vendor(checkout, vendor):
    for folder, crate in CRATES.items():
        target = vendor / crate
        changed = 0
        for file in sorted(target.rglob("*")):
            source = checkout / folder / file.relative_to(target)
            # Cargo rewrote the manifest for the vendor directory; everything else is upstream's.
            if not file.is_file() or file.name in ("Cargo.toml", ".cargo-checksum.json") or not source.is_file():
                continue
            data = source.read_bytes()
            if file.suffix in (".rs", ".toml", ".js"):
                data = data.replace(b"\r\n", b"\n")
            if data != file.read_bytes():
                file.write_bytes(data)
                changed += 1
        sums = {
            file.relative_to(target).as_posix(): hashlib.sha256(file.read_bytes()).hexdigest()
            for file in sorted(target.rglob("*"))
            if file.is_file() and file.name != ".cargo-checksum.json"
        }
        (target / ".cargo-checksum.json").write_text(json.dumps({"files": sums, "package": None}))
        print(f"{crate}: {changed} files updated")


def main():
    if len(sys.argv) not in (2, 3):
        sys.exit(__doc__)
    checkout = Path(sys.argv[1]).resolve()
    if git(checkout, "rev-parse", "HEAD").strip() != REVISION:
        sys.exit(f"{checkout} is not at {REVISION}")
    if git(checkout, "status", "--porcelain", "--untracked-files=no").strip():
        sys.exit(f"{checkout} has changes; start from a clean checkout")
    # The first patch has no context lines, so that it survives small moves upstream.
    patch(checkout, "cargo-makepad.patch", "--unidiff-zero")
    patch(checkout, "makepad.patch")
    # ImeEditor.java takes its place.
    (checkout / JAVA / "MakepadInputConnection.java").unlink()
    for source in sorted((HERE / "java/dev/makepad/android").glob("*.java")):
        shutil.copyfile(source, checkout / JAVA / source.name)
        print("added", source.name)
    if len(sys.argv) == 3:
        update_vendor(checkout, Path(sys.argv[2]).resolve())


if __name__ == "__main__":
    main()
