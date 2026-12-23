#!/usr/bin/env python3
"""Builds the kritzl.org pages.

Each page body lives in src/<lang>/<name>.html with a short header:

    title: Page title
    seo_title: Full <title> for search engines (optional; default: "Page title · Kritzl")
    description: One sentence for search engines and link previews
    nav: overview | download | docs | about | issue | (empty)
    ---
    <section>…</section>

This script wraps every body in the shared layout (header, navigation, footer) and writes
public/<name>.html (English) and public/de/<name>.html (German), plus a Markdown copy of every
page (<name>.md, for language models), llms.txt, llms-full.txt, sitemap.xml and public/_redirects
(short links such as kritzl.org/download/windows). Everything else in public/ (assets/, media/,
_headers, robots.txt) is maintained by hand.

Run it after changing anything under src/ and commit the generated pages too, so the site
deploys without a build step: python website/build.py
"""

from __future__ import annotations

import html
import json
import re
import sys
from pathlib import Path

import to_markdown

ROOT = Path(__file__).resolve().parent
SRC = ROOT / "src"
OUT = ROOT / "public"

SITE = "https://kritzl.org"
REPO = "DukeDuneMessiah/Kritzel"

# Pages that are only for people: the error page and the forwarder to GitHub's issue form.
NOT_INDEXED = {"404", "issue"}
# Order in the sitemap and in llms.txt.
ORDER = ["index", "switch", "onenote-alternative", "goodnotes-alternative", "engineering", "download", "docs", "about"]
# Pages that describe the app itself carry the SoftwareApplication data.
APP_PAGES = {"index", "onenote-alternative", "goodnotes-alternative", "engineering", "download", "switch"}

LANGS = {
    "en": {
        "dir": "",
        "root": "",
        "html_lang": "en",
        "nav": [
            ("overview", "index.html", "Overview"),
            ("switch", "switch.html", "Switch"),
            ("download", "download.html", "Download"),
            ("docs", "docs.html", "Guide"),
            ("about", "about.html", "About"),
        ],
        "issue": "Report a problem",
        "other_label": "Deutsch",
        "other_short": "DE",
        "theme": "Switch between light and dark",
        "menu": "Menu",
        "skip": "Skip to content",
        "tagline": "Handwritten notes that stay yours.",
        "foot_product": "Kritzl",
        "foot_help": "Help",
        "foot_project": "Project",
        "foot_source": "Source code on GitHub",
        "foot_releases": "All releases",
        "foot_changes": "What's new",
        "foot_license": "Free and open source under the GNU GPL v3.",
        "foot_compare": "Switching & study",
        "compare": [("onenote-alternative.html", "OneNote alternative"), ("goodnotes-alternative.html", "Goodnotes alternative"), ("engineering.html", "Engineering &amp; math")],
        "former": "Kritzl was formerly known as Kritzel.",
        "markdown": "Markdown version",
        "foot_made": "Made by students, for everyone who writes by hand.",
    },
    "de": {
        "dir": "de/",
        "root": "../",
        "html_lang": "de",
        "nav": [
            ("overview", "index.html", "Übersicht"),
            ("switch", "switch.html", "Umsteigen"),
            ("download", "download.html", "Download"),
            ("docs", "docs.html", "Anleitung"),
            ("about", "about.html", "Über Kritzl"),
        ],
        "issue": "Problem melden",
        "other_label": "English",
        "other_short": "EN",
        "theme": "Zwischen hell und dunkel wechseln",
        "menu": "Menü",
        "skip": "Zum Inhalt springen",
        "tagline": "Handschriftliche Notizen, die dir gehören.",
        "foot_product": "Kritzl",
        "foot_help": "Hilfe",
        "foot_project": "Projekt",
        "foot_source": "Quellcode auf GitHub",
        "foot_releases": "Alle Versionen",
        "foot_changes": "Was ist neu",
        "foot_license": "Frei und quelloffen unter der GNU GPL v3.",
        "foot_compare": "Umsteigen & Studium",
        "compare": [("onenote-alternative.html", "OneNote-Alternative"), ("goodnotes-alternative.html", "Goodnotes-Alternative"), ("engineering.html", "Technik &amp; Mathe")],
        "former": "Kritzl hiess früher Kritzel.",
        "markdown": "Als Markdown",
        "foot_made": "Von Studierenden gemacht, für alle, die von Hand schreiben.",
    },
}

