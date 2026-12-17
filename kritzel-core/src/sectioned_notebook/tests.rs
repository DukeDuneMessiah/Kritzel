use super::*;
use crate::chart::{ChartKind, Range};
use crate::model::Element;

fn draw(r: Rendered) -> Result<Drawn, String> {
    Ok((
        b"\x89PNG\r\n\x1a\nTEST".to_vec(),
        (10, 10),
        (r.width, r.height),
    ))
}

fn build(page: &OnePage) -> Built {
    build_page(
        page,
        1_763_200_000_000,
        &BuildOptions {
            id: "onetest".into(),
            title: "Test".into(),
            folder: "Physik/Theorie".into(),
            draw: &draw,
            sharp_pdf: false,
            progress: &|_, _| {},
        },
    )
    .unwrap()
}

fn elements(b: &Built) -> &[Element] {
    &b.file.pages["p1"].elements
}

#[test]
fn seite_wird_endlosheft_im_onenote_modus() {
    let b = build(&sample_page());
    let m = &b.file.meta;
    assert_eq!(m.pages.len(), 1);
    assert_eq!(m.pages[0].endless, Some(true));
    assert!(crate::endless::single_canvas(m));
    assert_eq!(
        crate::endless::CanvasMode::notebook_override(m),
        Some(crate::endless::CanvasMode::OneNote)
    );
    assert_eq!(m.folder, "Physik/Theorie");
    // Blank paper as in OneNote.
    let endless = crate::endless::EndlessData::read(b.file.entry("endless.json").unwrap()).unwrap();
    assert_eq!(endless.config("p1").bg, "BLANK");
    assert_eq!(m.created, 1_763_000_000_000);
    // Round trip through the archive without loss.
    let reread = KritzelFile::read(&b.file.write().unwrap()).unwrap();
    assert_eq!(reread.pages["p1"].elements, b.file.pages["p1"].elements);
    assert_eq!(reread.meta.sources, vec!["one1".to_string()]);
}

#[test]
fn ausdrucke_zeigen_auf_die_original_pdf_und_sind_gesperrt() {
    let b = build(&sample_page());
    let pdf_pages: Vec<_> = elements(&b)
        .iter()
        .filter_map(|e| crate::assets::pdf_image_source(e).map(|s| (s, e)))
        .collect();
    assert_eq!(pdf_pages.len(), 2);
    assert_eq!(pdf_pages[0].0, ("one1".to_string(), 0));
    assert_eq!(pdf_pages[1].0, ("one1".to_string(), 1));
    let Element::Image(first) = pdf_pages[0].1 else {
        panic!()
    };
    assert_eq!(first.lk, Some(true));
    assert!((first.w - 594.72).abs() < 0.01, "A4-Breite in Punkten");
    assert!(b
        .file
        .entry("sources/one1.pdf")
        .is_some_and(|d| d.starts_with(b"%PDF-")));
    assert_eq!(b.stats.pdf_pages, 2);
    // The original PDF is the source; its attachment note points there without storing the file twice.
    assert!(b.file.entry("attachments/Skript.pdf").is_none());
    assert!(elements(&b).iter().any(|e| matches!(e,
        Element::Text(t) if t.extra.get("att").and_then(|v| v.as_str()) == Some("sources/one1.pdf"))));
}

#[test]
fn hintergrund_liegt_unter_der_tinte() {
    let b = build(&sample_page());
    let first_stroke = elements(&b)
        .iter()
        .position(|e| matches!(e, Element::Stroke(_)))
        .unwrap();
    let last_pdf = elements(&b)
        .iter()
        .rposition(|e| crate::assets::pdf_image_source(e).is_some())
        .unwrap();
    assert!(last_pdf < first_stroke);
}

