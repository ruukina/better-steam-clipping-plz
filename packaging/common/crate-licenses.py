#!/usr/bin/env python3
"""Prints the licenses of the Rust libraries that become part of the executable.

Usage: crate-licenses.py <target platform>
"""

import json
import pathlib
import subprocess
import sys

NAMES = ("LICENSE", "LICENCE", "COPYING", "NOTICE", "COPYRIGHT", "OFL", "UFL")

metadata = json.loads(
    subprocess.check_output(
        ["cargo", "metadata", "--locked", "--format-version=1"]
        + ["--filter-platform", sys.argv[1]]
    )
)
packages = {package["id"]: package for package in metadata["packages"]}
nodes = {node["id"]: node for node in metadata["resolve"]["nodes"]}

# Follows only what becomes part of the executable, not what is only used to build it.
root = metadata["resolve"]["root"]
used, waiting = set(), [root]
while waiting:
    package = waiting.pop()
    if package in used:
        continue
    used.add(package)
    for dependency in nodes[package]["deps"]:
        if any(kind["kind"] is None for kind in dependency["dep_kinds"]):
            waiting.append(dependency["pkg"])
used.remove(root)

texts = {}
for package in sorted((packages[id] for id in used), key=lambda p: p["name"]):
    title = f"{package['name']} {package['version']} ({package['license']})"
    folder = pathlib.Path(package["manifest_path"]).parent
    # The licenses of fonts are in their own folder.
    files = sorted(
        file
        for file in [*folder.glob("*"), *folder.glob("fonts/*.txt")]
        if file.is_file() and file.name.upper().startswith(NAMES)
    )
    text = "\n\n".join(file.read_text(errors="replace").strip() for file in files)
    missing = f"The package has no license file. See {package['repository']}"
    texts.setdefault(text or missing, []).append(title)

for text, titles in texts.items():
    print("=" * 80, *titles, "-" * 80, text, "", sep="\n")