LOGO = (
    '<svg class="logo" viewBox="0 0 256 256" aria-hidden="true">'
    '<rect width="256" height="256" rx="54" fill="#1f3a5f"/>'
    '<path fill="#fff" d="M80 147 157 70a12 12 0 0 1 17 0l12 12a12 12 0 0 1 0 17l-76 76z"/>'
    '<path fill="#f2b84b" d="m80 147 30 28-39 10z"/></svg>'
)

THEME_ICON = (
    '<svg viewBox="0 0 24 24" aria-hidden="true"><path class="i-sun" d="M12 7a5 5 0 1 0 0 10 5 5 0 0 0 0-10Zm0-5v2m0 16v2'
    'M4.2 4.2l1.4 1.4m12.8 12.8 1.4 1.4M2 12h2m16 0h2M4.2 19.8l1.4-1.4M18.4 5.6l1.4-1.4"/>'
    '<path class="i-moon" d="M20 14.5A8 8 0 0 1 9.5 4 8 8 0 1 0 20 14.5Z"/></svg>'
)

MENU_ICON = '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 7h16M4 12h16M4 17h16"/></svg>'


def parse(path: Path) -> tuple[dict[str, str], str]:
    text = path.read_text(encoding="utf-8")
    head, sep, body = text.partition("\n---\n")
    if not sep:
        sys.exit(f"{path}: missing '---' line after the page header")
    meta = {}
    for line in head.splitlines():
        if line.strip():
            key, _, value = line.partition(":")
            meta[key.strip()] = value.strip()
    for key in ("title", "description"):
        if key not in meta:
            sys.exit(f"{path}: missing '{key}:'")
    return meta, body


def expand(text: str, lang: dict) -> str:
    repo = f"https://github.com/{REPO}"
    return (
        text.replace("{{root}}", lang["root"])
        .replace("{{repo}}", repo)
        .replace("{{releases}}", f"{repo}/releases")
        .replace("{{latest}}", f"{repo}/releases/latest/download")
        .replace("{{issues}}", f"{repo}/issues/new")
        .replace("{{api}}", f"https://api.github.com/repos/{REPO}/releases/latest")
    )


def plain(fragment: str) -> str:
    return " ".join(html.unescape(re.sub(r"<[^>]+>", " ", fragment)).split())


def structured_data(name: str, code: str, meta: dict[str, str], body: str, canonical: str) -> str:
    """JSON-LD for search engines. It only states what the page itself shows."""
    graph = []
    if name in APP_PAGES:
        graph.append({
            "@type": "SoftwareApplication",
            "@id": f"{SITE}/#app",
            "name": "Kritzl",
            "alternateName": "Kritzel",
            "url": f"{SITE}/",
            "description": meta["description"],
            "applicationCategory": "EducationalApplication",
            "operatingSystem": "Windows 10, Windows 11, Linux, Android",
            "isAccessibleForFree": True,
            "offers": {"@type": "Offer", "price": "0", "priceCurrency": "EUR"},
            "license": "https://www.gnu.org/licenses/gpl-3.0.html",
            "downloadUrl": SITE + ("/download" if code == "en" else "/de/download"),
            "sameAs": [f"https://github.com/{REPO}"],
            "screenshot": f"{SITE}/assets/social-preview.png",
        })
    questions = re.findall(r"<summary>(.*?)</summary>\s*<div>(.*?)</div>", body, re.S) if 'class="faq"' in body else []
    if questions:
        graph.append({
            "@type": "FAQPage",
            "@id": f"{canonical}#faq",
            "inLanguage": code,
            "mainEntity": [
                {"@type": "Question", "name": plain(q), "acceptedAnswer": {"@type": "Answer", "text": plain(a)}}
                for q, a in questions
            ],
        })
    if not graph:
        return ""
    data = json.dumps({"@context": "https://schema.org", "@graph": graph}, ensure_ascii=False)
    return '<script type="application/ld+json">' + data.replace("<", "\\u003c") + "</script>\n"