#[test]
fn tinte_wird_gewoehnlicher_strich_mit_farbe_und_breite() {
    let b = build(&sample_page());
    let strokes: Vec<&Stroke> = elements(&b)
        .iter()
        .filter_map(|e| match e {
            Element::Stroke(s) => Some(s),
            _ => None,
        })
        .collect();
    assert_eq!(strokes.len(), 4);
    let red = strokes[0];
    assert_eq!(red.pen, "BALLPOINT");
    assert_eq!(red.c, 0xFFE7_1224u32 as i32 as i64);
    assert_eq!(red.w, 0.71, "0,25 mm");
    // 6 pt spacing: just filled in, the original points stay.
    assert!(red.p.len() > 40 * 3);
    assert!(red.p.chunks(3).any(|p| (p[0], p[1]) == (86.0, 222.26)));
    assert!(red.p.chunks(3).all(|p| p[2] == 0.5));
    // A tap dot stays visible as a short stroke.
    assert_eq!(strokes[2].p.len(), 6);
    assert_eq!(strokes[3].pen, "HIGHLIGHTER");
    assert_eq!(b.stats.strokes, 4);
}

#[test]
fn rechteck_aus_onenote_bleibt_rechteck() {
    // This is how OneNote stores a drawn frame: 5 corner points (raw data from "Import Test.one", in pt).
    let rect = [
        (0.0, 0.0),
        (0.0, 37.0),
        (69.5, 37.0),
        (69.5, 0.0),
        (0.0, 0.0),
    ];
    let s = stroke_element(
        "r".into(),
        &InkStroke {
            points: rect.to_vec(),
            width: 0.71,
            color: 0x008C3A,
            highlighter: false,
        },
    )
    .unwrap();
    let pts: Vec<(f64, f64)> = s.p.chunks(3).map(|p| (p[0], p[1])).collect();
    assert!(
        pts.len() > 90,
        "dicht genug, damit die Darstellung keine Ecke abrundet"
    );
    for corner in rect {
        assert!(pts.contains(&corner), "Ecke {corner:?} bleibt");
    }
    // All points lie on the edge (no oval).
    assert!(pts
        .iter()
        .all(|&(x, y)| x == 0.0 || x == 69.5 || y == 0.0 || y == 37.0));
    assert!(pts
        .windows(2)
        .all(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1) <= 2.01));
    // Dense handwriting stays unchanged.
    let dense = [(0.0, 0.0), (1.0, 1.0), (2.0, 1.5), (3.0, 1.0)];
    assert_eq!(keep_straight(&dense), dense);
}

#[test]
fn farbe_aus_colorref_und_ungueltige_punkte() {
    let ink = InkStroke {
        points: vec![(f64::NAN, 1.0), (1.0, 1.0), (1.0, 1.0), (2.0, 3.0)],
        width: 0.0,
        color: 0x00_25_12_E7 & 0xFF_FFFF,
        highlighter: false,
    };
    let s = stroke_element("s".into(), &ink).unwrap();
    // Duplicate and invalid points are dropped; the 2.2 pt long segment gets a straight intermediate point.
    assert_eq!(s.p, vec![1.0, 1.0, 0.5, 1.5, 2.0, 0.5, 2.0, 3.0, 0.5]);
    assert_eq!(s.w, 0.71, "ohne Breite 0,25 mm");
    assert!(stroke_element(
        "s".into(),
        &InkStroke {
            points: vec![(f64::INFINITY, 0.0)],
            ..ink
        }
    )
    .is_none());
}

