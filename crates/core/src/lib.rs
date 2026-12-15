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
pub mod pdf;

pub use model::{Conflict, Dimension, Drawing, Layer, Line, Report, Text, Unit, P2};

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
}

impl Default for Options {
    fn default() -> Self {
        Options { page: 1, scale: None, unit: None, adjust: true }
    }
}

#[derive(Debug)]
pub enum Error {
    Pdf(pdf::PdfError),
    /// Images are not read yet.
    ImageNotYet(Format),
    UnknownFormat,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Pdf(e) => e.fmt(f),
            Error::ImageNotYet(_) => write!(f, "la lettura delle immagini (JPG, PNG, TIFF) arriverà in una prossima versione: per ora si leggono i PDF vettoriali"),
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
            let raw = pdf::read_page(bytes, opt.page.max(1))?;
            let mut d = classify::classify(&raw);
            fit::apply(&mut d, fit::FitOptions { scale: opt.scale.filter(|s| *s > 0.0), unit: opt.unit, adjust: opt.adjust });
            Ok(d)
        }
        f @ (Format::Png | Format::Jpeg | Format::Tiff) => Err(Error::ImageNotYet(f)),
        Format::Unknown => Err(Error::UnknownFormat),
    }
}

/// Reads the file and returns the DXF text.
pub fn to_dxf(bytes: &[u8], opt: &Options) -> Result<(String, Drawing), Error> {
    let d = convert(bytes, opt)?;
    Ok((dxf::write(&d), d))
}
