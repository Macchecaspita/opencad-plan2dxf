// SPDX-License-Identifier: GPL-3.0-only
//! From a scanned sheet (PNG, and the same picture inside a PDF) to the DXF.

use lopdf::content::{Content, Operation};
use lopdf::{dictionary, Document, Object, Stream};
use plan2dxf_core::{to_dxf, Layer, Options};

const DPI: f64 = 150.0;

/// A 4.00 × 3.00 m room at 1:100 with 30 cm walls, plus a thin line, on
/// greyish paper darker on the left (a photocopy), turned by 1.5°.
fn scan() -> (usize, usize, Vec<u8>) {
    let px_mm = DPI / 25.4;
    let (w, h) = ((80.0 * px_mm) as usize, (70.0 * px_mm) as usize);
    let (s, c) = 1.5f64.to_radians().sin_cos();
    let mut px = vec![0u8; w * h];
    for y in 0..h {
        for x in 0..w {
            // The point on the drawing (mm from the lower left), sheet turned.
            let (dx, dy) = (x as f64 - w as f64 / 2.0, y as f64 - h as f64 / 2.0);
            let (rx, ry) = (dx * c - dy * s + w as f64 / 2.0, dx * s + dy * c + h as f64 / 2.0);
            let (mx, my) = (rx / px_mm, (h as f64 - ry) / px_mm);
            // Room from (20, 20) to (60, 50) mm, walls 3 mm inward.
            let in_room = (20.0..60.0).contains(&mx) && (20.0..50.0).contains(&my);
            let in_hole = (23.0..57.0).contains(&mx) && (23.0..47.0).contains(&my);
            let wall = in_room && !in_hole;
            // A 0.3 mm line under the room, 40 mm long.
            let line = (20.0..60.0).contains(&mx) && (10.0..10.3).contains(&my);
            let paper = 205.0 + 40.0 * x as f64 / w as f64;
            px[y * w + x] = if wall || line { 30 } else { paper as u8 };
        }
    }
    (w, h, px)
}

fn png() -> Vec<u8> {
    let (w, h, px) = scan();
    let img = image::GrayImage::from_raw(w as u32, h as u32, px).unwrap();
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

/// The scan as the only content of an A4 PDF page, 80 × 70 mm.
fn scanned_pdf() -> Vec<u8> {
    let (w, h, px) = scan();
    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let mut img = Stream::new(
        dictionary! {
            "Type" => "XObject", "Subtype" => "Image",
            "Width" => w as i64, "Height" => h as i64,
            "ColorSpace" => "DeviceGray", "BitsPerComponent" => 8,
        },
        px,
    );
    img.compress().unwrap();
    let img_id = doc.add_object(img);
    let pt = 72.0 / 25.4;
    let ops = vec![
        Operation::new("q", vec![]),
        Operation::new("cm", vec![Object::Real(80.0 * pt), 0.into(), 0.into(), Object::Real(70.0 * pt), Object::Real(10.0 * pt), Object::Real(10.0 * pt)]),
        Operation::new("Do", vec!["Im1".into()]),
        Operation::new("Q", vec![]),
    ];
    let content_id = doc.add_object(Stream::new(dictionary! {}, Content { operations: ops }.encode().unwrap()));
    let page_id = doc.add_object(dictionary! {
        "Type" => "Page", "Parent" => pages_id, "Contents" => content_id,
        "Resources" => dictionary! { "XObject" => dictionary! { "Im1" => img_id } },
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

/// Width and height of what is on `layer`.
fn extent(d: &plan2dxf_core::Drawing, layer: Layer) -> (f64, f64) {
    let pts: Vec<_> = d.lines.iter().filter(|l| l.layer == layer).flat_map(|l| [l.a, l.b]).collect();
    let (x0, x1) = pts.iter().fold((f64::MAX, f64::MIN), |a, p| (a.0.min(p[0]), a.1.max(p[0])));
    let (y0, y1) = pts.iter().fold((f64::MAX, f64::MIN), |a, p| (a.0.min(p[1]), a.1.max(p[1])));
    (x1 - x0, y1 - y0)
}

fn check(d: &plan2dxf_core::Drawing) {
    // The walls: 4.00 × 3.00 m, straightened (within a pixel or two).
    let (w, h) = extent(d, Layer::Walls);
    assert!((w - 4000.0).abs() < 60.0 && (h - 3000.0).abs() < 60.0, "{w} × {h}\n{:?}", d.notes);
    let turned: f64 = d.notes.iter().find_map(|n| n.split("raddrizzato di ").nth(1)?.split("°").next()?.parse().ok()).unwrap();
    assert!((turned - 1.5).abs() < 0.1, "{turned}");
    // The thin line is not a wall, and the steps along the straightened
    // edges are not lines of their own.
    assert_eq!(d.count(Layer::Other), 1, "{:?}", d.lines);
}

#[test]
fn a_scanned_png_gives_straight_walls() {
    let png = png();
    let _ = std::fs::write(std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("scansione.png"), &png);
    let (_, d) = to_dxf(&png, &Options { scale: Some(100.0), dpi: Some(DPI), ..Options::default() }).unwrap();
    check(&d);
}

#[test]
fn a_scanned_pdf_gives_straight_walls() {
    let pdf = scanned_pdf();
    let _ = std::fs::write(std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("scansione.pdf"), &pdf);
    // The resolution comes from the size of the picture on the page.
    let (_, d) = to_dxf(&pdf, &Options { scale: Some(100.0), ..Options::default() }).unwrap();
    check(&d);
}