#[test]
fn textfeld_mit_liste_formatierung_und_link() {
    let b = build(&sample_page());
    let t = elements(&b)
        .iter()
        .find_map(|e| match e {
            Element::Text(t) if t.text.starts_with("Aus OneNote") => Some(t),
            _ => None,
        })
        .unwrap();
    assert_eq!(
        t.text,
        "Aus OneNote übernommen\n• Tinte bleibt bearbeitbar\n   ◦ Mehr dazu: kritzel.ch\nAnderer Abschnitt"
    );
    assert_eq!(t.size, 11.0);
    let f = TextFormat::read(t);
    assert!(f.has_runs);
    assert_eq!(f.width, Some(13.0 * HALF_INCH));
    let bold = f
        .runs
        .iter()
        .find(|r| r.s == "Aus OneNote übernommen")
        .unwrap();
    assert!(bold.style.b);
    assert_eq!(bold.style.sz, Some(14.0));
    let link = f.runs.iter().find(|r| r.s == "kritzel.ch").unwrap();
    assert_eq!(link.style.href.as_deref(), Some("https://kritzel.ch"));
    // OneNote-internal links stay text (Kritzel only opens web addresses).
    let inner = f.runs.iter().find(|r| r.s == "Anderer Abschnitt").unwrap();
    assert_eq!(inner.style.href, None);
    assert_eq!(inner.style.c, Some(0xFF0A_60EEu32 as i32 as i64));
    assert_eq!(b.stats.links, 1);
}

#[test]
fn excel_wird_verknuepfte_tabelle_mit_diagramm() {
    let b = build(&sample_page());
    let images: Vec<&Image> = elements(&b)
        .iter()
        .filter_map(|e| match e {
            Element::Image(i) => Some(i),
            _ => None,
        })
        .collect();
    let table = images
        .iter()
        .find(|i| linked_table::link_of(i).is_some_and(|l| l.kind == "xlsx"))
        .unwrap();
    let link = linked_table::link_of(table).unwrap();
    assert_eq!(link.path, None, "eingebettet, keine Datei auf dem Gerät");
    assert_eq!(
        b.file.entry(&link.src),
        Some(sample_with_chart().as_slice())
    );
    assert_eq!((table.x, table.y), (680.0, 480.0));
    let chart = images.iter().find(|i| chart::is_chart(i)).unwrap();
    let c = chart::link_of(chart).unwrap();
    assert_eq!(c.table, table.id);
    assert_eq!(c.kind, ChartKind::Scatter);
    assert_eq!(c.range, Range::between((0, 0), (3, 1)));
    assert!(
        chart.x > table.x + table.w,
        "Diagramm rechts neben der Tabelle"
    );
    assert_eq!((b.stats.tables, b.stats.charts), (2, 1));
    // OneNote table as CSV.
    let csv = images
        .iter()
        .find_map(|i| linked_table::link_of(i).filter(|l| l.kind == "csv"))
        .unwrap();
    assert_eq!(
        b.file.entry(&csv.src).unwrap(),
        b"Gr\xc3\xb6sse,Wert\r\nU,5 V\r\n\"I, max\",2 A\r\n"
    );
}

#[test]
fn anhang_liegt_im_heft_und_ist_vermerkt() {
    let b = build(&sample_page());
    assert!(b.file.entry("attachments/Aufgaben.docx").is_some());
    let note = elements(&b)
        .iter()
        .find_map(|e| match e {
            Element::Text(t) if t.text.ends_with(".docx") => Some(t),
            _ => None,
        })
        .unwrap();
    assert_eq!(note.text, "Anhang: Aufgaben.docx");
    assert_eq!(note.extra["att"], "attachments/Aufgaben.docx");
    assert_eq!(b.stats.attachments, 2);
    assert_eq!(
        b.stats.summary(),
        "4 Striche, 2 PDF-Seiten, 1 Textfeld, 1 Link, 2 Tabellen, 1 Diagramm, 2 Anhänge; \
         nicht übernommen: 1 × EMF-Bild"
    );
}

#[test]
fn fremde_bildformate_werden_gemeldet_nicht_eingefuegt() {
    let mut page = OnePage::default();
    let mut emf = vec![1, 0, 0, 0];
    emf.resize(40, 0);
    emf.extend_from_slice(b" EMF....");
    page.items.push(Item::Picture(Picture {
        x: 0.0,
        y: 0.0,
        w: 10.0,
        h: 10.0,
        data: emf,
        background: false,
        printout: None,
    }));
    let b = build(&page);
    assert!(elements(&b).is_empty());
    assert_eq!(b.stats.skipped, vec![("EMF-Bild".to_string(), 1)]);
}

