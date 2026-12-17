//! Math mode: turns handwritten fraction bars, root signs and double underlines into clean
//! strokes. Based on `MathAssist.kt` of the legacy Android app.
//!
//! The core only knows point lists `x, y, pressure` in page points (A4 = 595 wide, y grows downward). It returns a
//! [`Plan`] that the host applies as one undo step. The host takes pen, color and width from the
//! replaced stroke.
//!
//! Deliberate deviation: instead of the global fields `lastNote`/`signReject`, [`process`] and [`analyze_sign_why`]
//! return the reason for the rejection as a return value.

use crate::stroke_template::{Sample, TemplateSet};
use std::collections::HashSet;

const ON_AXIS: f32 = 5.5; // minus-like strokes this close to the fraction bar lie on the math axis
const MIN_BAR: f32 = 10.0;
const BAR_FLAT: f32 = 0.14; // height/width of the bounding box
const BAR_PATH: f32 = 1.3; // path length/width
const BAR_MAX_OVER: f32 = 2.6; // drawn stroke at most this much longer than the writing
const BAR_MAX_ADJ: f32 = 10.0; // the same when the writing sits right at the stroke
const MIN_ROOT_H: f32 = 4.0;
const OVERBAR_JITTER: f32 = 0.15; // share of the overbar's jitter that is kept
const OVERBAR_BOW_MAX: f32 = 0.03; // largest arc of the overbar relative to its length
/// Largest extent (page points) of an i/j dot.
const TINY_DOT: f32 = 4.0;
const UL_MIN_GAP: f32 = 1.5; // minimum distance between the two lines
const UL_MAX_TILT: f64 = 5.0; // each line inclined at most this much (degrees)
const UL_MAX_DIFF: f64 = 3.0; // the two lines' inclinations differ at most this much (degrees)

// Clean root sign relative to the height h; origin = top corner, y down.
const SIGN_X: [f32; 4] = [-0.46, -0.38, -0.27, 0.0];
const SIGN_Y: [f32; 4] = [0.58, 0.50, 1.00, 0.0];

/// An existing or new stroke: points as x, y, pressure.
#[derive(Clone, Debug, PartialEq)]
pub struct Ink {
    pub id: String,
    pub pts: Vec<f32>,
    pub l: f32,
    pub t: f32,
    pub r: f32,
    pub b: f32,
}

impl Ink {
    pub fn new(id: &str, pts: Vec<f32>) -> Ink {
        let (mut l, mut t, mut r, mut b) = (f32::MAX, f32::MAX, -f32::MAX, -f32::MAX);
        for p in pts.as_chunks::<3>().0 {
            l = l.min(p[0]);
            r = r.max(p[0]);
            t = t.min(p[1]);
            b = b.max(p[1]);
        }
        if l > r {
            (l, t, r, b) = (0.0, 0.0, 0.0, 0.0);
        }
        Ink {
            id: id.into(),
            pts,
            l,
            t,
            r,
            b,
        }
    }
    pub fn cx(&self) -> f32 {
        (self.l + self.r) / 2.0
    }
    pub fn cy(&self) -> f32 {
        (self.t + self.b) / 2.0
    }
}

/// Already adjusted fraction bar (horizontal from `x1` to `x2` at height `y`).
#[derive(Clone, Debug, PartialEq)]
pub struct BarRef {
    pub id: String,
    pub x1: f32,
    pub y: f32,
    pub x2: f32,
}

/// Already adjusted root: top edge of the sign (`tx`, `top`), baseline `base`, overbar up to `end_x`.
#[derive(Clone, Debug, PartialEq)]
pub struct RootRef {
    pub id: String,
    pub tx: f32,
    pub top: f32,
    pub base: f32,
    pub end_x: f32,
}

/// A result. `is_root = false`: fraction bar (`pts` = x1, y1, x2, y2) or, with `is_stroke`, a hand stroke
/// (x, y, pressure). `is_root = true`: root as a polyline, `meta` = tx, top, base, endX.
/// `replaces`: stroke that is replaced by it (`None` = only the new stroke).
#[derive(Clone, Debug, PartialEq)]
pub struct Out {
    pub is_root: bool,
    pub pts: Vec<f32>,
    pub meta: Vec<f32>,
    pub replaces: Option<String>,
    pub is_stroke: bool,
}

/// `keep_new`: the new stroke stays as well (it was ordinary writing).
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub outs: Vec<Out>,
    pub keep_new: bool,
    pub remove: Vec<String>,
    /// Which symbol was created, if it is one of the comparison symbols (for switching on/off in the menu).
    pub sign: CompareSign,
}

/// Comparison symbols that math mode builds from strokes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CompareSign {
    #[default]
    None,
    /// Equals sign (two strokes).
    Equals,
    /// ≥ or ≤ (angle with a bar).
    Compare,
    /// Gleichpfeil ⇒.
    Implies,
}

fn plan(outs: Vec<Out>, keep_new: bool) -> Plan {
    Plan {
        outs,
        keep_new,
        remove: vec![],
        sign: CompareSign::None,
    }
}

fn hypot(a: f32, b: f32) -> f32 {
    a.hypot(b)
}

// ---------- Einstieg ----------

/// Checks the stroke `s` that was just lifted. `ink` are the surrounding strokes (may contain `s`), `bars`/`roots` the
/// elements already adjusted in this session, `locked` adjusted underlines. Result: plan (or `None`
/// if there is nothing to do) and a hint why nothing was adjusted (for debugging on the device).
pub fn process(
    s: &Ink,
    ink: &[Ink],
    bars: &[BarRef],
    roots: &[RootRef],
    locked: &HashSet<String>,
) -> (Option<Plan>, Option<String>) {
    process_with(s, ink, bars, roots, locked, &TemplateSet::new())
}

/// Like [`process`], taught by the user's own examples: a root sign the rules reject is still taken if it resembles an
/// example of "ROOT", and one the user rejected ("not a root") is left alone.
pub fn process_with(
    s: &Ink,
    ink: &[Ink],
    bars: &[BarRef],
    roots: &[RootRef],
    locked: &HashSet<String>,
    templates: &TemplateSet,
) -> (Option<Plan>, Option<String>) {
    if s.pts.len() < 6 {
        return (None, None);
    }
    let mut known: HashSet<&str> = bars.iter().map(|b| b.id.as_str()).collect();
    known.extend(roots.iter().map(|r| r.id.as_str()));
    known.extend(locked.iter().map(String::as_str));
    let flat = straight_bar(&s.pts);

    if let Some(flat) = flat {
        // 1. overbar of an already adjusted root extended
        for r in roots {
            let h = r.base - r.top;
            if (flat[2] - r.top).abs() <= 0.20 * h + 1.0
                && flat[0] >= r.tx - 0.22 * h
                && flat[0] <= r.end_x + 0.22 * h
                && flat[1] > r.end_x + 0.15 * h
            {
                let end = flat[1];
                let Some(src) = ink.iter().find(|i| i.id == r.id) else {
                    continue;
                };
                let rad = radicand(r.tx, r.top, r.base, end, ink, Some(&s.id), Some(&r.id));
                return (
                    Some(plan(
                        vec![root_out(
                            &src.pts,
                            r.tx,
                            r.top,
                            r.base,
                            end,
                            &rad,
                            Some(&r.id),
                        )],
                        false,
                    )),
                    None,
                );
            }
        }
        // 2. sign and overbar in two strokes
        if let Some((under, sg)) = sign_under(&flat, ink, &known, &s.id, templates) {
            let end = flat[1];
            let rad = radicand(sg.tx, sg.ty, sg.by, end, ink, Some(&s.id), Some(&under.id));
            return (
                Some(plan(
                    vec![root_out(
                        &under.pts,
                        sg.tx,
                        sg.ty,
                        sg.by,
                        end,
                        &rad,
                        Some(&under.id),
                    )],
                    false,
                )),
                None,
            );
        }
        // 2b. Double underline
        if let Some(dbl) = double_underline(s, &flat, ink, &known) {
            return (Some(dbl), None);
        }
        // 3. Bruchstrich
        if let Some(fit) = fit_bar(&flat, ink, &s.id, true, s) {
            return (Some(plan(vec![bar_out(&fit, None)], false)), None);
        }
        if let Some(eq) = equals_sign(s, &flat, ink, &known) {
            return (Some(eq), None);
        }
        if let Some(cmp) = compare_sign(s, ink, &known) {
            return (Some(cmp), None);
        }
        let gap = 60f32.min(22f32.max(0.6 * (flat[1] - flat[0])));
        let up = side(flat[0], flat[1], flat[2], ink, &s.id, true, gap).is_some();
        let dn = side(flat[0], flat[1], flat[2], ink, &s.id, false, gap).is_some();
        let note = match (up, dn) {
            (false, false) => "Mathe: Strich waagrecht, aber weder oben noch unten Schrift gefunden",
            (false, true) => "Mathe: Strich waagrecht, oben fehlt Schrift (noch)",
            (true, false) => "Mathe: Strich unter Schrift; ein zweiter Strich darunter ergibt Doppelunterstreichung",
            (true, true) => "Mathe: Strich ist viel länger als die Schrift, bleibt Linie",
        };
        return (None, Some(note.into()));
    }

    // 3a. equals sign: also slanted, not exactly parallel strokes
    if let Some(sf) = loose_bar(&s.pts) {
        if let Some(eq) = equals_sign(s, &sf, ink, &known) {
            return (Some(eq), None);
        }
    }
    // 3b. greater/less sign with a bar below (≥, ≤) and double arrow (⇒)
    if let Some(sign) = implies_sign(s, ink).or_else(|| compare_sign(s, ink, &known)) {
        return (Some(sign), None);
    }

    // 4. Wurzelzeichen
    let sign = analyze_sign_with(&s.pts, templates);
    if let Some(sign) = sign.filter(|g| g.bar_end.is_none()) {
        // root sign after an existing long stroke: the stroke is its overbar
        for c in ink {
            if c.id == s.id || known.contains(c.id.as_str()) {
                continue;
            }
            let Some(cf) = straight_bar(&c.pts) else {
                continue;
            };
            if !bar_fits(&cf, &sign) {
                continue;
            }
            let end = cf[1];
            let rad = radicand(
                sign.tx,
                sign.ty,
                sign.by,
                end,
                ink,
                Some(&s.id),
                Some(&c.id),
            );
            let mut p = plan(
                vec![root_out(&s.pts, sign.tx, sign.ty, sign.by, end, &rad, None)],
                false,
            );
            p.remove = vec![c.id.clone()];
            return (Some(p), None);
        }
    }
    if let Some(
        sign @ Sign {
            bar_end: Some(end), ..
        },
    ) = sign
    {
        let rad = radicand(sign.tx, sign.ty, sign.by, end, ink, Some(&s.id), None);
        return (
            Some(plan(
                vec![root_out(&s.pts, sign.tx, sign.ty, sign.by, end, &rad, None)],
                false,
            )),
            None,
        );
    }

    // 5. ordinary writing: update already adjusted and still open symbols nearby
    let mut outs = Vec::new();
    let mut used: HashSet<String> = HashSet::new();
    let mut remove_extra = Vec::new();
    for r in roots {
        let h = r.base - r.top;
        // only writing under the overbar adjusts the root
        if s.cx() < r.tx - 0.1 * h || s.cx() > r.end_x + 0.1 * h {
            continue;
        }
        if s.cy() < r.top - 0.1 * h || s.cy() > r.base + 0.25 * h {
            continue;
        }
        let Some(src) = ink.iter().find(|i| i.id == r.id) else {
            continue;
        };
        let rad = radicand(r.tx, r.top, r.base, r.end_x, ink, None, Some(&r.id));
        if !rad.iter().any(|i| i.id == s.id) {
            continue;
        }
        outs.push(root_out(
            &src.pts,
            r.tx,
            r.top,
            r.base,
            r.end_x,
            &rad,
            Some(&r.id),
        ));
        used.insert(r.id.clone());
    }
    for b in bars {
        let Some(f) = fit_bar(&[b.x1, b.x2, b.y], ink, &b.id, false, s) else {
            continue;
        };
        if (f[0] - b.x1).abs() < 0.5 && (f[2] - b.x2).abs() < 0.5 {
            continue;
        }
        outs.push(bar_out(&f, Some(&b.id)));
        used.insert(b.id.clone());
    }
    for c in ink {
        if c.id == s.id || known.contains(c.id.as_str()) || used.contains(&c.id) {
            continue;
        }
        if c.r < s.l - 160.0 || c.l > s.r + 160.0 || c.b < s.t - 160.0 || c.t > s.b + 160.0 {
            continue;
        }
        let Some(cf) = straight_bar(&c.pts) else {
            continue;
        };
        // a stroke over a root sign without an overbar is its overbar, not a fraction bar
        if let Some((under, sg)) = sign_under(&cf, ink, &known, &c.id, templates) {
            if !used.contains(&under.id) {
                let end = cf[1];
                let rad = radicand(sg.tx, sg.ty, sg.by, end, ink, Some(&c.id), Some(&under.id));
                outs.push(root_out(
                    &under.pts,
                    sg.tx,
                    sg.ty,
                    sg.by,
                    end,
                    &rad,
                    Some(&under.id),
                ));
                used.insert(under.id.clone());
                used.insert(c.id.clone());
                remove_extra.push(c.id.clone());
                continue;
            }
        }
        let Some(f) = fit_bar(&cf, ink, &c.id, true, s) else {
            continue;
        };
        outs.push(bar_out(&f, Some(&c.id)));
        used.insert(c.id.clone());
    }
    if outs.is_empty() {
        (None, None)
    } else {
        (
            Some(Plan {
                outs,
                keep_new: true,
                remove: remove_extra,
                sign: CompareSign::None,
            }),
            None,
        )
    }
}

