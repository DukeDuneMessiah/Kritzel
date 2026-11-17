# Kritzel: plan from tool to product (as of 2026-11-03)

> Current technical requirements are in [ARCHITECTURE.md](../ARCHITECTURE.md); the old Tauri/two-codebase sections below are
> historical product context. Confirmed on 2026-11-05: now drawing speed/prediction, then the remaining features, then new
> features, design last with OneNote as inspiration, not a 1:1 clone. Full wishes F01–F18: [FEATURE_WISHES.md](FEATURE_WISHES.md);
> sources: [RESEARCH.md](RESEARCH.md).

## Decisions (project owner)
- **Goal:** one version that works for everyone, later with customers.
- **Platforms:** Windows and Android now; Mac and iPad possibly later.
- **Sync:** via several cloud services (not only OneDrive). **No Pi relay** in the product.
- **Business model:** free basic version, trial period, then a one-time purchase.
- **Name:** "Kritzel" must be checked for trademarks.

## Consequences for the technology
1. **No Pi:** today the relay handles "tablet tells the PC: open this notebook". That needs a replacement without an own server
   (e.g. a small command file in the sync folder that the PC watches). The behavior for the user stays the same.
2. **Mac/iPad:** WebKit does not know the browser API `showDirectoryPicker`. File access must therefore no longer depend directly
   on this API but needs a **storage layer** with interchangeable drivers (browser, Tauri file system, later iOS).
3. **Multiple clouds:** a **sync layer** with providers (OneDrive first; then Google Drive, Dropbox, iCloud, WebDAV). Android
   already has OneDrive (`OneDriveApi.kt`), Windows has so far used the OneDrive client's folder.
4. **Two codebases** (Kotlin Android, web/Tauri for the rest): the file format and the sync rules must be documented exactly so
   that both sides stay compatible. The `.kritzel` format becomes the interface.
5. **Trial and one-time purchase:** license keys that can be verified offline (signed). Payment via a "merchant of record" (e.g.
   Paddle or Lemon Squeezy) that handles VAT. In the Microsoft Store and the Apple App Store their own purchase paths apply
   (mandatory, fees 15–30 %).

## Phases
### Phase A: name and framework (first, costs hardly any money)
- Preliminary trademark check "Kritzel": Swissreg (CH), EUIPO/TMview (EU), WIPO Global Brand Database, plus domains, app stores,
  social media. Classes 9 and 42 (software).
- If encumbered or too generic: choose a new name **before** icons, installer names, bundle ID (`ch.kritzel.desktop`) and store
  entries are fixed.
- Clarify legal form and publisher (sole proprietorship or limited company), because certificates, stores and payment
  providers depend on it.
- Then possibly a trademark application (lawyer or self-filing with the IPI).

### Phase B: stable Windows app (goal: daily use)
- Windows build via GitHub Actions, fix errors.
- Test: pen with pressure, folder choice and remembering it, PDF, sync with the tablet, window to the front.
- Migration from the old `Kritzel.exe` (new storage location, choose the folder again).
- Acceptance: one week of everyday use without the old version.

### Phase C: architecture for "all platforms and clouds"
- Introduce a **storage layer** (file access drivers), decouple the web code from `showDirectoryPicker`.
- **Sync layer** with a provider interface; OneDrive as the first provider.
- **Pi replacement** for "open notebook on the PC" (command file in the sync folder).
- **Format document** for `.kritzel` and sync rules (conflicts, versions, snippets).
- Tests for format and sync that can run against both apps.

### Phase D: delivery
- Auto-update (Tauri updater, signing key, releases via GitHub).
- Code signing certificate (Windows), later an Apple developer account (Mac/iPad).
- Release flow: set a tag, the action builds, signed files appear.
- Microsoft Store as an additional channel.

### Phase E: product
- Trial logic and license keys (verifiable offline), basic features stay free.
- Decide what is free and what is part of the purchase.
- Connect a payment provider, website with download and purchase page.
- Privacy policy, imprint, terms, withdrawal/returns (Switzerland/EU).
- Support channel and error reporting from the app (the error log feature already exists).
- Optional: crash reports only with consent.

### Phase F: more platforms and clouds
- Additional sync providers.
- Mac: Tauri build (same code), Apple signing and notarization.
- iPad: evaluate Tauri iOS or a native app (Apple Pencil, file access, App Store rules, in-app purchase).

## Requested features after feature parity (2026-11-04)

Migrating the existing Android and browser features takes precedence. These wishes are explicitly recorded but not to be treated
as implemented yet:

