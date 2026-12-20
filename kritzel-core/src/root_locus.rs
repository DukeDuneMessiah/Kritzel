//! The root locus (Wurzelortskurve) of an open loop `L(s) = N(s)/D(s)` over a gain `K ≥ 0` (user wish 2026-12-18,
//! "root locus over a gain K"): the poles of the closed loop, the roots of `D(s) + K·N(s) = 0` (`1 + K·L(s) = 0`),
//! from the poles of L (K = 0) to its zeros or along the asymptotes (K → ∞), with an arrow in the direction of a
//! rising K.
//!
//! The formula box gives what the exercises ask for: the asymptotes (centre `σ_a` and angles), the breakaway points
//! (real roots of `N'D − ND' = 0` with K > 0), the stability limit `K_krit` with the frequency where a branch crosses
//! the imaginary axis, and the closed loop for K = 1 (the L as typed), whose poles are marked. The new chart is an
//! s-plane with the poles and zeros of L, so Bode, Nyquist and step response of L are one tap away. Computed once on
//! request (a few hundred root solves; never per frame).

use crate::control::{pieces, plane};
use crate::signal::format_three;
use crate::signal::ArrowAt;
use crate::signal_transform::{Curve, Tone, TransformResult, TransformedContent};
use crate::transfer::{roots, Transfer};

type Point = [f64; 2];

/// Ascending coefficients without trailing zeros.
fn trimmed(p: &[f64]) -> Vec<f64> {
    let mut p = p.to_vec();
    while p.len() > 1 && p.last().is_some_and(|c| c.abs() < 1e-14) {
        p.pop();
    }
    p
}

fn eval(p: &[f64], x: f64) -> f64 {
    p.iter().rev().fold(0.0, |acc, c| acc * x + c)
}

fn derivative(p: &[f64]) -> Vec<f64> {
    p.iter()
        .enumerate()
        .skip(1)
        .map(|(i, c)| i as f64 * c)
        .collect()
}

fn product(a: &[f64], b: &[f64]) -> Vec<f64> {
    let mut out = vec![0.0; a.len() + b.len() - 1];
    for (i, x) in a.iter().enumerate() {
        for (j, y) in b.iter().enumerate() {
            out[i + j] += x * y;
        }
    }
    out
}

/// `D + K·N`.
fn closed(den: &[f64], num: &[f64], k: f64) -> Vec<f64> {
    (0..den.len().max(num.len()))
        .map(|i| den.get(i).copied().unwrap_or(0.0) + k * num.get(i).copied().unwrap_or(0.0))
        .collect()
}

/// The largest real part of the closed-loop poles at gain `k`.
fn rightmost(den: &[f64], num: &[f64], k: f64) -> f64 {
    roots(&closed(den, num, k))
        .iter()
        .map(|r| r[0])
        .fold(f64::NEG_INFINITY, f64::max)
}

/// `−0,37 ± j1,09`, `−2,26`.
fn complex(r: Point) -> String {
    if r[1].abs() < 1e-9 {
        format_three(r[0])
    } else if r[0].abs() < 1e-9 {
        format!("±j{}", format_three(r[1].abs()))
    } else {
        format!("{} ± j{}", format_three(r[0]), format_three(r[1].abs()))
    }
}

/// The closed-loop poles as a list, each conjugate pair once.
fn pole_list(list: &[Point]) -> String {
    let mut shown: Vec<(Point, usize)> = Vec::new();
    for r in list {
        if r[1] < -1e-9 {
            continue;
        }
        match shown.iter_mut().find(|(p, _)| {
            (p[0] - r[0]).abs() < 1e-6 * (1.0 + r[0].abs()) && (p[1] - r[1]).abs() < 1e-6
        }) {
            Some((_, count)) => *count += 1,
            None => shown.push((*r, 1)),
        }
    }
    shown
        .iter()
        .map(|(p, count)| {
            if *count > 1 {
                format!("{} ({count}×)", complex(*p))
            } else {
                complex(*p)
            }
        })
        .collect::<Vec<_>>()
        .join("; ")
}

