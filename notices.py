#!/usr/bin/env python3
"""Write the third-party notices for one Arco Mobile build target.

The file lists every package the app links for the target, from `cargo metadata`, with its
version, license expression and the license files the package ships, and every font Makepad
bundles, with the copyright and license its own name table states. The Android and iOS packages
both carry it next to Arco's LICENSE, the mobile NOTICE and the license texts in LICENSES/.

Usage: notices.py <rust-target> <output-file>
"""

import hashlib
import json
from pathlib import Path
import re
import struct
import subprocess
import sys


WORKSPACE = Path(__file__).resolve().parent
APP = "arco-mobile"
# Arco's own crates; the repository LICENSE and the mobile NOTICE cover them.
OWN = {"arco-mobile", "arco-mobile-core", "arco-proto", "arco-relay-client", "arco-relay-channel"}
LICENSE_FILE = re.compile(r"^(licen[cs]e|copying|notice|copyright)([-._].*)?$", re.IGNORECASE)
FONT = re.compile(r"\.(ttf|otf)$", re.IGNORECASE)
# Fonts whose name table does not name their license, with what their publishers state.
STATED_ELSEWHERE = {
    "fa-solid-900.ttf": (
        "SIL Open Font License 1.1 (LICENSES/OFL-1.1.txt). The Font Awesome Free license applies\n"
        "  the OFL to its font files: https://fontawesome.com/license/free"
    ),
    "LiberationMono-Regular.ttf": (
        "Liberation fonts before 2.00 are licensed under the GNU General Public License v2\n"
        "  (LICENSES/GPL-2.0.txt) with these exceptions from Red Hat's Liberation font license\n"
        "  (https://fedoraproject.org/wiki/Licensing:LiberationFontLicense):\n"
        "  (a) As a special exception, if you create a document which uses this font, and embed\n"
        "  this font or unaltered portions of this font into the document, this font does not by\n"
        "  itself cause the resulting document to be covered by the GNU General Public License.\n"
        "  This exception does not however invalidate any other reasons why the document might be\n"
        "  covered by the GNU General Public License. If you modify this font, you may extend this\n"
        "  exception to your version of the font, but you are not obligated to do so. If you do\n"
        "  not wish to do so, delete this exception statement from your version.\n"
        "  (b) As a further exception, any distribution of the object code of the Software in a\n"
        "  physical product must provide you the right to access and modify the source code for\n"
        "  the Software and to reinstall that modified version of the Software in object code form\n"
        "  on the same physical product on which you received it.\n"
        "  Its source is published at https://github.com/liberationfonts/liberation-1.7-fonts."
    ),
}


def linked_packages(target):
    metadata = json.loads(subprocess.run(
        ["cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", target],
        cwd=WORKSPACE, check=True, text=True, stdout=subprocess.PIPE,
    ).stdout)
    packages = {entry["id"]: entry for entry in metadata["packages"]}
    nodes = {node["id"]: node for node in metadata["resolve"]["nodes"]}
    root = next(entry["id"] for entry in metadata["packages"] if entry["name"] == APP)
    pending, seen = [root], set()
    while pending:
        package_id = pending.pop()
        if package_id in seen:
            continue
        seen.add(package_id)
        # Normal dependencies only: build scripts and proc macros do not ship in the app.
        pending.extend(
            dep["pkg"] for dep in nodes[package_id]["deps"]
            if any(kind["kind"] is None for kind in dep["dep_kinds"])
        )
    linked = [packages[package_id] for package_id in seen]
    return sorted(linked, key=lambda entry: (entry["name"], entry["version"]))


def font_names(path):
    """Copyright (name ID 0), version (5), license (13) and license URL (14) from a font's name
    table."""
    data = path.read_bytes()
    (count,) = struct.unpack(">H", data[4:6])
    for index in range(count):
        tag, _, offset, _ = struct.unpack(">4sIII", data[12 + 16 * index:28 + 16 * index])
        if tag == b"name":
            break
    else:
        return {}
    _, records, strings = struct.unpack(">HHH", data[offset:offset + 6])
    names = {}
    for index in range(records):
        start = offset + 6 + 12 * index
        platform, _, _, name_id, length, text = struct.unpack(">HHHHHH", data[start:start + 12])
        if name_id not in (0, 5, 13, 14) or name_id in names:
            continue
        raw = data[offset + strings + text:offset + strings + text + length]
        # Windows and Unicode platform strings are UTF-16BE; Macintosh ones are single-byte.
        value = raw.decode("utf-16-be" if platform in (0, 3) else "latin-1", "replace")
        names[name_id] = " ".join(value.split())
    return names


