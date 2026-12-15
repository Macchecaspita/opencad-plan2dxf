// SPDX-License-Identifier: GPL-3.0-only
//! From a PDF built here, as a CAD would print it, to the DXF.

use lopdf::content::{Content, Operation};
use lopdf::{dictionary, Document, Object, Stream};
use plan2dxf_core::{to_dxf, Layer, Options};

/// A4 page: a 5 m wall at 1:100 drawn with a 0.7 mm pen, a thin window, and
/// a dimension line below the wall with the value "5.00" and its ticks.
fn sample_pdf() -> Vec<u8> {
    let ops = vec![
        // Everything 20 mm from the lower left corner, through a cm.
        op("q", vec![]),
        op("cm", vec![1.into(), 0.into(), 0.into(), 1.into(), r(20.0), r(20.0)]),
        // Wall: two heavy lines 3 mm apart.
        op("w", vec![r(0.7)]),
        op("m", vec![r(0.0), r(30.0)]),
        op("l", vec![r(50.0), r(30.0)]),
        op("m", vec![r(0.0), r(33.0)]),
        op("l", vec![r(50.0), r(33.0)]),
        op("S", vec![]),
        // Window, thin.
        op("w", vec![r(0.18)]),
        op("re", vec![r(20.0), r(30.0), r(10.0), r(3.0)]),
        op("S", vec![]),
        // Dimension line, ticks, extension lines.
        op("m", vec![r(0.0), r(20.0)]),
        op("l", vec![r(50.0), r(20.0)]),
        op("m", vec![r(-1.0), r(19.0)]),
        op("l", vec![r(1.0), r(21.0)]),
        op("m", vec![r(49.0), r(19.0)]),
        op("l", vec![r(51.0), r(21.0)]),
        op("m", vec![r(0.0), r(18.0)]),
        op("l", vec![r(0.0), r(29.0)]),
        op("m", vec![r(50.0), r(18.0)]),
        op("l", vec![r(50.0), r(29.0)]),
        op("S", vec![]),
        // A white mask: not drawn.
        op("g", vec![1.into()]),
        op("re", vec![r(60.0), r(60.0), r(20.0), r(20.0)]),
        op("f", vec![]),
        op("Q", vec![]),
        // Texts.
        op("BT", vec![]),
        op("Tf", vec!["F1".into(), r(2.5)]),
        op("Td", vec![r(20.0 + 22.0), r(20.0 + 21.0)]),
        op("Tj", vec![Object::string_literal("5.00")]),
        op("Td", vec![r(-20.0), r(30.0)]),
        op("Tj", vec![Object::string_literal("Soggiorno")]),
        op("ET", vec![]),
    ];
    page_pdf(ops)
}

fn op(o: &str, v: Vec<Object>) -> Operation {
    Operation::new(o, v)
}

/// A length in mm on the paper, in PDF points.
fn r(x: f64) -> Object {
    Object::Real(x * 72.0 / 25.4)
}

/// A one-page A4 PDF with this content and the font F1 (Helvetica).
fn page_pdf(ops: Vec<Operation>) -> Vec<u8> {
    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let font_id = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
    });
    let content = Content { operations: ops };
    let content_id = doc.add_object(Stream::new(dictionary! {}, content.encode().unwrap()));
    let page_id = doc.add_object(dictionary! {
        "Type" => "Page",
        "Parent" => pages_id,
        "Contents" => content_id,
        "Resources" => dictionary! { "Font" => dictionary! { "F1" => font_id } },
    });
    doc.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! {
            "Type" => "Pages", "Kids" => vec![page_id.into()], "Count" => 1,
            "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
        }),
    );
    let catalog_id = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
    doc.trailer.set("Root", catalog_id);
    let mut out = Vec::new();
    doc.save_to(&mut out).unwrap();
    out
}

