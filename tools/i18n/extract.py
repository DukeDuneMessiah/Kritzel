#!/usr/bin/env python3
"""Collects the German interface texts of kritzel-desktop and kritzel-core (string literals outside of tests and
debug output) and lists those that a catalog kritzel-desktop/i18n/<lang>.tsv does not translate yet.

    python3 -I tools/i18n/extract.py              # missing in en.tsv (one per line, escaped like the catalog)
    python3 -I tools/i18n/extract.py --lang fr    # missing in fr.tsv (those fall back to English in the app)
    python3 -I tools/i18n/extract.py --all        # all texts
    python3 -I tools/i18n/extract.py --loose      # also capitalized texts without typical German words
    python3 -I tools/i18n/extract.py --plural-hacks  # catalog texts that still write "Heft(e)" instead of plural()

format! strings become templates: every placeholder is written as {}. Calls of i18n::plural(n, "one", "other")
become the key "plural:one|other". How to add a language: kritzel-desktop/i18n/README.md.
"""
import glob, os, re, sys

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..")
SKIP = re.compile(r"(_tests|test_util|qa_render|qa_screenshot|readme_media|write_bench|wet_gpu_tests|icons_gen|icons_local|i18n)\.rs$")
NOISE_CALLS = re.compile(r"(eprintln!|println!|panic!|\.expect\(|unreachable!|assert(_eq|_ne)?!|debug_assert|log::|trace::|dbg!|#\[|\bkey\s*=|concat!|include_str!|include_bytes!|env!\()")
GERMAN = re.compile(r"[äöüÄÖÜß]|\bz\. ?B\.|\b(der|die|das|und|oder|nicht|kein|keine|ein|eine|einen|mit|für|auf|aus|im|in|ist|sind|wird|werden|zu|zum|zur|von|vom|bei|nach|vor|über|unter|bitte|noch|schon|als|wie|alle|alles|neu|neue|Seite|Seiten|Heft|Hefte|Stift|Datei|Bild|Ordner|Text|Abbrechen|Öffnen|Speichern|Löschen|Einfügen|Kopieren|Rückgängig|Wiederholen|Hell|Dunkel|Aus|Ein|Ganz|Hälfte|Endlos|Fläche|Rahmen|Formen|Lineal|Kommentar|Lernen|Zeichnen|Lasso|Radierer|Farbe|Farben|Papier|Vorlage|Tabelle|Diagramm|Ansicht|Ablage|Sicherung|Hilfe|Allgemein|Tasten|Schreiben|Fach|Fächer|Bibliothek|Favoriten|Notiz|Notizen|Klebeband|Abdecken|Aufgabe|Lösung|Zurück|Weiter|Fertig|Schliessen|Teilen|Exportieren|Importieren|Leer|Liniert|Kariert|Gepunktet|Füller|Kugelschreiber|Bleistift|Textmarker|Pinsel|Kalligrafie|Buntstift|Linie|Pfeil|Doppelpfeil|Rechteck|Ellipse|Dreieck|Raute|Stern|Mathe|Einrasten|Hand|Vollansicht|Suche|Suchen|Kopf|Gross|Klein|Breite|Höhe|Grösse|Hoch|Quer|Originalgrösse|Monat|Umsatz|Kosten|Reihe|Gitter|Kein|Grob|Fein|Achsen|Punkte|Säulen|Kreis|Name|Titel|Wochen?|heute|gestern)\b", re.I)
# Single capitalized words that are no UI text (HTTP headers, systems, fonts, ids, same in English).
NOT_UI = set("""Aa Accept Android Arrow Auto Authorization Cloud Content-Range Content-Type Depth Destination Deutsch
Diamond English Finger Format Games Hack If-Match Inter Kritzel Line Link Linux Nextcloud Overwrite Palette Pixel Px
Rect Star Touch Triangle Version Windows Markierung Strich Standardfamilie Relationship Id Target Calibri Credentials
Accounts Folders Multifolders Columns Test Legal Letter Set Marker Integral Orange Mint Cornell Neon Dests Names Kids
Outlines First Dest Title Next Annots Subtype Helvetica Helvetica-Bold Helvetica-Oblique Helvetica-BoldOblique""".split())
LIT = re.compile(r'(?<![A-Za-z0-9_])(r#*)?"((?:[^"\\]|\\.)*)"', re.S)
PLURAL_CALL = re.compile(r'plural\(\s*[^,"]+,\s*"((?:[^"\\]|\\.)*)",\s*"((?:[^"\\]|\\.)*)",?\s*\)', re.S)

