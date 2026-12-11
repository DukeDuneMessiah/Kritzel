use super::*;
use crate::model::Element;

/// PDF from object bodies (object `n` = `bodies[n - 1]`) with a classic cross-reference table.
fn build(bodies: &[String], trailer_extra: &str) -> Vec<u8> {
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offsets = vec![];
    for (i, body) in bodies.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n{body}\nendobj\n", i + 1).as_bytes());
    }
    let at = out.len();
    let size = bodies.len() + 1;
    let mut table = format!("xref\n0 {size}\n0000000000 65535 f \n");
    for o in &offsets {
        table.push_str(&format!("{o:010} 00000 n \n"));
    }
    table.push_str(&format!(
        "trailer\n<< /Size {size} /Root 1 0 R{trailer_extra} >>\nstartxref\n{at}\n%%EOF\n"
    ));
    out.extend_from_slice(table.as_bytes());
    out
}

fn stream(dict: &str, data: &str) -> String {
    format!(
        "<< {dict} /Length {} >>\nstream\n{data}\nendstream",
        data.len()
    )
}

/// One page 200 × 300 pt (optionally rotated) with:
/// 4 = red pen line from (20,280) to (180,280) in user space, width 2 via `/BS` (reference)
/// 5 = cyan highlighter (transparency only in the appearance, like Goodnotes) with two strokes
/// 6 = hidden ink, 7 = foreign note; plus a black ink dictionary written directly into `/Annots` (like PDFium).
fn sample(rotate: i32, trailer_extra: &str) -> Vec<u8> {
    sample_sized(rotate, trailer_extra, (200.0, 300.0))
}

/// [`sample`] on a page of another size (the ink stays in the lower left corner).
fn sample_sized(rotate: i32, trailer_extra: &str, (w, h): (f64, f64)) -> Vec<u8> {
    let page = format!(
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {w} {h}] /Rotate {rotate} /Contents 3 0 R \
         /Annots [4 0 R 5 0 R 6 0 R 7 0 R << /Type /Annot /Subtype /Ink /Rect [0 0 10 10] \
         /InkList [[1 1 9 9]] /C [0 0 0] >>] >>"
    );
    let bodies = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [8 0 R] /Count 1 >>".to_string(),
        stream("", ""),
        "<< /Type /Annot /Subtype /Ink /Rect [18 278 182 282] /F 4 /BS 9 0 R /Border [0 0 7] \
         /C [1 0 0] /InkList [[20 280 100 280 180 280]] /AP << /N 10 0 R >> >>"
            .to_string(),
        "<< /Type /Annot /Subtype /Ink /Rect [10 90 190 160] /F 4 /Border [0 0 8] /C [0 1 1] \
         /InkList [[20 100 180 100] [20 150 180 150]] /AP << /N 11 0 R >> >>"
            .to_string(),
        "<< /Type /Annot /Subtype /Ink /Rect [0 0 50 50] /F 2 /InkList [[5 5 40 40]] >>"
            .to_string(),
        "<< /Type /Annot /Subtype /Text /Rect [5 5 20 20] /Contents (fremd) >>".to_string(),
        page,
        "<< /W 2 >>".to_string(),
        stream(
            "/Type /XObject /Subtype /Form /BBox [18 278 182 282]",
            "1 0 0 RG 2 w 1 J 20 280 m 180 280 l S",
        ),
        stream(
            "/Type /XObject /Subtype /Form /BBox [10 90 190 160] \
             /Resources << /ExtGState << /Gs1 12 0 R /Gs2 << /BM /Multiply >> >> >>",
            "/Gs1 gs 0 1 1 RG 8 w 20 100 m 180 100 l S 20 150 m 180 150 l S",
        ),
        "<< /Type /ExtGState /CA 0.5 >>".to_string(),
    ];
    build(&bodies, trailer_extra)
}

/// Annotation references left on page 1.
fn remaining_annots(pdf: &[u8]) -> Vec<String> {
    let doc = Pdf::new(Arc::new(pdf.to_vec())).unwrap();
    let pages = doc.pages();
    let page = pages.iter().next().unwrap();
    let list = page.raw().get::<Array<'_>>(b"Annots").unwrap();
    list.raw_iter()
        .map(|item| match item {
            MaybeRef::Ref(r) => format!("{} R", r.obj_number),
            MaybeRef::NotRef(_) => "direct".into(),
        })
        .collect()
}