// ---------- Bruchstrich ----------

/// Almost horizontal, straight stroke: x left, x right, average height. Otherwise `None`.
pub fn straight_bar(p: &[f32]) -> Option<[f32; 3]> {
    let n = p.len() / 3;
    if n < 2 {
        return None;
    }
    let (mut l, mut r, mut t, mut b) = (f32::MAX, -f32::MAX, f32::MAX, -f32::MAX);
    let (mut sum_y, mut path) = (0f32, 0f32);
    for i in 0..n {
        let (x, y) = (p[i * 3], p[i * 3 + 1]);
        l = l.min(x);
        r = r.max(x);
        t = t.min(y);
        b = b.max(y);
        sum_y += y;
        if i > 0 {
            path += hypot(x - p[i * 3 - 3], y - p[i * 3 - 2]);
        }
    }
    let w = r - l;
    if w < MIN_BAR || b - t > 3.5f32.max(BAR_FLAT * w) || path > BAR_PATH * w {
        return None;
    }
    Some([l, r, sum_y / n as f32])
}

/// Adjusts a fraction bar: horizontal, as long as the writing above and below. `bar` = x left, x right, y.
/// `None` if there is no writing on one side or the stroke is more of a line. `must` must belong to the writing.
/// Result: x1, y, x2.
fn fit_bar(
    bar: &[f32],
    ink: &[Ink],
    self_id: &str,
    check_over: bool,
    must: &Ink,
) -> Option<[f32; 3]> {
    let len = bar[1] - bar[0];
    let y = bar[2];
    let gap = 60f32.min(22f32.max(0.6 * len));
    let ups = side_clusters(bar[0], bar[1], y, ink, self_id, true, gap);
    let dns = side_clusters(bar[0], bar[1], y, ink, self_id, false, gap);
    if ups.is_empty() || dns.is_empty() {
        return None;
    }
    // Choose the pair with the largest absolute horizontal overlap.
    let (mut up, mut dn) = (ups[0], dns[0]);
    let mut best = -f32::MAX;
    for u in &ups {
        for d in &dns {
            let ov = u[1].min(d[1]) - u[0].max(d[0]);
            let score = if ov >= 0.0 { ov } else { ov / 100.0 };
            if score > best {
                best = score;
                up = *u;
                dn = *d;
            }
        }
    }
    let mut x1 = up[0].min(dn[0]);
    let mut x2 = up[1].max(dn[1]);
    // A numerator or denominator written with spaces ("x² + 1") falls into several groups: the stroke covers every
    // group whose middle lies under it, not only the pair with the largest overlap (user report 2026-11-19).
    for c in ups.iter().chain(&dns) {
        let middle = 0.5 * (c[0] + c[1]);
        if middle >= bar[0] && middle <= bar[1] {
            x1 = x1.min(c[0]);
            x2 = x2.max(c[1]);
        }
    }
    let adjacent = up[2] <= 2.0 * up[3] + 6.0 && dn[2] <= 2.0 * dn[3] + 6.0;
    if check_over && len > (if adjacent { BAR_MAX_ADJ } else { BAR_MAX_OVER }) * (x2 - x1) {
        return None;
    }
    if must.id != self_id
        && (must.r < x1 - 1.0
            || must.l > x2 + 1.0
            || (must.cy() - y).abs() > gap + (must.b - must.t))
    {
        return None;
    }
    let pad = (0.12 * (x2 - x1)).clamp(3.0, 8.0);
    Some([x1 - pad, y, x2 + pad])
}

/// Writing on one side of the stroke: only the directly adjacent line, split into connected groups.
/// Each group: x left, x right, distance to the stroke, line height.
fn side_clusters(
    bx1: f32,
    bx2: f32,
    y: f32,
    ink: &[Ink],
    self_id: &str,
    above: bool,
    gap: f32,
) -> Vec<[f32; 4]> {
    // A "j" (or "i") next to the fraction: the dot sits in the numerator line, the stem starts at the fraction bar and
    // reaches into the denominator line (bug list 2026-11-12). Neither belongs to the numerator or denominator.
    let is_dot = |c: &Ink| c.r - c.l <= TINY_DOT && c.b - c.t <= TINY_DOT;
    let j_part = |c: &Ink| -> bool {
        if is_dot(c) {
            // Dot above the line, directly below it a stem that starts at the line.
            c.b <= y + 1.0
                && ink.iter().any(|k| {
                    k.id != c.id
                        && !is_dot(k)
                        && k.t >= y - 4.0
                        && k.t <= y + 0.5 * gap
                        && k.b - k.t >= 2.0 * TINY_DOT
                        && k.cx() >= c.l - 0.7 * (k.r - k.l) - 2.0
                        && k.cx() <= c.r + 0.7 * (k.r - k.l) + 2.0
                        && (k.t - c.b) <= 3.0 * gap
                })
        } else {
            // Stem below the line with a small dot above it.
            c.t >= y - 4.0
                && c.t <= y + 0.5 * gap
                && c.b - c.t >= 2.0 * TINY_DOT
                && ink.iter().any(|d| {
                    d.id != c.id
                        && is_dot(d)
                        && d.b <= y + 1.0
                        && (c.t - d.b) <= 3.0 * gap
                        && c.cx() >= d.l - 0.7 * (c.r - c.l) - 2.0
                        && c.cx() <= d.r + 0.7 * (c.r - c.l) + 2.0
                })
        }
    };
    let in_band = |c: &Ink| -> bool {
        // Thin horizontal stroke near the bar height: on the math axis, no writing above/below.
        if c.b - c.t <= 3.5 && (c.cy() - y).abs() <= ON_AXIS && c.r - c.l >= 5.0 {
            return false;
        }
        if j_part(c) {
            return false;
        }
        if above {
            c.b <= y + 4.0 && c.b >= y - gap && c.t >= y - 3.0 * gap
        } else {
            c.t >= y - 4.0 && c.t <= y + gap && c.b <= y + 3.0 * gap
        }
    };
    // Nearest writing that lies horizontally above/below the stroke
    let mut nearest: Option<&Ink> = None;
    for c in ink {
        if c.id == self_id || !in_band(c) || c.r <= bx1 || c.l >= bx2 {
            continue;
        }
        let better = match nearest {
            None => true,
            Some(n) => {
                if above {
                    c.b > n.b
                } else {
                    c.t < n.t
                }
            }
        };
        if better {
            nearest = Some(c);
        }
    }
    let Some(first) = nearest else {
        return vec![];
    };
    let row_h = (first.b - first.t).max(10.0);
    let first_h = (first.b - first.t).max(4.0); // actual height, without the minimum line
    let in_row = |c: &Ink| -> bool {
        if (c.cy() - first.cy()).abs() > 0.8 * row_h {
            return false;
        }
        let overlap = c.b.min(first.b) - c.t.max(first.t);
        let smaller = (c.b - c.t).min(first.b - first.t).max(0.2);
        overlap >= 0.5 * smaller
    };
    let mut members: Vec<&Ink> = vec![first];
    let mut taken: HashSet<&str> = HashSet::from([first.id.as_str()]);
    for c in ink {
        if c.id == self_id
            || taken.contains(c.id.as_str())
            || !in_band(c)
            || !in_row(c)
            || c.r <= bx1
            || c.l >= bx2
        {
            continue;
        }
        members.push(c);
        taken.insert(&c.id);
    }
    // Symbols of one numerator are often a full letter height apart ("x² + 1"); a smaller step left the "1" outside
    // and the bar did not grow with it (user report 2026-11-19).
    let step = row_h.max(6.0);
    let mut l = members.iter().map(|m| m.l).fold(f32::MAX, f32::min);
    let mut r = members.iter().map(|m| m.r).fold(-f32::MAX, f32::max);
    let mut grew = true;
    let mut rounds = 0;
    while grew && rounds < 4 {
        grew = false;
        rounds += 1;
        for c in ink {
            if c.id == self_id || taken.contains(c.id.as_str()) || !in_band(c) || !in_row(c) {
                continue;
            }
            // Neighbors that are clearly larger or sit lower/higher are another line (e.g. the
            // base line next to a small fraction in the exponent), not part of the numerator/denominator.
            // A taller digit or capital standing on the same base line ("x²+1") does belong to it.
            let same_base = (c.b - first.b).abs() <= 0.3 * first_h && c.b - c.t <= 2.5 * first_h;
            if !same_base
                && (c.b - c.t > 1.6 * first_h || (c.cy() - first.cy()).abs() > 0.5 * first_h)
            {
                continue;
            }
            if c.l <= r + step && c.r >= l - step {
                members.push(c);
                taken.insert(&c.id);
                l = l.min(c.l);
                r = r.max(c.r);
                grew = true;
            }
        }
    }
    members.sort_by(|a, b| a.l.total_cmp(&b.l));
    let dist = (if above { y - first.b } else { first.t - y }).max(0.0);
    let mut clusters = Vec::new();
    let (mut cl, mut cr) = (members[0].l, members[0].r);
    for m in &members[1..] {
        if m.l > cr + step {
            clusters.push([cl, cr, dist, row_h]);
            cl = m.l;
            cr = m.r;
        } else {
            cr = cr.max(m.r);
        }
    }
    clusters.push([cl, cr, dist, row_h]);
    clusters
}

/// All groups of one side united into one range (x left, x right, distance, line height).
fn side(
    bx1: f32,
    bx2: f32,
    y: f32,
    ink: &[Ink],
    self_id: &str,
    above: bool,
    gap: f32,
) -> Option<[f32; 4]> {
    let cs = side_clusters(bx1, bx2, y, ink, self_id, above, gap);
    let first = cs.first()?;
    let l = cs.iter().map(|c| c[0]).fold(f32::MAX, f32::min);
    let r = cs.iter().map(|c| c[1]).fold(-f32::MAX, f32::max);
    Some([l, r, first[2], first[3]])
}

fn bar_out(f: &[f32; 3], replaces: Option<&str>) -> Out {
    Out {
        is_root: false,
        pts: vec![f[0], f[1], f[2], f[1]],
        meta: vec![],
        replaces: replaces.map(str::to_string),
        is_stroke: false,
    }
}

// ---------- Double underline ----------

fn double_underline(s: &Ink, sf: &[f32; 3], ink: &[Ink], known: &HashSet<&str>) -> Option<Plan> {
    for c in ink {
        if c.id == s.id || known.contains(c.id.as_str()) {
            continue;
        }
        let Some(cf) = straight_bar(&c.pts) else {
            continue;
        };
        let overlap = sf[1].min(cf[1]) - sf[0].max(cf[0]);
        let shorter = (sf[1] - sf[0]).min(cf[1] - cf[0]);
        let longer = (sf[1] - sf[0]).max(cf[1] - cf[0]);
        if overlap < 0.6 * shorter || shorter < 0.6 * longer {
            continue;
        }
        if (sf[0] - cf[0]).abs() > 0.25 * longer || (sf[1] - cf[1]).abs() > 0.25 * longer {
            continue;
        }
        let (ang_s, ang_c) = (tilt_deg(&s.pts), tilt_deg(&c.pts));
        if ang_s.abs() > UL_MAX_TILT
            || ang_c.abs() > UL_MAX_TILT
            || (ang_s - ang_c).abs() > UL_MAX_DIFF
        {
            continue;
        }
        let (yu, yl) = (sf[2].min(cf[2]), sf[2].max(cf[2]));
        let gap_y = yl - yu;
        let (x1, x2) = ((sf[0] + cf[0]) / 2.0, (sf[1] + cf[1]) / 2.0);
        let len = x2 - x1;
        let rest: Vec<Ink> = ink
            .iter()
            .filter(|i| i.id != s.id && i.id != c.id)
            .cloned()
            .collect();
        let Some(above) = side(x1, x2, yu, &rest, "", true, 22f32.max(30.0)) else {
            continue;
        };
        let row_h = above[3];
        if above[2] > 1.2 * row_h + 4.0 {
            continue; // writing must sit directly above the upper line
        }
        if gap_y < UL_MIN_GAP || gap_y > 0.9 * row_h + 4.0 {
            continue;
        }
        if len < 12f32.max(row_h) {
            continue; // shorter than a digit: more likely an equals sign
        }
        if side(x1, x2, yl, &rest, "", false, 1.2 * row_h + 4.0).is_some() {
            continue;
        }
        let mid = (yu + yl) / 2.0;
        let sp = gap_y.clamp(2.0, 0.6 * row_h + 2.0);
        let s_is_upper = sf[2] <= cf[2];
        let (upper, lower) = if s_is_upper { (s, c) } else { (c, s) };
        let shared = (line_bow(&upper.pts) + line_bow(&lower.pts)) / 2.0;
        let mk = |src: &Ink, y: f32| Out {
            is_root: false,
            pts: smooth_line(&src.pts, x1, x2, y, shared),
            meta: vec![],
            replaces: (src.id == c.id).then(|| c.id.clone()),
            is_stroke: true,
        };
        return Some(plan(
            vec![mk(upper, mid - sp / 2.0), mk(lower, mid + sp / 2.0)],
            false,
        ));
    }
    None
}

