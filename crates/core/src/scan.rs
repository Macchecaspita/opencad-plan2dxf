// SPDX-License-Identifier: GPL-3.0-only
//! Scans and photocopies: from a picture of a drawing to lines.
//!
//! 1. **Ink**: each pixel is ink or paper, against the paper around it (so a
//!    photocopy greyer on one side, or with a shadow, still reads).
//! 2. **Straightening**: the drawing's lines are almost all horizontal or
//!    vertical; the angle that lines them up best is the skew of the sheet.
//! 3. **Lines**: horizontal and vertical strokes, with their thickness.
//!    A thin stroke is a line drawn with a pen of that width; a thick one is
//!    a filled band (a wall section).
//!
//! What it does not do yet: oblique lines and arcs, photos taken at an
//! angle (perspective), sheets made of several pieces.

use crate::model::P2;
use crate::pdf::{Fill, Raw, Stroke};

/// A grey picture: 0 black … 255 white, row by row from the top.
#[derive(Debug, Clone)]
pub struct Gray {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u8>,
}

/// Ink (1) or paper (0), row by row from the top.
#[derive(Debug, Clone)]
pub struct Ink {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u8>,
}

impl Ink {
    fn at(&self, x: usize, y: usize) -> bool {
        self.px[y * self.w + x] != 0
    }
}

/// Resolution assumed when the file does not say it.
pub const DEFAULT_DPI: f64 = 300.0;

/// Decodes a PNG, JPEG or TIFF to grey, with the resolution written in it.
pub fn decode(bytes: &[u8]) -> Result<(Gray, Option<f64>), String> {
    let img = image::load_from_memory(bytes).map_err(|e| e.to_string())?;
    let g = img.into_luma8();
    let (w, h) = (g.width() as usize, g.height() as usize);
    Ok((Gray { w, h, px: g.into_raw() }, dpi_of(bytes)))
}

/// The resolution written in a PNG (pHYs), JPEG (JFIF) or TIFF header.
pub fn dpi_of(b: &[u8]) -> Option<f64> {
    let be32 = |i: usize| b.get(i..i + 4).map(|s| u32::from_be_bytes([s[0], s[1], s[2], s[3]]));
    let be16 = |i: usize| b.get(i..i + 2).map(|s| u16::from_be_bytes([s[0], s[1]]));
    let ok = |d: f64| (30.0..=4800.0).contains(&d).then_some(d);
    if b.starts_with(b"\x89PNG") {
        let mut i = 8;
        while i + 8 <= b.len() {
            let len = be32(i)? as usize;
            if &b[i + 4..i + 8] == b"pHYs" && len >= 9 {
                let ppu = be32(i + 8)? as f64;
                // Unit 1: pixels per metre.
                return if b.get(i + 16) == Some(&1) { ok(ppu * 0.0254) } else { None };
            }
            if &b[i + 4..i + 8] == b"IDAT" {
                return None;
            }
            i += 12 + len;
        }
        return None;
    }
    if b.starts_with(&[0xFF, 0xD8]) {
        // APP0 "JFIF\0": units at +11 (1 dpi, 2 dpcm), density at +12.
        let i = b.windows(5).take(64).position(|w| w == b"JFIF\0")?;
        let unit = *b.get(i + 7)?;
        let d = be16(i + 8)? as f64;
        return match unit {
            1 => ok(d),
            2 => ok(d * 2.54),
            _ => None,
        };
    }
    if b.starts_with(b"II*\0") || b.starts_with(b"MM\0*") {
        let le = b[0] == b'I';
        let u16_at = |i: usize| b.get(i..i + 2).map(|s| if le { u16::from_le_bytes([s[0], s[1]]) } else { u16::from_be_bytes([s[0], s[1]]) });
        let u32_at = |i: usize| b.get(i..i + 4).map(|s| if le { u32::from_le_bytes([s[0], s[1], s[2], s[3]]) } else { u32::from_be_bytes([s[0], s[1], s[2], s[3]]) });
        let ifd = u32_at(4)? as usize;
        let n = u16_at(ifd)? as usize;
        let (mut res, mut unit) = (None, 2u16);
        for k in 0..n {
            let e = ifd + 2 + 12 * k;
            match u16_at(e)? {
                // XResolution: a RATIONAL at an offset.
                282 => {
                    let off = u32_at(e + 8)? as usize;
                    let (num, den) = (u32_at(off)? as f64, u32_at(off + 4)? as f64);
                    if den > 0.0 {
                        res = Some(num / den);
                    }
                }
                296 => unit = u16_at(e + 8)?,
                _ => {}
            }
        }
        return match unit {
            3 => res.and_then(|r| ok(r * 2.54)),
            _ => res.and_then(ok),
        };
    }
    None
}