fn darkest(pdf: &[u8], x: f64, y: f64) -> u8 {
    // The darkest channel in a small window around the point (display coordinates, y down).
    let raster = crate::pdf::render_page(Arc::new(pdf.to_vec()), 0, 600).unwrap();
    let scale = 600.0 / 300.0;
    let (cx, cy) = ((x * scale) as isize, (y * scale) as isize);
    let mut min = 255u8;
    for dy in -2..=2 {
        for dx in -2..=2 {
            let (px, py) = ((cx + dx) as usize, (cy + dy) as usize);
            let i = (py * raster.width + px) * 4;
            min = min
                .min(raster.rgba[i])
                .min(raster.rgba[i + 1])
                .min(raster.rgba[i + 2]);
        }
    }
    min
}

#[test]
fn ink_annotations_are_read_with_width_color_and_highlighter() {
    let pages = read(&sample(0, "")).unwrap();
    assert_eq!(pages.len(), 1);
    let inks = &pages[0];
    // The hidden ink is not taken over; the direct dictionary is.
    assert_eq!(inks.len(), 3);
    let pen = &inks[0];
    assert_eq!(pen.pos, 0);
    // `/BS /W` wins over `/Border`; y flipped into the display (300 - 280 = 20).
    assert_eq!(pen.width, 2.0);
    assert_eq!(pen.color, 0xFF0000);
    assert!(!pen.highlighter);
    assert_eq!(
        pen.lines,
        vec![vec![(20.0, 20.0), (100.0, 20.0), (180.0, 20.0)]]
    );
    let marker = &inks[1];
    assert!(marker.highlighter, "transparency from the appearance");
    assert_eq!(marker.color, 0x00FFFF);
    assert_eq!(marker.width, 8.0);
    assert_eq!(marker.lines.len(), 2);
    assert_eq!(marker.lines[1][0], (20.0, 150.0));
    let direct = &inks[2];
    assert_eq!((direct.pos, direct.color, direct.width), (4, 0x000000, 1.0));
    assert_eq!(direct.lines, vec![vec![(1.0, 299.0), (9.0, 291.0)]]);
}

#[test]
fn take_over_makes_strokes_and_removes_exactly_the_converted_annotations() {
    let original = sample(0, "");
    let taken = take_over(original.clone()).unwrap();
    assert_eq!(
        taken.strokes(),
        4,
        "pen + two highlighter strokes + direct ink"
    );
    let strokes = &taken.pages[0];
    assert_eq!(strokes[0].pen, "BALLPOINT");
    assert_eq!(strokes[0].w, 2.0);
    assert_eq!(strokes[0].c, 0xFFFF0000u32 as i32 as i64);
    assert_eq!(&strokes[0].p[..3], &[20.0, 20.0, 0.5]);
    assert_eq!(strokes[1].pen, "HIGHLIGHTER");
    assert_eq!(strokes[2].pen, "HIGHLIGHTER");
    let ids: BTreeSet<_> = strokes.iter().map(|s| s.id.clone()).collect();
    assert_eq!(ids.len(), 4, "unique stroke ids");
    // Original bytes in front, only an update appended (without Kritzel's overlay marker).
    assert!(taken.pdf.starts_with(&original));
    assert!(!taken.pdf.windows(15).any(|w| w == b"KritzelOverlay "));
    // Hidden ink and foreign note stay.
    assert_eq!(remaining_annots(&taken.pdf), ["6 R", "7 R"]);
    // The pen line is no longer drawn by the background, so it does not appear twice.
    assert!(darkest(&original, 100.0, 20.0) < 80);
    assert!(darkest(&taken.pdf, 100.0, 20.0) > 240);
}

#[test]
fn rotated_pages_put_the_strokes_where_the_pdf_shows_them() {
    let original = sample(90, "");
    let taken = take_over(original.clone()).unwrap();
    // Rotated by 90°: the display is 300 × 200 and the pen line runs vertically. Every stroke point must lie on the
    // line as the PDF draws it.
    let pen = &taken.pages[0][0];
    let points = pen.p.as_chunks::<3>().0.iter().map(|p| (p[0], p[1]));
    assert!(points.clone().all(|(x, _)| x == 280.0), "{:?}", pen.p);
    for (x, y) in points {
        assert!(
            darkest(&original, x, y) < 80,
            "({x}, {y}) not on the drawn line"
        );
    }
    assert!(darkest(&original, 200.0, 100.0) > 240);
}

#[test]
fn pdf_notebook_gets_editable_strokes_and_a_clean_background() {
    let file = crate::assets::pdf_notebook("n1".into(), "Export".into(), 1, sample(0, "")).unwrap();
    let elements = &file.pages["p0"].elements;
    assert_eq!(elements.len(), 5);
    assert!(elements[..4]
        .iter()
        .all(|e| matches!(e, Element::Stroke(_))));
    // The foreign sticky note became a comment (`pdf_notes`), the hidden ink stays.
    assert!(matches!(&elements[4], Element::Comment(c) if c.text.as_deref() == Some("fremd")));
    let reopened = crate::KritzelFile::read(&file.write().unwrap()).unwrap();
    assert_eq!(reopened.pages["p0"].elements.len(), 5);
    let background = reopened.entry("sources/pdf.pdf").unwrap();
    assert_eq!(remaining_annots(background), ["6 R"]);
}