def page(name: str, code: str, meta: dict[str, str], body: str) -> str:
    lang = LANGS[code]
    other = "de" if code == "en" else "en"
    # The 404 page is served for any missing path, also below /de/, so it links absolutely.
    absolute = meta.get("absolute") == "yes"
    base = "/" + lang["dir"] if absolute else ""
    root = "/" if absolute else lang["root"]
    here = "" if name == "index" else f"{name}.html"
    if absolute:
        other_href = "/" + LANGS[other]["dir"]
    elif code == "de":
        other_href = "../" + (here or "index.html")
    else:
        other_href = "de/" + (here or "index.html")

    path_en = "/" + ("" if name == "index" else name)
    path_de = "/de/" + ("" if name == "index" else name)
    canonical = SITE + (path_en if code == "en" else path_de)

    nav_items = []
    for key, href, label in lang["nav"]:
        current = ' aria-current="page"' if meta.get("nav") == key else ""
        nav_items.append(f'<a href="{base}{href}"{current}>{label}</a>')
    issue_current = ' aria-current="page"' if meta.get("nav") == "issue" else ""

    title = meta["title"]
    full_title = meta.get("seo_title") or f"{title} · Kritzl"
    desc = html.escape(meta["description"], quote=True)
    extra_head = ""
    if name == "index" and code == "en":
        # Send first-time visitors whose browser prefers German to the German page (boot.js reads this).
        extra_head = '<meta name="kritzl-lang-redirect" content="de/index.html">\n'
    if absolute:
        extra_head += '<meta name="robots" content="noindex">\n'
    if name not in NOT_INDEXED:
        md_url = SITE + (path_en if code == "en" else path_de) + ("index.md" if name == "index" else ".md")
        extra_head += f'<link rel="alternate" type="text/markdown" href="{md_url}" title="{lang["markdown"]}">\n'
        extra_head += structured_data(name, code, meta, expand(body, lang), canonical)
    if meta.get("redirect"):
        extra_head += f'<meta name="kritzl-redirect" content="{expand(meta["redirect"], lang)}">\n'

    out = f"""<!DOCTYPE html>
<html lang="{lang['html_lang']}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{html.escape(full_title)}</title>
<meta name="description" content="{desc}">
<link rel="canonical" href="{canonical}">
<link rel="alternate" hreflang="en" href="{SITE}{path_en}">
<link rel="alternate" hreflang="de" href="{SITE}{path_de}">
<link rel="alternate" hreflang="x-default" href="{SITE}{path_en}">
<meta property="og:type" content="website">
<meta property="og:site_name" content="Kritzl">
<meta property="og:title" content="{html.escape(full_title, quote=True)}">
<meta property="og:description" content="{desc}">
<meta property="og:url" content="{canonical}">
<meta property="og:image" content="{SITE}/assets/social-preview.png">
<meta property="og:image:width" content="1200">
<meta property="og:image:height" content="630">
<meta name="twitter:card" content="summary_large_image">
<meta name="theme-color" content="#F3F4F7" media="(prefers-color-scheme: light)">
<meta name="theme-color" content="#000000" media="(prefers-color-scheme: dark)">
<link rel="icon" href="{root}assets/icon.svg" type="image/svg+xml">
<link rel="apple-touch-icon" href="{root}assets/icon.png">
<link rel="preload" href="{root}assets/fonts/inter-500.ttf" as="font" type="font/ttf" crossorigin>
<link rel="stylesheet" href="{root}assets/site.css">
{extra_head}<script src="{root}assets/boot.js"></script>
<script src="{root}assets/site.js" defer></script>
</head>
<body class="page-{name}" data-api="{{{{api}}}}">
<a class="skip" href="#main">{lang['skip']}</a>
<header class="top">
  <div class="top-inner">
    <a class="brand" href="{base}index.html" aria-label="Kritzl">{LOGO}<span>Kritzl</span></a>
    <nav class="nav" id="nav" aria-label="{lang['menu']}">
      {''.join(nav_items)}
      <a class="nav-issue" href="{base}issue.html"{issue_current}>{lang['issue']}</a>
    </nav>
    <div class="top-tools">
      <a class="lang" href="{other_href}" hreflang="{other}" lang="{other}" data-lang="{other}" title="{lang['other_label']}">{lang['other_short']}</a>
      <button class="icon-btn theme-btn" type="button" title="{lang['theme']}" aria-label="{lang['theme']}">{THEME_ICON}</button>
      <button class="icon-btn menu-btn" type="button" aria-label="{lang['menu']}" aria-controls="nav" aria-expanded="false">{MENU_ICON}</button>
    </div>
  </div>
</header>
<main id="main">
{body.strip()}
</main>
<footer class="foot">
  <div class="foot-inner">
    <div class="foot-brand">
      <a class="brand" href="{base}index.html">{LOGO}<span>Kritzl</span></a>
      <p>{lang['tagline']}</p>
      <p class="fine">{lang['foot_license']}<br>{lang['foot_made']}<br>{lang['former']}</p>
    </div>
    <div>
      <h2>{lang['foot_product']}</h2>
      {''.join(f'<a href="{base}{h}">{l}</a>' for _, h, l in lang['nav'])}
    </div>
    <div>
      <h2>{lang['foot_compare']}</h2>
      {''.join(f'<a href="{base}{h}">{l}</a>' for h, l in lang['compare'])}
    </div>
    <div>
      <h2>{lang['foot_help']}</h2>
      <a href="{base}docs.html#faq">FAQ</a>
      <a href="{base}issue.html">{lang['issue']}</a>
      <a href="{{{{releases}}}}">{lang['foot_changes']}</a>
    </div>
    <div>
      <h2>{lang['foot_project']}</h2>
      <a href="{{{{repo}}}}">{lang['foot_source']}</a>
      <a href="{{{{releases}}}}">{lang['foot_releases']}</a>
      <a href="{other_href}" data-lang="{other}" hreflang="{other}">{lang['other_label']}</a>
    </div>
  </div>
</footer>
</body>
</html>
"""
    return expand(out, lang)


