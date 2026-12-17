// SPDX-License-Identifier: GPL-3.0-only
//! The engine for the web page. Everything runs in the browser: the file is
//! never sent anywhere.

use plan2dxf_core::{to_dxf, Drawing, Layer, Options, Unit};
use wasm_bindgen::prelude::*;

thread_local! {
    /// The reader of the words of scans, once its model is loaded.
    static READER: std::cell::RefCell<Option<std::sync::Arc<plan2dxf_core::ocr::Reader>>> = const { std::cell::RefCell::new(None) };
}

thread_local! {
    /// What the plugin learnt from the user's corrected drawings (profilo.txt).
    static PROFILE: std::cell::RefCell<Option<std::sync::Arc<plan2dxf_core::learn::Profile>>> = const { std::cell::RefCell::new(None) };
}

fn profile() -> Option<std::sync::Arc<plan2dxf_core::learn::Profile>> {
    PROFILE.with(|c| c.borrow().clone())
}

/// Takes the profile learnt by the plugin (the text of profilo.txt; empty to
/// drop it). Returns what it holds, as JSON, or "" when there is none.
#[wasm_bindgen]
pub fn set_profile(text: &str) -> String {
    if text.trim().is_empty() {
        PROFILE.with(|c| *c.borrow_mut() = None);
        return String::new();
    }
    let p = plan2dxf_core::learn::Profile::from_text(text);
    let names: Vec<String> = p.names.iter().map(|(_, n)| format!("{n:?}")).collect();
    let th: Vec<String> = p.thicknesses.iter().map(|t| format!("{t}")).collect();
    let json = format!(
        "{{\"sheets\":{},\"examples\":{},\"names\":[{}],\"thicknesses\":[{}],\"metres\":{},\"style\":{}}}",
        p.sheets,
        p.examples.len(),
        names.join(","),
        th.join(","),
        p.metres.map_or("null".into(), |m| m.to_string()),
        p.dim_style.as_ref().map_or("null".into(), |s| format!("{:?}", s.name))
    );
    PROFILE.with(|c| *c.borrow_mut() = Some(std::sync::Arc::new(p)));
    json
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
    cad: String,
    preview: String,
}

#[wasm_bindgen]
impl Result {
    /// The DXF text, to download.
    #[wasm_bindgen(getter)]
    pub fn dxf(&self) -> String {
        self.dxf.clone()
    }

    /// The drawing for ProgeCAD and IntelliCAD (command P2DXF).
    #[wasm_bindgen(getter)]
    pub fn cad(&self) -> String {
        self.cad.clone()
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
    let opt = Options { page, scale: (scale > 0.0).then_some(scale), unit: Unit::parse(unit), adjust, dpi: (dpi > 0.0).then_some(dpi), reader: READER.with(|c| c.borrow().clone()), metres: false, profile: profile() };
    let (dxf, d) = to_dxf(bytes, &opt).map_err(|e| JsError::new(&e.to_string()))?;
    Ok(Result { dxf, cad: plan2dxf_core::cad::write(&d), preview: preview_json(&d) })
}

thread_local! {
    /// The sheet being worked on in the guided steps.
    static SHEET: std::cell::RefCell<Option<plan2dxf_core::Sheet>> = const { std::cell::RefCell::new(None) };
}

/// Reads page `page` of the file and keeps it for the guided steps. Returns
/// JSON: `{lines: [[x1,y1,x2,y2,layer]…], texts: […], proposals: [[ax,ay,bx,by,value,text,check]…],
/// notes: […], bounds: [x0,y0,x1,y1], backdrop: [x0,y0,x1,y1] or null}`, all on
/// the paper in mm.
#[wasm_bindgen]
pub fn read_sheet(bytes: &[u8], page: usize, dpi: f64) -> std::result::Result<String, JsError> {
    let opt = Options { page, dpi: (dpi > 0.0).then_some(dpi), reader: READER.with(|c| c.borrow().clone()), profile: profile(), ..Options::default() };
    let s = plan2dxf_core::sheet(bytes, &opt).map_err(|e| JsError::new(&e.to_string()))?;
    let d = &s.drawing;
    let lines: Vec<String> = d.lines.iter().map(|l| format!("[{},{},{},{},{}]", num(l.a[0]), num(l.a[1]), num(l.b[0]), num(l.b[1]), esc(l.layer.name()))).collect();
    let texts: Vec<String> = d
        .texts
        .iter()
        .map(|t| format!("[{},{},{},{},{},{}]", num(t.at[0]), num(t.at[1]), num(t.height), num(t.angle), esc(&t.value), esc(t.layer.name())))
        .collect();
    let proposals: Vec<String> = d
        .dimensions
        .iter()
        .map(|m| {
            let shown = d.texts.get(m.label).map_or(String::new(), |t| t.value.clone());
            format!("[{},{},{},{},{},{}]", num(m.a[0]), num(m.a[1]), num(m.b[0]), num(m.b[1]), num(m.value), esc(&shown))
        })
        .collect();
    let notes: Vec<String> = d.notes.iter().map(|n| esc(n)).collect();
    let (lo, hi) = d.bounds().unwrap_or(([0.0, 0.0], [100.0, 100.0]));
    let backdrop = s.backdrop.as_ref().map_or("null".to_string(), |b| format!("[{},{},{},{}]", num(b.rect[0]), num(b.rect[1]), num(b.rect[2]), num(b.rect[3])));
    let json = format!(
        "{{\"lines\":[{}],\"texts\":[{}],\"proposals\":[{}],\"notes\":[{}],\"bounds\":[{},{},{},{}],\"backdrop\":{}}}",
        lines.join(","),
        texts.join(","),
        proposals.join(","),
        notes.join(","),
        num(lo[0]),
        num(lo[1]),
        num(hi[0]),
        num(hi[1]),
        backdrop
    );
    SHEET.with(|c| *c.borrow_mut() = Some(s));
    Ok(json)
}

/// The sheet straightened, as a PNG, to lay under the drawing (empty if none).
#[wasm_bindgen]
pub fn sheet_backdrop() -> Vec<u8> {
    SHEET.with(|c| c.borrow().as_ref().and_then(|s| s.backdrop.as_ref()).map(|b| b.png.clone()).unwrap_or_default())
}

/// The sheet read by [`read_sheet`] at real size, with the dimensions the
/// user confirmed: `given` is numbers five by five (ax ay bx by value-in-m),
/// `crop` four (x0 y0 x1 y1) or none. `metres`: the drawing in metres.
#[wasm_bindgen]
pub fn finish_sheet(given: &[f64], crop: &[f64], scale: f64, metres: bool) -> std::result::Result<Result, JsError> {
    let given: Vec<plan2dxf_core::Given> = given.chunks_exact(5).map(|g| plan2dxf_core::Given { a: [g[0], g[1]], b: [g[2], g[3]], value: g[4] }).collect();
    let crop = (crop.len() == 4).then(|| [crop[0], crop[1], crop[2], crop[3]]);
    let opt = Options { scale: (scale > 0.0).then_some(scale), metres, profile: profile(), ..Options::default() };
    SHEET.with(|c| {
        let c = c.borrow();
        let s = c.as_ref().ok_or_else(|| JsError::new("nessun foglio letto"))?;
        let d = plan2dxf_core::finish(s, &given, crop, &opt);
        Ok(Result { dxf: plan2dxf_core::dxf::write(&d), cad: plan2dxf_core::cad::write(&d), preview: preview_json(&d) })
    })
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