#[test]
fn opening_a_pdf_directly_leaves_its_ink_untouched() {
    let original = sample(0, "");
    let file = crate::pdf_overlay::open(original.clone(), "n1".into(), "PDF".into(), 1).unwrap();
    assert!(file.pages["p0"].elements.is_empty());
    assert_eq!(file.entry("sources/pdf.pdf"), Some(&original[..]));
}

#[test]
fn encrypted_or_ink_free_pdfs_stay_unchanged() {
    let encrypted = sample(0, " /Encrypt << /Filter /Standard >>");
    if let Ok(taken) = take_over(encrypted.clone()) {
        assert_eq!(taken.pdf, encrypted);
        assert_eq!(taken.strokes(), 0, "handwriting stays as background");
    }
    let plain = build(
        &[
            "<< /Type /Catalog /Pages 2 0 R >>".into(),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".into(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 300] >>".into(),
        ],
        "",
    );
    let taken = take_over(plain.clone()).unwrap();
    assert_eq!(taken.pdf, plain);
    assert_eq!(taken.strokes(), 0);
}

#[test]
fn colors_in_gray_rgb_and_cmyk() {
    assert_eq!(color(&[]), None);
    assert_eq!(color(&[0.5]), Some(0x808080));
    assert_eq!(color(&[0.0, 0.0, 1.0]), Some(0x0000FF));
    assert_eq!(color(&[0.0, 1.0, 1.0, 0.0]), Some(0xFF0000));
}

/// Local check against real exports (never committed): `KRITZEL_PDF_INK_DIR=<folder> cargo test -p kritzel-core
/// --features pdf real_exports -- --nocapture`. Every visible ink annotation must become strokes, and the background
/// must keep none of them.
#[test]
fn real_exports() {
    let Ok(dir) = std::env::var("KRITZEL_PDF_INK_DIR") else {
        return;
    };
    let mut files = vec![std::path::PathBuf::from(dir)];
    let mut pdfs = vec![];
    while let Some(path) = files.pop() {
        if path.is_dir() {
            files.extend(std::fs::read_dir(&path).unwrap().map(|e| e.unwrap().path()));
        } else if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
        {
            pdfs.push(path);
        }
    }
    pdfs.sort();
    for path in pdfs {
        let bytes = std::fs::read(&path).unwrap();
        let annots: usize = read(&bytes).unwrap().iter().map(Vec::len).sum();
        let start = std::time::Instant::now();
        let taken = take_over(bytes).unwrap();
        let ms = start.elapsed().as_millis();
        let left: usize = read(&taken.pdf).unwrap().iter().map(Vec::len).sum();
        println!(
            "{:>6} ink → {:>6} strokes, {left} left, {ms:>5} ms, {} pages",
            annots,
            taken.strokes(),
            taken.pages.len()
        );
        assert_eq!(left, 0, "{}", path.display());
        assert!(taken.strokes() >= annots);
    }
}

#[test]
fn the_sample_export_becomes_ten_editable_strokes_and_keeps_the_note() {
    let sample = sample_pdf();
    let taken = take_over(sample.clone()).unwrap();
    // Wave, underline, five circles, highlighter, two strokes of the direct "y".
    assert_eq!(taken.strokes(), 10);
    let pens: Vec<&str> = taken.pages[0].iter().map(|s| s.pen.as_str()).collect();
    assert_eq!(pens.iter().filter(|p| **p == "HIGHLIGHTER").count(), 1);
    assert_eq!(
        remaining_annots(&taken.pdf),
        ["15 R"],
        "only the foreign note"
    );
    // The printed text stays in the background, the handwriting does not.
    let raster = crate::pdf::render_page(Arc::new(taken.pdf), 0, 842).unwrap();
    let dark = |x: usize, y: usize| raster.rgba[(y * raster.width + x) * 4] < 128;
    assert!((60..140).any(|x| (64..76).any(|y| dark(x, y))), "title");
    let wave = &taken.pages[0][0];
    let (x, y) = (wave.p[30] as usize, wave.p[31] as usize);
    assert!(!(x - 1..=x + 1).any(|x| (y - 1..=y + 1).any(|y| dark(x, y))));
}