/// Ink or paper. A pixel is ink when it is clearly darker than the paper
/// around it: the paper is the brightest grey of its neighbourhood.
pub fn ink(g: &Gray) -> Ink {
    const B: usize = 48;
    let (bw, bh) = (g.w.div_ceil(B), g.h.div_ceil(B));
    // The paper of each block: its 95th percentile of brightness.
    let mut paper = vec![255u8; bw * bh];
    for by in 0..bh {
        for bx in 0..bw {
            let mut hist = [0u32; 256];
            let mut n = 0;
            for y in by * B..((by + 1) * B).min(g.h) {
                for &v in &g.px[y * g.w + bx * B..y * g.w + ((bx + 1) * B).min(g.w)] {
                    hist[v as usize] += 1;
                    n += 1;
                }
            }
            let mut acc = 0;
            for (v, c) in hist.iter().enumerate().rev() {
                acc += c;
                if acc * 20 >= n {
                    paper[by * bw + bx] = v as u8;
                    break;
                }
            }
        }
    }
    // A block all ink (inside a thick wall) takes the paper of its neighbours.
    let smooth: Vec<u8> = (0..bw * bh)
        .map(|i| {
            let (bx, by) = (i % bw, i / bw);
            let mut m = 0u8;
            for dy in -1i64..=1 {
                for dx in -1i64..=1 {
                    let (x, y) = (bx as i64 + dx, by as i64 + dy);
                    if x >= 0 && y >= 0 && (x as usize) < bw && (y as usize) < bh {
                        m = m.max(paper[y as usize * bw + x as usize]);
                    }
                }
            }
            m
        })
        .collect();
    let mut px = vec![0u8; g.w * g.h];
    for y in 0..g.h {
        for x in 0..g.w {
            let p = smooth[(y / B) * bw + x / B] as u32;
            let v = g.px[y * g.w + x] as u32;
            // Darker than 70% of the paper, and not paper-white on a dark page.
            px[y * g.w + x] = (v * 100 < p * 70 && v < 200) as u8;
        }
    }
    Ink { w: g.w, h: g.h, px }
}

/// The skew of the sheet, in degrees (counter-clockwise), within ±15°.
/// The angle at which the ink lines up best in rows.
pub fn skew(ink: &Ink) -> f64 {
    // A sample of the ink: at most about 400 000 points.
    let total = ink.px.iter().filter(|&&v| v != 0).count();
    if total < 100 {
        return 0.0;
    }
    let step = (total / 400_000).max(1);
    let pts: Vec<(f64, f64)> = ink
        .px
        .iter()
        .enumerate()
        .filter(|(_, &v)| v != 0)
        .step_by(step)
        .map(|(i, _)| ((i % ink.w) as f64, (i / ink.w) as f64))
        .collect();
    let diag = ((ink.w * ink.w + ink.h * ink.h) as f64).sqrt();
    let bin = 1.0;
    let n = (2.0 * diag / bin) as usize + 2;
    let score = |deg: f64| -> f64 {
        let (s, c) = deg.to_radians().sin_cos();
        let mut hist = vec![0u32; n];
        for &(x, y) in &pts {
            // The row the point falls in once the sheet is turned by -deg.
            let r = (y * c - x * s + diag) / bin;
            hist[(r as usize).min(n - 1)] += 1;
        }
        hist.iter().map(|&v| (v as f64) * (v as f64)).sum()
    };
    let best = |from: f64, to: f64, step: f64| -> f64 {
        let mut a = from;
        let (mut best, mut best_s) = (from, f64::MIN);
        while a <= to + 1e-9 {
            let s = score(a);
            if s > best_s {
                best_s = s;
                best = a;
            }
            a += step;
        }
        best
    };
    let coarse = best(-15.0, 15.0, 0.5);
    let fine = best(coarse - 0.5, coarse + 0.5, 0.05);
    best(fine - 0.05, fine + 0.05, 0.01)
}

