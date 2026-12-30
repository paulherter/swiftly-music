#!/usr/bin/env python3
"""Writes the licence texts a Swiftly Music package carries into a folder: the project's own licence, one overview and the
texts of what is in Music, and nothing of the Player's. What is in Music stands in one place, `PARTS` in licences.rs.

music-licences.py <folder>           the files
music-licences.py --one <file>       all of it in one file (the copyright file of the .deb)
"""
import json
import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent


def parts():
    source = (ROOT / "crates/swiftly-music-desktop/src/licences.rs").read_text(encoding="utf-8")
    ids = re.findall(r'"([^"]+)"', re.search(r"const PARTS[^=]*= \[(.*?)\];", source, re.S).group(1))
    data = json.loads((ROOT / "LICENSES/components.json").read_text(encoding="utf-8"))
    known = {c["id"]: c for group in data.values() if isinstance(group, list) for c in group if isinstance(c, dict) and "id" in c}
    missing = [i for i in ids if i not in known]
    if not ids or missing:
        sys.exit(f"music-licences: not in LICENSES/components.json: {missing or 'no parts read'}")
    return [known[i] for i in ids]


def overview(found):
    out = ["# Third-party notices", "", "Swiftly Music is published under the MPL-2.0 (see `LICENSE`). It contains the third-party "
           "components listed here. Each keeps its own license; the license texts lie in this folder.", ""]
    for c in found:
        texts = ", ".join(f"`{t}`" for t in c["texte"]) or c["quelle"]
        out += [f"## {c['name']}", "", f"- Version: {c['version']}", f"- License: {c.get('lizenz', c['spdx'])}",
                f"- Copyright: {c['urheber']}", f"- Source: {c['quelle']}", f"- License text: {texts}"]
        if c.get("notiz"):
            out.append(f"- Note: {c['notiz']}")
        out.append("")
    return "\n".join(out)


def main():
    one = len(sys.argv) == 3 and sys.argv[1] == "--one"
    if not one and len(sys.argv) != 2:
        sys.exit(__doc__)
    found = parts()
    files = {"LICENSE": (ROOT / "LICENSE").read_text(encoding="utf-8"), "THIRD-PARTY-NOTICES.md": overview(found)}
    for name in dict.fromkeys(t for c in found for t in c["texte"]):
        files[name] = (ROOT / "LICENSES" / name).read_text(encoding="utf-8")
    target = pathlib.Path(sys.argv[-1])
    if one:
        target.write_text("\n".join(files.values()), encoding="utf-8")
        return
    target.mkdir(parents=True, exist_ok=True)
    for name, text in files.items():
        (target / name).write_text(text, encoding="utf-8")


main()
