// SPDX-License-Identifier: GPL-3.0-only
//! Plan2DXF engine: from an architectural drawing (PDF, later scans and
//! photos) to DXF, with walls and dimensions on their own layers.
//!
//! The engine knows nothing of who uses it: the command line, the web page
//! (WebAssembly) and the Open CAD Studio plugin all call [`convert`].
//!
//! What works now: vector PDF printed from a CAD, brought to real size by
//! its dimension values.
//! What is planned: scans and
//! photocopies (straightening, joining the pieces, reading the numbers),
//! plans and sections on the same sheet, elevations from plans and sections.

pub mod cad;
pub mod classify;
pub mod dxf;
pub mod fit;
pub mod learn;
pub mod model;
pub mod ocr;
pub mod pdf;
pub mod rules;
pub mod scan;
pub mod trace;
pub mod tidy;

pub use model::{Conflict, Dimension, Drawing, Hatch, Layer, Line, Report, Rgb, Text, Unit, P2};

/// What kind of file the bytes are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Pdf,
    Png,
    Jpeg,
    Tiff,
    Unknown,
}

pub fn sniff(bytes: &[u8]) -> Format {
    // A PDF may have a few bytes before its header.
    if bytes[..bytes.len().min(1024)].windows(5).any(|w| w == b"%PDF-") {
        Format::Pdf
    } else if bytes.starts_with(b"\x89PNG") {
        Format::Png
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Format::Jpeg
    } else if bytes.starts_with(b"II*\0") || bytes.starts_with(b"MM\0*") {
        Format::Tiff
    } else {
        Format::Unknown
    }
}

/// Conversion settings.
#[derive(Debug, Clone)]
pub struct Options {
    /// Page of a PDF, from 1.
    pub page: usize,
    /// Scale of the drawing (100 for 1:100); `None`: found from the
    /// dimension values. The result is in real millimetres.
    pub scale: Option<f64>,
    /// Unit of the dimension values; `None`: found from the values.
    pub unit: Option<Unit>,
    /// Stretch the drawing so that every dimension measures its value.
    pub adjust: bool,
    /// Resolution of a scan, in pixels per inch; `None`: as written in the
    /// file (300 if it does not say).
    pub dpi: Option<f64>,
    /// Reads the words of a scan (the values of the dimensions); without it
    /// they stay drawn as they are.
    pub reader: Option<std::sync::Arc<ocr::Reader>>,
    /// The drawing in metres (otherwise millimetres), when at real size.
    pub metres: bool,
    /// What was learnt from the user's drawings (scans only).
    pub profile: Option<std::sync::Arc<learn::Profile>>,
}

impl Default for Options {
    fn default() -> Self {
        Options { page: 1, scale: None, unit: None, adjust: true, dpi: None, reader: None, metres: false, profile: None }
    }
}

#[derive(Debug)]
pub enum Error {
    Pdf(pdf::PdfError),
    /// The picture could not be decoded.
    Image(String),
    UnknownFormat,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Pdf(e) => e.fmt(f),
            Error::Image(e) => write!(f, "immagine non leggibile: {e}"),
            Error::UnknownFormat => write!(f, "formato del file non riconosciuto: servono PDF, JPG, PNG o TIFF"),
        }
    }
}

impl std::error::Error for Error {}

impl From<pdf::PdfError> for Error {
    fn from(e: pdf::PdfError) -> Self {
        Error::Pdf(e)
    }
}

/// Reads the file and classifies what it draws.
pub fn convert(bytes: &[u8], opt: &Options) -> Result<Drawing, Error> {
    let mut d = read(bytes, opt)?;
    // At real size: in metres, if asked.
    if opt.metres && (d.report.scale_found || opt.scale.is_some()) {
        d.transform(|p| [p[0] / 1000.0, p[1] / 1000.0], 0.001);
        d.report.in_metres = true;
        d.notes.push("Disegno in metri.".into());
    }
    Ok(d)
}

fn read(bytes: &[u8], opt: &Options) -> Result<Drawing, Error> {
    match sniff(bytes) {
        Format::Pdf => {
            let mut raw = pdf::read_page(bytes, opt.page.max(1))?;
            // A page with no drawing but a picture: a scan.
            if raw.strokes.is_empty() && raw.fills.is_empty() {
                if let Some((g, dpi)) = raw.scan.take() {
                    return Ok(from_scan(&g, opt.dpi.unwrap_or(dpi), true, opt));
                }
            }
            let mut d = classify::classify(&raw);
            if let (true, Some(e)) = (raw.strokes.is_empty(), &raw.scan_error) {
                d.notes.push(format!("La pagina è una scansione, ma l'immagine non si legge: {e}."));
            }
            fit::apply(&mut d, fit_options(opt));
            Ok(d)
        }
        Format::Png | Format::Jpeg | Format::Tiff => {
            let (g, dpi) = scan::decode(bytes).map_err(Error::Image)?;
            let known = opt.dpi.or(dpi);
            Ok(from_scan(&g, known.unwrap_or(scan::DEFAULT_DPI), known.is_some(), opt))
        }
        Format::Unknown => Err(Error::UnknownFormat),
    }
}