/// The ink turned by `deg` (clockwise, to undo a skew of `deg`), on a sheet
/// large enough to hold it.
pub fn rotate(ink: &Ink, deg: f64) -> Ink {
    if deg.abs() < 0.005 {
        return ink.clone();
    }
    let (s, c) = deg.to_radians().sin_cos();
    let (w, h) = (ink.w as f64, ink.h as f64);
    let nw = (w * c.abs() + h * s.abs()).ceil() as usize;
    let nh = (w * s.abs() + h * c.abs()).ceil() as usize;
    let (cx, cy) = (w / 2.0, h / 2.0);
    let (ncx, ncy) = (nw as f64 / 2.0, nh as f64 / 2.0);
    let mut px = vec![0u8; nw * nh];
    for y in 0..nh {
        let dy = y as f64 + 0.5 - ncy;
        for x in 0..nw {
            let dx = x as f64 + 0.5 - ncx;
            // Where this pixel was before turning (rows grow downwards).
            let sx = cx + dx * c - dy * s;
            let sy = cy + dx * s + dy * c;
            if sx >= 0.0 && sy >= 0.0 && sx < w && sy < h {
                px[y * nw + x] = ink.px[sy as usize * ink.w + sx as usize];
            }
        }
    }
    Ink { w: nw, h: nh, px }
}

/// A straight stroke found in the picture, in pixels.
#[derive(Debug, Clone, PartialEq)]
pub struct Band {
    pub horizontal: bool,
    /// Along the stroke: from, to.
    pub from: usize,
    pub to: usize,
    /// Across: first and last row (or column) of ink.
    pub lo: usize,
    pub hi: usize,
}

impl Band {
    pub fn length(&self) -> usize {
        self.to - self.from
    }
    pub fn thickness(&self) -> usize {
        self.hi - self.lo + 1
    }
}

/// The horizontal (or vertical) strokes at least `min_len` pixels long.
pub fn bands(ink: &Ink, horizontal: bool, min_len: usize) -> Vec<Band> {
    let (n_rows, n_cols) = if horizontal { (ink.h, ink.w) } else { (ink.w, ink.h) };
    let at = |row: usize, col: usize| if horizontal { ink.at(col, row) } else { ink.at(row, col) };
    struct Open {
        band: Band,
        last: (usize, usize),
        row: usize,
    }
    let mut open: Vec<Open> = Vec::new();
    let mut done: Vec<Band> = Vec::new();
    for row in 0..n_rows {
        // The long runs of ink in this row.
        let mut runs = Vec::new();
        let mut col = 0;
        while col < n_cols {
            if at(row, col) {
                let start = col;
                while col < n_cols && at(row, col) {
                    col += 1;
                }
                if col - start >= min_len {
                    runs.push((start, col));
                }
            } else {
                col += 1;
            }
        }
        // Each run continues the open band it overlaps most, if they cover
        // about the same stretch: a line ending on a wall is not the wall.
        let mut next: Vec<Open> = Vec::new();
        for (a, b) in runs {
            let best = open
                .iter()
                .enumerate()
                .filter(|(_, o)| o.row + 1 == row)
                .map(|(i, o)| (i, b.min(o.last.1) as i64 - a.max(o.last.0) as i64))
                .filter(|&(i, ov)| ov * 2 >= (b - a).max(open[i].last.1 - open[i].last.0) as i64)
                .max_by_key(|x| x.1)
                .map(|x| x.0);
            match best {
                Some(i) => {
                    let mut o = open.swap_remove(i);
                    o.band.from = o.band.from.min(a);
                    o.band.to = o.band.to.max(b);
                    o.band.hi = row;
                    o.last = (a, b);
                    o.row = row;
                    next.push(o);
                }
                None => next.push(Open { band: Band { horizontal, from: a, to: b, lo: row, hi: row }, last: (a, b), row }),
            }
        }
        done.extend(open.drain(..).map(|o| o.band));
        open = next;
    }
    done.extend(open.into_iter().map(|o| o.band));
    // A stroke is longer than thick: what is left is the cross-section of a
    // stroke going the other way.
    let kept: Vec<Band> = done.into_iter().filter(|b| b.length() >= 2 * b.thickness()).collect();
    without_steps(kept)
}

