"""Turns a page body into Markdown, for language models and other readers that prefer plain text."""

from __future__ import annotations

import re
from html.parser import HTMLParser
from urllib.parse import urljoin

SKIP = {"svg", "button", "script", "style"}
HEADINGS = {"h1": "#", "h2": "##", "h3": "###", "h4": "####"}
BLOCKS = {"p", "div", "section", "nav", "ul", "ol", "details", "table", "figure", "header", "footer"}


class _Markdown(HTMLParser):
    def __init__(self, link):
        super().__init__(convert_charrefs=True)
        self.link = link
        self.out: list[str] = []
        self.hrefs: list[str | None] = []
        self.skip = 0
        self.row: list[str] | None = None
        self.header_row = False

    def add(self, text: str) -> None:
        self.out.append(text)

    def handle_starttag(self, tag, attrs):
        a = dict(attrs)
        if tag in SKIP:
            self.skip += 1
        if self.skip:
            return
        if tag in HEADINGS:
            self.add(f"\n\n{HEADINGS[tag]} ")
        elif tag == "summary":
            self.add("\n\n### ")
        elif tag in BLOCKS:
            self.add("\n\n")
        elif tag == "li":
            self.add("\n- ")
        elif tag == "br":
            self.add(" ")
        elif tag in ("b", "strong"):
            self.add("**")
        elif tag in ("i", "em"):
            self.add("*")
        elif tag == "code":
            self.add("`")
        elif tag == "span":
            self.add(" ")
        elif tag == "a":
            href = a.get("href")
            self.hrefs.append(self.link(href) if href else None)
            self.add(" [")
        elif tag == "img" and a.get("alt"):
            self.add(f"\n\n![{a['alt']}]({self.link(a.get('src', ''))})\n\n")
        elif tag == "tr":
            self.row, self.header_row = [], False
        elif tag in ("td", "th"):
            self.header_row |= tag == "th"
            self.add("\x00")

    def handle_endtag(self, tag):
        if tag in SKIP:
            self.skip -= 1
            return
        if self.skip:
            return
        if tag in ("b", "strong"):
            self.add("**")
        elif tag in ("i", "em"):
            self.add("*")
        elif tag == "code":
            self.add("`")
        elif tag == "a" and self.hrefs:
            href = self.hrefs.pop()
            self.add(f"]({href}) " if href else "] ")
        elif tag in ("td", "th") and self.row is not None:
            start = len(self.out) - 1 - self.out[::-1].index("\x00")
            self.row.append(" ".join("".join(self.out[start + 1 :]).split()))
            del self.out[start:]
        elif tag == "tr" and self.row is not None:
            self.add("\n| " + " | ".join(self.row) + " |")
            # A table whose first row holds only <th> cells gets the Markdown header line.
            if self.header_row and not any(part.startswith("\n| ---") for part in self.out[-40:]):
                self.add("\n| " + " | ".join("---" for _ in self.row) + " |")
            self.row = None
        elif tag in HEADINGS or tag == "summary" or tag in BLOCKS:
            self.add("\n\n")

    def handle_data(self, data):
        if not self.skip:
            self.add(re.sub(r"\s+", " ", data))


def convert(body: str, page_url: str, pages: set[str]) -> str:
    """Links to other pages of the site point to their Markdown versions, all others are made absolute."""

    def link(href: str) -> str:
        url = urljoin(page_url, href)
        base, sep, anchor = url.partition("#")
        if base.endswith(".html"):
            base = base[: -len(".html")]
        key = base + "index" if base.endswith("/") else base
        if key in pages:
            return key + ".md" + sep + anchor
        return url

    parser = _Markdown(link)
    parser.feed(body)
    text = "".join(parser.out)
    lines = []
    for line in text.split("\n"):
        line = re.sub(r"(?<=\S) {2,}", " ", line.strip())
        line = re.sub(r" +([.,;:!?)])", r"\1", line)
        lines.append(line)
    return re.sub(r"\n{3,}", "\n\n", "\n".join(lines)).strip() + "\n"