def test_ranges(src):
    out = []
    for m in re.finditer(r"#\[cfg\((all\()?test[^\]]*\]\s*(pub(\([a-z]+\))?\s+)?mod\s+\w+\s*\{", src):
        k = m.end(); depth = 1
        while depth and k < len(src):
            if src[k] == '{': depth += 1
            elif src[k] == '}': depth -= 1
            k += 1
        out.append((m.start(), k))
    for m in re.finditer(r"#\[(test|cfg\(test\))\]\s*(#\[[^\]]*\]\s*)*fn\s+\w+[^{]*\{", src):
        k = m.end(); depth = 1
        while depth and k < len(src):
            if src[k] == '{': depth += 1
            elif src[k] == '}': depth -= 1
            k += 1
        out.append((m.start(), k))
    return out

def unrust(raw):
    """Value of a Rust string literal body: escapes and line continuations."""
    out = []
    i = 0
    while i < len(raw):
        c = raw[i]
        if c != "\\":
            out.append(c); i += 1; continue
        n = raw[i + 1]
        if n == "\n":
            i += 2
            while i < len(raw) and raw[i] in " \t\n\r":
                i += 1
            continue
        if n == "u":
            close = raw.index("}", i)
            out.append(chr(int(raw[i + 3:close], 16))); i = close + 1; continue
        out.append({"n": "\n", "t": "\t", "r": "\r", "0": "\0", "\\": "\\", '"': '"', "'": "'"}.get(n, n))
        i += 2
    return "".join(out)

def template(s):
    s = s.replace("{{", "\0").replace("}}", "\1")
    s = re.sub(r"\{[^{}]*\}", "{}", s)
    return s.replace("\0", "{").replace("\1", "}")

def escape(s):
    return s.replace("\\", "\\\\").replace("\n", "\\n").replace("\t", "\\t")

def texts():
    found = []
    seen = set()
    for crate in ("kritzel-desktop/src", "kritzel-core/src"):
        for path in sorted(glob.glob(os.path.join(ROOT, crate, "**/*.rs"), recursive=True)):
            if SKIP.search(path) or "/vendor/" in path or "/tests/" in path:
                continue
            src = open(path, encoding="utf-8").read()
            skip = test_ranges(src)
            # plural(n, "{} Heft", "{} Hefte") is one catalog entry, its two literals are not listed on their own.
            for m in PLURAL_CALL.finditer(src):
                if any(a <= m.start() < b for a, b in skip):
                    continue
                key = "plural:" + unrust(m.group(1)) + "|" + unrust(m.group(2))
                if key not in seen:
                    seen.add(key)
                    found.append(key)
                skip.append((m.start(), m.end()))
            for m in LIT.finditer(src):
                if any(a <= m.start() < b for a, b in skip):
                    continue
                line_start = src.rfind("\n", 0, m.start()) + 1
                line = src[line_start:src.find("\n", m.start())]
                before = src[max(0, m.start() - 40):m.start()]
                if line.lstrip().startswith("//") or NOISE_CALLS.search(before.split("\n")[-1] + line[:m.start() - line_start]):
                    continue
                raw = m.group(2)
                if m.group(1):  # raw string (SVG, JSON …)
                    continue
                text = unrust(raw)
                if len(text) < 2 or not re.search(r"[a-zäöü]", text):
                    continue
                word = re.fullmatch(r"[A-ZÄÖÜ][a-zäöüß]+(-[A-ZÄÖÜa-zäöüß]+)?", text) and text not in NOT_UI
                if re.fullmatch(r"[A-Za-z0-9_:.\-/#%*+]+", text) and not GERMAN.search(text) and not word:
                    continue  # ids, keys, paths, file names
                loose = "--loose" in sys.argv
                if not GERMAN.search(text) and not word and not (loose and re.match(r"[A-ZÄÖÜ][a-zäöüß]+", text)):
                    continue
                is_format = re.search(r"\b(format|write|writeln)!\s*\($", before.rstrip()) is not None or "{" in text and re.search(r"\{[a-z_0-9:.?]*\}", text)
                key = template(text) if is_format else text
                if key not in seen:
                    seen.add(key)
                    found.append(key)
    return found

def language():
    if "--lang" in sys.argv:
        return sys.argv[sys.argv.index("--lang") + 1]
    return "en"

def catalog():
    path = os.path.join(ROOT, "kritzel-desktop/i18n", language() + ".tsv")
    if not os.path.exists(path):
        return {}
    have = {}
    for line in open(path, encoding="utf-8"):
        line = line.rstrip("\n")
        if line.startswith("#") or "\t" not in line:
            continue
        de, en = line.split("\t", 1)
        have[de] = en
    return have

if __name__ == "__main__":
    have = catalog()
    if "--plural-hacks" in sys.argv:
        for key in have:
            if re.search(r"\w\((e|n|en|s)\)", key):
                print(key)
        sys.exit()
    for key in texts():
        k = escape(key)
        if "--all" in sys.argv or k not in have or not have[k]:
            print(k)
