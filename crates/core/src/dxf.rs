// SPDX-License-Identifier: GPL-3.0-only
//! Writes a [`Drawing`] as an ASCII DXF R2000 (AC1015): the oldest version
//! with lineweights, true colours and hatches, read by every current CAD.
//!
//! Layers with their colours; LINE with the pen's lineweight and colour;
//! TEXT; HATCH (solid fills) with their colour. Black is written as colour 7,
//! which a CAD shows black on white and white on black.

use std::fmt::Write;

use crate::model::{lineweight, Drawing, Layer, Rgb, BLACK};

fn pair(out: &mut String, code: i32, value: impl std::fmt::Display) {
    let _ = write!(out, "{code}\r\n{value}\r\n");
}

/// Numbers with no more digits than needed (micrometres at most).
fn n(x: f64) -> String {
    let s = format!("{x:.4}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}

/// Text is 8-bit: anything beyond ASCII goes as `\U+XXXX`.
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

/// The RGB of an AutoCAD Color Index (the standard palette, closely).
fn aci_rgb(i: u8) -> Rgb {
    const BASE: [Rgb; 10] = [[0, 0, 0], [255, 0, 0], [255, 255, 0], [0, 255, 0], [0, 255, 255], [0, 0, 255], [255, 0, 255], [255, 255, 255], [128, 128, 128], [192, 192, 192]];
    match i {
        0..=9 => BASE[i as usize],
        250..=255 => {
            let g = [51, 91, 132, 173, 214, 255][(i - 250) as usize];
            [g; 3]
        }
        _ => {
            let hue = ((i - 10) / 10) as f64 * 15.0;
            let v = [1.0, 1.0, 0.65, 0.65, 0.5, 0.5, 0.3, 0.3, 0.15, 0.15][(i % 10) as usize];
            let pastel = i % 2 == 1;
            let h = hue / 60.0;
            let x = 1.0 - (h % 2.0 - 1.0).abs();
            let (r, g, b) = match h as u32 {
                0 => (1.0, x, 0.0),
                1 => (x, 1.0, 0.0),
                2 => (0.0, 1.0, x),
                3 => (0.0, x, 1.0),
                4 => (x, 0.0, 1.0),
                _ => (1.0, 0.0, x),
            };
            let f = |c: f64| {
                let c = if pastel { 0.5 + c / 2.0 } else { c };
                (c * v * 255.0).round() as u8
            };
            [f(r), f(g), f(b)]
        }
    }
}

/// The colour index nearest to a colour (black is 7).
fn aci(c: Rgb) -> u8 {
    if c == BLACK {
        return 7;
    }
    let d = |p: Rgb| (0..3).map(|k| (p[k] as i32 - c[k] as i32).pow(2)).sum::<i32>();
    (1..=255u8).filter(|&i| i != 7).min_by_key(|&i| d(aci_rgb(i))).unwrap_or(7)
}

/// Writes the colour of an entity: index, and the exact colour if it is not
/// black.
fn colour(o: &mut String, c: Rgb) {
    pair(o, 62, aci(c));
    if c != BLACK {
        pair(o, 420, (c[0] as u32) << 16 | (c[1] as u32) << 8 | c[2] as u32);
    }
}

// Handles of the fixed objects.
const BLOCK_RECORDS: u32 = 0x1;
const LAYERS: u32 = 0x2;
const STYLES: u32 = 0x3;
const LTYPES: u32 = 0x5;
const VIEWS: u32 = 0x6;
const UCSS: u32 = 0x7;
const VPORTS: u32 = 0x8;
const APPIDS: u32 = 0x9;
const DIMSTYLES: u32 = 0xA;
const ROOT: u32 = 0xC;
const GROUPS: u32 = 0xD;
const PLOT_STYLES: u32 = 0xE;
const PLOT_STYLE_NORMAL: u32 = 0xF;
const LAYER_0: u32 = 0x10;
const STYLE_STANDARD: u32 = 0x11;
const APPID_ACAD: u32 = 0x12;
const LTYPE_BYBLOCK: u32 = 0x14;
const LTYPE_BYLAYER: u32 = 0x15;
const LTYPE_CONTINUOUS: u32 = 0x16;
const LAYOUTS: u32 = 0x1A;
const PAPER_RECORD: u32 = 0x1B;
const PAPER_BLOCK: u32 = 0x1C;
const PAPER_END: u32 = 0x1D;
const PAPER_LAYOUT: u32 = 0x1E;
const MODEL_RECORD: u32 = 0x1F;
const MODEL_BLOCK: u32 = 0x20;
const MODEL_END: u32 = 0x21;
const MODEL_LAYOUT: u32 = 0x22;
const DIMSTYLE_STANDARD: u32 = 0x27;
const VPORT_ACTIVE: u32 = 0x29;
/// Our layers, one after the other.
const FIRST_LAYER: u32 = 0x40;
/// The entities, one after the other.
const FIRST_ENTITY: u32 = 0x100;

fn h(o: &mut String, handle: u32) {
    pair(o, 5, format!("{handle:X}"));
}

fn owner(o: &mut String, handle: u32) {
    pair(o, 330, format!("{handle:X}"));
}

fn table(o: &mut String, name: &str, handle: u32, count: usize) {
    pair(o, 0, "TABLE");
    pair(o, 2, name);
    h(o, handle);
    owner(o, 0);
    pair(o, 100, "AcDbSymbolTable");
    pair(o, 70, count);
}

fn record(o: &mut String, kind: &str, handle: u32, table: u32, subclass: &str) {
    pair(o, 0, kind);
    h(o, handle);
    owner(o, table);
    pair(o, 100, "AcDbSymbolTableRecord");
    pair(o, 100, subclass);
}

fn layout(o: &mut String, handle: u32, name: &str, tab: u32, record: u32, size: (f64, f64)) {
    pair(o, 0, "LAYOUT");
    h(o, handle);
    owner(o, LAYOUTS);
    pair(o, 100, "AcDbPlotSettings");
    pair(o, 1, "");
    pair(o, 2, "none_device");
    pair(o, 4, "");
    pair(o, 6, "");
    for code in 40..=49 {
        pair(o, code, "0.0");
    }
    pair(o, 140, "0.0");
    pair(o, 141, "0.0");
    pair(o, 142, "1.0");
    pair(o, 143, "1.0");
    pair(o, 70, if tab == 0 { 1712 } else { 688 });
    pair(o, 72, 1);
    pair(o, 73, 0);
    pair(o, 74, 5);
    pair(o, 7, "");
    pair(o, 75, 16);
    pair(o, 147, "1.0");
    pair(o, 148, "0.0");
    pair(o, 149, "0.0");
    pair(o, 100, "AcDbLayout");
    pair(o, 1, name);
    pair(o, 70, 1);
    pair(o, 71, tab);
    pair(o, 10, "0.0");
    pair(o, 20, "0.0");
    pair(o, 11, n(size.0));
    pair(o, 21, n(size.1));
    for (a, b, c) in [(12, 22, 32), (14, 24, 34), (15, 25, 35)] {
        pair(o, a, "0.0");
        pair(o, b, "0.0");
        pair(o, c, "0.0");
    }
    pair(o, 146, "0.0");
    for (a, b, c, v) in [(13, 23, 33, [0.0, 0.0, 0.0]), (16, 26, 36, [1.0, 0.0, 0.0]), (17, 27, 37, [0.0, 1.0, 0.0])] {
        pair(o, a, n(v[0]));
        pair(o, b, n(v[1]));
        pair(o, c, n(v[2]));
    }
    pair(o, 76, 0);
    owner(o, record);
}

pub fn write(d: &Drawing) -> String {
    let mut o = String::new();
    let o = &mut o;
    let (lo, hi) = d.bounds().unwrap_or(([0.0; 2], [0.0; 2]));
    let entities = d.hatches.len() + d.lines.len() + d.texts.len();
    let seed = FIRST_ENTITY + entities as u32;

    pair(o, 0, "SECTION");
    pair(o, 2, "HEADER");
    pair(o, 9, "$ACADVER");
    pair(o, 1, "AC1015");
    pair(o, 9, "$DWGCODEPAGE");
    pair(o, 3, "ANSI_1252");
    pair(o, 9, "$INSBASE");
    pair(o, 10, "0.0");
    pair(o, 20, "0.0");
    pair(o, 30, "0.0");
    pair(o, 9, "$EXTMIN");
    pair(o, 10, n(lo[0]));
    pair(o, 20, n(lo[1]));
    pair(o, 30, "0.0");
    pair(o, 9, "$EXTMAX");
    pair(o, 10, n(hi[0]));
    pair(o, 20, n(hi[1]));
    pair(o, 30, "0.0");
    // Millimetres, metric, lineweights shown.
    pair(o, 9, "$INSUNITS");
    pair(o, 70, 4);
    pair(o, 9, "$MEASUREMENT");
    pair(o, 70, 1);
    pair(o, 9, "$LWDISPLAY");
    pair(o, 290, 1);
    pair(o, 9, "$HANDSEED");
    pair(o, 5, format!("{seed:X}"));
    pair(o, 0, "ENDSEC");

    pair(o, 0, "SECTION");
    pair(o, 2, "CLASSES");
    pair(o, 0, "ENDSEC");

    pair(o, 0, "SECTION");
    pair(o, 2, "TABLES");

    table(o, "VPORT", VPORTS, 1);
    record(o, "VPORT", VPORT_ACTIVE, VPORTS, "AcDbViewportTableRecord");
    pair(o, 2, "*ACTIVE");
    pair(o, 70, 0);
    let (w, ht) = ((hi[0] - lo[0]).max(1.0), (hi[1] - lo[1]).max(1.0));
    for (code, v) in [(10, 0.0), (20, 0.0), (11, 1.0), (21, 1.0), (12, (lo[0] + hi[0]) / 2.0), (22, (lo[1] + hi[1]) / 2.0), (13, 0.0), (23, 0.0), (14, 10.0), (24, 10.0), (15, 10.0), (25, 10.0), (16, 0.0), (26, 0.0), (36, 1.0), (17, 0.0), (27, 0.0), (37, 0.0)] {
        pair(o, code, n(v));
    }
    pair(o, 40, n(ht.max(w / 1.5) * 1.1));
    pair(o, 41, "1.5");
    pair(o, 42, "50.0");
    pair(o, 43, "0.0");
    pair(o, 44, "0.0");
    pair(o, 50, "0.0");
    pair(o, 51, "0.0");
    for (code, v) in [(71, 0), (72, 100), (73, 1), (74, 3), (75, 0), (76, 0), (77, 0), (78, 0)] {
        pair(o, code, v);
    }
    pair(o, 0, "ENDTAB");

    table(o, "LTYPE", LTYPES, 3);
    for (handle, name, descr) in [(LTYPE_BYBLOCK, "ByBlock", ""), (LTYPE_BYLAYER, "ByLayer", ""), (LTYPE_CONTINUOUS, "Continuous", "Solid line")] {
        record(o, "LTYPE", handle, LTYPES, "AcDbLinetypeTableRecord");
        pair(o, 2, name);
        pair(o, 70, 0);
        pair(o, 3, descr);
        pair(o, 72, 65);
        pair(o, 73, 0);
        pair(o, 40, "0.0");
    }
    pair(o, 0, "ENDTAB");

    // One record for each name (two layers may have the same user's name).
    let mut named: Vec<(String, i16, u32)> = vec![("0".to_string(), 7, LAYER_0)];
    for (i, l) in Layer::ALL.iter().enumerate() {
        let n = d.layer_name(*l);
        if !named.iter().any(|x| x.0 == n) {
            named.push((n, l.aci(), FIRST_LAYER + i as u32));
        }
    }
    table(o, "LAYER", LAYERS, named.len());
    let layers = named.iter().map(|(n, c, h)| (n.as_str(), *c, *h));
    for (name, colour, handle) in layers {
        record(o, "LAYER", handle, LAYERS, "AcDbLayerTableRecord");
        pair(o, 2, name);
        pair(o, 70, 0);
        pair(o, 62, colour);
        pair(o, 6, "Continuous");
        pair(o, 370, -3);
        pair(o, 390, format!("{PLOT_STYLE_NORMAL:X}"));
    }
    pair(o, 0, "ENDTAB");

    table(o, "STYLE", STYLES, 1);
    record(o, "STYLE", STYLE_STANDARD, STYLES, "AcDbTextStyleTableRecord");
    pair(o, 2, "Standard");
    pair(o, 70, 0);
    pair(o, 40, "0.0");
    pair(o, 41, "1.0");
    pair(o, 50, "0.0");
    pair(o, 71, 0);
    pair(o, 42, "2.5");
    pair(o, 3, "txt");
    pair(o, 4, "");
    pair(o, 0, "ENDTAB");

    table(o, "VIEW", VIEWS, 0);
    pair(o, 0, "ENDTAB");
    table(o, "UCS", UCSS, 0);
    pair(o, 0, "ENDTAB");

    table(o, "APPID", APPIDS, 1);
    record(o, "APPID", APPID_ACAD, APPIDS, "AcDbRegAppTableRecord");
    pair(o, 2, "ACAD");
    pair(o, 70, 0);
    pair(o, 0, "ENDTAB");

    table(o, "DIMSTYLE", DIMSTYLES, 1);
    pair(o, 100, "AcDbDimStyleTable");
    pair(o, 71, 0);
    pair(o, 0, "DIMSTYLE");
    pair(o, 105, format!("{DIMSTYLE_STANDARD:X}"));
    owner(o, DIMSTYLES);
    pair(o, 100, "AcDbSymbolTableRecord");
    pair(o, 100, "AcDbDimStyleTableRecord");
    pair(o, 2, "Standard");
    pair(o, 70, 0);
    pair(o, 0, "ENDTAB");

    table(o, "BLOCK_RECORD", BLOCK_RECORDS, 2);
    for (handle, name, layout) in [(MODEL_RECORD, "*Model_Space", MODEL_LAYOUT), (PAPER_RECORD, "*Paper_Space", PAPER_LAYOUT)] {
        record(o, "BLOCK_RECORD", handle, BLOCK_RECORDS, "AcDbBlockTableRecord");
        pair(o, 2, name);
        pair(o, 340, format!("{layout:X}"));
    }
    pair(o, 0, "ENDTAB");
    pair(o, 0, "ENDSEC");

    pair(o, 0, "SECTION");
    pair(o, 2, "BLOCKS");
    for (begin, end, record, name, paper) in [(MODEL_BLOCK, MODEL_END, MODEL_RECORD, "*Model_Space", false), (PAPER_BLOCK, PAPER_END, PAPER_RECORD, "*Paper_Space", true)] {
        pair(o, 0, "BLOCK");
        h(o, begin);
        owner(o, record);
        pair(o, 100, "AcDbEntity");
        if paper {
            pair(o, 67, 1);
        }
        pair(o, 8, "0");
        pair(o, 100, "AcDbBlockBegin");
        pair(o, 2, name);
        pair(o, 70, 0);
        pair(o, 10, "0.0");
        pair(o, 20, "0.0");
        pair(o, 30, "0.0");
        pair(o, 3, name);
        pair(o, 1, "");
        pair(o, 0, "ENDBLK");
        h(o, end);
        owner(o, record);
        pair(o, 100, "AcDbEntity");
        if paper {
            pair(o, 67, 1);
        }
        pair(o, 8, "0");
        pair(o, 100, "AcDbBlockEnd");
    }
    pair(o, 0, "ENDSEC");

    pair(o, 0, "SECTION");
    pair(o, 2, "ENTITIES");
    let mut next = FIRST_ENTITY;
    let mut entity = |o: &mut String, kind: &str, layer: Layer| {
        pair(o, 0, kind);
        h(o, next);
        next += 1;
        owner(o, MODEL_RECORD);
        pair(o, 100, "AcDbEntity");
        pair(o, 8, d.layer_name(layer));
    };
    // Fills first: the lines are drawn over them.
    for hatch in &d.hatches {
        let rings: Vec<&Vec<_>> = hatch.rings.iter().filter(|r| r.len() >= 3).collect();
        if rings.is_empty() {
            continue;
        }
        entity(o, "HATCH", hatch.layer);
        colour(o, hatch.color);
        pair(o, 100, "AcDbHatch");
        pair(o, 10, "0.0");
        pair(o, 20, "0.0");
        pair(o, 30, "0.0");
        pair(o, 210, "0.0");
        pair(o, 220, "0.0");
        pair(o, 230, "1.0");
        pair(o, 2, "SOLID");
        pair(o, 70, 1);
        pair(o, 71, 0);
        pair(o, 91, rings.len());
        for (i, r) in rings.iter().enumerate() {
            // Polyline loop; the first is the outer one.
            pair(o, 92, if i == 0 { 3 } else { 2 });
            pair(o, 72, 0);
            pair(o, 73, 1);
            pair(o, 93, r.len());
            for p in r.iter() {
                pair(o, 10, n(p[0]));
                pair(o, 20, n(p[1]));
            }
            pair(o, 97, 0);
        }
        // Odd parity: the inner loops are holes, as in the PDF.
        pair(o, 75, 0);
        pair(o, 76, 1);
        pair(o, 98, 0);
    }
    for l in &d.lines {
        entity(o, "LINE", l.layer);
        colour(o, l.color);
        pair(o, 370, lineweight(l.width));
        pair(o, 100, "AcDbLine");
        pair(o, 10, n(l.a[0]));
        pair(o, 20, n(l.a[1]));
        pair(o, 30, "0.0");
        pair(o, 11, n(l.b[0]));
        pair(o, 21, n(l.b[1]));
        pair(o, 31, "0.0");
    }
    for t in &d.texts {
        entity(o, "TEXT", t.layer);
        pair(o, 100, "AcDbText");
        pair(o, 10, n(t.at[0]));
        pair(o, 20, n(t.at[1]));
        pair(o, 30, "0.0");
        pair(o, 40, n(t.height));
        pair(o, 1, text(&t.value));
        if t.angle.abs() > 1e-6 {
            pair(o, 50, n(t.angle));
        }
        pair(o, 100, "AcDbText");
    }
    pair(o, 0, "ENDSEC");

    pair(o, 0, "SECTION");
    pair(o, 2, "OBJECTS");
    pair(o, 0, "DICTIONARY");
    h(o, ROOT);
    owner(o, 0);
    pair(o, 100, "AcDbDictionary");
    pair(o, 281, 1);
    for (name, handle) in [("ACAD_GROUP", GROUPS), ("ACAD_LAYOUT", LAYOUTS), ("ACAD_PLOTSTYLENAME", PLOT_STYLES)] {
        pair(o, 3, name);
        pair(o, 350, format!("{handle:X}"));
    }
    pair(o, 0, "DICTIONARY");
    h(o, GROUPS);
    owner(o, ROOT);
    pair(o, 100, "AcDbDictionary");
    pair(o, 281, 1);
    pair(o, 0, "DICTIONARY");
    h(o, LAYOUTS);
    owner(o, ROOT);
    pair(o, 100, "AcDbDictionary");
    pair(o, 281, 1);
    pair(o, 3, "Layout1");
    pair(o, 350, format!("{PAPER_LAYOUT:X}"));
    pair(o, 3, "Model");
    pair(o, 350, format!("{MODEL_LAYOUT:X}"));
    pair(o, 0, "ACDBDICTIONARYWDFLT");
    h(o, PLOT_STYLES);
    owner(o, ROOT);
    pair(o, 100, "AcDbDictionary");
    pair(o, 281, 1);
    pair(o, 3, "Normal");
    pair(o, 350, format!("{PLOT_STYLE_NORMAL:X}"));
    pair(o, 100, "AcDbDictionaryWithDefault");
    pair(o, 340, format!("{PLOT_STYLE_NORMAL:X}"));
    pair(o, 0, "ACDBPLACEHOLDER");
    h(o, PLOT_STYLE_NORMAL);
    owner(o, PLOT_STYLES);
    layout(o, MODEL_LAYOUT, "Model", 0, MODEL_RECORD, (420.0, 297.0));
    layout(o, PAPER_LAYOUT, "Layout1", 1, PAPER_RECORD, (420.0, 297.0));
    pair(o, 0, "ENDSEC");
    pair(o, 0, "EOF");
    std::mem::take(o)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Hatch, Line, Text};

    #[test]
    fn colour_indexes_follow_the_palette() {
        assert_eq!(aci([255, 0, 0]), 1);
        assert_eq!(aci([0, 0, 255]), 5);
        assert_eq!(aci(BLACK), 7);
        assert_eq!(aci([128, 128, 128]), 8);
        assert_eq!(aci_rgb(10), [255, 0, 0]);
        assert_eq!(aci_rgb(50), [255, 255, 0]);
    }

    #[test]
    fn writes_layers_lines_hatches_and_texts() {
        let d = Drawing {
            lines: vec![Line { width: 0.466, color: [255, 0, 0], ..Line::new([0.0, 0.0], [1000.0, 0.0], Layer::Walls) }],
            hatches: vec![Hatch { rings: vec![vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]]], color: [254, 232, 165], layer: Layer::Hatches }],
            texts: vec![Text { at: [1.0, 2.0], height: 25.0, angle: 90.0, value: "Ø 3.45".into(), layer: Layer::Dimensions }],
            ..Drawing::default()
        };
        let s = write(&d);
        assert!(s.contains("AC1015"));
        assert!(s.contains("AcDbLayerTableRecord\r\n2\r\nRETINI\r\n"));
        assert!(s.contains("8\r\nMURI\r\n62\r\n1\r\n420\r\n16711680\r\n370\r\n50\r\n100\r\nAcDbLine\r\n10\r\n0\r\n20\r\n0\r\n"));
        assert!(s.contains("8\r\nRETINI\r\n62\r\n"));
        assert!(s.contains("2\r\nSOLID\r\n70\r\n1\r\n"));
        assert!(s.contains("1\r\n\\U+00D8 3.45\r\n50\r\n90\r\n"));
        assert!(s.ends_with("EOF\r\n"));
    }
}