# Short links served by Cloudflare Pages; release assets keep the names the release workflow gives them.
REDIRECTS = [
    ("/download/windows", "{latest}/Kritzel-Setup.exe", 302),
    ("/download/windows-portable", "{latest}/kritzel-windows-x64.exe", 302),
    ("/download/linux", "{latest}/Kritzel-x86_64.AppImage", 302),
    ("/download/flatpak", "{latest}/Kritzel-x86_64.flatpak", 302),
    ("/download/android", "{latest}/kritzel-android-arm64.apk", 302),
    ("/releases", "{repo}/releases", 302),
    ("/github", "{repo}", 302),
    ("/bug", "{repo}/issues/new", 302),
    ("/report", "/issue", 301),
]


def write_redirects() -> None:
    repo = f"https://github.com/{REPO}"
    lines = [
        "# Generated by website/build.py: edit REDIRECTS there.",
        "# Cloudflare Pages short links (https://developers.cloudflare.com/pages/configuration/redirects/).",
    ]
    for source, target, status in REDIRECTS:
        url = target.format(repo=repo, latest=f"{repo}/releases/latest/download")
        lines.append(f"{source:<28} {url} {status}")
    (OUT / "_redirects").write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")


def markdown_url(name: str, code: str) -> str:
    """Address of a page without ".html" or ".md"; the start page is ".../index"."""
    return f"{SITE}/{LANGS[code]['dir']}{name}"