fn fit_options(opt: &Options) -> fit::FitOptions {
    fit::FitOptions { scale: opt.scale.filter(|s| *s > 0.0), unit: opt.unit, adjust: opt.adjust, reread: false }
}

/// A sheet read and drawn on the paper (in mm), before its dimensions are
/// confirmed: the dimensions found are proposals.
#[derive(Debug, Clone)]
pub struct Sheet {
    /// The drawing on the paper; its dimensions are those proposed.
    pub drawing: Drawing,
    /// The sheet as it was read (straightened), to lay under the drawing.
    pub backdrop: Option<Backdrop>,
    words: Vec<pdf::Word>,
    notes: Vec<String>,
    scanned: bool,
    dpi_known: bool,
}

/// A picture of the sheet: a PNG in grey and the rectangle it covers on the
/// paper (mm, lowest corner first).
#[derive(Debug, Clone)]
pub struct Backdrop {
    pub png: Vec<u8>,
    pub rect: [f64; 4],
}

/// A dimension confirmed by the user: its two ends on the paper (mm) and
/// its value in metres.
#[derive(Debug, Clone, Copy)]
pub struct Given {
    pub a: P2,
    pub b: P2,
    pub value: f64,
}

/// Reads the file and draws it on the paper, with the dimensions it finds
/// proposed (not yet applied).
pub fn sheet(bytes: &[u8], opt: &Options) -> Result<Sheet, Error> {
    match sniff(bytes) {
        Format::Pdf => {
            let mut raw = pdf::read_page(bytes, opt.page.max(1))?;
            if raw.strokes.is_empty() && raw.fills.is_empty() {
                if let Some((g, dpi)) = raw.scan.take() {
                    return Ok(scan_sheet(&g, opt.dpi.unwrap_or(dpi), true, opt));
                }
            }
            let mut d = classify::classify(&raw);
            if let (true, Some(e)) = (raw.strokes.is_empty(), &raw.scan_error) {
                d.notes.push(format!("La pagina è una scansione, ma l'immagine non si legge: {e}."));
            }
            Ok(Sheet { drawing: d, backdrop: None, words: Vec::new(), notes: Vec::new(), scanned: false, dpi_known: true })
        }
        Format::Png | Format::Jpeg | Format::Tiff => {
            let (g, dpi) = scan::decode(bytes).map_err(Error::Image)?;
            let known = opt.dpi.or(dpi);
            Ok(scan_sheet(&g, known.unwrap_or(scan::DEFAULT_DPI), known.is_some(), opt))
        }
        Format::Unknown => Err(Error::UnknownFormat),
    }
}

/// A sheet brought to real size: with the dimensions the user confirmed
/// (`given`; empty: those proposed), only what lies in `crop` (paper mm,
/// x0 y0 x1 y1) if given.
pub fn finish(sheet: &Sheet, given: &[Given], crop: Option<[f64; 4]>, opt: &Options) -> Drawing {
    let mut d = sheet.drawing.clone();
    if let Some(c) = crop {
        crop_to(&mut d, c);
    }
    if !given.is_empty() {
        give(&mut d, given);
    }
    let mut d = if sheet.scanned {
        finish_scan(d, &sheet.words, sheet.notes.clone(), sheet.dpi_known, !given.is_empty(), opt)
    } else {
        let mut fo = fit_options(opt);
        if !given.is_empty() {
            fo.unit = Some(Unit::Metres);
        }
        fit::apply(&mut d, fo);
        d
    };
    if opt.metres && (d.report.scale_found || opt.scale.is_some()) {
        d.transform(|p| [p[0] / 1000.0, p[1] / 1000.0], 0.001);
        d.report.in_metres = true;
        d.notes.push("Disegno in metri.".into());
    }
    d
}

