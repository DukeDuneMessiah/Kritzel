//! Cover tool after the legacy Android InkPageView.begin/move/finishCover and EditorController.
use crate::{geom::Bounds, model::Element, selection, study::Cover};
use serde::{Deserialize, Serialize};
#[derive(Clone, Copy, Debug)]
pub struct CoverOptions {
    pub w: f64,
    pub h: f64,
    pub handle_radius: f64,
    pub hit_slop: f64,
    pub endless: bool,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CoverEdit {
    pub removed: Vec<String>,
    pub added: Vec<Cover>,
}
#[derive(Clone, Debug)]
enum Kind {
    New,
    Move(Cover),
    Resize(Cover),
}
#[derive(Clone, Debug)]
pub struct CoverGesture {
    kind: Kind,
    start: (f64, f64),
    anchor: (f64, f64),
    size: (f64, f64),
    color: i64,
    preview: Option<Cover>,
    endless: bool,
}
impl CoverGesture {
    #[allow(clippy::too_many_arguments)]
    pub fn begin(
        covers: &[Cover],
        selected: Option<&str>,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        handle_radius: f64,
        color: i64,
    ) -> Result<Self, String> {
        Self::begin_options(
            covers,
            selected,
            x,
            y,
            CoverOptions {
                w,
                h,
                handle_radius,
                hit_slop: 0.,
                endless: false,
            },
            color,
        )
    }
    pub fn begin_options(
        covers: &[Cover],
        selected: Option<&str>,
        x: f64,
        y: f64,
        options: CoverOptions,
        color: i64,
    ) -> Result<Self, String> {
        let CoverOptions {
            w,
            h,
            handle_radius,
            hit_slop,
            endless,
        } = options;
        if ![x, y, w, h, handle_radius, hit_slop]
            .iter()
            .all(|v| v.is_finite())
            || w <= 0.
            || h <= 0.
            || handle_radius < 0.
            || hit_slop < 0.
        {
            return Err("Ungültige Abdeckungsgeste oder Seitengrösse.".into());
        }
        let mut kind = Kind::New;
        let mut anchor = (x, y);
        let mut preview = None;
        if let Some(cover) = covers
            .iter()
            .find(|c| Some(c.id.as_str()) == selected && c.valid())
        {
            let b = cover.bounds();
            let mut distance = handle_radius;
            for (hx, hy, ax, ay) in [
                (b.l, b.t, b.r, b.b),
                (b.r, b.t, b.l, b.b),
                (b.r, b.b, b.l, b.t),
                (b.l, b.b, b.r, b.t),
            ] {
                let d = (x - hx).hypot(y - hy);
                if d <= distance {
                    distance = d;
                    anchor = (ax, ay);
                    kind = Kind::Resize(cover.clone());
                    preview = Some(cover.clone());
                }
            }
        }
        if matches!(kind, Kind::New) {
            if let Some(hit) = covers
                .iter()
                .rev()
                .find(|c| c.valid() && c.bounds().expanded(hit_slop).contains(x, y))
            {
                kind = Kind::Move(hit.clone());
                preview = Some(hit.clone());
            }
        }
        Ok(Self {
            kind,
            start: (x, y),
            anchor,
            size: (w, h),
            color,
            preview,
            endless,
        })
    }
    pub fn selected_id(&self) -> Option<&str> {
        match &self.kind {
            Kind::New => None,
            Kind::Move(c) | Kind::Resize(c) => Some(&c.id),
        }
    }
    pub fn preview(&self) -> Option<&Cover> {
        self.preview.as_ref()
    }
    pub fn update(&mut self, x: f64, y: f64) -> Result<(), String> {
        if !x.is_finite() || !y.is_finite() {
            return Err("Ungültige Stiftposition.".into());
        }
        let clamp = |v: f64, max: f64| if self.endless { v } else { v.clamp(0., max) };
        match &self.kind {
            Kind::New => {
                let (l, r, t, b) = (
                    clamp(self.anchor.0.min(x), self.size.0),
                    clamp(self.anchor.0.max(x), self.size.0),
                    clamp(self.anchor.1.min(y), self.size.1),
                    clamp(self.anchor.1.max(y), self.size.1),
                );
                if r - l >= 1. && b - t >= 1. {
                    let next = self.preview.get_or_insert_with(|| Cover {
                        id: "preview".into(),
                        x: l,
                        y: t,
                        w: r - l,
                        h: b - t,
                        c: self.color,
                        extra: Default::default(),
                    });
                    next.x = l;
                    next.y = t;
                    next.w = r - l;
                    next.h = b - t;
                } else {
                    self.preview = None;
                }
            }
            Kind::Move(base) => {
                let next = self.preview.as_mut().ok_or("Abdeckungsvorschau fehlt.")?;
                next.x = clamp(base.x + x - self.start.0, (self.size.0 - base.w).max(0.));
                next.y = clamp(base.y + y - self.start.1, (self.size.1 - base.h).max(0.));
            }
            Kind::Resize(_) => {
                let (px, py) = (clamp(x, self.size.0), clamp(y, self.size.1));
                let (mut l, mut r, mut t, mut b) = (
                    self.anchor.0.min(px),
                    self.anchor.0.max(px),
                    self.anchor.1.min(py),
                    self.anchor.1.max(py),
                );
                if r - l < 12. {
                    if px >= self.anchor.0 {
                        r = l + 12.;
                    } else {
                        l = r - 12.;
                    }
                }
                if b - t < 12. {
                    if py >= self.anchor.1 {
                        b = t + 12.;
                    } else {
                        t = b - 12.;
                    }
                }
                let next = self.preview.as_mut().ok_or("Abdeckungsvorschau fehlt.")?;
                next.x = l;
                next.y = t;
                next.w = r - l;
                next.h = b - t;
            }
        }
        Ok(())
    }
    pub fn finish(self, id: &str, is_tap: bool) -> Option<CoverEdit> {
        let mut next = self.preview?;
        match self.kind {
            Kind::New if next.w >= 12. && next.h >= 12. && !id.is_empty() => {
                next.id = id.into();
                Some(CoverEdit {
                    removed: vec![],
                    added: vec![next],
                })
            }
            Kind::Move(base) | Kind::Resize(base) if !is_tap && base != next => Some(CoverEdit {
                removed: vec![base.id],
                added: vec![next],
            }),
            _ => None,
        }
    }
}
pub fn cover_selection(
    elements: &[Element],
    ids: &[String],
    id: &str,
    w: f64,
    h: f64,
    color: i64,
) -> Option<Cover> {
    if id.is_empty() || !w.is_finite() || !h.is_finite() || w <= 0. || h <= 0. {
        return None;
    }
    let b = elements
        .iter()
        .filter(|e| e.id().is_some_and(|id| ids.iter().any(|s| s == id)))
        .filter_map(selection::bounds)
        .reduce(Bounds::union)?;
    let x = (b.l - 4.).max(0.);
    let y = (b.t - 4.).max(0.);
    let cover = Cover {
        id: id.into(),
        x,
        y,
        w: ((b.r + 4.).min(w) - x).max(12.),
        h: ((b.b + 4.).min(h) - y).max(12.),
        c: color,
        extra: Default::default(),
    };
    cover.valid().then_some(cover)
}

/// Tape in a lasso selection under a selection command (user wish 2026-12-12): a transform moves and scales it, a
/// recolor colors it, delete removes it; other commands leave tape alone. `None`: no tape changes.
pub fn selection_edit(
    covers: &[Cover],
    ids: &[String],
    command: &selection::Command,
) -> Option<CoverEdit> {
    let picked: Vec<&Cover> = covers
        .iter()
        .filter(|c| ids.contains(&c.id))
        .collect();
    if picked.is_empty() {
        return None;
    }
    let removed = picked.iter().map(|c| c.id.clone()).collect();
    let added = match command {
        selection::Command::Delete => vec![],
        selection::Command::Transform { transform } => picked
            .iter()
            .map(|c| c.transformed(*transform))
            .collect::<Option<Vec<_>>>()?,
        selection::Command::Recolor { color } => picked
            .iter()
            .map(|c| Cover {
                c: *color,
                ..(*c).clone()
            })
            .collect(),
        _ => return None,
    };
    let unchanged = added.len() == picked.len() && added.iter().zip(&picked).all(|(a, b)| a == *b);
    (!unchanged).then_some(CoverEdit { removed, added })
}
