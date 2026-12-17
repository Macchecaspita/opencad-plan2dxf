// SPDX-License-Identifier: GPL-3.0-only
//! The drawing for a CAD that reads it with the command P2DXF
//! (plan2dxf.lsp, for ProgeCAD and IntelliCAD): plain text, one thing a
//! line, fields split by tabs. The CAD draws the lines and the texts, and
//! makes the dimensions itself, with its current dimension style.
//!
//! ```text
//! P2D	1
//! UNITA	m                         (or mm)
//! SCALA	100
//! LAYER	name	aci
//! LINE	layer	x1	y1	x2	y2	lineweight
//! TEXT	layer	x	y	height	angle°	text
//! QUOTA	layer	ax	ay	bx	by	H|V|A	text-or-empty
//! ```

use crate::model::{lineweight, Drawing, Layer};

fn n(x: f64) -> String {
    let s = format!("{x:.6}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}

/// Tabs and line ends out of a text; letters beyond ASCII (à, è…) as the
/// CAD writes them, \\U+00E0, so that they survive any code page.
fn clean(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\t' | '\r' | '\n' => o.push(' '),
            c if c.is_ascii() => o.push(c),
            c => o.push_str(&format!("\\U+{:04X}", c as u32)),
        }
    }
    o
}

/// The drawing as text for the command P2DXF.
pub fn write(d: &Drawing) -> String {
    let mut o = String::from("P2D\t1\n");
    o.push_str(&format!("UNITA\t{}\n", if d.report.in_metres { "m" } else { "mm" }));
    o.push_str(&format!("SCALA\t{}\n", n(d.report.scale)));
    for l in Layer::ALL {
        o.push_str(&format!("LAYER\t{}\t{}\n", clean(&d.layer_name(l)), l.aci()));
    }
    // The dimensions are drawn by the CAD: the lines and values of the scan
    // that make them are left out.
    let dims = !d.dimensions.is_empty() && d.report.unit.is_some();
    for l in d.lines.iter().filter(|l| !(dims && l.layer == Layer::Dimensions)) {
        o.push_str(&format!("LINE\t{}\t{}\t{}\t{}\t{}\t{}\n", clean(&d.layer_name(l.layer)), n(l.a[0]), n(l.a[1]), n(l.b[0]), n(l.b[1]), lineweight(l.width)));
    }
    let labels: Vec<usize> = if dims { d.dimensions.iter().map(|m| m.label).collect() } else { Vec::new() };
    for (i, t) in d.texts.iter().enumerate() {
        if labels.contains(&i) || t.value.trim().is_empty() {
            continue;
        }
        o.push_str(&format!("TEXT\t{}\t{}\t{}\t{}\t{}\t{}\n", clean(&d.layer_name(t.layer)), n(t.at[0]), n(t.at[1]), n(t.height), n(t.angle), clean(&t.value)));
    }
    if dims {
        for m in &d.dimensions {
            let (dx, dy) = ((m.b[0] - m.a[0]).abs(), (m.b[1] - m.a[1]).abs());
            let how = if dy <= 0.02 * dx { "H" } else if dx <= 0.02 * dy { "V" } else { "A" };
            let check = d.texts.get(m.label).is_some_and(|t| t.layer == Layer::Check);
            let (layer, text) = if check {
                let written = d.texts.get(m.label).map_or(String::new(), |t| t.value.clone());
                (Layer::Check, format!("<> (scritto {})", clean(&written)))
            } else {
                (Layer::Dimensions, String::new())
            };
            o.push_str(&format!("QUOTA\t{}\t{}\t{}\t{}\t{}\t{how}\t{text}\n", clean(&d.layer_name(layer)), n(m.a[0]), n(m.a[1]), n(m.b[0]), n(m.b[1])));
        }
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Dimension, Line, Text, Unit};

    #[test]
    fn lines_texts_and_dimensions_for_the_cad() {
        let mut d = Drawing {
            lines: vec![Line::new([0.0, 0.0], [4.3, 0.0], Layer::Walls), Line::new([0.0, 0.5], [4.3, 0.5], Layer::Dimensions)],
            texts: vec![Text { at: [2.0, 0.6], height: 0.25, angle: 0.0, value: "4,30".into(), layer: Layer::Dimensions }, Text { at: [1.0, 2.0], height: 0.3, angle: 0.0, value: "cucina".into(), layer: Layer::Texts }],
            dimensions: vec![Dimension { a: [0.0, 0.5], b: [4.3, 0.5], text: "4.3".into(), value: 4.3, label: 0 }],
            ..Drawing::default()
        };
        d.report.unit = Some(Unit::Metres);
        d.report.in_metres = true;
        d.report.scale = 100.0;
        let s = write(&d);
        assert!(s.starts_with("P2D\t1\nUNITA\tm\n"));
        assert!(s.contains("LINE\tMURI\t0\t0\t4.3\t0\t"));
        assert!(!s.contains("LINE\tQUOTE"));
        assert!(s.contains("TEXT\tTESTI\t1\t2\t0.3\t0\tcucina\n"));
        assert!(!s.contains("4,30"));
        assert!(s.contains("QUOTA\tQUOTE\t0\t0.5\t4.3\t0.5\tH\t\n"));
        assert_eq!(clean("città"), "citt\\U+00E0");
    }
}
