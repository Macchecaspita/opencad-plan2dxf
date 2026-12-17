// SPDX-License-Identifier: GPL-3.0-only
//! Reading the words of a scan (OCR) with ocrs.
//!
//! The words are already found by [`crate::scan`] (letters side by side):
//! here only the recognition model reads each box. The model is not part of
//! the engine: it is loaded at run time from a file
//! (`text-recognition.onnx`, Ocrs models by Robert Knight, trained on the
//! HierText dataset by Google Research, licensed CC BY-SA 4.0).

use ocrs::{ImageSource, OcrEngine, OcrEngineParams};
use rten_imageproc::{PointF, RotatedRect, Vec2};

use crate::scan::Gray;

/// Name of the model file the reader needs.
pub const MODEL_FILE: &str = "text-recognition.onnx";

/// A loaded reader.
pub struct Reader {
    engine: OcrEngine,
}

/// A box to read, in pixels (rows downwards), and whether it is written
/// upright.
#[derive(Debug, Clone, Copy)]
pub struct Boxed {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
    pub upright: bool,
}

/// What was read in a box. For upright writing, `upward` tells which way it
/// reads: from the bottom up (turned anticlockwise) or from the top down.
#[derive(Debug, Clone, PartialEq)]
pub struct Read {
    pub text: String,
    pub upward: bool,
}

impl std::fmt::Debug for Reader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Reader")
    }
}

impl Reader {
    /// Loads the recognition model (the bytes of `text-recognition.onnx`).
    pub fn new(model: Vec<u8>) -> Result<Reader, String> {
        let recognition_model = rten::Model::load(model).map_err(|e| e.to_string())?;
        let engine = OcrEngine::new(OcrEngineParams { recognition_model: Some(recognition_model), ..Default::default() }).map_err(|e| e.to_string())?;
        Ok(Reader { engine })
    }