#[test]
fn walls_dimensions_and_texts_on_their_layers() {
    let pdf = sample_pdf();
    // Kept for trying the web page and the plugin by hand.
    let _ = std::fs::write(std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("esempio.pdf"), &pdf);
    let (dxf, d) = to_dxf(&pdf, &Options { scale: Some(100.0), ..Options::default() }).unwrap();
    assert_eq!(d.count(Layer::Walls), 2, "{:?}", d.lines);
    assert_eq!(d.count(Layer::Dimensions), 5, "{:?}", d.lines);
    assert_eq!(d.count(Layer::Other), 4);
    assert_eq!(d.dimensions.len(), 1);
    let dim = &d.dimensions[0];
    assert_eq!(dim.text, "5.00");
    // 50 mm on the paper at 1:100: 5000 mm.
    let len = ((dim.b[0] - dim.a[0]).powi(2) + (dim.b[1] - dim.a[1]).powi(2)).sqrt();
    assert!((len - 5000.0).abs() < 1.0, "{len}");
    let room = d.texts.iter().find(|t| t.value == "Soggiorno").unwrap();
    assert_eq!(room.layer, Layer::Texts);
    assert!((room.height - 250.0).abs() < 1.0);
    assert!(dxf.contains("MURI") && dxf.contains("QUOTE") && dxf.contains("Soggiorno"));
    assert_eq!(d.notes, ["Scala 1:100 (indicata), quote in m. Disegno adattato a 1 quota."]);
}

#[test]
fn the_scale_comes_from_the_values() {
    let (_, d) = to_dxf(&sample_pdf(), &Options::default()).unwrap();
    assert_eq!(d.report.scale, 100.0);
    assert!(d.report.scale_found);
    assert_eq!(d.report.unit, Some(plan2dxf_core::Unit::Metres));
    assert!(d.report.conflicts.is_empty());
    let wall = d.lines.iter().find(|l| l.layer == Layer::Walls).unwrap();
    let len = ((wall.b[0] - wall.a[0]).powi(2) + (wall.b[1] - wall.a[1]).powi(2)).sqrt();
    assert!((len - 5000.0).abs() < 1.0, "{len}");
}

#[test]
fn a_broken_image_is_an_error() {
    let png = b"\x89PNG\r\n\x1a\n0000";
    let e = to_dxf(png, &Options::default()).unwrap_err();
    assert!(e.to_string().contains("immagine non leggibile"), "{e}");
}

/// A dimension: line from `a` to `b` (horizontal or vertical), ticks and
/// extension lines toward the drawing, the value written above it.
fn dimension(ops: &mut Vec<Operation>, a: [f64; 2], b: [f64; 2], value: &str) {
    let vertical = a[0] == b[0];
    ops.push(op("w", vec![r(0.18)]));
    for (p, q) in [(a, b)] {
        ops.push(op("m", vec![r(p[0]), r(p[1])]));
        ops.push(op("l", vec![r(q[0]), r(q[1])]));
    }
    for e in [a, b] {
        ops.push(op("m", vec![r(e[0] - 1.0), r(e[1] - 1.0)]));
        ops.push(op("l", vec![r(e[0] + 1.0), r(e[1] + 1.0)]));
        if vertical {
            ops.push(op("m", vec![r(e[0] - 2.0), r(e[1])]));
            ops.push(op("l", vec![r(e[0] + 6.0), r(e[1])]));
        } else {
            ops.push(op("m", vec![r(e[0]), r(e[1] - 2.0)]));
            ops.push(op("l", vec![r(e[0]), r(e[1] + 6.0)]));
        }
    }
    ops.push(op("S", vec![]));
    let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
    ops.push(op("BT", vec![]));
    ops.push(op("Tf", vec!["F1".into(), r(2.5)]));
    let m = if vertical { [0.0, 1.0, -1.0, 0.0, mid[0] - 0.8, mid[1] - 3.0] } else { [1.0, 0.0, 0.0, 1.0, mid[0] - 3.0, mid[1] + 0.8] };
    ops.push(op("Tm", vec![m[0].into(), m[1].into(), m[2].into(), m[3].into(), r(m[4]), r(m[5])]));
    ops.push(op("Tj", vec![Object::string_literal(value)]));
    ops.push(op("ET", vec![]));
}

