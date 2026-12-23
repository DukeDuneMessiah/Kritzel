# kritzl.org

The public website for Kritzl: overview, download, guide, about and "report a problem", in English and German.
Plain static HTML, CSS and a little JavaScript; no framework, no build step on the server, no third-party requests
except the GitHub API on the download page (for the version number and file sizes; the links work without it).

```
website/
├── build.py          wraps the page bodies in the shared header and footer, writes the pages, sitemap and llms.txt
├── to_markdown.py    makes the Markdown copy of each page
├── src/en/*.html     English page bodies (short header: title, description, nav; then ---)
├── src/de/*.html     German page bodies, same file names
└── public/           the finished site, deployed as it is
    ├── assets/       site.css, site.js, boot.js, app icon, Inter and Caveat fonts (from kritzel-desktop/assets)
    ├── media/        screen recordings (copied from docs/media)
    ├── _headers      Cloudflare Pages security and cache headers
    ├── *.md, llms*   generated: Markdown copies, llms.txt and llms-full.txt for language models
    ├── sitemap.xml   generated
    └── _redirects    generated: short links such as /download/windows
```

## Change a page

1. Edit the body in `src/en/` **and** `src/de/` (every page exists in both languages; the build fails otherwise).
2. Run `python website/build.py` (Python 3, no packages needed).
3. Preview: `python -m http.server 4180 --directory website/public`, then open http://127.0.0.1:4180.
4. Commit the sources **and** the generated files in `public/`.

Page headers may set `seo_title:` for the full `<title>`. Questions written as `<div class="faq">` with `<details>` become
FAQ structured data. `assets/social-preview.png` (1200×630, the link preview picture) is maintained by hand.

Placeholders in page bodies: `{{root}}` (path to the site root, for `media/` and `assets/`), `{{repo}}`,
`{{releases}}`, `{{latest}}` (newest release download folder), `{{issues}}` (new issue form). The GitHub
repository is set once, in `REPO` in `build.py`.

## Look

The site follows the app's design (`docs/UI_STYLE.md`): colors from `kritzel-desktop/src/theme.rs` ("Ruhiges Papier",
light and OLED dark), Inter for text, Caveat for handwritten accents, pill buttons, cards with hairline borders, and
the squared paper of the page templates. Dark or light follows the system; the sun/moon button overrides it.
New sections reuse the classes in `site.css` (`card`, `show`, `values`, `notice`, `tip`, `steps`, …).

## Screen recordings

`public/media/` holds copies of the README recordings, so the site deploys on its own. After the recordings in
`docs/media/` are re-made (`tools/readme/record.sh`), copy them again:
`cp docs/media/*.gif docs/media/*.png website/public/media/`.

## Download links

Buttons point to `https://github.com/<repo>/releases/latest/download/<file>`, which GitHub redirects to the file of
the newest release, so a new release needs no change here. The file names are the ones the release workflow
(`.github/workflows/windows-release.yml`) uploads: if one is renamed there, change it in `src/*/download.html` and in
`REDIRECTS` in `build.py`. The download page also detects the visitor's system and puts that platform first.

## Deploy on Cloudflare Pages

Connect the repository in Cloudflare Pages with:

- Production branch: `main`
- Build command: *(empty)*
- Build output directory: `website/public`

Or upload the folder `website/public` directly (Direct Upload / `wrangler pages deploy website/public`).
Then add `kritzl.org` (and `www.kritzl.org`) under *Custom domains*. Cloudflare serves `download.html` as
`/download`, uses `404.html` for unknown paths, and applies `_headers` and `_redirects`. Every file stays far below
Cloudflare's 25 MiB limit (the largest, `media/modes.gif`, is about 3 MB).

Short links: `/download/windows`, `/download/windows-portable`, `/download/linux`, `/download/flatpak`,
`/download/android`, `/releases`, `/github`, `/bug`.