/// Puts an almost horizontal hand stroke at `y_target` between `x1` and `x2`: x is stretched, the height smoothed
/// as a parabola (`OVERBAR_JITTER` of the jitter remains), the original's points and pressure stay.
fn smooth_line(src: &[f32], x1: f32, x2: f32, y_target: f32, bow: f32) -> Vec<f32> {
    let n = src.len() / 3;
    let (mut l, mut r, mut sum_y) = (f32::MAX, -f32::MAX, 0f32);
    for p in src.as_chunks::<3>().0 {
        l = l.min(p[0]);
        r = r.max(p[0]);
        sum_y += p[1];
    }
    let w = (r - l).max(1e-3);
    let mean = sum_y / n as f32;
    let ts: Vec<f32> = src
        .as_chunks::<3>()
        .0
        .iter()
        .map(|p| ((p[0] - l) / w).clamp(0.0, 1.0))
        .collect();
    let ys: Vec<f32> = src.as_chunks::<3>().0.iter().map(|p| p[1] - mean).collect();
    let q = quad_fit(&ts, &ys);
    let len = x2 - x1;
    let max_bow = OVERBAR_BOW_MAX * len + 0.6;
    let c = if bow.abs() / 4.0 > max_bow {
        bow.signum_kotlin() * 4.0 * max_bow
    } else {
        bow
    };
    let mut out = Vec::with_capacity(n * 3);
    for i in 0..n {
        let t = ts[i];
        let fit = q[0] + q[1] * t + q[2] * t * t;
        out.extend([
            x1 + t * len,
            y_target + c * (t * t - t) + OVERBAR_JITTER * (ys[i] - fit),
            src[i * 3 + 2],
        ]);
    }
    densify(&out, 6.0)
}

/// Kotlin: `if (bow < 0f) -1f else 1f`.
trait SignumKotlin {
    fn signum_kotlin(self) -> f32;
}
impl SignumKotlin for f32 {
    fn signum_kotlin(self) -> f32 {
        if self < 0.0 {
            -1.0
        } else {
            1.0
        }
    }
}

/// Curvature of a hand stroke as parabola coefficient `c` of the form `c·(t² − t)`; sign = direction.
fn line_bow(src: &[f32]) -> f32 {
    let n = src.len() / 3;
    let (mut l, mut r, mut sum_y) = (f32::MAX, -f32::MAX, 0f32);
    for p in src.as_chunks::<3>().0 {
        l = l.min(p[0]);
        r = r.max(p[0]);
        sum_y += p[1];
    }
    let w = (r - l).max(1e-3);
    let mean = sum_y / n as f32;
    let ts: Vec<f32> = src
        .as_chunks::<3>()
        .0
        .iter()
        .map(|p| ((p[0] - l) / w).clamp(0.0, 1.0))
        .collect();
    let ys: Vec<f32> = src.as_chunks::<3>().0.iter().map(|p| p[1] - mean).collect();
    quad_fit(&ts, &ys)[2]
}

/// Inclination of an almost horizontal stroke in degrees (fitted line), positive = toward the bottom right.
fn tilt_deg(p: &[f32]) -> f64 {
    let n = p.len() / 3;
    let (mut mx, mut my) = (0f64, 0f64);
    for q in p.as_chunks::<3>().0 {
        mx += q[0] as f64;
        my += q[1] as f64;
    }
    mx /= n as f64;
    my /= n as f64;
    let (mut sxx, mut sxy) = (0f64, 0f64);
    for q in p.as_chunks::<3>().0 {
        let dx = q[0] as f64 - mx;
        sxx += dx * dx;
        sxy += dx * (q[1] as f64 - my);
    }
    if sxx < 1e-9 {
        0.0
    } else {
        sxy.atan2(sxx).to_degrees()
    }
}

// ---------- Wurzel ----------

/// Root sign without its own overbar for which the horizontal stroke `flat` fits as an overbar.
fn sign_under<'a>(
    flat: &[f32; 3],
    ink: &'a [Ink],
    known: &HashSet<&str>,
    exclude: &str,
    templates: &TemplateSet,
) -> Option<(&'a Ink, Sign)> {
    let mut best: Option<(&Ink, Sign)> = None;
    let mut best_d = f32::MAX;
    for c in ink {
        if c.id == exclude || known.contains(c.id.as_str()) {
            continue;
        }
        let Some(sg) = analyze_sign_with(&c.pts, templates) else {
            continue;
        };
        if sg.bar_end.is_some() || !bar_fits(flat, &sg) {
            continue;
        }
        let d = (flat[2] - sg.ty).abs();
        if d < best_d {
            best_d = d;
            best = Some((c, sg));
        }
    }
    best
}

/// A separate overbar must start near the peak and extend clearly to the right.
fn bar_fits(flat: &[f32; 3], sg: &Sign) -> bool {
    let h = sg.by - sg.ty;
    (sg.tx - flat[0]).abs() <= 0.25 * h + 0.75
        && (sg.ty - flat[2]).abs() <= 0.23 * h + 0.75
        && flat[1] - sg.tx >= 0.55 * h
}

/// Recognized handwritten root sign. (`tx`, `ty`) = top corner, `by` = low point, `bar_end` = end of the overbar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sign {
    pub tx: f32,
    pub ty: f32,
    pub by: f32,
    pub has_hook: bool,
    pub bar_end: Option<f32>,
}

pub fn analyze_sign(p: &[f32]) -> Option<Sign> {
    analyze_sign_why(p).ok()
}

/// [`analyze_sign`] with the user's examples. Without examples this is the same call. With them, a stroke the rules
/// refuse is read leniently if it resembles a taught "ROOT", and a root the user rejected is refused.
pub fn analyze_sign_with(p: &[f32], templates: &TemplateSet) -> Option<Sign> {
    let strict = analyze_sign(p);
    if templates.is_empty() {
        return strict;
    }
    let sample = Sample::from_xyp(p)?;
    if strict.is_some() {
        return (!templates.rejects(&sample, "ROOT")).then_some(strict?);
    }
    if templates.recognize(&sample)?.label != "ROOT" {
        return None;
    }
    lenient_sign(p)
}

/// Geometry of a stroke that is known to be a root sign (an example says so) but crooked for the rules: low point and
/// peak as [`locate`] finds them (the same the clean-up uses), the overbar as far as there is one.
fn lenient_sign(p: &[f32]) -> Option<Sign> {
    let (ib, it) = locate(p)?;
    let n = p.len() / 3;
    let (tx, ty, by) = (p[it * 3], p[it * 3 + 1], p[ib * 3 + 1]);
    if by - ty < MIN_ROOT_H {
        return None;
    }
    let ex = (it..n).map(|i| p[i * 3]).fold(f32::MIN, f32::max);
    Some(Sign {
        tx,
        ty,
        by,
        has_hook: false,
        bar_end: (ex - tx >= 0.55 * (by - ty)).then_some(ex),
    })
}

/// Like [`analyze_sign`], with the reason for the rejection.
pub fn analyze_sign_why(p: &[f32]) -> Result<Sign, &'static str> {
    let n = p.len() / 3;
    if n < 5 {
        return Err("zu wenige Punkte");
    }
    let mut xy = Vec::with_capacity(n * 2);
    let mut path = 0f32;
    for i in 0..n {
        xy.push(p[i * 3]);
        xy.push(p[i * 3 + 1]);
        if i > 0 {
            path += hypot(xy[i * 2] - xy[i * 2 - 2], xy[i * 2 + 1] - xy[i * 2 - 1]);
        }
    }
    if path < 6.0 {
        return Err("zu kurz");
    }
    let keep = rdp(&xy, 0.5f32.max(0.035 * path));
    let k = keep.len() - 1;
    if k < 2 {
        return Err("zu wenige Ecken");
    }
    let vx = |i: usize| xy[keep[i] * 2];
    let vy = |i: usize| xy[keep[i] * 2 + 1];

    // Low point: lowest inner corner point
    let (mut bi, mut by) = (0usize, -f32::MAX);
    for i in 1..k {
        if vy(i) > by {
            by = vy(i);
            bi = i;
        }
    }
    if bi < 1 {
        return Err("kein Tiefpunkt");
    }
    let bx = vx(bi);

    // Peak: first corner after the low point after which it continues flat to the right
    let mut ti = None;
    for i in bi + 1..=k {
        if i == k {
            ti = Some(i);
            break;
        }
        let (dx, dy) = (vx(i + 1) - vx(i), vy(i + 1) - vy(i));
        if dx > 0.0 && dy.abs() < 0.35 * dx {
            ti = Some(i);
            break;
        }
    }
    let ti = ti.ok_or("keine Spitze")?;
    let (tx, ty) = (vx(ti), vy(ti));
    let h = by - ty;
    if h < MIN_ROOT_H {
        return Err("zu niedrig 2");
    }

    // Upstroke: to the top right, steep
    let up_dx = tx - bx;
    let up_len = hypot(up_dx, ty - by);
    let up_ang = ((by - ty) as f64).atan2(up_dx as f64).to_degrees();
    if !(43.0..=94.0).contains(&up_ang) {
        return Err("Aufstrich Winkel");
    }

    // Downstroke: corner before the low point, at least 25 % of the height above the low point
    let ai = (0..bi)
        .rev()
        .find(|&i| by - vy(i) >= 0.25 * h)
        .ok_or("kein Abstrich")?;
    let (ax, ay) = (vx(ai), vy(ai));
    let dn_dx = bx - ax;
    let dn_len = hypot(dn_dx, by - ay);
    if dn_dx < -0.4 * dn_len {
        return Err("Abstrich nach links");
    }
    if dn_len < 0.20 * up_len || dn_len > 0.82 * up_len {
        return Err("Abstrich Länge");
    }
    if ay - ty < 0.24 * h {
        return Err("Abstrich unter Spitze");
    }

    // Upstroke almost straight, the path does not cross itself
    for i in keep[bi]..=keep[ti] {
        if dist_to_segment(xy[i * 2], xy[i * 2 + 1], bx, by, tx, ty) > 0.12 * up_len {
            return Err("Aufstrich gekrümmt");
        }
    }
    if largest_loop(&xy) > 0.05 * h * h {
        return Err("Schleife/Selbstkreuzung");
    }

    // Overbar (optional)
    let mut bar_end = None;
    if ti < k {
        let mut ei = ti;
        for i in ti..=k {
            if vx(i) > vx(ei) {
                ei = i;
            }
        }
        let ex = vx(ei);
        if ex - tx < 0.55 * h {
            return Err("Überstrich zu kurz");
        }
        for i in ti..=ei {
            if (vy(i) - ty).abs() > 0.15 * (vx(i) - tx) + 0.10 * h + 0.75 {
                return Err("Überstrich nicht waagrecht");
            }
        }
        if k - ei > 2 {
            return Err("zu viele Ecken nach Überstrich");
        }
        for i in ei + 1..=k {
            if vy(i) < ty - 0.20 * h || vy(i) > ty + 0.65 * h || vx(i) < ex - 0.25 * h {
                return Err("Endhaken falsch");
            }
        }
        bar_end = Some(ex);
    }
    Ok(Sign {
        tx,
        ty,
        by,
        has_hook: ai > 0,
        bar_end,
    })
}

/// Writing under the overbar: strokes right of the sign whose center lies between the top edge and the baseline.
fn radicand<'a>(
    tx: f32,
    top: f32,
    base: f32,
    end_x: f32,
    ink: &'a [Ink],
    skip_a: Option<&str>,
    skip_b: Option<&str>,
) -> Vec<&'a Ink> {
    let h = base - top;
    let skipped = |c: &Ink| Some(c.id.as_str()) == skip_a || Some(c.id.as_str()) == skip_b;
    ink.iter()
        .filter(|c| !skipped(c))
        .filter(|c| c.l >= tx - 0.15 * h && c.cx() <= end_x + 0.1 * h)
        .filter(|c| c.cy() >= top - 0.1 * h && c.cy() <= base + 0.25 * h)
        .collect()
}

/// Final geometry (with writing: tight around the writing, otherwise as drawn) and the polyline.
fn root_out(
    src: &[f32],
    tx: f32,
    top: f32,
    base: f32,
    end_x: f32,
    rad: &[&Ink],
    replaces: Option<&str>,
) -> Out {
    let (mut gtx, mut gtop, mut gbase, mut gend) = (tx, top, base, end_x);
    if !rad.is_empty() {
        let l = rad.iter().map(|c| c.l).fold(f32::MAX, f32::min);
        let t = rad.iter().map(|c| c.t).fold(f32::MAX, f32::min);
        let r = rad.iter().map(|c| c.r).fold(-f32::MAX, f32::max);
        let b = rad.iter().map(|c| c.b).fold(-f32::MAX, f32::max);
        let ih = (b - t).max(8.0);
        gtop = t - (0.2 * ih).clamp(1.5, 7.0);
        gbase = b + (0.1 * ih).clamp(1.0, 5.0);
        let h = gbase - gtop;
        gtx = l - (0.1 * h + 1.5);
        gend = r + (0.25 * ih).clamp(2.0, 8.0);
    }
    if gend < gtx + 5.0 {
        gend = gtx + 5.0;
    }
    Out {
        is_root: true,
        pts: warp_root(src, gtx, gtop, gbase, gend),
        meta: vec![gtx, gtop, gbase, gend],
        replaces: replaces.map(str::to_string),
        is_stroke: false,
    }
}