/// Keeps what lies inside `c` (x0 y0 x1 y1).
fn crop_to(d: &mut Drawing, c: [f64; 4]) {
    let inside = |p: P2| p[0] >= c[0].min(c[2]) && p[0] <= c[0].max(c[2]) && p[1] >= c[1].min(c[3]) && p[1] <= c[1].max(c[3]);
    d.lines.retain(|l| inside(l.a) && inside(l.b));
    d.hatches.retain(|h| h.rings.iter().flatten().all(|p| inside(*p)));
    // The texts by their place; the dimensions keep theirs.
    let keep: Vec<bool> = d.texts.iter().map(|t| inside(t.at)).collect();
    d.dimensions.retain(|m| inside(m.a) && inside(m.b) && keep.get(m.label).copied().unwrap_or(false));
    let mut map = vec![usize::MAX; d.texts.len()];
    let mut n = 0;
    for (i, k) in keep.iter().enumerate() {
        if *k {
            map[i] = n;
            n += 1;
        }
    }
    let mut i = 0;
    d.texts.retain(|_| {
        i += 1;
        keep[i - 1]
    });
    for m in &mut d.dimensions {
        m.label = map[m.label];
    }
}

/// The dimensions confirmed by the user in place of those proposed: their
/// values written beside them, in metres.
fn give(d: &mut Drawing, given: &[Given]) {
    let labels: Vec<usize> = d.dimensions.iter().map(|m| m.label).collect();
    let mut i = 0;
    d.texts.retain(|_| {
        i += 1;
        !labels.contains(&(i - 1))
    });
    d.dimensions.clear();
    for g in given {
        let v = [g.b[0] - g.a[0], g.b[1] - g.a[1]];
        let len = (v[0] * v[0] + v[1] * v[1]).sqrt().max(1e-9);
        let n = [-v[1] / len, v[0] / len];
        let mid = [(g.a[0] + g.b[0]) / 2.0 + n[0], (g.a[1] + g.b[1]) / 2.0 + n[1]];
        let value = format!("{:.2}", g.value).replace('.', ",");
        d.texts.push(Text { at: mid, height: 2.5, angle: v[1].atan2(v[0]).to_degrees(), value, layer: Layer::Dimensions });
        d.dimensions.push(Dimension { a: g.a, b: g.b, text: format!("{}", g.value), value: g.value, label: d.texts.len() - 1 });
    }
}

/// A scanned sheet: straightened, turned into lines, classified.
fn from_scan(g: &scan::Gray, dpi: f64, dpi_known: bool, opt: &Options) -> Drawing {
    let s = scan_sheet(g, dpi, dpi_known, opt);
    finish(&s, &[], None, &Options { metres: false, ..opt.clone() })
}

/// A scan on the paper: straightened, turned into lines, classified, its
/// dimensions found.
fn scan_sheet(g: &scan::Gray, dpi: f64, dpi_known: bool, opt: &Options) -> Sheet {
    let scan::Scan { raw, angle, blots, backdrop } = scan::vectorize(g, dpi, opt.reader.as_deref());
    let mut d = classify::classify(&raw);
    // Lines as a CAD drawing has them, not the ink traced.
    let tidied = tidy::tidy(&mut d);
    // The notes for vector PDFs do not apply to a scan.
    d.notes.retain(|n| !n.starts_with("Il PDF") && !n.starts_with("La pagina contiene solo immagini"));
    let mut notes = vec![format!("Scansione {}×{} pixel a {dpi:.0} dpi{}.", g.w, g.h, if dpi_known { "" } else { " (non indicati nel file: presunti)" })];
    if angle != 0.0 {
        notes.push(format!("Foglio raddrizzato di {:.2}°.", -angle));
    }
    if blots > 0 {
        notes.push(format!("Lasciati fuori {blots} timbri, fotografie o macchie."));
    }
    notes.push(format!(
        "Linee ridisegnate: {} raddrizzate, {} pezzi uniti alla loro linea, {} estremità portate a toccarsi, {} frammenti e riccioli tolti.",
        tidied.squared, tidied.merged, tidied.joined, tidied.dropped
    ));
    if opt.reader.is_none() {
        notes.push(format!("Lettura delle scritte non attiva (manca il modello {}): i numeri delle quote non si leggono.", ocr::MODEL_FILE));
    } else {
        let read = raw.words.iter().filter(|w| w.text.is_some()).count();
        notes.push(format!("Scritte lette: {read} su {}.", raw.words.len()));
    }
    Sheet { drawing: d, backdrop, words: raw.words, notes, scanned: true, dpi_known }
}