/// A line straightened from a scan has steps along its edges: thin pieces
/// of a row just above or below it. Those that lie along a larger band,
/// touching it, belong to it and are dropped.
fn without_steps(mut bands: Vec<Band>) -> Vec<Band> {
    const STEP: usize = 2;
    bands.sort_by_key(|b| b.lo);
    let n = bands.len();
    let mut drop = vec![false; n];
    for i in 0..n {
        let b = &bands[i];
        if b.thickness() > STEP + 1 {
            continue;
        }
        // Bands starting at most a few rows before: sorted by `lo`, so look
        // back while they could still reach it, and forward a few rows.
        let near = |j: usize| -> bool {
            let o = &bands[j];
            j != i
                && !drop[j]
                && (o.thickness() > b.thickness() || o.length() > b.length())
                && o.length() >= b.length()
                && b.lo <= o.hi + STEP
                && o.lo <= b.hi + STEP
                && b.from + STEP >= o.from
                && b.to <= o.to + STEP
        };
        let mut found = false;
        let mut j = i;
        while j > 0 && !found {
            j -= 1;
            // A band ending far above cannot touch (bands are rarely thicker
            // than a wall: stop after 2000 candidates).
            if i - j > 2000 {
                break;
            }
            found = near(j);
        }
        let mut j = i + 1;
        while !found && j < n && bands[j].lo <= b.hi + STEP {
            found = near(j);
            j += 1;
        }
        drop[i] = found;
    }
    bands.into_iter().zip(drop).filter(|(_, d)| !d).map(|(b, _)| b).collect()
}

/// A band thicker than this (mm on the paper) is a filled area, not a pen.
const FILLED: f64 = 0.9;