/// Low point and peak index of a root stroke (also of one already adjusted).
fn locate(p: &[f32]) -> Option<(usize, usize)> {
    let n = p.len() / 3;
    if n < 4 {
        return None;
    }
    let mut ib = 0;
    for i in 1..n {
        if p[i * 3 + 1] > p[ib * 3 + 1] {
            ib = i;
        }
    }
    if ib >= n - 1 {
        return None;
    }
    let min_y = (ib + 1..n).map(|i| p[i * 3 + 1]).fold(f32::MAX, f32::min);
    let h0 = p[ib * 3 + 1] - min_y;
    if h0 < 1.0 {
        return None;
    }
    let it = (ib + 1..n)
        .find(|&i| p[i * 3 + 1] <= min_y + 0.12 * h0)
        .unwrap_or(n - 1);
    Some((ib, it))
}

/// Geometry of a root stroke: tx, top, base, endX (for later extension).
pub fn root_geometry(p: &[f32]) -> Option<[f32; 4]> {
    let (ib, it) = locate(p)?;
    let n = p.len() / 3;
    let max_x = (it..n).map(|i| p[i * 3]).fold(-f32::MAX, f32::max);
    Some([p[it * 3], p[it * 3 + 1], p[ib * 3 + 1], max_x])
}

/// Reshapes the stroke itself: hook, down- and upstroke are placed by rotation and scaling so that the low point and
/// the peak lie on the target points; the overbar is made horizontal. One single stroke.
fn warp_root(src: &[f32], tx: f32, top: f32, base: f32, end_x: f32) -> Vec<f32> {
    let Some((ib, it)) = locate(src) else {
        return build_root(tx, top, base, end_x);
    };
    let n = src.len() / 3;
    let h = base - top;
    let (b0x, b0y) = (src[ib * 3], src[ib * 3 + 1]);
    let (t0x, t0y) = (src[it * 3], src[it * 3 + 1]);
    let (b1x, b1y) = (tx + SIGN_X[2] * h, top + SIGN_Y[2] * h);
    let (v0x, v0y) = (t0x - b0x, t0y - b0y);
    let (v1x, v1y) = (tx - b1x, top - b1y);
    let d = v0x * v0x + v0y * v0y;
    if d < 1e-6 {
        return build_root(tx, top, base, end_x);
    }
    let zr = (v1x * v0x + v1y * v0y) / d;
    let zi = (v1y * v0x - v1x * v0y) / d;
    let mut out: Vec<f32> = Vec::new();
    for i in 0..=it {
        let (dx, dy) = (src[i * 3] - b0x, src[i * 3 + 1] - b0y);
        out.extend([
            b1x + zr * dx - zi * dy,
            b1y + zi * dx + zr * dy,
            src[i * 3 + 2],
        ]);
    }
    // End of the overbar = rightmost point after the peak; the small end hook comes after it
    let mut ie = it;
    for j in it..n {
        if src[j * 3] > src[ie * 3] {
            ie = j;
        }
    }
    let (ex, ey) = (src[ie * 3], src[ie * 3 + 1]);
    let width0 = ex - t0x;
    if ie > it && width0 >= 3.0 {
        let sc = h / (b0y - t0y).max(1e-3);
        let mut new_ey = top;
        let cnt = ie - it + 1;
        let mut ts = vec![0f32; cnt];
        let mut ys = vec![0f32; cnt];
        for m in 0..cnt {
            ts[m] = ((src[(it + m) * 3] - t0x) / width0).clamp(0.0, 1.0);
            ys[m] = src[(it + m) * 3 + 1] - t0y;
        }
        let q = quad_fit(&ts, &ys);
        let len = end_x - tx;
        let max_bow = OVERBAR_BOW_MAX * len + 0.6;
        let bow_scale = if q[2].abs() / 4.0 > max_bow {
            max_bow / (q[2].abs() / 4.0)
        } else {
            1.0
        };
        for j in it + 1..=ie {
            let m = j - it;
            let t = ts[m];
            let fit = q[0] + q[1] * t + q[2] * t * t;
            let arc = q[2] * (t * t - t) * bow_scale;
            let ny = top + arc + 0.3 * (q[1] + q[2]) * t + OVERBAR_JITTER * (ys[m] - fit);
            out.extend([tx + t * (end_x - tx), ny, src[j * 3 + 2]]);
            if j == ie {
                new_ey = ny;
            }
        }
        for j in ie + 1..n {
            out.extend([
                end_x + (src[j * 3] - ex) * sc,
                new_ey + (src[j * 3 + 1] - ey) * sc,
                src[j * 3 + 2],
            ]);
        }
    } else {
        let len = end_x - tx;
        let steps = 2usize.max((len / 4.0) as usize);
        let pr = src[it * 3 + 2];
        let amp = (0.02 * len).clamp(0.4, 1.6);
        // Slight arc and small inclination, a bit different for every root (derived from the position)
        let seed = (((tx * 7.31 + top * 3.17) as i32) & 7) as f32 / 7.0 - 0.5;
        for j in 1..=steps {
            let f = j as f32 / steps as f32;
            out.extend([
                tx + len * f,
                top - amp * (std::f64::consts::PI as f32 * f).sin() + seed * 0.03 * len * f,
                pr * (1.0 - 0.3 * f * f),
            ]);
        }
    }
    densify(&out, 6.0)
}

/// Least squares for `y ≈ a + b·t + c·t²`: `[a, b, c]` (with too few points only the mean).
fn quad_fit(t: &[f32], y: &[f32]) -> [f32; 3] {
    let n = t.len();
    let (mut s1, mut s2, mut s3, mut s4) = (0f64, 0f64, 0f64, 0f64);
    let (mut r0, mut r1, mut r2) = (0f64, 0f64, 0f64);
    for i in 0..n {
        let (a, b) = (t[i] as f64, y[i] as f64);
        s1 += a;
        s2 += a * a;
        s3 += a * a * a;
        s4 += a * a * a * a;
        r0 += b;
        r1 += a * b;
        r2 += a * a * b;
    }
    let s0 = n as f64;
    if n < 4 {
        return [(r0 / s0.max(1.0)) as f32, 0.0, 0.0];
    }
    #[allow(clippy::too_many_arguments)]
    fn det(
        m00: f64,
        m01: f64,
        m02: f64,
        m10: f64,
        m11: f64,
        m12: f64,
        m20: f64,
        m21: f64,
        m22: f64,
    ) -> f64 {
        m00 * (m11 * m22 - m12 * m21) - m01 * (m10 * m22 - m12 * m20)
            + m02 * (m10 * m21 - m11 * m20)
    }
    let d = det(s0, s1, s2, s1, s2, s3, s2, s3, s4);
    if d.abs() < 1e-9 {
        return [(r0 / s0) as f32, 0.0, 0.0];
    }
    let a = det(r0, s1, s2, r1, s2, s3, r2, s3, s4) / d;
    let b = det(s0, r0, s2, s1, r1, s3, s2, r2, s4) / d;
    let c = det(s0, s1, r0, s1, s2, r1, s2, s3, r2) / d;
    [a as f32, b as f32, c as f32]
}

/// Inserts points only where gaps above `max_gap` occur, along a curve (Catmull-Rom).
fn densify(p: &[f32], max_gap: f32) -> Vec<f32> {
    let n = p.len() / 3;
    let at = |i: isize, k: usize| p[(i.clamp(0, n as isize - 1) as usize) * 3 + k];
    let mut out = Vec::with_capacity(p.len());
    for i in 0..n {
        if i > 0 {
            let k =
                (hypot(p[i * 3] - p[i * 3 - 3], p[i * 3 + 1] - p[i * 3 - 2]) / max_gap) as usize;
            for j in 1..=k {
                let t = j as f32 / (k as f32 + 1.0);
                let (t2, t3) = (t * t, t * t * t);
                let cr = |a: f32, b: f32, c: f32, d: f32| {
                    0.5 * (2.0 * b
                        + (-a + c) * t
                        + (2.0 * a - 5.0 * b + 4.0 * c - d) * t2
                        + (-a + 3.0 * b - 3.0 * c + d) * t3)
                };
                let i = i as isize;
                out.push(cr(at(i - 2, 0), at(i - 1, 0), at(i, 0), at(i + 1, 0)));
                out.push(cr(at(i - 2, 1), at(i - 1, 1), at(i, 1), at(i + 1, 1)));
                let iu = i as usize;
                out.push(p[iu * 3 - 1] + (p[iu * 3 + 2] - p[iu * 3 - 1]) * t);
            }
        }
        out.extend_from_slice(&p[i * 3..i * 3 + 3]);
    }
    out
}

/// Fallback: purely constructed root sign with overbar as a dense polyline.
pub fn build_root(tx: f32, top: f32, base: f32, end_x: f32) -> Vec<f32> {
    let h = base - top;
    let mut nx: Vec<f32> = SIGN_X.iter().map(|x| tx + x * h).collect();
    let mut ny: Vec<f32> = SIGN_Y.iter().map(|y| top + y * h).collect();
    nx.push(end_x);
    ny.push(top);
    let mut out = Vec::new();
    for i in 0..nx.len() - 1 {
        let len = hypot(nx[i + 1] - nx[i], ny[i + 1] - ny[i]);
        let steps = 1usize.max((len / 3.0) as usize);
        for j in 0..steps {
            let f = j as f32 / steps as f32;
            out.extend([
                nx[i] + (nx[i + 1] - nx[i]) * f,
                ny[i] + (ny[i + 1] - ny[i]) * f,
                0.5,
            ]);
        }
    }
    out.extend([nx[nx.len() - 1], ny[ny.len() - 1], 0.5]);
    out
}

// ---------- Marking in the notebook (phase 2) ----------

/// Key on the stroke or line by which an adjusted symbol is recognized. Unknown fields are kept in the
/// notebook format; every host must keep them when saving.
pub const MARK_KEY: &str = "math";

/// Kind of an adjusted symbol.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkKind {
    /// Fraction bar as a `LINE` shape.
    Bar,
    /// Root as a stroke; the geometry is derived from the stroke.
    Root,
    /// Part of a double underline: never turn it into a fraction bar.
    Lock,
}

impl MarkKind {
    fn name(self) -> &'static str {
        match self {
            MarkKind::Bar => "bar",
            MarkKind::Root => "root",
            MarkKind::Lock => "lock",
        }
    }
}

/// Marking for a result of the plan.
pub fn mark_of(out: &Out) -> MarkKind {
    if out.is_root {
        MarkKind::Root
    } else if out.is_stroke {
        MarkKind::Lock
    } else {
        MarkKind::Bar
    }
}

/// Sets the marking on an element's extra fields.
pub fn set_mark(extra: &mut crate::model::Extra, kind: MarkKind) {
    extra.insert(MARK_KEY.into(), kind.name().into());
}

pub fn mark_in(extra: &crate::model::Extra) -> Option<MarkKind> {
    match extra.get(MARK_KEY)?.as_str()? {
        "bar" => Some(MarkKind::Bar),
        "root" => Some(MarkKind::Root),
        "lock" => Some(MarkKind::Lock),
        _ => None,
    }
}

/// Fraction bar as a point path in the pen's style (bug list 2026-11-12: "fraction bars in the pen's style"): the
/// exact stroke gets the pressure profile of handwriting, starting weak, strongest in the middle.
/// `line` = x1, y1, x2, y2; result x, y, pressure.
pub fn bar_pen_points(line: &[f64]) -> Vec<f64> {
    let [x1, y1, x2, y2] = [line[0], line[1], line[2], line[3]];
    let steps = ((x2 - x1).hypot(y2 - y1) / 3.0).ceil().clamp(2.0, 400.0) as usize;
    let mut out = Vec::with_capacity((steps + 1) * 3);
    for i in 0..=steps {
        let t = i as f64 / steps as f64;
        out.extend([
            x1 + (x2 - x1) * t,
            y1 + (y2 - y1) * t,
            0.45 + 0.3 * (std::f64::consts::PI * t).sin(),
        ]);
    }
    out
}

/// Registry of the adjusted symbols, derived from the marked elements of a page. That way they survive
/// restarts, moving, scaling and undo; there is no separate state.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Session {
    pub bars: Vec<BarRef>,
    pub roots: Vec<RootRef>,
    pub locked: HashSet<String>,
}

/// Reads the marked elements. Markings whose shape no longer fits (e.g. a line that has become a curve,
/// a root without a recognizable peak) are skipped.
pub fn session_of(elements: &[crate::model::Element]) -> Session {
    use crate::model::Element;
    let mut out = Session::default();
    for e in elements {
        match e {
            Element::Shape(sh)
                if mark_in(&sh.extra) == Some(MarkKind::Bar)
                    && sh.k == "LINE"
                    && sh.p.len() >= 4 =>
            {
                let (x1, y1, x2, y2) = (
                    sh.p[0] as f32,
                    sh.p[1] as f32,
                    sh.p[2] as f32,
                    sh.p[3] as f32,
                );
                if (y1 - y2).abs() <= 0.5 && x2 > x1 {
                    out.bars.push(BarRef {
                        id: sh.id.clone(),
                        x1,
                        y: y1,
                        x2,
                    });
                }
            }
            Element::Stroke(st) => match mark_in(&st.extra) {
                Some(MarkKind::Root) => {
                    let pts: Vec<f32> = st.p.iter().map(|v| *v as f32).collect();
                    if let Some(g) = root_geometry(&pts) {
                        out.roots.push(RootRef {
                            id: st.id.clone(),
                            tx: g[0],
                            top: g[1],
                            base: g[2],
                            end_x: g[3],
                        });
                    }
                }
                Some(MarkKind::Lock) => {
                    out.locked.insert(st.id.clone());
                }
                _ => {}
            },
            _ => {}
        }
    }
    out
}