#[test]
fn only_a_single_page_far_beyond_a3_and_no_paper_format_counts_as_a_canvas() {
    use crate::assets::is_canvas_export;
    // Goodnotes "Infinite Space" export.
    assert!(is_canvas_export(&[(3052.0, 2597.0)]));
    assert!(is_canvas_export(&[(1500.0, 1500.0)]));
    // Paper stays paper, also large formats and landscape.
    for size in [
        (595.0, 842.0),
        (842.0, 595.0),
        (842.0, 1191.0),
        (1191.0, 1684.0),
        (2384.0, 3370.0),
        (612.0, 792.0),
    ] {
        assert!(!is_canvas_export(&[size]), "{size:?}");
    }
    // Small odd sizes (slides, scans) and several pages stay pages.
    assert!(!is_canvas_export(&[(720.0, 405.0)]));
    assert!(!is_canvas_export(&[(3052.0, 2597.0), (3052.0, 2597.0)]));
}

#[test]
fn a_canvas_export_becomes_an_endless_notebook_with_the_page_as_locked_background() {
    let pdf = sample_sized(0, "", (3000.0, 2500.0));
    let file = crate::assets::pdf_notebook("n1".into(), "Tafel".into(), 1, pdf).unwrap();
    assert!(
        crate::endless::single_canvas(&file.meta),
        "one endless page"
    );
    let page = &file.meta.pages[0];
    assert_eq!(page.tpl, "BLANK");
    let elements = &file.pages[&page.id].elements;
    // Background first, then the four strokes on top.
    let Element::Image(background) = &elements[0] else {
        panic!("background image first");
    };
    assert_eq!(
        (background.x, background.y, background.w, background.h),
        (0.0, 0.0, 3000.0, 2500.0)
    );
    assert_eq!(background.lk, Some(true));
    assert_eq!(background.extra["src"], "pdf");
    assert_eq!(background.extra["idx"], 0);
    // Plus the foreign sticky note as a comment.
    assert_eq!(elements.len(), 6);
    assert!(matches!(&elements[5], Element::Comment(_)));
    let Element::Stroke(pen) = &elements[1] else {
        panic!("stroke");
    };
    // User y = 280 on a 2500 pt high page lies at 2220 from the top.
    assert_eq!(&pen.p[..2], &[20.0, 2220.0]);
    // The background PDF no longer draws the ink, and everything survives saving.
    let reopened = crate::KritzelFile::read(&file.write().unwrap()).unwrap();
    assert_eq!(reopened.pages[&page.id].elements.len(), 6);
    assert_eq!(
        remaining_annots(reopened.entry("sources/pdf.pdf").unwrap()),
        ["6 R"]
    );
    assert!(reopened.entry("endless.json").is_some());
}

/// Browser highlighters: Firefox (pdf.js) draws them opaque with `/BM /Multiply` and names them
/// `/IT /InkHighlight`; Edge uses the same intent with `/CA 0.8`. A plain opaque pen next to them stays a pen.
#[test]
fn browser_highlighters_are_recognized_by_intent_and_multiply() {
    let page = "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 300] /Contents 3 0 R \
                /Annots [4 0 R 5 0 R 6 0 R] >>";
    let bodies = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [7 0 R] /Count 1 >>".to_string(),
        stream("", ""),
        // Firefox: intent and multiplying appearance, fully opaque.
        "<< /Type /Annot /Subtype /Ink /IT /InkHighlight /CA 1 /Rect [10 90 190 110] /F 4 /BS << /W 12 >> \
         /C [1 1 0] /InkList [[20 100 180 100]] /AP << /N 8 0 R >> >>"
            .to_string(),
        // Only the multiplying appearance, no intent.
        "<< /Type /Annot /Subtype /Ink /Rect [10 190 190 210] /F 4 /BS << /W 12 >> \
         /C [0 1 0] /InkList [[20 200 180 200]] /AP << /N 9 0 R >> >>"
            .to_string(),
        // An opaque pen.
        "<< /Type /Annot /Subtype /Ink /Rect [10 40 190 60] /F 4 /BS << /W 1.5 >> \
         /C [0 0 0] /InkList [[20 50 180 50]] >>"
            .to_string(),
        page.to_string(),
        stream(
            "/Type /XObject /Subtype /Form /BBox [10 90 190 110] \
             /Resources << /ExtGState << /R0 << /BM /Multiply >> >> >>",
            "/R0 gs 1 1 0 RG 12 w 20 100 m 180 100 l S",
        ),
        stream(
            "/Type /XObject /Subtype /Form /BBox [10 190 190 210] \
             /Resources << /ExtGState << /R0 << /BM /Multiply /CA 1 >> >> >>",
            "/R0 gs 0 1 0 RG 12 w 20 200 m 180 200 l S",
        ),
    ];
    let inks = &read(&build(&bodies, "")).unwrap()[0];
    let kinds: Vec<bool> = inks.iter().map(|i| i.highlighter).collect();
    assert_eq!(kinds, [true, true, false]);
}
