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

pub mod classify;
pub mod dxf;
pub mod fit;
pub mod model;
pub mod ocr;
pub mod pdf;
pub mod scan;
pub mod trace;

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
}

impl Default for Options {
    fn default() -> Self {
        Options { page: 1, scale: None, unit: None, adjust: true, dpi: None, reader: None }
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
    fit::FitOptions { scale: opt.scale.filter(|s| *s > 0.0), unit: opt.unit, adjust: opt.adjust }
}

/// A scanned sheet: straightened, turned into lines, classified.
fn from_scan(g: &scan::Gray, dpi: f64, dpi_known: bool, opt: &Options) -> Drawing {
    let scan::Scan { raw, angle, blots } = scan::vectorize(g, dpi, opt.reader.as_deref());
    let mut d = classify::classify(&raw);
    // Values written "m. 4,30": the unit is said on the sheet.
    let said_metres = raw.words.iter().any(|w| w.text.as_deref().and_then(ocr::scan_value).is_some_and(|v| v.1));
    // The notes for vector PDFs do not apply to a scan.
    d.notes.retain(|n| !n.starts_with("Il PDF") && !n.starts_with("La pagina contiene solo immagini"));
    let mut notes = vec![format!("Scansione {}×{} pixel a {dpi:.0} dpi{}.", g.w, g.h, if dpi_known { "" } else { " (non indicati nel file: presunti)" })];
    if angle != 0.0 {
        notes.push(format!("Foglio raddrizzato di {:.2}°.", -angle));
    }
    if blots > 0 {
        notes.push(format!("Lasciati fuori {blots} timbri, fotografie o macchie."));
    }
    if opt.reader.is_none() {
        notes.push(format!("Lettura delle scritte non attiva (manca il modello {}): i numeri delle quote non si leggono.", ocr::MODEL_FILE));
    } else {
        let read = raw.words.iter().filter(|w| w.text.is_some()).count();
        notes.push(format!("Scritte lette: {read} su {}.", raw.words.len()));
    }
    let mut fo = fit_options(opt);
    if said_metres {
        fo.unit = fo.unit.or(Some(Unit::Metres));
        // A value read wrong, or a number that is not a dimension, gives a
        // scale no building drawing has: left out (between 1:20 and 1:5000).
        let before = d.dimensions.len();
        d.dimensions.retain(|dm| {
            let paper = model::dist(dm.a, dm.b);
            let ratio = dm.value * 1000.0 / paper.max(1e-9);
            (20.0..=5000.0).contains(&ratio)
        });
        let dropped = before - d.dimensions.len();
        if dropped > 0 {
            notes.push(format!("{dropped} numeri letti non sono stati usati come quote: darebbero una scala impossibile."));
        }
        // One value alone could be read wrong: nothing to check it against.
        if d.dimensions.len() == 1 && opt.scale.is_none() {
            d.dimensions.clear();
            notes.push("Una sola quota leggibile: la scala non viene ricavata da quella sola. Indicala per avere il disegno a grandezza reale.".into());
        }
    }
    fit::apply(&mut d, fo);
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