// ---------- Equals, greater/less or equal, double arrow ----------

/// Largest extent of an equals sign (page points): longer is more likely an underline.
const EQ_MAX_LEN: f32 = 45.0;
/// Largest line distance between the two strokes of an equals sign.
const EQ_MAX_GAP: f32 = 16.0;

/// Largest inclination of one stroke of the equals sign and largest inclination difference (degrees): by hand
/// the two strokes are rarely parallel.
const EQ_MAX_TILT: f64 = 22.0;
const EQ_MAX_DIFF: f64 = 18.0;

/// Like [`straight_bar`], but also for slanted strokes (up to about 22°): x left, x right, average height.
fn loose_bar(p: &[f32]) -> Option<[f32; 3]> {
    let n = p.len() / 3;
    if n < 2 {
        return None;
    }
    let (mut l, mut r, mut t, mut b) = (f32::MAX, -f32::MAX, f32::MAX, -f32::MAX);
    let (mut sum_y, mut path) = (0f32, 0f32);
    for i in 0..n {
        let (x, y) = (p[i * 3], p[i * 3 + 1]);
        l = l.min(x);
        r = r.max(x);
        t = t.min(y);
        b = b.max(y);
        sum_y += y;
        if i > 0 {
            path += hypot(x - p[i * 3 - 3], y - p[i * 3 - 2]);
        }
    }
    let w = r - l;
    if w < 3.5 || b - t > 0.42 * w + 2.0 || path > 1.45 * w + 3.0 {
        return None;
    }
    Some([l, r, sum_y / n as f32])
}

/// Cut cleanly from a horizontal line: x1 to x2 at height `y`, the original's pressure.
fn exact_line(src: &Ink, x1: f32, x2: f32, y: f32) -> Vec<f32> {
    smooth_line(&src.pts, x1, x2, y, 0.0)
}

/// Two almost horizontal, parallel strokes one below the other without writing above and below: equals sign.
/// Both become exactly horizontal, equally long and equally spaced (marking "locked").
fn equals_sign(s: &Ink, sf: &[f32; 3], ink: &[Ink], known: &HashSet<&str>) -> Option<Plan> {
    for c in ink {
        if c.id == s.id || known.contains(c.id.as_str()) {
            continue;
        }
        let Some(cf) = loose_bar(&c.pts) else {
            continue;
        };
        let (ls, lc) = (sf[1] - sf[0], cf[1] - cf[0]);
        let overlap = sf[1].min(cf[1]) - sf[0].max(cf[0]);
        let (shorter, longer) = (ls.min(lc), ls.max(lc));
        if overlap < 0.4 * shorter || shorter < 0.4 * longer || longer > EQ_MAX_LEN {
            continue;
        }
        let (ang_s, ang_c) = (tilt_deg(&s.pts), tilt_deg(&c.pts));
        if ang_s.abs() > EQ_MAX_TILT
            || ang_c.abs() > EQ_MAX_TILT
            || (ang_s - ang_c).abs() > EQ_MAX_DIFF
        {
            continue;
        }
        let (yu, yl) = (sf[2].min(cf[2]), sf[2].max(cf[2]));
        let gap_y = yl - yu;
        if gap_y < UL_MIN_GAP || gap_y > EQ_MAX_GAP.min(0.9 * longer + 2.0) {
            continue;
        }
        let (x1, x2) = ((sf[0] + cf[0]) / 2.0, (sf[1] + cf[1]) / 2.0);
        let rest: Vec<Ink> = ink
            .iter()
            .filter(|i| i.id != s.id && i.id != c.id)
            .cloned()
            .collect();
        let near = (x2 - x1).max(10.0);
        if side(x1, x2, yu, &rest, "", true, near).is_some_and(|a| a[2] <= near)
            || side(x1, x2, yl, &rest, "", false, near).is_some_and(|a| a[2] <= near)
        {
            continue; // writing above or below: underline or fraction bar
        }
        let mid = (yu + yl) / 2.0;
        let sp = gap_y.clamp(2.5, 0.6 * (x2 - x1) + 2.0);
        let (upper, lower) = if sf[2] <= cf[2] { (s, c) } else { (c, s) };
        let mk = |src: &Ink, y: f32| Out {
            is_root: false,
            pts: exact_line(src, x1, x2, y),
            meta: vec![],
            replaces: (src.id == c.id).then(|| c.id.clone()),
            is_stroke: true,
        };
        return Some(Plan {
            sign: CompareSign::Equals,
            ..plan(
                vec![mk(upper, mid - sp / 2.0), mk(lower, mid + sp / 2.0)],
                false,
            )
        });
    }
    None
}

/// Angle sign "<" or ">" from one stroke: end points and peak.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Chevron {
    pub a: [f32; 2],
    pub apex: [f32; 2],
    pub b: [f32; 2],
    /// Peak on the right (">")?
    pub right: bool,
}

impl Chevron {
    fn l(&self) -> f32 {
        self.a[0].min(self.b[0]).min(self.apex[0])
    }
    fn r(&self) -> f32 {
        self.a[0].max(self.b[0]).max(self.apex[0])
    }
    fn bottom(&self) -> f32 {
        self.a[1].max(self.b[1]).max(self.apex[1])
    }
    fn height(&self) -> f32 {
        (self.a[1] - self.b[1]).abs().max(1.0)
    }
}

/// Recognizes "<" and ">": a stroke of two straight legs, open side roughly vertical (up to 45° inclination), peak
/// not far from the middle; hand-drawn legs may be crooked.
pub fn chevron(p: &[f32]) -> Option<Chevron> {
    let n = p.len() / 3;
    if n < 4 {
        return None;
    }
    let pt = |i: usize| [p[i * 3], p[i * 3 + 1]];
    let (a, b) = (pt(0), pt(n - 1));
    let chord = hypot(b[0] - a[0], b[1] - a[1]);
    if !(3.5..=80.0).contains(&chord) {
        return None;
    }
    // Chord almost vertical (at most 31° inclination).
    if (b[0] - a[0]).abs() > 1.4 * (b[1] - a[1]).abs() {
        return None;
    }
    let (mut apex, mut best, mut at) = (pt(0), 0f32, 0usize);
    for i in 1..n - 1 {
        let q = pt(i);
        let d = dist_to_segment(q[0], q[1], a[0], a[1], b[0], b[1]);
        if d > best {
            best = d;
            apex = q;
            at = i;
        }
    }
    if best < 0.15 * chord || best > 1.1 * chord {
        return None;
    }
    // Peak not at the ends. By hand ">" is often written like a "7" (short first leg, peak
    // close to the start), so the range is wide.
    let along =
        ((apex[0] - a[0]) * (b[0] - a[0]) + (apex[1] - a[1]) * (b[1] - a[1])) / (chord * chord);
    if !(-0.1..=0.95).contains(&along) {
        return None;
    }
    // Both legs straight (deviation at most 14 % of the chord).
    let dev = (0..n)
        .map(|i| {
            let q = pt(i);
            if i <= at {
                dist_to_segment(q[0], q[1], a[0], a[1], apex[0], apex[1])
            } else {
                dist_to_segment(q[0], q[1], apex[0], apex[1], b[0], b[1])
            }
        })
        .fold(0f32, f32::max);
    if dev > 0.3 * chord {
        return None;
    }
    // Both ends lie on the same side of the peak and each at least a fifth of the chord away from it. A "1"
    // (flag, then a vertical stem) is not a ">": its stem ends below the peak (bug list 2026-11-13).
    if (a[0] - apex[0]) * (b[0] - apex[0]) <= 0.0
        || (a[0] - apex[0]).abs() < 0.2 * chord
        || (b[0] - apex[0]).abs() < 0.2 * chord
    {
        return None;
    }
    let mid_x = (a[0] + b[0]) / 2.0;
    Some(Chevron {
        a,
        apex,
        b,
        right: apex[0] > mid_x,
    })
}

/// Even angle from a handwritten one: peak at the original's position, both legs equally long
/// (about 36° to the horizontal), as tall as `hh * 2`, centered on the height `cy`. Without values: center and height
/// of the original. A "7"-shaped ">" thus becomes a clean arrowhead.
fn clean_chevron(c: &Chevron, cy: Option<f32>, hh: Option<f32>) -> Chevron {
    let cy = cy.unwrap_or((c.a[1] + c.b[1]) / 2.0);
    let hh = hh.unwrap_or(c.height() / 2.0).max(1.5);
    let dx = hh * 1.35;
    let end_x = if c.right {
        c.apex[0] - dx
    } else {
        c.apex[0] + dx
    };
    Chevron {
        a: [end_x, cy - hh],
        apex: [c.apex[0], cy],
        b: [end_x, cy + hh],
        right: c.right,
    }
}

fn chevron_points(c: &Chevron) -> Vec<f32> {
    // Linear, not smoothed: the peak stays a sharp corner.
    let corners = [c.a, c.apex, c.b];
    let mut out: Vec<f32> = Vec::new();
    for (i, w) in corners.windows(2).enumerate() {
        let n = ((hypot(w[1][0] - w[0][0], w[1][1] - w[0][1]) / 2.0).ceil() as usize).max(2);
        for k in (if i == 0 { 0 } else { 1 })..=n {
            let t = k as f32 / n as f32;
            out.extend([
                w[0][0] + (w[1][0] - w[0][0]) * t,
                w[0][1] + (w[1][1] - w[0][1]) * t,
                0.5,
            ]);
        }
    }
    out
}

/// Angle sign with a horizontal bar below: ≥ or ≤. The bar can be written before or after the angle.
/// Both strokes are made exact (angle with two straight legs, bar horizontal), marking "locked".
fn compare_sign(s: &Ink, ink: &[Ink], known: &HashSet<&str>) -> Option<Plan> {
    let pair = |chev_ink: &Ink, bar_ink: &Ink| -> Option<Plan> {
        let raw = chevron(&chev_ink.pts)?;
        let chev = clean_chevron(&raw, None, None);
        let bf = loose_bar(&bar_ink.pts)?;
        let width = raw.r() - raw.l();
        let h = chev.height();
        let overlap = bf[1].min(raw.r()) - bf[0].max(raw.l());
        if overlap < 0.4 * width || (bf[1] - bf[0]) > 3.5 * width + 10.0 {
            return None;
        }
        // Bar just below the angle.
        let gap = bf[2] - chev.bottom();
        if gap < -0.15 * h || gap > 0.7 * h + 3.0 {
            return None;
        }
        let y = (chev.bottom() + 0.18 * h + 1.5).max(bf[2].min(chev.bottom() + 0.5 * h));
        let (x1, x2) = (chev.l(), chev.r());
        let bar = |replaces: Option<String>| Out {
            is_root: false,
            pts: exact_line(bar_ink, x1, x2, y),
            meta: vec![],
            replaces,
            is_stroke: true,
        };
        let sign = |replaces: Option<String>| Out {
            is_root: false,
            pts: chevron_points(&chev),
            meta: vec![],
            replaces,
            is_stroke: true,
        };
        let s_is_chev = chev_ink.id == s.id;
        let (chev_rep, bar_rep) = if s_is_chev {
            (None, Some(bar_ink.id.clone()))
        } else {
            (Some(chev_ink.id.clone()), None)
        };
        Some(Plan {
            sign: CompareSign::Compare,
            ..plan(vec![sign(chev_rep), bar(bar_rep)], false)
        })
    };
    for c in ink {
        if c.id == s.id || known.contains(c.id.as_str()) {
            continue;
        }
        if let Some(plan) = pair(s, c).or_else(|| pair(c, s)) {
            return Some(plan);
        }
    }
    None
}

/// ">" (also written like a "7") directly right of two strokes one below the other: double arrow ⇒. The two
/// strokes then reach up to the peak of the angle.
fn implies_sign(s: &Ink, ink: &[Ink]) -> Option<Plan> {
    let chev = chevron(&s.pts).filter(|c| c.right)?;
    let lines: Vec<(&Ink, [f32; 3])> = ink
        .iter()
        .filter(|c| c.id != s.id)
        .filter_map(|c| loose_bar(&c.pts).map(|f| (c, f)))
        .collect();
    for (i, (u, uf)) in lines.iter().enumerate() {
        for (l, lf) in &lines[i + 1..] {
            let (upper, lower, uu, ll) = if uf[2] <= lf[2] {
                (u, l, uf, lf)
            } else {
                (l, u, lf, uf)
            };
            let gap = ll[2] - uu[2];
            if !(UL_MIN_GAP..=EQ_MAX_GAP).contains(&gap) {
                continue;
            }
            if (uu[0] - ll[0]).abs() > 8.0 || (uu[1] - ll[1]).abs() > 8.0 {
                continue;
            }
            // Angle directly right of the equals sign, at its height.
            let mid = (uu[2] + ll[2]) / 2.0;
            // Peak right of the strokes (the lower end of the "7" may reach back below them).
            if chev.apex[0] < uu[1] - 3.0
                || chev.apex[0] > uu[1] + chev.height() + 10.0
                || chev.l() < uu[0]
                || mid < chev.a[1].min(chev.b[1]) - 3.0
                || mid > chev.a[1].max(chev.b[1])
            {
                continue;
            }
            // Arrowhead centered on the two strokes: about twice as tall as their distance.
            let hh = (0.5 * chev.height()).clamp(1.1 * gap, 1.5 * gap + 1.5);
            let head = clean_chevron(&chev, Some(mid), Some(hh));
            // Small gap between the equals sign and the arrowhead (user request, 2026-11-13).
            let cross = (head.a[0] - (0.7 * gap).max(2.0)).max(uu[0] + 3.0);
            let mk = |src: &Ink, y: f32| Out {
                is_root: false,
                pts: exact_line(src, uu[0], cross, y),
                meta: vec![],
                replaces: Some(src.id.clone()),
                is_stroke: true,
            };
            let sign = Out {
                is_root: false,
                pts: chevron_points(&head),
                meta: vec![],
                replaces: None,
                is_stroke: true,
            };
            return Some(Plan {
                sign: CompareSign::Implies,
                ..plan(vec![mk(upper, uu[2]), mk(lower, ll[2]), sign], false)
            });
        }
    }
    None
}