/// Puts the roots `new` in the order of `old` (each to its nearest, closest pairs first), so every branch is one
/// line.
fn follow(old: &[Point], new: Vec<Point>) -> Vec<Point> {
    let n = old.len().min(new.len());
    let mut pairs: Vec<(f64, usize, usize)> = Vec::with_capacity(n * n);
    for (i, a) in old.iter().enumerate() {
        for (j, b) in new.iter().enumerate() {
            pairs.push(((a[0] - b[0]).hypot(a[1] - b[1]), i, j));
        }
    }
    pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out = old.to_vec();
    let (mut used_old, mut used_new) = (vec![false; old.len()], vec![false; new.len()]);
    for (_, i, j) in pairs {
        if !used_old[i] && !used_new[j] {
            out[i] = new[j];
            used_old[i] = true;
            used_new[j] = true;
        }
    }
    out
}

/// A small square around `at` (a marked closed-loop pole).
fn square(at: Point, r: f64) -> Vec<Point> {
    vec![
        [at[0] - r, at[1] - r],
        [at[0] + r, at[1] - r],
        [at[0] + r, at[1] + r],
        [at[0] - r, at[1] + r],
        [at[0] - r, at[1] - r],
    ]
}

/// The root locus of `tf` as an open loop. `None` for an improper `L` or one without poles.
pub fn root_locus(tf: &Transfer) -> Option<TransformResult> {
    let num = trimmed(&tf.num);
    let den = trimmed(&tf.den);
    let (n, m) = (den.len() - 1, num.len() - 1);
    if n == 0 || m > n || num.iter().all(|c| *c == 0.0) {
        return None;
    }
    let poles = tf.poles();
    let zeros = tf.zeros();
    // The gains: from 0 over a wide logarithmic range around the one where K·N is as large as D.
    let k_ref = (den[n].abs() / num[m].abs()).max(1e-12);
    let mut gains = vec![0.0];
    const STEPS: usize = 700;
    gains.extend((0..=STEPS).map(|i| k_ref * 10f64.powf(-4.0 + 10.0 * i as f64 / STEPS as f64)));
    let mut current: Vec<Point> = roots(&den);
    if current.len() != n {
        return None;
    }
    let mut branches: Vec<Vec<Point>> = current.iter().map(|r| vec![*r]).collect();
    let right = |list: &[Point]| list.iter().map(|r| r[0]).fold(f64::NEG_INFINITY, f64::max);
    // The largest real part at each gain, for the stability limit.
    let mut rightmost_at: Vec<(f64, f64)> = vec![(0.0, right(&current))];
    for &k in &gains[1..] {
        let next = roots(&closed(&den, &num, k));
        if next.len() != n {
            continue;
        }
        current = follow(&current, next);
        rightmost_at.push((k, right(&current)));
        for (b, r) in branches.iter_mut().zip(&current) {
            b.push(*r);
        }
    }

    // Asymptotes, breakaway points and the stability limit.
    let q = n - m;
    let sigma = if q > 0 {
        let sp: f64 = poles.iter().map(|p| p[0]).sum();
        let sz: f64 = zeros.iter().map(|z| z[0]).sum();
        Some((sp - sz) / q as f64)
    } else {
        None
    };
    let split = {
        let p = closed(
            &product(&derivative(&num), &den),
            &product(&num, &derivative(&den)),
            -1.0,
        );
        let p = trimmed(&p);
        if p.len() < 2 {
            Vec::new()
        } else {
            roots(&p)
                .into_iter()
                .filter(|r| r[1] == 0.0)
                .filter_map(|r| {
                    let nv = eval(&num, r[0]);
                    let k = -eval(&den, r[0]) / nv;
                    (nv.abs() > 1e-12 && k > 1e-9 && k.is_finite()).then_some((r[0], k))
                })
                .collect::<Vec<_>>()
        }
    };
    let mut limits: Vec<(f64, f64, bool)> = Vec::new();
    // Stable (−1), on the axis (0) or unstable (+1); a pole on the axis at K = 0 (an integrator) is no crossing.
    let side = |re: f64| {
        if re < -1e-7 {
            -1
        } else if re > 1e-7 {
            1
        } else {
            0
        }
    };
    let mut known: Option<(f64, f64)> = None;
    let mut steps: Vec<((f64, f64), (f64, f64))> = Vec::new();
    for &(k, re) in &rightmost_at {
        if side(re) == 0 || !re.is_finite() {
            continue;
        }
        if let Some((ka, last)) = known {
            if side(last) != side(re) {
                steps.push(((ka, last), (k, re)));
            }
        }
        known = Some((k, re));
    }
    for ((ka, last), (kb, next)) in steps {
        // Bisection on K for the crossing of the imaginary axis.
        let (mut a, mut b) = (ka, kb);
        for _ in 0..60 {
            let mid = 0.5 * (a + b);
            if (rightmost(&den, &num, mid) < 0.0) == (last < 0.0) {
                a = mid;
            } else {
                b = mid;
            }
        }
        let k = 0.5 * (a + b);
        let omega = roots(&closed(&den, &num, k))
            .iter()
            .filter(|r| r[0].abs() < 1e-3 * (1.0 + r[1].abs()))
            .map(|r| r[1].abs())
            .fold(0.0_f64, f64::max);
        limits.push((k, omega, next >= 0.0));
    }

    // The view: poles, zeros, the centre of the asymptotes, the crossings and the breakaway points, with room.
    let mut reach = 1.0_f64;
    for p in poles.iter().chain(&zeros) {
        reach = reach.max(p[0].abs()).max(p[1].abs());
    }
    if let Some(s) = sigma {
        reach = reach.max(s.abs());
    }
    for &(_, w, _) in &limits {
        reach = reach.max(w);
    }
    for &(s, _) in &split {
        reach = reach.max(s.abs());
    }
    let cap = reach * 1.6;
    let mut curves: Vec<Curve> = Vec::new();
    let (mut x0, mut x1, mut y0, mut y1) = (-cap * 0.4, cap * 0.4, -cap * 0.4, cap * 0.4);
    for b in &branches {
        for piece in pieces(b, cap) {
            for p in &piece {
                (x0, x1) = (x0.min(p[0]), x1.max(p[0]));
                (y0, y1) = (y0.min(p[1]), y1.max(p[1]));
            }
            let mut c = Curve::new(piece, "");
            c.arrow = ArrowAt::Middle;
            curves.push(c);
        }
    }
    if curves.is_empty() {
        return None;
    }
    let mut asymptotes: Vec<Curve> = Vec::new();
    let mut rows: Vec<(String, String)> = vec![(
        "Pole des geschlossenen Kreises für K = 0 … ∞".into(),
        "1 + K·L(s) = 0".into(),
    )];
    if let Some(s) = sigma {
        let mut angles: Vec<String> = Vec::new();
        for k in 0..q {
            let a = (2 * k + 1) as f64 * 180.0 / q as f64;
            let a = if a > 180.0 { a - 360.0 } else { a };
            if a > 0.0 && a < 180.0 - 1e-9 {
                angles.push(format!("±{}°", format_three(a)));
            } else if (a - 180.0).abs() < 1e-9 {
                angles.push("180°".into());
            }
        }
        rows.push((
            "Asymptoten".into(),
            format!("σ_a = {}; {}", format_three(s), angles.join(", ")),
        ));
        // The asymptotes, dashed, from their centre to the edge of the view, under the branches (2026-12-20:
        // drawn on top they hid the branches that run along them). Named in the rows of the locus.
        for k in 0..q {
            let a = ((2 * k + 1) as f64 * 180.0 / q as f64).to_radians();
            let far = cap * 1.2;
            let mut c = Curve::new(vec![[s, 0.0], [s + far * a.cos(), far * a.sin()]], "");
            c.dashed = true;
            c.tone = Tone::Neutral;
            asymptotes.push(c);
        }
    }
    for &(s, k) in &split {
        rows.push((
            "Verzweigungspunkt".into(),
            format!("s = {} (K = {})", format_three(s), format_three(k)),
        ));
    }
    for &(k, w, unstable) in &limits {
        rows.push((
            if unstable {
                "Stabilitätsgrenze: instabil ab"
            } else {
                "Stabilitätsgrenze: stabil ab"
            }
            .into(),
            format!("K_krit = {}, s = ±j{}", format_three(k), format_three(w)),
        ));
    }
    let typed = roots(&closed(&den, &num, 1.0));
    let stable = typed.iter().all(|r| r[0] < -1e-9);
    rows.push((
        if stable {
            "Mit K = 1 (wie eingegeben) stabil"
        } else {
            "Mit K = 1 (wie eingegeben) instabil"
        }
        .into(),
        format!("s = {}", pole_list(&typed)),
    ));
    curves[0].label = "Wurzelortskurve".into();
    curves[0].rows = rows;
    asymptotes.append(&mut curves);
    let mut curves = asymptotes;
    let mut spec = plane(x0, x1, y0, y1);
    let r = spec.x.step * 0.07;
    for (i, p) in typed.iter().enumerate() {
        if p[0].hypot(p[1]) > cap {
            continue;
        }
        let mut c = Curve::new(square(*p, r), if i == 0 { "K = 1" } else { "" });
        c.tone = Tone::Warning;
        curves.push(c);
    }
    spec.poles = poles;
    spec.zeros = zeros;
    spec.tf = format!("L(s) = {}", crate::control::to_text(tf));
    Some(TransformResult {
        spec,
        content: TransformedContent::Curves(curves),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(r: &TransformResult) -> Vec<String> {
        let TransformedContent::Curves(c) = &r.content else {
            panic!()
        };
        let main = c.iter().find(|c| c.label == "Wurzelortskurve").unwrap();
        main.rows.iter().map(|(w, f)| format!("{w}: {f}")).collect()
    }

    #[test]
    fn three_equal_poles_cross_the_axis_at_k_four() {
        // L = 2/(s + 1)³: (s + 1)³ + 2K = 0 crosses at 1 + 2K·… = 8, K = 4, ω = √3; asymptotes from −1 at ±60°, 180°.
        let tf = Transfer::parse("2/(s+1)^3", 's').unwrap();
        let r = root_locus(&tf).unwrap();
        let text = rows(&r);
        assert!(
            text.iter().any(|t| t == "Asymptoten: σ_a = −1; ±60°, 180°"),
            "{text:?}"
        );
        assert!(
            text.iter()
                .any(|t| t == "Stabilitätsgrenze: instabil ab: K_krit = 4, s = ±j1,73"),
            "{text:?}"
        );
        assert!(
            text.iter()
                .any(|t| t.starts_with("Mit K = 1 (wie eingegeben) stabil")),
            "{text:?}"
        );
        assert_eq!(r.spec.poles.len(), 3);
        assert!(r.spec.tf.starts_with("L(s) = "));
        let TransformedContent::Curves(c) = &r.content else {
            panic!()
        };
        // Three branches with arrows from −1, three dashed asymptotes, three marked poles for K = 1.
        assert_eq!(c.iter().filter(|c| c.arrow == ArrowAt::Middle).count(), 3);
        assert_eq!(c.iter().filter(|c| c.dashed).count(), 3);
        assert_eq!(c.iter().filter(|c| c.tone == Tone::Warning).count(), 3);
        // The asymptotes come first, under the branches, without names of their own.
        assert!(c[..3].iter().all(|c| c.dashed && c.label.is_empty()));
        assert_eq!(c[3].label, "Wurzelortskurve");
    }

    #[test]
    fn two_poles_break_away_halfway_between_them() {
        // L = 1/(s(s + 2)): s² + 2s + K = 0 breaks away at s = −1 with K = 1, asymptotes ±90° from −1, always stable.
        let tf = Transfer::parse("1/(s*(s+2))", 's').unwrap();
        let text = rows(&root_locus(&tf).unwrap());
        assert!(
            text.iter()
                .any(|t| t == "Verzweigungspunkt: s = −1 (K = 1)"),
            "{text:?}"
        );
        assert!(
            text.iter().any(|t| t == "Asymptoten: σ_a = −1; ±90°"),
            "{text:?}"
        );
        assert!(
            !text.iter().any(|t| t.starts_with("Stabilitätsgrenze")),
            "{text:?}"
        );
        // A zero more than poles has no locus.
        assert!(root_locus(&Transfer::parse("s^2/(s+1)", 's').unwrap()).is_none());
    }
}
