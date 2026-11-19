# Languages of the interface

German is the language of the code: every text in the interface is written in German and passed through
`kritzel-desktop/src/i18n.rs` (`t`, `tr`, `trs`, `tx`, `plural`). Every other language is a catalog in this folder that
maps the German text to the translation, plus one row in the table `LANGUAGES` in `i18n.rs`.

| File | Language |
|---|---|
| `en.tsv` | English (also the fallback for every other language) |

## Adding a language (example: French)

1. Copy `en.tsv` to `fr.tsv` and replace the second column with French. The first column (German) stays as it is.
   Lines you have not translated yet can stay English or be deleted: whatever `fr.tsv` lacks falls back to English.
2. Add a row to `LANGUAGES` in `src/i18n.rs`:

   ```rust
   Language {
       code: "fr",
       name: "Français",
       source: include_str!("../i18n/fr.tsv"),
       locale: Locale {
           decimal_comma: true,
           months: Some(["janv.", "févr.", "mars", "avr.", "mai", "juin",
                         "juil.", "août", "sept.", "oct.", "nov.", "déc."]),
       },
       plural: zero_one_other, // French: 0 and 1 singular
   },
   ```

   `code` is matched against the system language (`fr_CH.UTF-8`, `fr-FR` → `fr`), so the app starts in French on a
   French system. `name` is how the language calls itself in the language picker (from four languages on, the picker
   becomes a drop-down). `locale` sets numbers (`0,5` or `0.5`) and dates (`03.11.2025` or `3 nov. 2025`).
   `plural` returns which plural form to use for a count; write a small function next to `one_other` if the language
   needs one (French: `usize::from(n > 1)`; Polish has three forms).
3. Check what is still missing: `python3 -I tools/i18n/extract.py --lang fr`.
4. `cargo test -p kritzel-desktop i18n` checks every catalog line (tab, placeholders, plural forms).
5. Look at the app: the language picker sits at the top of *Settings › General*. The README recordings
   (`tools/readme/record.sh`) list drawn texts that are not translated for English; set `language` in `app_with`
   (`kritzel-desktop/src/editor_readme_media.rs`) to check another language the same way.

## Catalog format

One line per text: `German<TAB>translation`. Lines starting with `#` are comments.

- `{}` placeholders are filled in order; `{0}`, `{1}` … may reorder them: `{} von {} Seiten` → `{1} pages, page {0}`.
- `\n` is a line break.
- Plurals: `plural:<German singular>|<German plural><TAB><forms>`, every form with one `{}` for the count, as many
  forms as the language has (in the order its `plural` function counts them):

  ```
  plural:{} Heft|{} Hefte	{} notebook|{} notebooks
  ```

  In the code: `i18n::plural(n, "{} Heft", "{} Hefte")`. Older texts still write `{} Heft(e)`; English copes with
  `notebook(s)`, languages with several plural forms do not. `extract.py --plural-hacks` lists them for conversion.

Notebook content (titles, text boxes, handwriting, table cells) is never translated.