// ---------- Hilfen ----------

/// Largest area of a loop in which the polyline crosses itself (0 = no crossing), on the thinned path.
fn largest_loop(xy: &[f32]) -> f32 {
    let n = xy.len() / 2;
    let (mut px, mut py) = (vec![xy[0]], vec![xy[1]]);
    let (mut lx, mut ly) = (xy[0], xy[1]);
    for i in 1..n {
        if hypot(xy[i * 2] - lx, xy[i * 2 + 1] - ly) >= 1.2 || i == n - 1 {
            lx = xy[i * 2];
            ly = xy[i * 2 + 1];
            px.push(lx);
            py.push(ly);
        }
    }
    let m = px.len();
    let mut best = 0f32;
    for i in 0..m.saturating_sub(1) {
        for j in i + 2..m.saturating_sub(1) {
            if !segments_cross(
                px[i],
                py[i],
                px[i + 1],
                py[i + 1],
                px[j],
                py[j],
                px[j + 1],
                py[j + 1],
            ) {
                continue;
            }
            let (rx, ry) = (px[i + 1] - px[i], py[i + 1] - py[i]);
            let (qx, qy) = (px[j + 1] - px[j], py[j + 1] - py[j]);
            let den = rx * qy - ry * qx;
            if den.abs() < 1e-9 {
                continue;
            }
            let t = ((px[j] - px[i]) * qy - (py[j] - py[i]) * qx) / den;
            let (ix, iy) = (px[i] + t * rx, py[i] + t * ry);
            // area of the polygon intersection point, points i+1..=j (shoelace)
            let mut sum = 0f32;
            let (mut ax, mut ay) = (ix, iy);
            for k in i + 1..=j {
                sum += ax * py[k] - px[k] * ay;
                ax = px[k];
                ay = py[k];
            }
            sum += ax * iy - ix * ay;
            best = best.max(sum.abs() / 2.0);
        }
    }
    best
}

#[allow(clippy::too_many_arguments)]
fn segments_cross(ax: f32, ay: f32, bx: f32, by: f32, cx: f32, cy: f32, dx: f32, dy: f32) -> bool {
    let o = |px: f32, py: f32, qx: f32, qy: f32, rx: f32, ry: f32| {
        (qx - px) * (ry - py) - (qy - py) * (rx - px)
    };
    let (d1, d2) = (o(cx, cy, dx, dy, ax, ay), o(cx, cy, dx, dy, bx, by));
    let (d3, d4) = (o(ax, ay, bx, by, cx, cy), o(ax, ay, bx, by, dx, dy));
    ((d1 > 0.0 && d2 < 0.0) || (d1 < 0.0 && d2 > 0.0))
        && ((d3 > 0.0 && d4 < 0.0) || (d3 < 0.0 && d4 > 0.0))
}

/// Ramer-Douglas-Peucker on x,y pairs: kept indices.
fn rdp(xy: &[f32], eps: f32) -> Vec<usize> {
    let n = xy.len() / 2;
    if n < 3 {
        return (0..n).collect();
    }
    let mut keep = vec![false; n];
    keep[0] = true;
    keep[n - 1] = true;
    let mut stack = vec![(0usize, n - 1)];
    while let Some((a, b)) = stack.pop() {
        let (mut worst, mut wi) = (0f32, None);
        for i in a + 1..b {
            let d = dist_to_segment(
                xy[i * 2],
                xy[i * 2 + 1],
                xy[a * 2],
                xy[a * 2 + 1],
                xy[b * 2],
                xy[b * 2 + 1],
            );
            if d > worst {
                worst = d;
                wi = Some(i);
            }
        }
        if let Some(wi) = wi.filter(|_| worst > eps) {
            keep[wi] = true;
            stack.push((a, wi));
            stack.push((wi, b));
        }
    }
    (0..n).filter(|&i| keep[i]).collect()
}

