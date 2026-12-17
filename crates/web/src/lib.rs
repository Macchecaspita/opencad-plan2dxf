// SPDX-License-Identifier: GPL-3.0-only
//! The engine for the web page. Everything runs in the browser: the file is
//! never sent anywhere.

use plan2dxf_core::{to_dxf, Drawing, Layer, Options, Unit};
use wasm_bindgen::prelude::*;

thread_local! {
    /// The reader of the words of scans, once its model is loaded.
    static READER: std::cell::RefCell<Option<std::sync::Arc<plan2dxf_core::ocr::Reader>>> = const { std::cell::RefCell::new(None) };
}

/// Loads the model that reads the words of scans (text-recognition.onnx).
#[wasm_bindgen]
pub fn load_reader(model: Vec<u8>) -> std::result::Result<(), JsError> {
    let r = plan2dxf_core::ocr::Reader::new(model).map_err(|e| JsError::new(&e))?;
    READER.with(|c| *c.borrow_mut() = Some(std::sync::Arc::new(r)));
    Ok(())
}

/// The result of a conversion, for the page.
#[wasm_bindgen]
pub struct Result {
    dxf: String,
    preview: String,
}

#[wasm_bindgen]
impl Result {
    /// The DXF text, to download.
    #[wasm_bindgen(getter)]
    pub fn dxf(&self) -> String {
        self.dxf.clone()
    }

    /// JSON for the preview: `{lines: [[x1,y1,x2,y2,layer]…],
    /// texts: [[x,y,h,angle,text,layer]…], counts: {...}, dimensions,
    /// notes: [...], report: {scale, found, unit, fitted, conflicts: [[x,y,text]…]}}`.
    #[wasm_bindgen(getter)]
    pub fn preview(&self) -> String {
        self.preview.clone()
    }
}

/// Converts page `page` (from 1) of the file. `scale` 0 and `unit` "" are
/// found from the dimension values; `adjust` fits the drawing to them.
/// `dpi` 0: the resolution written in a scan (300 if it does not say).
#[wasm_bindgen]
pub fn convert(bytes: &[u8], page: usize, scale: f64, unit: &str, adjust: bool, dpi: f64) -> std::result::Result<Result, JsError> {
    let opt = Options { page, scale: (scale > 0.0).then_some(scale), unit: Unit::parse(unit), adjust, dpi: (dpi > 0.0).then_some(dpi), reader: READER.with(|c| c.borrow().clone()) };
    let (dxf, d) = to_dxf(bytes, &opt).map_err(|e| JsError::new(&e.to_string()))?;
    Ok(Result { dxf, preview: preview_json(&d) })
}

/// How many pages a PDF has.
#[wasm_bindgen]
pub fn pages(bytes: &[u8]) -> usize {
    plan2dxf_core::pdf::page_count(bytes).unwrap_or(0)
}

#[wasm_bindgen]
pub fn version() -> String {
    env!("CARGO_PKG_VERSION").into()
}

fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn num(x: f64) -> String {
    if x.is_finite() { format!("{x:.3}") } else { "0".into() }
}

fn hex(c: plan2dxf_core::Rgb) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

pub fn preview_json(d: &Drawing) -> String {
    let lines: Vec<String> = d
        .lines
        .iter()
        .map(|l| format!("[{},{},{},{},{},{},{}]", num(l.a[0]), num(l.a[1]), num(l.b[0]), num(l.b[1]), esc(l.layer.name()), esc(&hex(l.color)), num(l.width)))
        .collect();
    let hatches: Vec<String> = d
        .hatches
        .iter()
        .map(|h| {
            let rings: Vec<String> = h.rings.iter().map(|r| format!("[{}]", r.iter().map(|p| format!("{},{}", num(p[0]), num(p[1]))).collect::<Vec<_>>().join(","))).collect();
            format!("[[{}],{},{}]", rings.join(","), esc(&hex(h.color)), esc(h.layer.name()))
        })
        .collect();
    let hatch_counts: Vec<String> = Layer::ALL.iter().map(|l| format!("{}:{}", esc(l.name()), d.hatch_count(*l))).collect();
    let texts: Vec<String> = d
        .texts
        .iter()
        .map(|t| format!("[{},{},{},{},{},{}]", num(t.at[0]), num(t.at[1]), num(t.height), num(t.angle), esc(&t.value), esc(t.layer.name())))
        .collect();
    let counts: Vec<String> = Layer::ALL.iter().map(|l| format!("{}:{}", esc(l.name()), d.count(*l))).collect();
    let notes: Vec<String> = d.notes.iter().map(|n| esc(n)).collect();
    let r = &d.report;
    let conflicts: Vec<String> = r
        .conflicts
        .iter()
        .zip(r.conflict_lines())
        .map(|(c, s)| format!("[{},{},{}]", num(c.at[0]), num(c.at[1]), esc(&s)))
        .collect();
    let report = format!(
        "{{\"scale\":{},\"found\":{},\"unit\":{},\"fitted\":{},\"conflicts\":[{}]}}",
        num(r.scale),
        r.scale_found,
        esc(r.unit.map_or("", |u| u.symbol())),
        r.fitted,
        conflicts.join(",")
    );
    format!(
        "{{\"lines\":[{}],\"hatches\":[{}],\"texts\":[{}],\"counts\":{{{}}},\"hatchCounts\":{{{}}},\"dimensions\":{},\"notes\":[{}],\"report\":{}}}",
        lines.join(","),
        hatches.join(","),
        texts.join(","),
        counts.join(","),
        hatch_counts.join(","),
        d.dimensions.len(),
        notes.join(","),
        report
    )
}