/// A 4.00 × 3.00 m room drawn by eye at 1:100 (42 × 29 mm), with a chain of
/// dimensions 1.00 + 3.20 that does not agree with the total 4.00.
fn room_pdf() -> Vec<u8> {
    let (x0, y0) = (60.0, 150.0);
    let mut ops = vec![op("w", vec![r(0.7)]), op("re", vec![r(x0), r(y0), r(42.0), r(29.0)]), op("S", vec![])];
    dimension(&mut ops, [x0, y0 - 10.0], [x0 + 42.0, y0 - 10.0], "4.00");
    dimension(&mut ops, [x0, y0 - 20.0], [x0 + 10.0, y0 - 20.0], "1.00");
    dimension(&mut ops, [x0 + 10.0, y0 - 20.0], [x0 + 42.0, y0 - 20.0], "3.20");
    dimension(&mut ops, [x0 + 52.0, y0], [x0 + 52.0, y0 + 29.0], "3.00");
    page_pdf(ops)
}

#[test]
fn a_room_drawn_by_eye_takes_its_measures_and_the_disagreement_is_reported() {
    let pdf = room_pdf();
    let _ = std::fs::write(std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("esempio_stanza.pdf"), &pdf);
    let (dxf, d) = to_dxf(&pdf, &Options::default()).unwrap();
    assert_eq!(d.dimensions.len(), 4, "{:?}", d.dimensions);
    assert_eq!(d.report.scale, 100.0);
    // The height has one value only: met exactly.
    let walls: Vec<_> = d.lines.iter().filter(|l| l.layer == Layer::Walls).collect();
    let height = walls.iter().map(|l| (l.b[1] - l.a[1]).abs()).fold(0.0, f64::max);
    assert!((height - 3000.0).abs() < 1.0, "{height}");
    // 1.00 + 3.20 against 4.00: reported, and on the layer to check.
    assert!(!d.report.conflicts.is_empty());
    assert!(dxf.contains("QUOTE_DA_VERIFICARE"));
}

/// An elevation: a coloured wall (fill), a roof with a pattern of short
/// strokes, the outline with a heavy red pen.
fn elevation_pdf() -> Vec<u8> {
    let mut ops = vec![
        // Plaster, yellow: a 60 × 30 mm area with a window (a hole, even-odd).
        op("rg", vec![0.996.into(), 0.91.into(), 0.65.into()]),
        op("re", vec![r(20.0), r(20.0), r(60.0), r(30.0)]),
        op("re", vec![r(30.0), r(30.0), r(10.0), r(10.0)]),
        op("f*", vec![]),
        // Outline: red, 0.5 mm.
        op("RG", vec![0.84.into(), 0.into(), 0.into()]),
        op("w", vec![r(0.5)]),
        op("re", vec![r(20.0), r(20.0), r(60.0), r(30.0)]),
        op("S", vec![]),
        // Roof tiles: rows of 1 mm strokes, 0.18 mm black.
        op("RG", vec![0.into(), 0.into(), 0.into()]),
        op("w", vec![r(0.18)]),
    ];
    for row in 0..8 {
        for col in 0..30 {
            let (x, y) = (20.0 + col as f64 * 2.0, 52.0 + row as f64 * 1.5);
            ops.push(op("m", vec![r(x), r(y)]));
            ops.push(op("l", vec![r(x), r(y + 1.0)]));
        }
    }
    ops.push(op("S", vec![]));
    page_pdf(ops)
}

#[test]
fn colours_widths_and_hatches_come_through() {
    let pdf = elevation_pdf();
    std::fs::write(std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("prospetto.pdf"), &pdf).unwrap();
    let opt = Options { adjust: false, ..Options::default() };
    let d = plan2dxf_core::convert(&pdf, &opt).unwrap();
    // The plaster is a hatch, with its colour and its window.
    assert_eq!(d.hatch_count(Layer::Hatches), 1);
    let h = &d.hatches[0];
    assert_eq!(h.color, [254, 232, 166]);
    assert_eq!(h.rings.len(), 2);
    // The roof tiles are a pattern.
    assert_eq!(d.count(Layer::Hatches), 240);
    // The outline keeps its pen.
    let outline: Vec<_> = d.lines.iter().filter(|l| l.color == [214, 0, 0]).collect();
    assert_eq!(outline.len(), 4);
    assert!(outline.iter().all(|l| (l.width - 0.5).abs() < 1e-6));
    assert!(d.notes.iter().any(|n| n.contains("1 campiture colorate e 240 linee")), "{:?}", d.notes);
    let dxf = plan2dxf_core::dxf::write(&d);
    assert!(dxf.contains("AcDbHatch"));
    std::fs::write(std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("prospetto.dxf"), dxf).unwrap();
}