/// From a picture to the paths of a page, in mm on the paper.
/// `dpi`: pixels per inch. Returns the content and the skew undone (°).
pub fn vectorize(g: &Gray, dpi: f64) -> (Raw, f64) {
    let ink0 = ink(g);
    // Less than 0.1° moves a line by under 2 px across a sheet: left as it is.
    let angle = Some(skew(&ink0)).filter(|a| a.abs() >= 0.1).unwrap_or(0.0);
    let ink = rotate(&ink0, angle);
    let mm = 25.4 / dpi;
    // Strokes at least 2 mm long on the paper.
    let min_len = ((2.0 / mm) as usize).max(8);
    let h = ink.h as f64;
    let to_mm = |x: f64, y: f64| -> P2 { [x * mm, (h - y) * mm] };
    let mut raw = Raw { size: [ink.w as f64 * mm, h * mm], ..Raw::default() };
    for horizontal in [true, false] {
        for b in bands(&ink, horizontal, min_len) {
            let t = b.thickness() as f64;
            let mid = (b.lo + b.hi) as f64 / 2.0 + 0.5;
            let (from, to) = (b.from as f64, b.to as f64);
            let (lo, hi) = (b.lo as f64, b.hi as f64 + 1.0);
            if t * mm > FILLED {
                let ring = if horizontal {
                    vec![to_mm(from, lo), to_mm(to, lo), to_mm(to, hi), to_mm(from, hi)]
                } else {
                    vec![to_mm(lo, from), to_mm(hi, from), to_mm(hi, to), to_mm(lo, to)]
                };
                raw.fills.push(Fill { rings: vec![ring], color: crate::pdf::BLACK, pattern: false, order: 0 });
            } else {
                let pts = if horizontal { vec![to_mm(from, mid), to_mm(to, mid)] } else { vec![to_mm(mid, from), to_mm(mid, to)] };
                raw.strokes.push(Stroke { pts, closed: false, width: t * mm, color: crate::pdf::BLACK, order: 0 });
            }
        }
    }
    (raw, angle)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A white sheet with black rectangles (x, y, w, h).
    fn sheet(w: usize, h: usize, rects: &[(usize, usize, usize, usize)]) -> Gray {
        let mut px = vec![235u8; w * h];
        for &(x, y, rw, rh) in rects {
            for yy in y..y + rh {
                for xx in x..x + rw {
                    px[yy * w + xx] = 20;
                }
            }
        }
        Gray { w, h, px }
    }

    #[test]
    fn reads_the_resolution_of_a_png() {
        let mut png = Vec::new();
        png.extend_from_slice(b"\x89PNG\r\n\x1a\n");
        png.extend_from_slice(&9u32.to_be_bytes());
        png.extend_from_slice(b"pHYs");
        png.extend_from_slice(&11811u32.to_be_bytes());
        png.extend_from_slice(&11811u32.to_be_bytes());
        png.push(1);
        png.extend_from_slice(&[0, 0, 0, 0]);
        assert!((dpi_of(&png).unwrap() - 300.0).abs() < 0.1);
    }

    #[test]
    fn ink_follows_the_paper_around_it() {
        // Left half grey paper (a photocopy shadow), lines on both halves.
        let mut g = sheet(200, 100, &[(10, 50, 180, 2)]);
        for y in 0..100 {
            for x in 0..100 {
                if g.px[y * 200 + x] > 100 {
                    g.px[y * 200 + x] = 150;
                }
            }
        }
        let k = ink(&g);
        assert!(k.at(20, 50) && k.at(150, 50));
        assert!(!k.at(20, 20) && !k.at(150, 20));
    }

    #[test]
    fn finds_the_skew_and_straightens() {
        // Horizontal lines turned by 2°.
        let (w, h) = (600, 400);
        let mut px = vec![0u8; w * h];
        let a = 2f64.to_radians();
        for row in [100.0, 180.0, 260.0] {
            for x in 50..550 {
                let y = row + (x as f64 - 300.0) * a.tan();
                for t in 0..3 {
                    px[(y as usize + t) * w + x] = 1;
                }
            }
        }
        let k = Ink { w, h, px };
        let s = skew(&k);
        // Rows grow downwards: a line going down to the right is turned clockwise.
        assert!((s - (-2.0)).abs() < 0.1 || (s - 2.0).abs() < 0.1, "{s}");
        let straight = rotate(&k, s);
        let b = bands(&straight, true, 100);
        assert_eq!(b.len(), 3, "{b:?}");
        assert!(b.iter().all(|b| b.thickness() <= 6), "{b:?}");
    }

    #[test]
    fn thin_lines_and_thick_walls() {
        // 300 dpi: a 0.25 mm line (3 px) and a 3 mm wall (35 px), 100 mm long.
        let g = sheet(1400, 600, &[(100, 100, 1181, 3), (100, 300, 1181, 35), (100, 100, 3, 235)]);
        let (raw, angle) = vectorize(&g, 300.0);
        assert!(angle.abs() < 0.05, "{angle}");
        assert_eq!(raw.fills.len(), 1, "{:?}", raw.fills);
        assert_eq!(raw.strokes.len(), 2, "{:?}", raw.strokes);
        let line = raw.strokes.iter().find(|s| s.pts[0][1] == s.pts[1][1]).unwrap();
        assert!((line.width - 0.254).abs() < 0.01);
        assert!(((line.pts[1][0] - line.pts[0][0]) - 100.0).abs() < 0.2);
    }
}
