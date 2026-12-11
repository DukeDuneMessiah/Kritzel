#!/usr/bin/env python3
"""Sort sample files for the foreign-format importers into import-samples/<format>/.

Files dropped into import-samples/_inbox/ (any folder depth) are classified by content and extension and moved into
the matching format folder, keeping their relative path below the inbox (so Goodnotes folder trees and paired native/PDF
exports stay comparable). Anything unknown stays in the inbox and is listed.

A first-level inbox folder named like a format folder is a hint that wins over detection, e.g. everything in
_inbox/xournal/ goes to xournal/. PDFs cannot be told apart from Goodnotes PDF exports by content (Goodnotes writes only
the iOS version as producer), so put Goodnotes PDF exports into _inbox/goodnotes/: PDFs there go to goodnotes/pdf-export/,
.goodnotes files to goodnotes/native/.

Without --apply this only prints what it would do. With --manifest it also writes import-samples/manifest.json
(path, format, bytes, SHA-256 of every sample) for tracking which files the importers handle.

Usage: python -I tools/sort_import_samples.py [--apply] [--manifest] [--root import-samples]
"""

from __future__ import annotations

import argparse
import hashlib
import json
import shutil
import sys
import zipfile
from pathlib import Path

FORMATS = [
    "goodnotes", "pdf", "xournal", "excalidraw", "inkml", "onenote", "saber", "rnote", "supernote", "notability",
    "remarkable", "openboard", "tldraw", "svg",
]

EXTENSIONS = {
    ".goodnotes": "goodnotes/native",
    ".pdf": "pdf",
    ".xopp": "xournal",
    ".xoj": "xournal",
    ".excalidraw": "excalidraw",
    ".inkml": "inkml",
    ".one": "onenote",
    ".onepkg": "onenote",
    ".onetoc2": "onenote",
    ".sbn": "saber",
    ".sbn2": "saber",
    ".rnote": "rnote",
    ".rmdoc": "remarkable",
    ".rm": "remarkable",
    ".ubz": "openboard",
    ".tldr": "tldraw",
    ".svg": "svg",
}

SKIP = {".gitkeep", "README.md", "desktop.ini", ".DS_Store", "Thumbs.db"}


def classify(path: Path, hint: str | None) -> str | None:
    name = path.name.lower()
    ext = path.suffix.lower()
    with path.open("rb") as f:
        head = f.read(64)

    if hint == "goodnotes":
        if ext == ".pdf" or head.startswith(b"%PDF"):
            return "goodnotes/pdf-export"
        return "goodnotes/native"
    if hint:
        return hint

    if name.endswith(".excalidraw.md"):
        return "excalidraw"
    # Saber stores assets beside the note as <name>.sbn2.0, <name>.sbn2.1, ...
    stem, _, tail = name.rpartition(".")
    if tail.isdigit() and stem.endswith((".sbn2", ".sbn")):
        return "saber"
    if ext == ".note":
        if head.startswith(b"noteSN_FILE_VER_") or b"SN_FILE" in head:
            return "supernote"
        if head.startswith(b"PK"):
            return "notability"
        return None
    if ext in EXTENSIONS:
        return EXTENSIONS[ext]
    if head.startswith(b"%PDF"):
        return "pdf"
    if head.startswith(b"PK") and zipfile.is_zipfile(path):
        try:
            names = zipfile.ZipFile(path).namelist()
        except zipfile.BadZipFile:
            return None
        if any(n.endswith("Session.plist") for n in names):
            return "notability"
        if any(n.endswith(".rm") for n in names):
            return "remarkable"
    return None


def sha256(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--root", default="import-samples", type=Path)
    ap.add_argument("--apply", action="store_true", help="move the files (default: dry run)")
    ap.add_argument("--manifest", action="store_true", help="write <root>/manifest.json over all sorted samples")
    args = ap.parse_args()

    root: Path = args.root
    inbox = root / "_inbox"
    if not inbox.is_dir():
        print(f"no inbox at {inbox}", file=sys.stderr)
        return 1

    moved, unknown = 0, []
    for path in sorted(p for p in inbox.rglob("*") if p.is_file() and p.name not in SKIP):
        rel = path.relative_to(inbox)
        hint = rel.parts[0].lower() if len(rel.parts) > 1 and rel.parts[0].lower() in FORMATS else None
        target = classify(path, hint)
        if target is None:
            unknown.append(rel)
            continue
        if hint:
            rel = Path(*rel.parts[1:])
        dest = root / target / rel
        if dest.exists():
            print(f"exists, skipped: {dest}")
            continue
        print(f"{'move' if args.apply else 'would move'}: {path.relative_to(root)} -> {dest.relative_to(root)}")
        if args.apply:
            dest.parent.mkdir(parents=True, exist_ok=True)
            shutil.move(str(path), str(dest))
        moved += 1

    if args.apply:
        # Remove inbox folders emptied by the move, keep the inbox itself.
        for d in sorted((p for p in inbox.rglob("*") if p.is_dir()), key=lambda p: len(p.parts), reverse=True):
            if not any(d.iterdir()):
                d.rmdir()

    for rel in unknown:
        print(f"unknown format, left in inbox: {rel}")
    print(f"{moved} file(s) {'moved' if args.apply else 'to move'}, {len(unknown)} unknown")

    if args.manifest:
        entries = []
        for fmt in FORMATS:
            for p in sorted(q for q in (root / fmt).rglob("*") if q.is_file() and q.name not in SKIP):
                if "_archive" in p.relative_to(root).parts:
                    continue
                entries.append({
                    "path": p.relative_to(root).as_posix(),
                    "format": fmt,
                    "bytes": p.stat().st_size,
                    "sha256": sha256(p),
                })
        (root / "manifest.json").write_text(json.dumps(entries, indent=1, ensure_ascii=False) + "\n", encoding="utf-8")
        print(f"manifest: {len(entries)} sample(s) -> {root / 'manifest.json'}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
