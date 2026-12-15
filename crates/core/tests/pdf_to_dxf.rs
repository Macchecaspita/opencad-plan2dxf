// SPDX-License-Identifier: GPL-3.0-only
//! From a PDF built here, as a CAD would print it, to the DXF.

use lopdf::content::{Content, Operation};
use lopdf::{dictionary, Document, Object, Stream};
use plan2dxf_core::{to_dxf, Layer, Options};

/// A4 page: a 5 m wall at 1:100 drawn with a 0.7 mm pen, a thin window, and
/// a dimension line below the wall with the value "5.00" and its ticks.
fn sample_pdf() -> Vec<u8> {
    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let font_id = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
    });
    let mm = 72.0 / 25.4;
    let op = |o: &str, v: Vec<Object>| Operation::new(o, v);
    let r = |x: f64| Object::Real(x * mm);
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
    let (dxf, d) = to_dxf(&pdf, &Options { page: 1, scale: 100.0 }).unwrap();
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
    assert!(d.notes.is_empty(), "{:?}", d.notes);
}

#[test]
fn images_are_not_read_yet() {
    let png = b"\x89PNG\r\n\x1a\n0000";
    let e = to_dxf(png, &Options::default()).unwrap_err();
    assert!(e.to_string().contains("prossima versione"));
}
