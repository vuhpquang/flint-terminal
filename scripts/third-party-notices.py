#!/usr/bin/env python3
"""Write THIRD-PARTY-NOTICES.txt: the licences of everything that is compiled into Flint or ships with it.

    scripts/third-party-notices.py

Run it after a dependency changes, and commit the result. scripts/bundle.sh puts the file into the app, the Linux and
Windows packages carry it too. It reads the licence files of the crates in ~/.cargo, for every platform Flint is built
for, and stops when a crate has a licence this project hasn't looked at yet.
"""
import collections
import glob
import json
import os
import re
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT = os.path.join(ROOT, "THIRD-PARTY-NOTICES.txt")
TARGETS = ["aarch64-apple-darwin", "x86_64-apple-darwin", "x86_64-unknown-linux-gnu", "x86_64-pc-windows-msvc"]
# All of these allow use in an MIT program; what they ask for is this file. MPL-2.0 covers only its own, unmodified files.
KNOWN = {
    "0BSD", "Apache-2.0", "BSD-2-Clause", "BSD-3-Clause", "BSL-1.0", "CC0-1.0", "CDLA-Permissive-2.0", "ISC", "MIT",
    "MIT-0", "MPL-2.0", "OFL-1.1", "Ubuntu-font-1.0", "Unicode-3.0", "Unlicense", "Zlib", "LLVM-exception",
}
LICENCE_FILE = re.compile(r"(licen[sc]e|copying|notice|copyright|unlicense|ofl|ufl)", re.I)
MIT = open(os.path.join(ROOT, "LICENSE"), encoding="utf-8").read().split("\n\n", 2)[2].strip()


def packages():
    """Every crate that ends up in a build (not build scripts or test tools), for all targets."""
    found = {}
    for target in TARGETS:
        raw = subprocess.run(
            ["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", target],
            cwd=ROOT, stdout=subprocess.PIPE, check=True).stdout
        data = json.loads(raw)
        by_id = {p["id"]: p for p in data["packages"]}
        nodes = {n["id"]: n for n in data["resolve"]["nodes"]}
        root = data["resolve"]["root"]
        stack, seen = [root], set()
        while stack:
            current = stack.pop()
            if current in seen:
                continue
            seen.add(current)
            for dep in nodes[current]["deps"]:
                if any(kind["kind"] is None for kind in dep["dep_kinds"]):
                    stack.append(dep["pkg"])
        found.update({i: by_id[i] for i in seen if i != root})
    return sorted(found.values(), key=lambda p: (p["name"], p["version"]))


def texts(package):
    """The licence texts a crate ships. Where MIT is one of the choices, its MIT file is enough."""
    folder = os.path.dirname(package["manifest_path"])
    names = sorted(n for n in os.listdir(folder) if LICENCE_FILE.match(n) and os.path.isfile(os.path.join(folder, n)))
    expression = package["license"] or ""
    if "AND" not in expression and re.search(r"\bMIT\b", expression):
        mit = [n for n in names if "mit" in n.lower()]
        names = mit or names
    paths = [os.path.join(folder, n) for n in names]
    paths += sorted(glob.glob(os.path.join(folder, "fonts", "*.txt")))
    read = (open(p, encoding="utf-8", errors="replace").read().replace("\r\n", "\n").strip() for p in paths)
    return [text for text in read if text]


def main():
    all_packages = packages()
    for p in all_packages:
        words = set(re.findall(r"[A-Za-z0-9][A-Za-z0-9.\-]*", p["license"] or "none")) - {"OR", "AND", "WITH"}
        if words - KNOWN:
            sys.exit(f"{p['name']} {p['version']}: look at its licence first ({p['license']})")

    users = collections.OrderedDict()
    apache = boost = None
    missing = []
    for p in all_packages:
        found = texts(p)
        if p["license"] == "Apache-2.0" and p["name"] == "alacritty_terminal":
            apache = found[0]
        if p["license"] == "BSL-1.0" and found:
            boost = found[0]
        # epaint_default_fonts ships only the texts of its fonts, not its own.
        if not found or p["name"] == "epaint_default_fonts":
            missing.append(p)
        for text in found:
            users.setdefault(text, []).append(p)
    for p in missing:
        expression = p["license"]
        if re.search(r"\bMIT\b", expression):
            authors = ", ".join(re.sub(r"\s*<[^>]*>", "", a) for a in p["authors"]) or f"the {p['name']} contributors"
            text = f"MIT License\n\nCopyright (c) {authors}\n\n{MIT}"
        elif expression == "Apache-2.0":
            text = apache
        elif expression == "BSL-1.0":
            text = boost
        elif expression == "CC0-1.0":
            text = "CC0 1.0 Universal: dedicated to the public domain. https://creativecommons.org/publicdomain/zero/1.0/"
        else:
            text = None
        if not text:
            sys.exit(f"{p['name']} {p['version']} ships no licence file and has no fallback ({expression})")
        users.setdefault(text, []).append(p)

    if not any("SIL OPEN FONT LICENSE Version 1.1" in t for t in users):
        sys.exit("the Open Font License text is gone from the crates: the bundled font needs it")
    line = "=" * 100
    out = [
        "Third-party notices for Flint",
        "",
        "Flint is under the MIT license (LICENSE). It contains the work of others, listed here with their licences.",
        "Written by scripts/third-party-notices.py; don't edit by hand.",
        "",
        line,
        "Font: JetBrains Mono, patched by Nerd Fonts 3.3.0 (JetBrainsMonoNerdFontMono-Regular.ttf), and JetBrains Mono 2.304 as",
        "released (JetBrainsMono-Bold.ttf, JetBrainsMono-Italic.ttf, JetBrainsMono-BoldItalic.ttf)",
        "",
        "Copyright 2020 The JetBrains Mono Project Authors (https://github.com/JetBrains/JetBrainsMono)",
        "SIL Open Font License 1.1, the text is further down. JetBrains Mono is a trademark of JetBrains s.r.o.",
        "",
        "Glyphs added by Nerd Fonts (https://github.com/ryanoasis/nerd-fonts, patcher under MIT), changed in size to fit one cell:",
        "  Codicons (Microsoft)          CC BY 4.0    https://github.com/microsoft/vscode-codicons",
        "  Font Awesome Free (Fonticons) CC BY 4.0    https://fontawesome.com",
        "  Material Design Icons         Apache 2.0   https://github.com/Templarian/MaterialDesign",
        "  Weather Icons, Pomicons       SIL OFL 1.1  https://github.com/erikflowers/weather-icons, https://github.com/gabrielelana/pomicons",
        "  Devicons, Font Awesome Extension, IEC Power Symbols, Octicons, Powerline Extra Symbols, Seti-UI   MIT",
        "  Font Logos                    Unlicense    https://github.com/lukas-w/font-logos",
        "  Powerline Symbols             free licence https://github.com/powerline/powerline",
        "CC BY 4.0: https://creativecommons.org/licenses/by/4.0/",
        "",
        line,
        "Crates",
        "",
    ]
    for p in all_packages:
        out.append(f"  {p['name']} {p['version']}  {p['license']}  {p['repository'] or ''}".rstrip())
    for text, crates in users.items():
        names = ", ".join(sorted({f"{p['name']} {p['version']}" for p in crates}))
        out += ["", line, f"Used by: {names}", "", text]
    with open(OUT, "w", encoding="utf-8") as f:
        f.write("\n".join(out) + "\n")
    print(f"{os.path.basename(OUT)}: {len(all_packages)} crates, {len(users)} licence texts")


if __name__ == "__main__":
    main()