#[test]
fn ordner_nach_wahl_der_struktur() {
    assert_eq!(
        target_folder("Studium", Some("Physik2"), &["Theorie"], Structure::Keep),
        "Studium/Physik2/Theorie"
    );
    assert_eq!(
        target_folder("", None, &["Theorie"], Structure::Keep),
        "Theorie"
    );
    assert_eq!(
        target_folder("Studium/", Some("Physik2"), &["Theorie"], Structure::Flat),
        "Studium"
    );
}

#[test]
fn natuerliche_reihenfolge_und_abschnittsdateien() {
    let mut names = vec!["10.one", "2.one", "01.one", "B.one", "a.one"];
    names.sort_by(|a, b| natural_cmp(a, b));
    assert_eq!(names, ["01.one", "2.one", "10.one", "a.one", "B.one"]);
    assert!(is_section_file("Theorie.ONE"));
    assert!(!is_section_file("Notizbuch öffnen.onetoc2"));
    assert!(!is_section_file("~$Lock.one"));
}

#[test]
fn section_keeps_named_canvases_and_separates_their_resources() {
    let mut first = sample_page();
    first.title = " Overview ".into();
    let mut second = sample_page();
    second.title = "Review".into();
    second.level = 2;
    let section = Section {
        name: "Workshop".into(),
        pages: vec![first, second, OnePage::default()],
        ..Default::default()
    };
    let options = BuildOptions {
        id: "workshop".into(),
        title: section.name.clone(),
        folder: "Notebook/Exercises".into(),
        draw: &draw,
        sharp_pdf: false,
        progress: &|_, _| {},
    };
    let built = build_section(&section, 0, &options, &|| false)
        .unwrap()
        .unwrap();
    let file = KritzelFile::read(&built.file.write().unwrap()).unwrap();
    assert_eq!(file.meta.title, "Workshop");
    assert_eq!(file.meta.folder, "Notebook/Exercises");
    let titles: Vec<_> = file.meta.pages.iter().map(|page| page.title()).collect();
    assert_eq!(titles, [Some("Overview"), Some("Review"), None]);
    assert_eq!(file.meta.pages[1].navigation_depth(), 1);
    assert!(file
        .meta
        .pages
        .iter()
        .all(|page| page.endless == Some(true)));
    assert_eq!(file.endless_data().unwrap().config("p2").bg, "BLANK");
    assert_eq!(built.stats.pdf_pages, 4);
    assert_eq!(file.meta.sources.len(), 2);
    for (id, source) in [("p1", "one1"), ("p2", "one2")] {
        let image = file.pages[id]
            .elements
            .iter()
            .find_map(|element| match element {
                Element::Image(image) if image.extra.contains_key("src") => Some(image),
                _ => None,
            })
            .unwrap();
        assert_eq!(image.extra["src"], source);
        assert!(file.entry(&format!("images/{}", image.file)).is_some());
        assert!(file.entry(&format!("sources/{source}.pdf")).is_some());
    }
    let cancelled = std::cell::Cell::new(false);
    assert!(
        build_section(&section, 0, &options, &|| cancelled.replace(true))
            .unwrap()
            .is_none()
    );
}

#[test]
fn bildgroessen_aus_dem_dateikopf() {
    let png = [
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 13, b'I', b'H', b'D', b'R', 0, 0,
        3, 0x19, 0, 0, 4, 0x62,
    ];
    assert_eq!(picture_pixels(&png), Some((793, 1122)));
    assert_eq!(picture_kind(&png), Some("png"));
    assert_eq!(picture_kind(b"GIF89a"), None);
    assert_eq!(picture_format_name(b"GIF89a"), "GIF-Bild");
}
