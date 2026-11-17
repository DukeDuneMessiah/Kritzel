//! Replays a pen recording (docs/stift-latenz, report 20) against the predictor.
//! Usage: KRITZEL_REPLAY_LOG=path/to/stift-....log cargo test -p kritzel-core --test predict_replay -- --nocapture
//! Without the environment variable the test does nothing.

use kritzel_core::predict::PenPredictor;

const MM_PER_UNIT: f64 = 1.0 / 97.0;
const STEP: f64 = 7.5;

fn lade(pfad: &str) -> Vec<Vec<(f64, f64)>> {
    let text = std::fs::read_to_string(pfad).expect("Log lesbar");
    let mut strecken: Vec<Vec<(f64, f64)>> = vec![];
    let mut cur: Vec<(f64, f64)> = vec![];
    let mut prev: Option<u16> = None;
    for z in text.lines() {
        let p: Vec<&str> = z.split_whitespace().collect();
        if p.len() < 6 || p[0] != "HID" || p[3] != "20" {
            continue;
        }
        let h: Vec<u8> = (0..p[5].len() / 2)
            .map(|i| u8::from_str_radix(&p[5][2 * i..2 * i + 2], 16).unwrap())
            .collect();
        let g = |i: usize| h[i] as u16 | (h[i + 1] as u16) << 8;
        let (x, y, pr, c) = (g(2), g(4), g(6), g(20));
        let luecke = prev.is_some_and(|q| !(74..=76).contains(&c.wrapping_sub(q)));
        prev = Some(c);
        if luecke || pr == 0 {
            if cur.len() > 12 {
                strecken.push(std::mem::take(&mut cur));
            }
            cur.clear();
        }
        if pr > 0 {
            cur.push((x as f64 * MM_PER_UNIT, y as f64 * MM_PER_UNIT));
        }
    }
    if cur.len() > 12 {
        strecken.push(cur);
    }
    strecken
}

fn q95(mut v: Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[(0.95 * v.len() as f64) as usize]
}

#[test]
fn abspielen() {
    let Ok(pfad) = std::env::var("KRITZEL_REPLAY_LOG") else {
        return;
    };
    let strecken = lade(&pfad);
    println!(
        "{} Strecken, {} Punkte",
        strecken.len(),
        strecken.iter().map(Vec::len).sum::<usize>()
    );
    for h in [20.0, 30.0, 40.0] {
        let (mut fehler, mut ueber) = (vec![], vec![]);
        for pts in &strecken {
            let mut p = PenPredictor::new(1.0);
            for (i, &(x, y)) in pts.iter().enumerate() {
                p.push(STEP, x, y);
                let hi = (h / STEP).ceil() as usize;
                if i < 8 || i + hi + 1 >= pts.len() {
                    continue;
                }
                let tt = i as f64 + h / STEP;
                let a = tt as usize;
                let fr = tt - a as f64;
                let truth = (
                    pts[a].0 * (1.0 - fr) + pts[a + 1].0 * fr,
                    pts[a].1 * (1.0 - fr) + pts[a + 1].1 * fr,
                );
                let Some((dx, dy)) = p.displacement(h) else {
                    continue;
                };
                let pr = (x + dx, y + dy);
                fehler.push((pr.0 - truth.0).hypot(pr.1 - truth.1));
                let tv = (truth.0 - pts[i].0, truth.1 - pts[i].1);
                let nt = tv.0.hypot(tv.1);
                if nt > 0.05 {
                    let along = ((pr.0 - truth.0) * tv.0 + (pr.1 - truth.1) * tv.1) / nt;
                    ueber.push(along.max(0.0));
                }
            }
        }
        let mut s = fehler.clone();
        s.sort_by(|a, b| a.partial_cmp(b).unwrap());
        println!(
            "h{h}: Median {:.2} p95 {:.2} Ueberschwingen p95 {:.2} (Fehler in mm)",
            s[s.len() / 2],
            q95(fehler),
            q95(ueber)
        );
    }
}