    /// Reads each box of the picture.
    pub fn read(&self, g: &Gray, boxes: &[Boxed]) -> Vec<Option<Read>> {
        if boxes.is_empty() {
            return Vec::new();
        }
        let Ok(src) = ImageSource::from_bytes(&g.px, (g.w as u32, g.h as u32)) else { return vec![None; boxes.len()] };
        let Ok(input) = self.engine.prepare_input(src) else { return vec![None; boxes.len()] };
        // A little paper round the letters.
        let rect = |b: &Boxed, up: Vec2| {
            let pad = 0.25 * if b.upright { b.x1 - b.x0 } else { b.y1 - b.y0 };
            let (w, h) = (b.x1 - b.x0 + 2.0 * pad, b.y1 - b.y0 + 2.0 * pad);
            let centre = PointF::from_yx((b.y0 + b.y1) / 2.0, (b.x0 + b.x1) / 2.0);
            // The rect's width runs along the writing, its height across.
            if b.upright { RotatedRect::new(centre, up, h, w) } else { RotatedRect::new(centre, up, w, h) }
        };
        let run = |up: Vec2, which: &[usize]| -> Vec<Option<String>> {
            let lines: Vec<Vec<RotatedRect>> = which.iter().map(|&i| vec![rect(&boxes[i], up)]).collect();
            match self.engine.recognize_text(&input, &lines) {
                Ok(v) => v.into_iter().map(|l| l.map(|l| l.to_string().trim().to_string()).filter(|t| !t.is_empty())).collect(),
                Err(_) => vec![None; which.len()],
            }
        };
        let flat: Vec<usize> = (0..boxes.len()).filter(|&i| !boxes[i].upright).collect();
        let mut out = vec![None; boxes.len()];
        // Upwards in the picture is rows going up: y −1.
        for (i, t) in flat.iter().zip(run(Vec2::from_yx(-1.0, 0.0), &flat)) {
            out[*i] = t.map(|text| Read { text, upward: false });
        }
        // Upright writing: the box is cut out and turned a quarter both ways;
        // the way that reads better is kept.
        for (i, b) in boxes.iter().enumerate().filter(|(_, b)| b.upright) {
            let pad = 0.25 * (b.x1 - b.x0);
            let (x0, y0) = ((b.x0 - pad).max(0.0) as usize, (b.y0 - pad).max(0.0) as usize);
            let (x1, y1) = (((b.x1 + pad) as usize).min(g.w), ((b.y1 + pad) as usize).min(g.h));
            if x1 <= x0 || y1 <= y0 {
                continue;
            }
            let (cw, ch) = (x1 - x0, y1 - y0);
            // Turned so that writing going up (anticlockwise) reads along the rows.
            let turn = |upward: bool| -> Vec<u8> {
                let mut px = vec![255u8; cw * ch];
                for ny in 0..cw {
                    for nx in 0..ch {
                        let (x, y) = if upward { (cw - 1 - ny, nx) } else { (ny, ch - 1 - nx) };
                        px[ny * ch + nx] = g.px[(y0 + y) * g.w + x0 + x];
                    }
                }
                px
            };
            let mut best: Option<(i32, Read)> = None;
            for upward in [true, false] {
                let px = turn(upward);
                let Ok(src) = ImageSource::from_bytes(&px, (ch as u32, cw as u32)) else { continue };
                let Ok(inp) = self.engine.prepare_input(src) else { continue };
                let r = RotatedRect::new(PointF::from_yx(cw as f32 / 2.0, ch as f32 / 2.0), Vec2::from_yx(-1.0, 0.0), ch as f32, cw as f32);
                let Ok(v) = self.engine.recognize_text(&inp, &[vec![r]]) else { continue };
                let Some(text) = v.into_iter().next().flatten().map(|l| l.to_string().trim().to_string()).filter(|t| !t.is_empty()) else { continue };
                let score = (scan_value(&text).is_some() as i32) * 100 + text.chars().filter(|c| c.is_alphanumeric()).count() as i32;
                if best.as_ref().is_none_or(|b| score > b.0) {
                    best = Some((score, Read { text, upward }));
                }
            }
            out[i] = best.map(|b| b.1);
        }
        out
    }
}

/// The value of a dimension as written by hand on a drawing: "m.4,30",
/// "m 10.70", "4.30", "40". Returns the number and whether it is said to be
/// in metres (the "m" before it).
pub fn scan_value(text: &str) -> Option<(f64, bool)> {
    // Bits of the line or of a tick read as signs at the ends are dropped.
    let t: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    let t = t.trim_matches(|c: char| !c.is_alphanumeric());
    let (metres, rest) = match t.strip_prefix('m').or_else(|| t.strip_prefix('M')) {
        Some(r) => (true, r.trim_start_matches(['.', ','])),
        None => (false, t),
    };
    // Letters the reader takes for figures.
    let fixed: String = rest
        .chars()
        .map(|c| match c {
            'o' | 'O' => '0',
            'l' | 'I' | 'i' | '|' => '1',
            ',' => '.',
            c => c,
        })
        .collect();
    let ok = !fixed.is_empty()
        && fixed.chars().next()?.is_ascii_digit()
        && fixed.chars().last()?.is_ascii_digit()
        && fixed.chars().all(|c| c.is_ascii_digit() || c == '.')
        && fixed.matches('.').count() <= 1;
    if !ok {
        return None;
    }
    fixed.parse().ok().map(|v| (v, metres))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_written_by_hand() {
        assert_eq!(scan_value("m.4,30"), Some((4.3, true)));
        assert_eq!(scan_value("m 10.70"), Some((10.7, true)));
        assert_eq!(scan_value("40"), Some((40.0, false)));
        assert_eq!(scan_value("1O"), Some((10.0, false)));
        assert_eq!(scan_value("camera"), None);
        assert_eq!(scan_value("m."), None);
        assert_eq!(scan_value("-m.4,30"), Some((4.3, true)));
    }
}