/// A scan on the paper brought to real size by its dimensions.
fn finish_scan(mut d: Drawing, words: &[pdf::Word], mut notes: Vec<String>, dpi_known: bool, given: bool, opt: &Options) -> Drawing {
    // Values written "m. 4,30": the unit is said on the sheet.
    let said_metres = given || words.iter().any(|w| w.text.as_deref().and_then(ocr::scan_value).is_some_and(|v| v.1));
    // The dimensions from the faces of the walls (by hand their ends miss
    // them by a millimetre or two).
    let snapped = rules::dims_to_walls(&mut d, 2.5);
    if snapped > 0 {
        notes.push(format!("{snapped} estremità di quote portate sulla faccia del muro a cui si riferiscono."));
    }
    let mut fo = fit_options(opt);
    // Confirmed by the user: as they are.
    fo.reread = !given;
    if given {
        fo.unit = Some(Unit::Metres);
    }
    if said_metres && !given {
        fo.unit = fo.unit.or(Some(Unit::Metres));
        // One value alone could be read wrong: nothing to check it against.
        if d.dimensions.len() == 1 && opt.scale.is_none() {
            d.dimensions.clear();
            notes.push("Una sola quota leggibile: la scala non viene ricavata da quella sola. Indicala per avere il disegno a grandezza reale.".into());
        }
    }
    fit::apply(&mut d, fo);
    // At real size: the walls to the thicknesses written on the sheet (or
    // the usual ones), the thin ones and the stairs on their layers.
    if d.report.scale_found || opt.scale.is_some() {
        let mut usual: Vec<f64> = words
            .iter()
            .filter_map(|w| w.text.as_deref())
            .filter_map(|t| t.trim_matches(|c: char| !c.is_ascii_digit()).parse::<u32>().ok())
            .filter(|cm| (10..=80).contains(cm) && cm % 5 == 0)
            .map(|cm| f64::from(cm) * 10.0)
            .collect();
        usual.sort_by(f64::total_cmp);
        usual.dedup();
        let written = usual.clone();
        // The user's own thicknesses, if learnt; else the usual ones.
        match opt.profile.as_deref().filter(|p| !p.thicknesses.is_empty()) {
            Some(p) => usual.extend(&p.thicknesses),
            None => usual.extend(rules::THICKNESS),
        }
        let (moved, thin) = rules::wall_thickness(&mut d, &usual);
        if moved > 0 {
            let said: Vec<String> = written.iter().map(|t| format!("{}", t / 10.0)).collect();
            let from = if said.is_empty() { String::new() } else { format!(" (scritti sulla tavola: {} cm)", said.join(", ")) };
            notes.push(format!("{moved} facce di muri spostate per avere gli spessori indicati{from}."));
        }
        if thin > 0 {
            notes.push(format!("{thin} linee di muri fino a 15 cm sul layer {}.", Layer::ThinWalls.name()));
        }
        let reach = 6.0 * d.report.scale;
        let cut = rules::square_corners(&mut d, reach);
        let partners = rules::wall_partners(&mut d);
        if cut + partners > 0 {
            notes.push(format!("{cut} angoli rifatti a squadra; {partners} facce di muri rimaste fuori portate su {}.", Layer::Walls.name()));
        }
        let closed = rules::close_wall_ends(&mut d);
        if closed > 0 {
            notes.push(format!("{closed} testate di muri chiuse e allineate alle aperture."));
        }
        let steps = rules::stairs(&mut d);
        if steps > 0 {
            notes.push(format!("{steps} gradini sul layer {}.", Layer::Stairs.name()));
        }
        if let Some(p) = opt.profile.as_deref() {
            let f = d.report.scale;
            let n = learn::apply(p, &mut d, f);
            notes.push(format!("Applicato quanto imparato da {} disegni corretti ({} esempi): {n} linee cambiate di layer o tolte.", p.sheets, p.examples.len()));
        }
        // The walls moved: the dimensions back on their faces.
        let reach = 0.5 * d.report.scale;
        rules::dims_to_walls(&mut d, reach);
        if let Some(unit) = d.report.unit {
            rules::recheck_thickness(&mut d, unit);
            let wrong = rules::chain_sums(&mut d, unit);
            if !wrong.is_empty() {
                notes.push(format!("Catene di quote che non tornano col totale (il totale è sul layer {}): {}.", Layer::Check.name(), wrong.join("; ")));
            }
        }
    }
    if opt.scale.is_some() && !dpi_known {
        notes.push("Con la risoluzione presunta la scala può non tornare: indica i dpi della scansione.".into());
    }
    d.notes.splice(0..0, notes);
    d
}

/// Reads the file and returns the DXF text.
pub fn to_dxf(bytes: &[u8], opt: &Options) -> Result<(String, Drawing), Error> {
    let d = convert(bytes, opt)?;
    Ok((dxf::write(&d), d))
}
