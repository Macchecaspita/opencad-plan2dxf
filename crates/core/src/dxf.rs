// SPDX-License-Identifier: GPL-3.0-only
//! Writes a [`Drawing`] as an ASCII DXF (R12): the oldest version, which
//! every CAD reads. Layers with their colours, LINE and TEXT entities.

use std::fmt::Write;

use crate::model::{Drawing, Layer};

fn pair(out: &mut String, code: i32, value: impl std::fmt::Display) {
    let _ = write!(out, "{code}\r\n{value}\r\n");
}

/// Numbers with no more digits than needed (micrometres at most).
fn n(x: f64) -> String {
    let s = format!("{x:.4}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}

/// R12 text is 8-bit: anything beyond ASCII goes as `\U+XXXX`.
fn text(value: &str) -> String {
    let mut s = String::new();
    for c in value.chars() {
        match c {
            ' '..='~' => s.push(c),
            c if (c as u32) < 0x20 => s.push(' '),
            c => {
                let _ = write!(s, "\\U+{:04X}", c as u32);
            }
        }
    }
    s
}

pub fn write(d: &Drawing) -> String {
    let mut o = String::new();
    let (lo, hi) = d.bounds().unwrap_or(([0.0; 2], [0.0; 2]));
    pair(&mut o, 0, "SECTION");
    pair(&mut o, 2, "HEADER");
    pair(&mut o, 9, "$ACADVER");
    pair(&mut o, 1, "AC1009");
    pair(&mut o, 9, "$EXTMIN");
    pair(&mut o, 10, n(lo[0]));
    pair(&mut o, 20, n(lo[1]));
    pair(&mut o, 9, "$EXTMAX");
    pair(&mut o, 10, n(hi[0]));
    pair(&mut o, 20, n(hi[1]));
    pair(&mut o, 0, "ENDSEC");

    pair(&mut o, 0, "SECTION");
    pair(&mut o, 2, "TABLES");
    pair(&mut o, 0, "TABLE");
    pair(&mut o, 2, "LTYPE");
    pair(&mut o, 70, 1);
    pair(&mut o, 0, "LTYPE");
    pair(&mut o, 2, "CONTINUOUS");
    pair(&mut o, 70, 0);
    pair(&mut o, 3, "Solid line");
    pair(&mut o, 72, 65);
    pair(&mut o, 73, 0);
    pair(&mut o, 40, "0.0");
    pair(&mut o, 0, "ENDTAB");
    pair(&mut o, 0, "TABLE");
    pair(&mut o, 2, "LAYER");
    pair(&mut o, 70, Layer::ALL.len() + 1);
    pair(&mut o, 0, "LAYER");
    pair(&mut o, 2, "0");
    pair(&mut o, 70, 0);
    pair(&mut o, 62, 7);
    pair(&mut o, 6, "CONTINUOUS");
    for l in Layer::ALL {
        pair(&mut o, 0, "LAYER");
        pair(&mut o, 2, l.name());
        pair(&mut o, 70, 0);
        pair(&mut o, 62, l.aci());
        pair(&mut o, 6, "CONTINUOUS");
    }
    pair(&mut o, 0, "ENDTAB");
    pair(&mut o, 0, "ENDSEC");

    pair(&mut o, 0, "SECTION");
    pair(&mut o, 2, "ENTITIES");
    for l in &d.lines {
        pair(&mut o, 0, "LINE");
        pair(&mut o, 8, l.layer.name());
        pair(&mut o, 10, n(l.a[0]));
        pair(&mut o, 20, n(l.a[1]));
        pair(&mut o, 30, 0);
        pair(&mut o, 11, n(l.b[0]));
        pair(&mut o, 21, n(l.b[1]));
        pair(&mut o, 31, 0);
    }
    for t in &d.texts {
        pair(&mut o, 0, "TEXT");
        pair(&mut o, 8, t.layer.name());
        pair(&mut o, 10, n(t.at[0]));
        pair(&mut o, 20, n(t.at[1]));
        pair(&mut o, 30, 0);
        pair(&mut o, 40, n(t.height));
        pair(&mut o, 1, text(&t.value));
        if t.angle.abs() > 1e-6 {
            pair(&mut o, 50, n(t.angle));
        }
    }
    pair(&mut o, 0, "ENDSEC");
    pair(&mut o, 0, "EOF");
    o
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Line, Text};

    #[test]
    fn writes_layers_lines_and_texts() {
        let d = Drawing {
            lines: vec![Line { a: [0.0, 0.0], b: [1000.0, 0.0], layer: Layer::Walls }],
            texts: vec![Text { at: [1.0, 2.0], height: 25.0, angle: 90.0, value: "Ø 3.45".into(), layer: Layer::Dimensions }],
            ..Drawing::default()
        };
        let s = write(&d);
        assert!(s.contains("LAYER\r\n2\r\nMURI\r\n70\r\n0\r\n62\r\n7"));
        assert!(s.contains("LINE\r\n8\r\nMURI\r\n10\r\n0\r\n20\r\n0\r\n30\r\n0\r\n11\r\n1000\r\n"));
        assert!(s.contains("1\r\n\\U+00D8 3.45\r\n50\r\n90\r\n"));
        assert!(s.ends_with("EOF\r\n"));
    }
}