fn dist_to_segment(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let (dx, dy) = (bx - ax, by - ay);
    let l2 = dx * dx + dy * dy;
    if l2 <= 1e-9 {
        return hypot(px - ax, py - ay);
    }
    let t = (((px - ax) * dx + (py - ay) * dy) / l2).clamp(0.0, 1.0);
    hypot(px - (ax + t * dx), py - (ay + t * dy))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 5 mm box = 47 px = 14.2 points (screenshots of real handwriting).
    const U: f32 = 14.2 / 47.0;

    struct Rnd(u64);
    impl Rnd {
        fn next(&mut self) -> f32 {
            self.0 = self
                .0
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((self.0 >> 33) as f32) / (1u64 << 31) as f32
        }
    }

    /// Hand stroke along the pixel points (alternating x, y) with slight jitter.
    fn hand(id: &str, px: &[f32], rnd: &mut Rnd) -> Ink {
        let mut out = Vec::new();
        for w in px.windows(4).step_by(2) {
            let (x0, y0, x1, y1) = (w[0] * U, w[1] * U, w[2] * U, w[3] * U);
            let n = 2usize.max((hypot(x1 - x0, y1 - y0) / 0.8) as usize);
            for j in 0..n {
                let f = j as f32 / n as f32;
                out.extend([
                    x0 + (x1 - x0) * f + (rnd.next() - 0.5) * 0.25,
                    y0 + (y1 - y0) * f + (rnd.next() - 0.5) * 0.25,
                    0.4 + 0.3 * rnd.next(),
                ]);
            }
        }
        out.extend([px[px.len() - 2] * U, px[px.len() - 1] * U, 0.5]);
        Ink::new(id, out)
    }

    /// Digit as a zigzag in the frame (pixels, 60 px per box).
    fn digit(id: &str, l: f32, t: f32, r: f32, b: f32) -> Ink {
        let u = 14.2 / 60.0;
        let px = [l, t, r, t + (b - t) / 3.0, l, t + 2.0 * (b - t) / 3.0, r, b];
        let mut out = Vec::new();
        for i in 0..3 {
            for j in 0..8 {
                let f = j as f32 / 8.0;
                out.extend([
                    (px[i * 2] + (px[i * 2 + 2] - px[i * 2]) * f) * u,
                    (px[i * 2 + 1] + (px[i * 2 + 3] - px[i * 2 + 1]) * f) * u,
                    0.5,
                ]);
            }
        }
        out.extend([r * u, b * u, 0.5]);
        Ink::new(id, out)
    }

    fn bar(id: &str, l: f32, r: f32, y: f32, rnd: &mut Rnd) -> Ink {
        let u = 14.2 / 60.0;
        let pts = (0..=60)
            .flat_map(|j| {
                let f = j as f32 / 60.0;
                [
                    (l + (r - l) * f) * u,
                    (y + (rnd.next() - 0.5) * 2.0) * u,
                    0.5,
                ]
            })
            .collect();
        Ink::new(id, pts)
    }

    fn none() -> HashSet<String> {
        HashSet::new()
    }

    #[test]
    fn handwritten_root_signs_are_recognized_and_cleaned() {
        let shapes: [(&str, Vec<f32>, bool); 4] = [
            (
                "gross, Endhaken",
                vec![
                    463., 138., 490., 132., 485., 157., 500., 105., 512., 106., 570., 110., 567.,
                    130.,
                ],
                true,
            ),
            (
                "mittel",
                vec![
                    818., 177., 835., 177., 840., 202., 857., 157., 912., 153., 908., 178.,
                ],
                true,
            ),
            (
                "klein",
                vec![
                    833., 275., 843., 273., 847., 297., 858., 258., 886., 257., 883., 270.,
                ],
                true,
            ),
            (
                "klein ohne Endhaken",
                vec![833., 275., 843., 273., 847., 297., 858., 258., 886., 257.],
                true,
            ),
        ];
        for (name, px, _) in shapes {
            let mut ok = 0;
            for seed in 0..20 {
                let mut rnd = Rnd(seed + 1);
                let s = hand("s", &px, &mut rnd);
                let (plan, _) = process(&s, std::slice::from_ref(&s), &[], &[], &none());
                if let Some(p) = plan.filter(|p| p.outs[0].is_root) {
                    ok += 1;
                    // One stroke, the root's peak lies on the overbar.
                    let o = &p.outs[0];
                    assert_eq!(o.meta.len(), 4);
                    assert!(o.pts.len() > 9 && o.pts.len().is_multiple_of(3));
                    assert!((o.pts[o.pts.len() - 2] - o.meta[1]).abs() < 8.0, "{name}");
                }
            }
            assert!(ok >= 18, "{name}: {ok}/20");
        }
    }

    #[test]
    fn a_crooked_root_is_cleaned_once_taught_and_a_rejected_stroke_is_left_alone() {
        // The stroke starts at the height of its peak: the strict rules call that "not a root".
        let crooked: [&[f32]; 3] = [
            &[500., 100., 514., 140., 526., 98., 570., 98.],
            &[300., 201., 311., 241., 326., 199., 372., 200.],
            &[80., 52., 92., 90., 104., 50., 150., 51., 150., 60.],
        ];
        let probe = hand(
            "s",
            &[700., 303., 713., 343., 727., 301., 772., 301.],
            &mut Rnd(4),
        );
        assert!(
            analyze_sign(&probe.pts).is_none(),
            "premise: the rules refuse it"
        );
        let own = std::slice::from_ref(&probe);
        let (plain, _) = process(&probe, own, &[], &[], &none());
        assert!(plain.is_none_or(|p| !p.outs[0].is_root));

        let mut set = TemplateSet::new();
        for (i, px) in crooked.iter().enumerate() {
            let s = hand("t", px, &mut Rnd(10 + i as u64));
            assert!(set.add("ROOT", &Sample::from_xyp(&s.pts).unwrap(), false));
        }
        let (plan, _) = process_with(&probe, own, &[], &[], &none(), &set);
        let out = &plan.expect("taught root").outs[0];
        assert!(out.is_root);
        assert_eq!(out.meta.len(), 4);
        assert!(
            root_geometry(&out.pts).is_some(),
            "the clean root is found again later"
        );

        // The user says "this was not a root": it stays handwriting, also for the strict rules.
        let strict = hand(
            "v",
            &[
                463., 138., 490., 132., 485., 157., 500., 105., 512., 106., 570., 110.,
            ],
            &mut Rnd(2),
        );
        assert!(analyze_sign(&strict.pts).is_some());
        let mut vetoed = TemplateSet::new();
        vetoed.add("ROOT", &Sample::from_xyp(&strict.pts).unwrap(), true);
        assert!(analyze_sign_with(&strict.pts, &vetoed).is_none());
        assert!(analyze_sign_with(&strict.pts, &TemplateSet::new()).is_some());
    }

    #[test]
    fn ticks_digits_and_loops_are_not_roots() {
        let mut rnd = Rnd(3);
        // A check mark alone stays as handwriting.
        let tick = hand("t", &[100., 100., 110., 118., 130., 80.], &mut rnd);
        assert!(
            process(&tick, std::slice::from_ref(&tick), &[], &[], &none())
                .0
                .is_none()
        );
        // An 8-like loop is rejected.
        let eight = hand(
            "e",
            &[
                100., 100., 120., 100., 120., 125., 100., 125., 100., 100., 120., 125.,
            ],
            &mut rnd,
        );
        assert!(analyze_sign_why(&eight.pts).is_err());
        assert_eq!(analyze_sign_why(&[0.0; 6]), Err("zu wenige Punkte"));
        assert_eq!(analyze_sign_why(&[0.0; 15]), Err("zu kurz"));
        assert!(analyze_sign(
            &hand(
                "w",
                &[833., 275., 843., 273., 847., 297., 858., 258., 886., 257.],
                &mut rnd
            )
            .pts
        )
        .is_some());
    }

    #[test]
    fn a_root_needs_a_clear_overbar() {
        let mut rnd = Rnd(3);
        let tick = hand(
            "tick",
            &[90., 108., 98., 106., 100., 124., 109., 94.],
            &mut rnd,
        );
        let digit = digit("digit", 116., 101., 125., 122.);
        assert!(analyze_sign(&tick.pts).is_some());
        let recognizes = |new: &Ink, ink: &[Ink]| {
            process(new, ink, &[], &[], &none())
                .0
                .is_some_and(|plan| plan.outs.iter().any(|out| out.is_root))
        };
        assert!(!recognizes(&tick, &[tick.clone(), digit]));

        for (name, points, expected) in [
            ("connected", [110., 94., 161., 94.], true),
            ("too far above", [109., 77., 160., 77.], false),
            ("starts far left", [91., 94., 145., 94.], false),
            ("starts far right", [125., 94., 176., 94.], false),
            ("too short", [109., 94., 121., 94.], false),
        ] {
            let bar = hand(name, &points, &mut rnd);
            let ink = [tick.clone(), bar.clone()];
            assert_eq!(recognizes(&bar, &ink), expected, "sign first: {name}");
            assert_eq!(recognizes(&tick, &ink), expected, "bar first: {name}");
        }

        for (name, points) in [
            ("short top", [96., 107., 100., 124., 109., 94., 121., 94.]),
            (
                "diagonal top",
                [96., 107., 100., 124., 109., 94., 147., 111.],
            ),
            (
                "shallow rise",
                [96., 107., 100., 124., 140., 95., 177., 95.],
            ),
        ] {
            let stroke = hand(name, &points, &mut rnd);
            assert!(
                !recognizes(&stroke, std::slice::from_ref(&stroke)),
                "{name}"
            );
        }
    }

    #[test]
    fn a_fraction_bar_spans_numerator_and_denominator_but_not_other_rows() {
        let mut rnd = Rnd(4);
        let row: Vec<Ink> = [
            (138., 180.),
            (208., 250.),
            (285., 325.),
            (338., 375.),
            (410., 440.),
        ]
        .iter()
        .enumerate()
        .map(|(i, (l, r))| digit(&format!("r{i}"), *l, 82., *r, 133.))
        .collect();
        let five = digit("f", 256., 200., 297., 247.);
        let two = digit("z", 252., 318., 296., 376.);
        let b = bar("bar", 105., 478., 263., &mut rnd);
        let mut all = row;
        all.extend([five, two, b.clone()]);
        let (plan, _) = process(&b, &all, &[], &[], &none());
        let o = &plan.expect("Bruchstrich").outs[0];
        let u = 14.2 / 60.0;
        assert!(!o.is_root && o.pts.len() == 4);
        assert!((o.pts[0] / u - 239.3).abs() < 2.0, "links {}", o.pts[0] / u);
        assert!(
            (o.pts[2] / u - 309.7).abs() < 2.0,
            "rechts {}",
            o.pts[2] / u
        );
        assert_eq!(o.pts[1], o.pts[3], "exakt waagrecht");
        // Without writing below it stays a line, with a hint.
        let lone = bar("l", 105., 478., 263., &mut rnd);
        let (p, note) = process(&lone, std::slice::from_ref(&lone), &[], &[], &none());
        assert!(p.is_none() && note.unwrap().contains("weder oben noch unten"));
    }

    #[test]
    fn a_bar_under_a_spaced_numerator_covers_all_of_it() {
        let mut rnd = Rnd(9);
        // "x  +  1" over "2x": three groups far apart above, one group below.
        let ups = [(100., 140.), (200., 240.), (300., 330.)];
        let mut all: Vec<Ink> = ups
            .iter()
            .enumerate()
            .map(|(i, (l, r))| digit(&format!("n{i}"), *l, 200., *r, 247.))
            .collect();
        all.push(digit("d", 180., 318., 250., 376.));
        let b = bar("bar", 92., 340., 263., &mut rnd);
        all.push(b.clone());
        let (plan, _) = process(&b, &all, &[], &[], &none());
        let o = &plan.expect("Bruchstrich").outs[0];
        let u = 14.2 / 60.0;
        assert!(o.pts[0] / u <= 100.0, "links {}", o.pts[0] / u);
        assert!(o.pts[2] / u >= 330.0, "rechts {}", o.pts[2] / u);
    }

    #[test]
    fn the_bar_grows_with_a_taller_digit_on_the_same_base_line() {
        let mut rnd = Rnd(11);
        // "x" over "d", then a tall "1" next to the x on the same base line ("x+1" written later).
        let x = digit("x", 100., 200., 140., 247.);
        let d = digit("d", 100., 290., 150., 340.);
        let b = bar("bar", 92., 150., 263., &mut rnd);
        let (plan, _) = process(&b, &[x.clone(), d.clone(), b.clone()], &[], &[], &none());
        let o = &plan.expect("Bruchstrich").outs[0];
        let bars = [BarRef {
            id: "bar".into(),
            x1: o.pts[0],
            y: o.pts[1],
            x2: o.pts[2],
        }];
        let one = digit("one", 158., 160., 172., 247.);
        let all = [x, d, one.clone()];
        let (plan, _) = process(&one, &all, &bars, &[], &none());
        let o = &plan.expect("Strich wächst mit").outs[0];
        let u = 14.2 / 60.0;
        assert!(o.pts[2] / u >= 172.0, "rechts {}", o.pts[2] / u);
    }

    /// Straight segments as a stroke (x, y, pressure), with slight jitter.
    fn poly(id: &str, pts: &[(f32, f32)]) -> Ink {
        let mut out = Vec::new();
        for w in pts.windows(2) {
            let n = 8;
            for j in 0..n {
                let f = j as f32 / n as f32;
                out.extend([
                    w[0].0 + (w[1].0 - w[0].0) * f,
                    w[0].1 + (w[1].1 - w[0].1) * f + 0.15 * ((j % 3) as f32 - 1.0),
                    0.5,
                ]);
            }
        }
        let last = pts[pts.len() - 1];
        out.extend([last.0, last.1, 0.5]);
        Ink::new(id, out)
    }

    #[test]
    fn two_short_parallel_lines_without_text_become_an_equals_sign() {
        let a = poly("a", &[(100., 100.), (125., 100.5)]);
        let b = poly("b", &[(101., 108.), (126., 107.5)]);
        let all = vec![a.clone(), b.clone()];
        let (plan, _) = process(&b, &all, &[], &[], &none());
        let plan = plan.expect("Gleichheitszeichen");
        assert_eq!(plan.sign, CompareSign::Equals);
        assert_eq!(plan.outs.len(), 2);
        for out in &plan.outs {
            assert!(out.is_stroke && !out.is_root);
            let ys: Vec<f32> = out.pts.chunks(3).map(|p| p[1]).collect();
            assert!(ys.iter().all(|y| (y - ys[0]).abs() < 0.5), "waagrecht");
        }
        // With writing below, however, it is not an equation (fraction bar or underline).
        let text = poly(
            "t",
            &[(102., 113.), (112., 113.), (102., 122.), (112., 122.)],
        );
        let mut with_text = all.clone();
        with_text.push(text);
        let (plan, _) = process(&b, &with_text, &[], &[], &none());
        assert!(plan.is_none_or(|p| p.sign != CompareSign::Equals));
    }

    #[test]
    fn a_greater_sign_with_a_bar_below_becomes_a_greater_or_equal_sign_in_either_order() {
        let chev = poly("c", &[(100., 90.), (112., 100.), (100., 110.)]);
        let bar = poly("b", &[(98., 115.), (114., 115.3)]);
        let all = vec![chev.clone(), bar.clone()];
        for last in [&bar, &chev] {
            let (plan, _) = process(last, &all, &[], &[], &none());
            let plan = plan.expect("≥");
            assert_eq!(plan.sign, CompareSign::Compare);
            assert_eq!(plan.outs.len(), 2);
        }
        // An angle alone stays writing.
        let (plan, _) = process(&chev, std::slice::from_ref(&chev), &[], &[], &none());
        assert!(plan.is_none());
        // Peak on the left: ≤.
        assert!(
            !chevron(&poly("l", &[(112., 90.), (100., 100.), (112., 110.)]).pts)
                .unwrap()
                .right
        );
    }

    #[test]
    fn a_greater_sign_right_of_an_equals_sign_makes_an_implies_arrow() {
        let l1 = poly("l1", &[(100., 100.), (125., 100.)]);
        let l2 = poly("l2", &[(100., 108.), (125., 108.)]);
        let chev = poly("c", &[(127., 92.), (139., 104.), (127., 116.)]);
        let locked: HashSet<String> = ["l1".to_string(), "l2".to_string()].into();
        let all = vec![l1, l2, chev.clone()];
        let (plan, _) = process(&chev, &all, &[], &[], &locked);
        let plan = plan.expect("⇒");
        assert_eq!(plan.sign, CompareSign::Implies);
        assert_eq!(plan.outs.len(), 3);
    }

    #[test]
    fn sloppy_hand_drawn_equals_and_compare_signs_are_still_recognized() {
        // Equals: strokes rising 8° and falling 6°, different lengths, slightly curved.
        let a = poly("a", &[(100., 104.), (112., 102.8), (126., 100.)]);
        let b = poly("b", &[(104., 109.), (114., 110.0), (121., 111.0)]);
        let all = vec![a.clone(), b.clone()];
        let (plan, _) = process(&b, &all, &[], &[], &none());
        assert_eq!(
            plan.expect("= trotz schiefer Striche").sign,
            CompareSign::Equals
        );
        // ≥: angle with crooked legs and an inclined chord, bar slanted below it.
        let chev = poly(
            "c",
            &[
                (100., 90.),
                (104., 94.),
                (112., 100.5),
                (105., 107.),
                (103., 112.),
            ],
        );
        let bar = poly("b", &[(98., 117.), (106., 116.), (115., 113.5)]);
        let all = vec![chev.clone(), bar.clone()];
        for last in [&bar, &chev] {
            let (plan, _) = process(last, &all, &[], &[], &none());
            assert_eq!(
                plan.expect("≥ trotz krummer Striche").sign,
                CompareSign::Compare
            );
        }
        // Two strokes far apart or with very different inclinations stay separate.
        let far = poly("f", &[(100., 140.), (125., 140.)]);
        let (plan, _) = process(&far, &[a.clone(), far.clone()], &[], &[], &none());
        assert!(plan.is_none_or(|p| p.sign != CompareSign::Equals));
        let steep = poly("s", &[(100., 105.), (125., 125.)]);
        let (plan, _) = process(&steep, &[a, steep.clone()], &[], &[], &none());
        assert!(plan.is_none_or(|p| p.sign != CompareSign::Equals));
    }

    #[test]
    fn a_greater_sign_written_like_a_seven_is_recognized() {
        // As written by hand: short first leg, peak close to the start, long leg back to the left.
        let hook = poly("h", &[(130., 90.), (141., 92.), (129., 113.)]);
        assert!(chevron(&hook.pts).is_some_and(|c| c.right));
        // ⇒: equals sign (locked) and the "7" next to it, whose foot reaches back below the strokes.
        let l1 = poly("l1", &[(100., 98.), (126., 98.)]);
        let l2 = poly("l2", &[(100., 106.), (126., 106.)]);
        let locked: HashSet<String> = ["l1".to_string(), "l2".to_string()].into();
        let all = vec![l1, l2, hook.clone()];
        let (plan, _) = process(&hook, &all, &[], &[], &locked);
        assert_eq!(plan.expect("⇒").sign, CompareSign::Implies);
        // ≥: the same "7" with a bar below it.
        let bar = poly("b", &[(126., 118.), (142., 118.5)]);
        let all = vec![hook.clone(), bar.clone()];
        for last in [&bar, &hook] {
            let (plan, _) = process(last, &all, &[], &[], &none());
            assert_eq!(plan.expect("≥").sign, CompareSign::Compare);
        }
    }

    #[test]
    fn long_underlines_and_steep_sevens_still_make_compare_and_implies_signs() {
        // "≤": round angle with a clearly longer bar below it.
        let chev = poly(
            "c",
            &[
                (380., 335.),
                (370., 341.),
                (358., 347.),
                (369., 353.),
                (381., 360.),
            ],
        );
        let bar = poly("b", &[(333., 372.), (365., 371.5), (396., 371.)]);
        let all = vec![chev.clone(), bar.clone()];
        let (plan, _) = process(&bar, &all, &[], &[], &none());
        assert_eq!(
            plan.expect("≤ mit langem Strich").sign,
            CompareSign::Compare
        );
        // "=7": the peak lies almost at the start, the long leg falls steeply to the left.
        let seven = poly("s", &[(532., 340.), (556., 345.), (527., 381.)]);
        let l1 = poly("l1", &[(484., 345.), (524., 346.)]);
        let l2 = poly("l2", &[(486., 355.), (526., 354.)]);
        let all = vec![l1, l2, seven.clone()];
        let (plan, _) = process(&seven, &all, &[], &[], &none());
        let plan = plan.expect("⇒ mit steiler 7");
        assert_eq!(plan.sign, CompareSign::Implies);
        // The arrowhead is even: both legs equally long and centered between the strokes.
        let head = &plan.outs[2].pts;
        let (first, last) = (&head[..2], &head[head.len() - 3..head.len() - 1]);
        assert!(
            (first[0] - last[0]).abs() < 0.01,
            "Schenkelenden untereinander"
        );
        assert!(
            ((first[1] + last[1]) / 2.0 - 350.0).abs() < 1.5,
            "mittig zwischen den Strichen"
        );
        let apex_y = head.chunks(3).map(|p| p[0]).fold(f32::MIN, f32::max);
        assert!(apex_y >= 556.0 - 0.01, "Spitze am Ort der alten Spitze");
    }

    #[test]
    fn tiny_handwriting_still_makes_equals_and_compare_signs() {
        // From the tablet log: symbols only 5 to 8 points wide (written small or zoomed out).
        let a = poly("a", &[(206.9, 103.1), (212.3, 103.0)]);
        let b = poly("b", &[(207.6, 96.8), (215.5, 97.2)]);
        let all = vec![a.clone(), b.clone()];
        let (plan, _) = process(&b, &all, &[], &[], &none());
        assert_eq!(plan.expect("kleines =").sign, CompareSign::Equals);
        let chev = poly(
            "c",
            &[
                (459.2, 80.4),
                (462.0, 82.0),
                (466.0, 83.6),
                (462.0, 85.2),
                (459.6, 86.8),
            ],
        );
        let bar = poly("bar", &[(455.8, 89.4), (460.0, 89.5), (465.4, 89.6)]);
        let all = vec![chev.clone(), bar.clone()];
        for last in [&chev, &bar] {
            let (plan, _) = process(last, &all, &[], &[], &none());
            assert_eq!(plan.expect("kleines ≥").sign, CompareSign::Compare);
        }
    }

    #[test]
    fn a_one_after_an_equals_sign_is_not_an_implies_arrow() {
        let l1 = poly("l1", &[(100., 98.), (126., 98.)]);
        let l2 = poly("l2", &[(100., 106.), (126., 106.)]);
        // "1": flag at the top left, then a vertical stem (also slightly slanted).
        for one in [
            poly("one", &[(129., 94.), (133., 90.), (133., 110.)]),
            poly("lean", &[(129., 94.), (134., 90.), (131.5, 110.)]),
        ] {
            assert!(chevron(&one.pts).is_none(), "keine Winkelform");
            let locked: HashSet<String> = ["l1".to_string(), "l2".to_string()].into();
            let all = vec![l1.clone(), l2.clone(), one.clone()];
            let (plan, _) = process(&one, &all, &[], &[], &locked);
            assert!(plan.is_none_or(|p| p.sign != CompareSign::Implies));
        }
        // The arrow leaves a small gap between the strokes and the head.
        let seven = poly("s", &[(130., 90.), (141., 92.), (129., 113.)]);
        let locked: HashSet<String> = ["l1".to_string(), "l2".to_string()].into();
        let (plan, _) = process(&seven, &[l1, l2, seven.clone()], &[], &[], &locked);
        let plan = plan.expect("⇒");
        let line_end = plan.outs[0]
            .pts
            .chunks(3)
            .map(|p| p[0])
            .fold(f32::MIN, f32::max);
        let head_start = plan.outs[2]
            .pts
            .chunks(3)
            .map(|p| p[0])
            .fold(f32::MAX, f32::min);
        assert!(
            head_start - line_end >= 1.5,
            "Abstand {}",
            head_start - line_end
        );
    }

    #[test]
    fn a_j_next_to_the_fraction_does_not_stretch_the_bar() {
        // Bug list 2026-11-12: e^(π/2 j): the j sits to the right of the fraction: its stem starts at the fraction bar
        // and reaches into the denominator line, its dot sits in the numerator line. Neither may extend the fraction
        // bar.
        let mut rnd = Rnd(9);
        let five = digit("f", 252., 200., 296., 247.);
        let two = digit("z", 252., 318., 296., 376.);
        // `hand` computes with 47 px per box, `digit` with 60.
        let px = |v: &[f32]| v.iter().map(|x| x * 47.0 / 60.0).collect::<Vec<f32>>();
        let stem = hand(
            "stem",
            &px(&[330., 288., 330., 330., 326., 355., 316., 360., 310., 352.]),
            &mut rnd,
        );
        let dot = hand("dot", &px(&[328., 232., 332., 237.]), &mut rnd);
        let b = bar("bar", 235., 310., 283., &mut rnd);
        let u = 14.2 / 60.0;
        let known = BarRef {
            id: "bar".into(),
            x1: 235. * u,
            y: 283. * u,
            x2: 310. * u,
        };
        let all = vec![five, two, stem, dot.clone(), b];
        // First the stem of the j, then the dot: the adjusted fraction bar stays as it is.
        for s in [&all[2], &dot] {
            let (plan, _) = process(s, &all, std::slice::from_ref(&known), &[], &none());
            let stretched = plan.is_some_and(|p| {
                p.outs
                    .iter()
                    .any(|o| !o.is_root && o.pts.len() == 4 && o.pts[2] / u > 312.0)
            });
            assert!(!stretched, "das j darf den Bruchstrich nicht verlängern");
        }
    }

    #[test]
    fn a_small_exponent_fraction_does_not_swallow_the_base_line() {
        // Bug list 2026-11-11: e^(π/2): small fraction in the exponent, next to it the normal-size line.
        let mut rnd = Rnd(6);
        let e = digit("e", 100., 200., 150., 260.);
        let pi = digit("pi", 172., 150., 202., 184.);
        let two = digit("two", 174., 196., 200., 226.);
        let j = digit("j", 222., 196., 240., 280.);
        let u = 14.2 / 60.0;
        let b = Ink::new(
            "bar",
            (0..=12)
                .flat_map(|k| {
                    [
                        (160. + 56. * k as f32 / 12.) * u,
                        (190. + (rnd.next() - 0.5)) * u,
                        0.5,
                    ]
                })
                .collect(),
        );
        let all = vec![e, pi, two, j, b.clone()];
        let (plan, note) = process(&b, &all, &[], &[], &none());
        let o = &plan.unwrap_or_else(|| panic!("Bruchstrich: {note:?}")).outs[0];
        let u = 14.2 / 60.0;
        assert!(o.pts[0] / u > 150.0, "links {}", o.pts[0] / u);
        assert!(o.pts[2] / u < 225.0, "rechts {}", o.pts[2] / u);
    }

    #[test]
    fn two_parallel_lines_under_text_become_a_double_underline() {
        let mut rnd = Rnd(5);
        let word: Vec<Ink> = (0..5)
            .map(|i| {
                digit(
                    &format!("w{i}"),
                    100. + 45. * i as f32,
                    100.,
                    130. + 45. * i as f32,
                    150.,
                )
            })
            .collect();
        let first = bar("u1", 95., 330., 165., &mut rnd);
        let second = bar("u2", 98., 328., 178., &mut rnd);
        let mut ink = word;
        ink.push(first.clone());
        ink.push(second.clone());
        let (plan, _) = process(&second, &ink, &[], &[], &none());
        let p = plan.expect("Doppelunterstreichung");
        assert_eq!(p.outs.len(), 2);
        assert!(p.outs.iter().all(|o| o.is_stroke && !o.is_root));
        assert_eq!(
            p.outs
                .iter()
                .filter(|o| o.replaces.as_deref() == Some("u1"))
                .count(),
            1
        );
        // Equal length: both lines start and end the same.
        let (a, b) = (&p.outs[0].pts, &p.outs[1].pts);
        assert!((a[0] - b[0]).abs() < 1e-3 && (a[a.len() - 3] - b[b.len() - 3]).abs() < 1e-3);
        // Slanted strokes are not an underline.
        let mut tilted = ink.clone();
        let last = tilted.len() - 1;
        let steep: Vec<f32> = tilted[last]
            .pts
            .as_chunks::<3>()
            .0
            .iter()
            .enumerate()
            .flat_map(|(i, p)| [p[0], p[1] + i as f32 * 0.15, p[2]])
            .collect();
        tilted[last] = Ink::new("u2", steep);
        let s2 = tilted[last].clone();
        let (p2, _) = process(&s2, &tilted, &[], &[], &none());
        assert!(p2.is_none_or(|p| p.outs.iter().all(|o| !o.is_stroke)));
    }

    #[test]
    fn root_stays_stable_and_geometry_is_recoverable() {
        let mut rnd = Rnd(6);
        let px = [
            463., 138., 490., 132., 485., 157., 500., 105., 512., 106., 570., 110., 567., 130.,
        ];
        let s = hand("s", &px, &mut rnd);
        let (plan, _) = process(&s, std::slice::from_ref(&s), &[], &[], &none());
        let o = plan.unwrap().outs.remove(0);
        // The adjusted root can be read back from the stroke and adjusted again (idempotent).
        let g = root_geometry(&o.pts).unwrap();
        assert!(
            (g[0] - o.meta[0]).abs() < 1.5 && (g[1] - o.meta[1]).abs() < 1.5,
            "{g:?} {:?}",
            o.meta
        );
        let again = warp_root(&o.pts, o.meta[0], o.meta[1], o.meta[2], o.meta[3]);
        let g2 = root_geometry(&again).unwrap();
        assert!((g2[1] - g[1]).abs() < 1.0 && (g2[3] - g[3]).abs() < 1.0);
        // The fallback constructs a valid polyline.
        let built = build_root(100., 50., 70., 140.);
        assert!(built.len() > 20 && built.len().is_multiple_of(3));
        assert_eq!(&built[built.len() - 3..], &[140., 50., 0.5]);
        assert!(root_geometry(&[0.0; 6]).is_none());
    }

    #[test]
    fn text_under_the_overbar_makes_the_root_wrap_it_tightly() {
        let mut rnd = Rnd(7);
        let px = [
            463., 138., 490., 132., 485., 157., 500., 105., 512., 106., 570., 110., 567., 130.,
        ];
        let sign = hand("sign", &px, &mut rnd);
        let (first, _) = process(&sign, std::slice::from_ref(&sign), &[], &[], &none());
        let root = first.unwrap().outs.remove(0);
        let m = &root.meta;
        let root_ink = Ink::new("sign", root.pts.clone());
        // Number written under the overbar: the root adapts.
        let n = digit("n", 520., 118., 545., 148.);
        let mid_x = ((m[0] + m[3]) / 2.0) / (14.2 / 60.0);
        let _ = mid_x;
        let n = Ink::new(
            "n",
            n.pts
                .iter()
                .enumerate()
                .map(|(i, v)| match i % 3 {
                    0 => v + m[0] + 6.0 - n.l,
                    1 => v + m[1] + 3.0 - n.t,
                    _ => *v,
                })
                .collect(),
        );
        let roots = [RootRef {
            id: "sign".into(),
            tx: m[0],
            top: m[1],
            base: m[2],
            end_x: m[3],
        }];
        let ink = vec![root_ink, n.clone()];
        let (plan, _) = process(&n, &ink, &[], &roots, &none());
        let p = plan.expect("Wurzel nachgezogen");
        assert!(p.keep_new);
        assert!(p.outs[0].is_root && p.outs[0].replaces.as_deref() == Some("sign"));
        // Writing far to the right of the root does not count.
        let far = Ink::new(
            "far",
            n.pts
                .iter()
                .enumerate()
                .map(|(i, v)| if i % 3 == 0 { v + 300.0 } else { *v })
                .collect(),
        );
        let ink2 = vec![ink[0].clone(), far.clone()];
        assert!(process(&far, &ink2, &[], &roots, &none()).0.is_none());
    }

    #[test]
    fn marks_survive_a_restart_and_follow_the_element() {
        use crate::model::{Element, Shape, Stroke};
        let mut rnd = Rnd(9);
        let px = [
            463., 138., 490., 132., 485., 157., 500., 105., 512., 106., 570., 110., 567., 130.,
        ];
        let sign = hand("sign", &px, &mut rnd);
        let (plan, _) = process(&sign, std::slice::from_ref(&sign), &[], &[], &none());
        let out = plan.unwrap().outs.remove(0);
        assert_eq!(mark_of(&out), MarkKind::Root);
        let mut extra = crate::model::Extra::default();
        set_mark(&mut extra, mark_of(&out));
        let root = Element::Stroke(Stroke {
            id: "w".into(),
            pen: "BALLPOINT".into(),
            c: -1,
            w: 2.0,
            p: out.pts.iter().map(|v| f64::from(*v)).collect(),
            d: None,
            extra,
        });
        let mut bar_extra = crate::model::Extra::default();
        set_mark(&mut bar_extra, MarkKind::Bar);
        let bar = Element::Shape(Shape {
            id: "b".into(),
            k: "LINE".into(),
            pen: "BALLPOINT".into(),
            c: -1,
            w: 2.0,
            p: vec![10.0, 50.0, 90.0, 50.0],
            d: None,
            f: None,
            extra: bar_extra,
        });
        let mut lock_extra = crate::model::Extra::default();
        set_mark(&mut lock_extra, MarkKind::Lock);
        let lock = Element::Stroke(Stroke {
            id: "u".into(),
            pen: "BALLPOINT".into(),
            c: -1,
            w: 1.0,
            p: vec![0.0; 6],
            d: None,
            extra: lock_extra,
        });
        // The notebook is written and read back: the markings are stored as an extra field in the format.
        let page = crate::model::Page {
            elements: vec![
                root,
                bar,
                lock,
                Element::Stroke(Stroke {
                    id: "plain".into(),
                    pen: "BALLPOINT".into(),
                    c: -1,
                    w: 1.0,
                    p: vec![0.0; 6],
                    d: None,
                    extra: Default::default(),
                }),
            ],
            extra: Default::default(),
        };
        let back: crate::model::Page =
            serde_json::from_str(&serde_json::to_string(&page).unwrap()).unwrap();
        let s = session_of(&back.elements);
        assert_eq!(s.bars.len(), 1);
        assert_eq!(
            (s.bars[0].x1, s.bars[0].y, s.bars[0].x2),
            (10.0, 50.0, 90.0)
        );
        assert_eq!(s.roots.len(), 1);
        assert!(
            (s.roots[0].tx - out.meta[0]).abs() < 1.5 && (s.roots[0].top - out.meta[1]).abs() < 1.5,
            "{:?} {:?}",
            s.roots[0],
            out.meta
        );
        assert_eq!(s.locked, HashSet::from(["u".to_string()]));
        // A marked line that is no longer a horizontal line does not count.
        let mut tilted = back.elements.clone();
        if let Element::Shape(sh) = &mut tilted[1] {
            sh.p = vec![10.0, 50.0, 90.0, 70.0];
        }
        assert!(session_of(&tilted).bars.is_empty());
    }
}