def license_files(package, directory):
    """The package's own license files, or for a crate inside a Git checkout without any, those
    at the root of that checkout (Makepad keeps one LICENSE for all its crates)."""
    def found(folder):
        return sorted(entry for entry in folder.iterdir()
                      if entry.is_file() and LICENSE_FILE.match(entry.name))
    files = found(directory)
    if files or not (package.get("source") or "").startswith("git+"):
        return files, directory
    folder = directory
    while folder.parent != folder and not (folder / ".git").exists() \
            and not (folder / ".cargo-ok").exists():
        folder = folder.parent
        files = found(folder)
        if files:
            return files, folder
    return [], directory


def main():
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    target, output = sys.argv[1], Path(sys.argv[2])
    lines = [
        f"Third-party notices for Arco Mobile on {target}",
        "",
        "Arco's own code is under the MIT License (LICENSE). Material adapted from Moly Kit is",
        "listed in NOTICE. The license texts named below are in LICENSES/ when a package does not",
        "ship its own copy.",
        "",
    ]
    texts = {}
    fonts = []
    for package in linked_packages(target):
        if package["name"] in OWN:
            continue
        directory = Path(package["manifest_path"]).parent
        source = package.get("repository") or package.get("homepage") or package.get("source") or ""
        lines += ["=" * 78, f"{package['name']} {package['version']}",
                  f"License: {package.get('license') or package.get('license_file') or 'not stated'}"]
        if source:
            lines.append(f"Source: {source}")
        if package.get("authors"):
            lines.append(f"Authors: {', '.join(package['authors'])}")
        files, origin = license_files(package, directory)
        if not files:
            lines.append("The package ships no license file. Its authors above hold the copyright;"
                         " the named license texts are in LICENSES/ (MIT.txt, Apache-2.0.txt).")
        elif origin != directory:
            lines.append(f"License files from the root of its repository checkout ({origin.name}).")
        for entry in files:
            text = entry.read_text(encoding="utf-8", errors="replace").strip()
            digest = hashlib.sha256(text.encode()).hexdigest()
            if digest in texts:
                lines += ["", f"{entry.name}: same text as {texts[digest]}."]
                continue
            texts[digest] = f"{package['name']} {package['version']} {entry.name}"
            lines += ["", f"--- {entry.name} ---", text]
        resources = directory / "resources"
        if resources.is_dir():
            fonts += [(package, path) for path in sorted(resources.rglob("*")) if FONT.search(path.name)]
        lines.append("")
    lines += ["=" * 78, "Fonts bundled by Makepad", "",
              "Makepad's crates are MIT OR Apache-2.0; the fonts in their resources keep their own",
              "licenses, stated in each font or by its publisher. The SIL Open Font License 1.1 is in",
              "LICENSES/OFL-1.1.txt and the GNU General Public License v2 in LICENSES/GPL-2.0.txt.",
              ""]
    for package, path in fonts:
        if path.name.startswith("LXGWWenKai"):
            weight = "SemiBold" if "Bold" in path.name else "Regular"
            path = WORKSPACE / "fonts" / f"ArcoSansSC-{weight}.ttf"
        names = font_names(path)
        source = "Noto Sans SC 2.04" if path.name.startswith("ArcoSansSC") else f"{package['name']} {package['version']}"
        lines += [f"{path.name} (from {source})",
                  f"  Version: {names.get(5, 'not stated in the font')}",
                  f"  Copyright: {names.get(0, 'not stated in the font')}",
                  f"  License: {names.get(13, 'not stated in the font')}"]
        if 14 in names:
            lines.append(f"  License URL: {names[14]}")
        if path.name in STATED_ELSEWHERE:
            lines.append(f"  Stated by its publisher: {STATED_ELSEWHERE[path.name]}")
        lines.append("")
    output.parent.mkdir(parents=True, exist_ok=True)
    output.write_text("\n".join(lines), encoding="utf-8")
    print(f"{output}: {len(texts)} license texts, {len(fonts)} fonts")


if __name__ == "__main__":
    main()