def write_text(path: Path, text: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8", newline="\n")


def write_for_readers(pages: dict[tuple[str, str], tuple[dict[str, str], str]]) -> None:
    """Markdown copies, llms.txt, llms-full.txt and the sitemap."""
    known = {markdown_url(name, code) for name, code in pages}
    names = sorted({name for name, _ in pages}, key=lambda n: (ORDER.index(n) if n in ORDER else len(ORDER), n))
    texts = {}
    for (name, code), (meta, body) in pages.items():
        url = markdown_url(name, code)
        canonical = url[: -len("index")] if name == "index" else url
        head = f"> {meta['description']}\n>\n> Web page: {canonical}\n\n"
        texts[name, code] = head + to_markdown.convert(expand(body, LANGS[code]), url, known)
        write_text(OUT / LANGS[code]["dir"] / f"{name}.md", texts[name, code])

    intro = (
        "# Kritzl\n\n"
        "> Kritzl (formerly known as Kritzel) is a free, open-source handwritten note-taking app for Windows, Linux\n"
        "> (Wayland and X11) and Android tablets, written in Rust and made by students. It is an alternative to\n"
        "> OneNote and Goodnotes with importers for both, PDF annotation, an endless canvas, and tools for\n"
        "> engineering and mathematics: hand-drawn plots with formulas, integrals, transforms and Bode diagrams.\n\n"
        "No account or subscription. Notebooks are files in a folder the user chooses. The app, its file names and\n"
        "the source repository still use the former spelling \"Kritzel\" while the rename is in progress.\n"
    )
    index = [intro]
    for code, heading in (("en", "Pages"), ("de", "Seiten auf Deutsch")):
        index.append(f"\n## {heading}\n\n")
        for name in names:
            meta = pages[name, code][0]
            index.append(f"- [{meta['title']}]({markdown_url(name, code)}.md): {meta['description']}\n")
    index.append(
        "\n## Project\n\n"
        f"- [Source code and README](https://github.com/{REPO})\n"
        f"- [Releases and downloads](https://github.com/{REPO}/releases)\n"
        f"- [Everything in one file]({SITE}/llms-full.txt): all English pages\n"
    )
    write_text(OUT / "llms.txt", "".join(index))
    write_text(OUT / "llms-full.txt", intro + "".join(f"\n---\n\n{texts[name, 'en']}" for name in names))

    entries = []
    for name in names:
        path = "" if name == "index" else name
        en, de = f"{SITE}/{path}", f"{SITE}/de/{path}"
        for loc in (en, de):
            entries.append(
                f"  <url>\n    <loc>{loc}</loc>\n"
                f'    <xhtml:link rel="alternate" hreflang="en" href="{en}"/>\n'
                f'    <xhtml:link rel="alternate" hreflang="de" href="{de}"/>\n'
                "  </url>\n"
            )
    write_text(
        OUT / "sitemap.xml",
        '<?xml version="1.0" encoding="UTF-8"?>\n'
        '<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9" xmlns:xhtml="http://www.w3.org/1999/xhtml">\n'
        + "".join(entries)
        + "</urlset>\n",
    )


def main() -> None:
    write_redirects()
    names: dict[str, set[str]] = {}
    pages = {}
    for code, lang in LANGS.items():
        for src in sorted((SRC / code).glob("*.html")):
            meta, body = parse(src)
            name = src.stem
            if meta.get("absolute") != "yes":
                names.setdefault(name, set()).add(code)
            if name not in NOT_INDEXED:
                pages[name, code] = (meta, body)
            target = OUT / lang["dir"] / f"{name}.html"
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_text(page(name, code, meta, body), encoding="utf-8", newline="\n")
            print(f"wrote {target.relative_to(ROOT)}")
    missing = [f"{n} ({', '.join(sorted(set(LANGS) - c))})" for n, c in names.items() if c != set(LANGS)]
    if missing:
        sys.exit("pages missing in a language: " + "; ".join(missing))
    write_for_readers(pages)
    leftover = [p for p in OUT.rglob("*.html") if re.search(r"\{\{\w+\}\}", p.read_text(encoding="utf-8"))]
    if leftover:
        sys.exit(f"unexpanded placeholders in: {leftover}")


if __name__ == "__main__":
    main()