- **Recognize shapes by holding:** with the normal pen, e.g. draw a rectangle and hold briefly at the end; Kritzel converts it into
  an editable shape without selecting the shape tool first. The existing Android recognition rules are taken over first for
  parity; the desired interaction is preserved.
- **Handwritten shape style:** optionally slightly imperfect lines, corners and curves like Excalidraw; reproducible rendering,
  shapes stay geometrically selectable/editable. No random change on redraw.
- **Inserted text as handwriting:** optionally a handwritten style for inserted or typed text like Excalidraw; text should stay
  editable, searchable and identical across platforms.
- **Endless canvas flush at top and left:** extendable to the right and bottom, clear origin at the top left as wished; do not
  cut off existing content. The existing browser endless page feature is already part of parity.
- All these rules and style parameters together in Rust; desktop and browser use the same UI.

## Open product questions
- Should Android be made in parallel with the product (Play Store, same license)?
- What belongs in the free version, what in the purchase? (Proposal later with a feature list)
- How long should the trial be, and does the purchase apply per device, per person or per platform?
- Should a Mac/iPad license be included in the same purchase?

## Risks
- The trademark situation can kill the name (hence phase A first).
- File access in the Tauri app must be tested for real (permissions at start).
- Apple requires in-app purchase; an own license alone is not enough on the iPad.
- Maintenance of two codebases.

## Appendix: preliminary name research (2026-11-03)

> Merged on 2026-11-12 from a former separate research note.

**Not a legal review.** Only open web search and GitHub/npm. The official registers (Swissreg, EUIPO/TMview, WIPO, USPTO) and the
domain lookup were not reachable or not conclusive from the environment and must be checked by hand or by a trademark lawyer.

### Findings
- **Kritzel = an existing software product:** an open-source toolkit for infinite canvas applications (whiteboards, knowledge
  maps), repo `kasual1/kritzel` on GitHub, listed on AlternativeTo, npm packages under the scope `@kritzel/*` (engine, core,
  editor, wrappers for React/Angular/Vue). That is software, i.e. exactly trademark class 9/42 where this app would also be. It is
  also thematically close (canvas, drawing, whiteboard).
- Other GitHub repos with the name (Qt handwriting recognition, simple drawing programs): small hobby projects, no trademark hint.
- No entry "Kritzel" as a notes app found in the App Store or Google Play (search results incomplete).
- No trademark entry "Kritzel" in the search results (that does not mean none exists).
- "Kritzel/Kritzeln" is an **ordinary German word** (Gekritzel, doodle). For drawing/notes software it is descriptive to
  suggestive. That makes registration harder and protection weaker.

### Assessment
- **Risk medium to high**, mainly because of (1) likelihood of confusion with the existing Kritzel toolkit in the same industry,
  (2) weak distinctiveness of the word, (3) likely conflicts with domains and social media names.
- For a product with customers the name should **not be fixed unchecked**. The bundle ID `ch.kritzel.desktop` and the Android
  package names `ch.kritzel.app` can still be changed as long as nothing is published.

### Next steps
1. Search by hand in Swissreg, TMview (EUIPO) and the WIPO Global Brand Database for "Kritzel" (classes 9, 42, similar
   spellings: Kritzl, Kritzell, Kritsel).
2. Query domains (kritzel.ch/.com/.app/.io) and app store names directly.
3. If encumbered: collect alternative names and check them right away (a coined word is stronger under trademark law than an
   everyday word).
4. Before filing and publishing, a short consultation with a trademark lawyer or the IPI.

### Candidate check (2026-11-03, web search, GitHub, npm only)
No trademark, domain or store queries in official sources. Similar names = hint of a possible likelihood of confusion.

| Name | GitHub (repos with the name) | npm | Web search | Assessment |
|---|---|---|---|---|
| Skriblet | 0 | 0 | No hit; similar: Scribblet (Mac notes app, discontinued), Skribisto (writing app) | Good, but sounds close to Scribblet |
| KribleIT | 0 | 0 | No hit | Free, but looks like an IT service provider |
| Skribo | 27 | @skribo/client | No hit; similar: Skribr, Skrib, Scribo (writing/AI tools) | Medium, many similar names in writing software |
| Inkara | 37 | 0 | Hit: Inkara = SaaS for parking operations (Brandfetch) | Medium, different field, but exists |
| Notizo | 14 | 0 | No hit; similar: Notiv, Notivio, NotioNotes (notes apps) | Medium, many similar notes apps |
| Penvo | 7 | 0 | No hit; similar: Penveu (camera pen), Penoval (pens) | Good, but sounds close to Penveu |
| Tintra | 49 | 0 | Hit: Tintra PLC (London, fintech, possibly no longer listed), Tntra (software) | Rather weak (fintech company) |
