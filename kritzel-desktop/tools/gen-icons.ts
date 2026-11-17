// Generates src/icons_gen.rs from the icons of the legacy web app (kritzel-web/src/icons.ts and ICON in main.ts),
// so desktop and web show the same icons. Usage: node kritzel-desktop/tools/gen-icons.ts
// Since 2026-11-12 the legacy web app (kritzel-web) is archived and not part of this repository. To regenerate, both
// source files (kritzel-web/src/icons.ts and kritzel-web/src/main.ts) have to be put back temporarily.
// Caution: icons_gen.rs has been extended by hand since (a_cloud, a_cloudUpload); regenerating would remove these icons.
import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'
import { M, GLYPH, mat } from '../../kritzel-web/src/icons.ts'

const here = path.dirname(fileURLToPath(import.meta.url))
const mainTs = fs.readFileSync(path.join(here, '../../kritzel-web/src/main.ts'), 'utf8')
const block = mainTs.slice(mainTs.indexOf('const ICON = {'), mainTs.indexOf('\n}', mainTs.indexOf('const ICON = {')))
const lib: Record<string, string> = {}
for (const m of block.matchAll(/^\s+(\w+): '([^']+)'/gm)) lib[m[1]] = m[2]

// Draw in white: egui tints when displaying
const white = (s: string) => s.replace('<svg ', '<svg xmlns="http://www.w3.org/2000/svg" width="48" height="48" ').replaceAll('currentColor', '#ffffff')
const all: [string, string][] = []
for (const [k, d] of Object.entries(lib)) all.push(['lib_' + k, white(mat(d))])
for (const [k, d] of Object.entries(M)) all.push(['m_' + k, white(mat(d as string))])
for (const [k, s] of Object.entries(GLYPH)) all.push(['g_' + k, white(s)])
// Material symbols only the Android app uses (Material Icons, Apache-2.0, as in Compose `Icons.Default.*`)
const ANDROID: Record<string, string> = {
  cloudOff: 'M19.35 10.04C18.67 6.59 15.64 4 12 4c-1.48 0-2.85.43-4.01 1.17l1.46 1.46C10.21 6.23 11.08 6 12 6c3.04 0 5.5 2.46 5.5 5.5v.5H19c1.66 0 3 1.34 3 3 0 1.13-.64 2.11-1.56 2.62l1.45 1.45C23.16 18.16 24 16.68 24 15c0-2.64-2.05-4.78-4.65-4.96zM3 5.27l2.75 2.74C2.56 8.15 0 10.77 0 14c0 3.31 2.69 6 6 6h11.73l2 2L21 20.73 4.27 4 3 5.27zM7.73 10l8 8H6c-2.21 0-4-1.79-4-4s1.79-4 4-4h1.73z',
  cloudDone: 'M19.35 10.04C18.67 6.59 15.64 4 12 4 9.11 4 6.6 5.64 5.35 8.04 2.34 8.36 0 10.91 0 14c0 3.31 2.69 6 6 6h13c2.76 0 5-2.24 5-5 0-2.64-2.05-4.78-4.65-4.96zM10 17l-3.5-3.5 1.41-1.41L10 14.17 15.18 9l1.41 1.41L10 17z',
  deleteSweep: 'M15 16h4v2h-4zm0-8h7v2h-7zm0 4h6v2h-6zM3 18c0 1.1.9 2 2 2h6c1.1 0 2-.9 2-2V8H3v10zM14 5h-3l-1-1H6L5 5H2v2h12z',
  description: 'M14 2H6c-1.1 0-1.99.9-1.99 2L4 20c0 1.1.89 2 1.99 2H18c1.1 0 2-.9 2-2V8l-6-6zm2 16H8v-2h8v2zm0-4H8v-2h8v2zm-3-5V3.5L18.5 9H13z',
  checklist: 'M22 7h-9v2h9V7zm0 8h-9v2h9v-2zM5.54 11 2 7.46l1.41-1.41 2.12 2.12 4.24-4.24 1.41 1.41L5.54 11zm0 8L2 15.46l1.41-1.41 2.12 2.12 4.24-4.24 1.41 1.41L5.54 19z',
  menu: 'M3 18h18v-2H3v2zm0-5h18v-2H3v2zm0-7v2h18V6H3z',
  gridView: 'M3 3v8h8V3H3zm6 6H5V5h4v4zm-6 4v8h8v-8H3zm6 6H5v-4h4v4zm4-16v8h8V3h-8zm6 6h-4V5h4v4zm-6 4v8h8v-8h-8zm6 6h-4v-4h4v4z',
  viewColumn: 'M10 18h5V5h-5v13zm-6 0h5V5H4v13zM16 5v13h5V5h-5z',
  fitScreen: 'M17 4h3c1.1 0 2 .9 2 2v2h-2V6h-3V4zM4 8V6h3V4H4c-1.1 0-2 .9-2 2v2h2zm16 8v2h-3v2h3c1.1 0 2-.9 2-2v-2h-2zM7 18H4v-2H2v2c0 1.1.9 2 2 2h3v-2zM18 8H6v8h12V8z',
  addComment: 'M22 4c0-1.1-.9-2-2-2H4c-1.1 0-1.99.9-1.99 2L2 16c0 1.1.9 2 2 2h14l4 4V4zm-5 7h-4v4h-2v-4H7V9h4V5h2v4h4v2z',
  pictureAsPdf: 'M20 2H8c-1.1 0-2 .9-2 2v12c0 1.1.9 2 2 2h12c1.1 0 2-.9 2-2V4c0-1.1-.9-2-2-2zm-8.5 7.5c0 .83-.67 1.5-1.5 1.5H9v2H7.5V7H10c.83 0 1.5.67 1.5 1.5v1zm5 2c0 .83-.67 1.5-1.5 1.5h-2.5V7H15c.83 0 1.5.67 1.5 1.5v3zm4-3H19v1h1.5V11H19v2h-1.5V7h3v1.5zM9 9.5h1v-1H9v1zM4 6H2v14c0 1.1.9 2 2 2h14v-2H4V6zm10 5.5h1v-3h-1v3z',
  school: 'M5 13.18v4L12 21l7-3.82v-4L12 17l-7-3.82zM12 3 1 9l11 6 9-4.91V17h2V9L12 3z',
  extension: 'M20.5 11H19V7c0-1.1-.9-2-2-2h-4V3.5C13 2.12 11.88 1 10.5 1S8 2.12 8 3.5V5H4c-1.1 0-1.99.9-1.99 2v3.8H3.5c1.49 0 2.7 1.21 2.7 2.7s-1.21 2.7-2.7 2.7H2V20c0 1.1.9 2 2 2h3.8v-1.5c0-1.49 1.21-2.7 2.7-2.7 1.49 0 2.7 1.21 2.7 2.7V22H17c1.1 0 2-.9 2-2v-4h1.5c1.38 0 2.5-1.12 2.5-2.5S21.88 11 20.5 11z',
  arrowUpward: 'M4 12l1.41 1.41L11 7.83V20h2V7.83l5.58 5.59L20 12l-8-8-8 8z',
  arrowDownward: 'M20 12l-1.41-1.41L13 16.17V4h-2v12.17l-5.58-5.59L4 12l8 8 8-8z',
  chevronLeft: 'M15.41 7.41 14 6l-6 6 6 6 1.41-1.41L10.83 12z',
  keyboardArrowUp: 'M7.41 15.41 12 10.83l4.59 4.58L18 14l-6-6-6 6z',
  keyboardArrowDown: 'M7.41 8.59 12 13.17l4.59-4.58L18 10l-6 6-6-6 1.41-1.41z',
  contentCopy: 'M16 1H4c-1.1 0-2 .9-2 2v14h2V3h12V1zm3 4H8c-1.1 0-2 .9-2 2v14c0 1.1.9 2 2 2h11c1.1 0 2-.9 2-2V7c0-1.1-.9-2-2-2zm0 16H8V7h11v14z',
  delete: 'M6 19c0 1.1.9 2 2 2h8c1.1 0 2-.9 2-2V7H6v12zM19 4h-3.5l-1-1h-5l-1 1H5v2h14V4z',
  arrowDropDown: 'M7 10l5 5 5-5z',
}
// Tool glyphs only the Android app has (ToolIcons.kt: SHAPE, MARK, RULER), lines 1.5 wide like GlyphIcon
const gl = (inner: string) => `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">${inner}</svg>`
const AGLYPH: Record<string, string> = {
  shape: gl('<rect x="3.5" y="11" width="9" height="9" rx="2"/><circle cx="15.5" cy="8.5" r="5"/>'),
  mark: gl('<path d="M4 21h6 M9 15l8.5-8.5 3 3L12 18l-4 1z M14 9l3 3"/>'),
  ruler: gl('<g transform="rotate(-35 12 12)"><rect x="2" y="8.5" width="18" height="7" rx="2"/><path d="M6.5 8.5v3 M10 8.5v2 M13.5 8.5v3 M17 8.5v2"/></g>'),
  cover: gl('<path d="M6 8h12 M6 16h12 M6 8l-2 2 2 2-2 2 2 2 M18 8l2 2-2 2 2 2-2 2 M9.5 12h5"/>'),
}
for (const [k, d] of Object.entries(ANDROID)) all.push(['a_' + k, white(mat(d))])
for (const [k, d] of Object.entries(AGLYPH)) all.push(['ag_' + k, white(d)])

let out = '// Erzeugt von tools/gen-icons.ts aus kritzel-web/src/icons.ts und main.ts – nicht von Hand ändern.\n\n'
out += 'pub fn svg(name: &str) -> Option<&\'static str> {\n    Some(match name {\n'
for (const [k, s] of all) out += `        ${JSON.stringify(k)} => r##"${s}"##,\n`
out += '        _ => return None,\n    })\n}\n'
fs.writeFileSync(path.join(here, '../src/icons_gen.rs'), out)
console.log(`${all.length} Symbole`)
