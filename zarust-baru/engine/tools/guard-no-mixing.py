#!/usr/bin/env python3
"""Anti-mixing guard for the ZaRust Baru engine source.

Fails hard (exit 1) if any string from another project, or from an
invented download screen, appears in OUR source: everything under
engine/ (Cargo.toml, src/, tools/, READMEs) plus the ADDED lines
of patches/*.patch. Deleted and context lines of a patch are
upstream text the patch removes or anchors on -- patch 0001 exists
precisely to delete a third-party-adapted stack, so its deleted
lines necessarily carry that stack's headers; what we ADD must
never carry it. File names under engine/ are checked too.

The banned literals are assembled from fragments below so this
guard's own source stays clean under its own scan.

Usage: guard-no-mixing.py [engine-dir]   (default: parent of tools/)
"""

import os
import re
import sys

# Project names / invented-UI markers that must never appear in
# our source. Name patterns are case-insensitive; the download
# screen marker is case-sensitive (ordinary prose about a download
# in progress is fine, the invented screen's label is not).
BANNED = [
    ("other project name", re.compile("Re" + "born", re.IGNORECASE)),
    ("other project name", re.compile("Dia" + "mond", re.IGNORECASE)),
    ("third-party touch project", re.compile("Star" + "ling", re.IGNORECASE)),
    ("previous project identity", re.compile("ZaRust" + "-nightly", re.IGNORECASE)),
    ("invented download screen", re.compile("DOWN" + "LOADING ")),
    ("invented progress file", re.compile("pro" + "gress" + r"\.txt", re.IGNORECASE)),
]

SKIP_DIRS = {"target", ".git", "__pycache__", "upstream"}


def check_text(label, text, hits):
    for lineno, line in enumerate(text.splitlines(), 1):
        for what, pattern in BANNED:
            if pattern.search(line):
                hits.append(f"{label}:{lineno}: {what}: {line.strip()[:120]}")


def main():
    engine_dir = sys.argv[1] if len(sys.argv) > 1 else os.path.join(
        os.path.dirname(os.path.abspath(__file__)), "..")
    engine_dir = os.path.normpath(engine_dir)
    hits = []
    scanned = 0
    for root, dirs, files in os.walk(engine_dir):
        dirs[:] = [d for d in dirs if d not in SKIP_DIRS]
        for name in sorted(files):
            path = os.path.join(root, name)
            rel = os.path.relpath(path, engine_dir)
            for what, pattern in BANNED:
                if pattern.search(rel):
                    hits.append(f"{rel}: {what} in file name")
            try:
                with open(path, encoding="utf-8") as f:
                    text = f.read()
            except (UnicodeDecodeError, OSError):
                continue  # binary or unreadable: not our source text
            scanned += 1
            if rel.startswith("patches" + os.sep) and name.endswith(".patch"):
                added = "\n".join(
                    line[1:] for line in text.splitlines()
                    if line.startswith("+") and not line.startswith("+++"))
                check_text(rel + " (added lines)", added, hits)
            else:
                check_text(rel, text, hits)
    if hits:
        print("guard-no-mixing: FAILED, mixed-in strings in engine source:",
              file=sys.stderr)
        for hit in hits:
            print("  " + hit, file=sys.stderr)
        return 1
    print(f"guard-no-mixing: clean ({scanned} files scanned under {engine_dir})")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
