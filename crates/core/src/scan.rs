// SPDX-License-Identifier: GPL-3.0-only
//! Scans and photocopies: from a picture of a drawing to lines.
//!
//! 1. **Ink**: each pixel is ink or paper, against the paper around it (so a
//!    photocopy greyer on one side, or with a shadow, still reads).
//! 2. **Straightening**: the drawing's lines are almost all horizontal or
//!    vertical; the angle that lines them up best is the skew of the sheet.
//! 3. **Pieces**: the ink is cut into pieces that hold together. Stamps and
//!    photographs are left out; letters side by side make words, kept apart
//!    from the drawing (to be read later).
//! 4. **Lines**: thick parts become fills (wall sections); the rest is
//!    thinned to its middle line and followed, so lines come out straight
//!    at any angle, with the width of their pen.
//!
//! What it does not do yet: read the words, arcs as arcs (they come out as
//! short straight pieces), photos taken at an angle (perspective), sheets
//! made of several pieces.

use crate::model::P2;
use crate::pdf::{Fill, Raw, Stroke, Word};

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
    // A stroke is longer than thick: what is left is the cross-section of a
    // stroke going the other way.
    let kept: Vec<Band> = runs_joined(ink, horizontal, min_len).into_iter().filter(|b| b.length() >= 2 * b.thickness()).collect();
    without_steps(kept)
}

/// The runs of ink at least `min_len` long, joined row after row into bands.
fn runs_joined(ink: &Ink, horizontal: bool, min_len: usize) -> Vec<Band> {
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
    done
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
/// A letter is this big at least and at most (mm on the paper).
const GLYPH_MIN: f64 = 0.6;
const GLYPH_MAX: f64 = 10.0;
/// Letters of a word are closer than this, in letter heights.
const GLYPH_GAP: f64 = 0.9;
/// Ink smaller than this (mm) is dust.
const DUST: f64 = 0.3;
/// Pieces of one line broken by a faint copy are joined across this (mm).
const JOIN_GAP: f64 = 0.6;

/// What a scan gives: the lines and fills of the sheet, and what was set
/// apart.
#[derive(Debug, Clone, Default)]
pub struct Scan {
    pub raw: Raw,
    /// Skew undone (°).
    pub angle: f64,
    /// Stamps, photographs and blots left out.
    pub blots: usize,
    /// The sheet straightened, to lay under the drawing.
    pub backdrop: Option<crate::Backdrop>,
}

/// The ink straightened as a PNG in grey (ink black on white), at most
/// `MAX` pixels on its longer side, and the rectangle it covers on the paper.
fn backdrop(ink: &Ink, mm: f64) -> Option<crate::Backdrop> {
    const MAX: usize = 2400;
    let step = ink.w.max(ink.h).div_ceil(MAX).max(1);
    let (w, h) = (ink.w.div_ceil(step), ink.h.div_ceil(step));
    let mut px = vec![255u8; w * h];
    for y in 0..h {
        for x in 0..w {
            // Ink anywhere in the cell: the cell is ink.
            let mut any = false;
            'cell: for yy in y * step..((y + 1) * step).min(ink.h) {
                for xx in x * step..((x + 1) * step).min(ink.w) {
                    if ink.at(xx, yy) {
                        any = true;
                        break 'cell;
                    }
                }
            }
            if any {
                px[y * w + x] = 0;
            }
        }
    }
    let mut png = Vec::new();
    image::ImageEncoder::write_image(image::codecs::png::PngEncoder::new(&mut png), &px, w as u32, h as u32, image::ExtendedColorType::L8).ok()?;
    Some(crate::Backdrop { png, rect: [0.0, 0.0, ink.w as f64 * mm, ink.h as f64 * mm] })
}

/// A piece of ink all in one: its box, its pixels and how many of them
/// touch the paper.
#[derive(Debug, Clone)]
struct Blob {
    x0: usize,
    y0: usize,
    x1: usize,
    y1: usize,
    n: usize,
    edge: usize,
}

impl Blob {
    fn w(&self) -> usize {
        self.x1 - self.x0 + 1
    }
    fn h(&self) -> usize {
        self.y1 - self.y0 + 1
    }
    fn size(&self) -> usize {
        self.w().max(self.h())
    }
}

/// The pieces of ink (touching across corners too). Labels: 0 paper,
/// otherwise the index of the piece plus one.
fn blobs(ink: &Ink) -> (Vec<u32>, Vec<Blob>) {
    let (w, h) = (ink.w, ink.h);
    let mut label = vec![0u32; w * h];
    let mut out = Vec::new();
    let mut stack = Vec::new();
    for start in 0..w * h {
        if ink.px[start] == 0 || label[start] != 0 {
            continue;
        }
        let id = out.len() as u32 + 1;
        let mut b = Blob { x0: usize::MAX, y0: usize::MAX, x1: 0, y1: 0, n: 0, edge: 0 };
        label[start] = id;
        stack.push(start);
        while let Some(i) = stack.pop() {
            let (x, y) = (i % w, i / w);
            b.x0 = b.x0.min(x);
            b.x1 = b.x1.max(x);
            b.y0 = b.y0.min(y);
            b.y1 = b.y1.max(y);
            b.n += 1;
            let mut paper = false;
            for (dx, dy) in [(-1i64, -1i64), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)] {
                let (nx, ny) = (x as i64 + dx, y as i64 + dy);
                if nx < 0 || ny < 0 || nx >= w as i64 || ny >= h as i64 {
                    paper = true;
                    continue;
                }
                let j = ny as usize * w + nx as usize;
                if ink.px[j] == 0 {
                    paper |= dx == 0 || dy == 0;
                } else if label[j] == 0 {
                    label[j] = id;
                    stack.push(j);
                }
            }
            b.edge += paper as usize;
        }
        out.push(b);
    }
    (label, out)
}

/// The holes of a piece of ink: the bits of paper inside it, closed all
/// round. A stamp or a photograph has many; a letter, a room or a wall few.
fn holes(label: &[u32], w: usize, b: &Blob, id: u32) -> usize {
    let (bw, bh) = (b.w() + 2, b.h() + 2);
    // Paper of the box (one pixel wider all round): not this piece.
    let paper = |x: usize, y: usize| -> bool {
        if x == 0 || y == 0 || x == bw - 1 || y == bh - 1 {
            return true;
        }
        label[(b.y0 + y - 1) * w + b.x0 + x - 1] != id
    };
    let mut seen = vec![false; bw * bh];
    let mut count = 0;
    let mut stack = Vec::new();
    for start in 0..bw * bh {
        if seen[start] || !paper(start % bw, start / bw) {
            continue;
        }
        seen[start] = true;
        stack.push(start);
        let mut n = 0;
        while let Some(i) = stack.pop() {
            n += 1;
            let (x, y) = (i % bw, i / bw);
            for (dx, dy) in [(-1i64, 0i64), (1, 0), (0, -1), (0, 1)] {
                let (nx, ny) = (x as i64 + dx, y as i64 + dy);
                if nx < 0 || ny < 0 || nx >= bw as i64 || ny >= bh as i64 {
                    continue;
                }
                let j = ny as usize * bw + nx as usize;
                if !seen[j] && paper(nx as usize, ny as usize) {
                    seen[j] = true;
                    stack.push(j);
                }
            }
        }
        // The first is the paper outside; specks of one or two pixels are grain.
        if start != 0 && n > 2 {
            count += 1;
        }
    }
    count
}

struct Sets(Vec<usize>);

impl Sets {
    fn find(&mut self, mut i: usize) -> usize {
        while self.0[i] != i {
            self.0[i] = self.0[self.0[i]];
            i = self.0[i];
        }
        i
    }
    fn join(&mut self, a: usize, b: usize) {
        let (a, b) = (self.find(a), self.find(b));
        if a != b {
            self.0[a] = b;
        }
    }
}

/// The words: letters of about the same height side by side (or one above
/// the other, for writing turned upright), close together. A letter alone
/// is not a word: a small square on its own stays a drawing.
/// Returns for each piece the word it is in, and for each word whether it
/// is written upright.
fn words(blobs: &[Blob], skip: &[bool], mm: f64) -> (Vec<Option<usize>>, Vec<bool>) {
    let (lo, hi) = ((GLYPH_MIN / mm) as usize, (GLYPH_MAX / mm) as usize);
    let cand: Vec<usize> = (0..blobs.len()).filter(|&i| !skip[i] && (lo..=hi).contains(&blobs[i].size())).collect();
    let mut sets = Sets((0..blobs.len()).collect());
    let mut upright_links = vec![0i32; blobs.len()];
    for upright in [false, true] {
        // (along, across): x and y for writing along the rows.
        let span = |b: &Blob| if upright { ((b.y0, b.y1), (b.x0, b.x1)) } else { ((b.x0, b.x1), (b.y0, b.y1)) };
        let mut order = cand.clone();
        order.sort_by_key(|&i| span(&blobs[i]).0 .0);
        for (k, &a) in order.iter().enumerate() {
            let ((a0, a1), (c0, c1)) = span(&blobs[a]);
            let ha = c1 - c0 + 1;
            for &b in &order[k + 1..] {
                let ((b0, _), (d0, d1)) = span(&blobs[b]);
                if b0 > a1 + (GLYPH_GAP * hi as f64) as usize {
                    break;
                }
                let hb = d1 - d0 + 1;
                let (small, big) = (ha.min(hb) as f64, ha.max(hb) as f64);
                // Letters stand at least this tall; dashes side by side
                // (a hatch, a dotted line) are no word.
                if big > 2.5 * small || small * mm < GLYPH_TALL {
                    continue;
                }
                let gap = b0.saturating_sub(a1 + 1) as f64;
                let overlap = (c1.min(d1) as f64 - c0.max(d0) as f64 + 1.0).max(0.0);
                if gap <= GLYPH_GAP * big && overlap >= 0.5 * small {
                    let _ = a0;
                    sets.join(a, b);
                    let v = if upright { 1 } else { -1 };
                    upright_links[a] += v;
                    upright_links[b] += v;
                }
            }
        }
    }
    let mut members: std::collections::BTreeMap<usize, Vec<usize>> = std::collections::BTreeMap::new();
    for &i in &cand {
        let r = sets.find(i);
        members.entry(r).or_default().push(i);
    }
    let mut word = vec![None; blobs.len()];
    let mut upright = Vec::new();
    let mut boxes: Vec<(usize, usize, usize, usize, usize)> = Vec::new();
    for (_, m) in members {
        if m.len() < 2 {
            continue;
        }
        let id = upright.len();
        upright.push(m.iter().map(|&i| upright_links[i]).sum::<i32>() > 0);
        let (mut x0, mut y0, mut x1, mut y1, mut th) = (usize::MAX, usize::MAX, 0, 0, 0);
        for &i in &m {
            let b = &blobs[i];
            word[i] = Some(id);
            x0 = x0.min(b.x0);
            y0 = y0.min(b.y0);
            x1 = x1.max(b.x1);
            y1 = y1.max(b.y1);
            th = th.max(if upright[id] { b.w() } else { b.h() });
        }
        boxes.push((x0, y0, x1, y1, th));
    }
    // Dots and accents inside a word, or just by it, are of the word.
    for (i, b) in blobs.iter().enumerate() {
        if skip[i] || word[i].is_some() || b.size() > lo.max(1) * 3 {
            continue;
        }
        for (id, &(x0, y0, x1, y1, th)) in boxes.iter().enumerate() {
            let m = th / 2;
            if b.x0 + m >= x0 && b.x1 <= x1 + m && b.y0 + m >= y0 && b.y1 <= y1 + m && b.size() * 2 <= th.max(2) {
                word[i] = Some(id);
                break;
            }
        }
    }
    (word, upright)
}

/// A straight piece found in the scan, in pixels (rows downwards).
#[derive(Debug, Clone, Copy)]
struct Piece {
    a: [f64; 2],
    b: [f64; 2],
    /// Width in pixels.
    w: f64,
}

impl Piece {
    fn len(&self) -> f64 {
        ((self.b[0] - self.a[0]).powi(2) + (self.b[1] - self.a[1]).powi(2)).sqrt()
    }
}

/// Joins pieces of the same line: on the same line within `tol`, and with a
/// gap of at most `gap` between them (or overlapping).
fn join_pieces(pieces: Vec<Piece>, tol: f64, gap: f64) -> Vec<Piece> {
    let (mut flat, mut upright, mut other) = (Vec::new(), Vec::new(), Vec::new());
    for p in pieces {
        if p.a[1] == p.b[1] {
            flat.push(p);
        } else if p.a[0] == p.b[0] {
            upright.push(p);
        } else {
            other.push(p);
        }
    }
    // Along the rows (or the columns): sorted across, then along.
    let along_axis = |v: Vec<Piece>, ax: usize| -> Vec<Piece> {
        let cr = 1 - ax;
        let mut v = v;
        v.sort_by(|p, q| p.a[cr].total_cmp(&q.a[cr]));
        let mut out = Vec::new();
        let mut i = 0;
        while i < v.len() {
            // A run of pieces at about the same height.
            let mut j = i + 1;
            while j < v.len() && v[j].a[cr] - v[j - 1].a[cr] <= tol {
                j += 1;
            }
            let mut run: Vec<Piece> = v[i..j].to_vec();
            for p in &mut run {
                if p.a[ax] > p.b[ax] {
                    std::mem::swap(&mut p.a, &mut p.b);
                }
            }
            run.sort_by(|p, q| p.a[ax].total_cmp(&q.a[ax]));
            let mut cur = run[0];
            let mut sum = (cur.a[cr] * cur.len(), cur.w * cur.len(), cur.len());
            let flush = |cur: &mut Piece, sum: (f64, f64, f64), out: &mut Vec<Piece>| {
                if sum.2 > 0.0 {
                    cur.a[cr] = sum.0 / sum.2;
                    cur.b[cr] = cur.a[cr];
                    cur.w = sum.1 / sum.2;
                }
                out.push(*cur);
            };
            for p in &run[1..] {
                let thin_vs_thick = p.w > 2.5 * cur.w.max(1.0) || cur.w > 2.5 * p.w.max(1.0);
                if p.a[ax] <= cur.b[ax] + gap && !thin_vs_thick {
                    cur.b[ax] = cur.b[ax].max(p.b[ax]);
                    let l = p.len();
                    sum = (sum.0 + p.a[cr] * l, sum.1 + p.w * l, sum.2 + l);
                } else {
                    flush(&mut cur, sum, &mut out);
                    cur = *p;
                    sum = (cur.a[cr] * cur.len(), cur.w * cur.len(), cur.len());
                }
            }
            flush(&mut cur, sum, &mut out);
            i = j;
        }
        out
    };
    let mut out = along_axis(flat, 0);
    out.extend(along_axis(upright, 1));
    // Oblique pieces: few, compared two by two.
    let mut other = other;
    loop {
        other.sort_by(|p, q| q.len().total_cmp(&p.len()));
        let mut used = vec![false; other.len()];
        let mut next = Vec::new();
        let mut merged = false;
        for i in 0..other.len() {
            if used[i] {
                continue;
            }
            used[i] = true;
            let mut s = other[i];
            for j in i + 1..other.len() {
                if used[j] {
                    continue;
                }
                let t = other[j];
                let l = s.len();
                let u = [(s.b[0] - s.a[0]) / l, (s.b[1] - s.a[1]) / l];
                let rel = |p: [f64; 2]| [p[0] - s.a[0], p[1] - s.a[1]];
                let off = |p: [f64; 2]| (u[0] * rel(p)[1] - u[1] * rel(p)[0]).abs();
                let at = |p: [f64; 2]| u[0] * rel(p)[0] + u[1] * rel(p)[1];
                if off(t.a).max(off(t.b)) > tol || t.w > 2.5 * s.w.max(1.0) || s.w > 2.5 * t.w.max(1.0) {
                    continue;
                }
                let (lo, hi) = (at(t.a).min(at(t.b)), at(t.a).max(at(t.b)));
                if lo > l + gap || hi < -gap {
                    continue;
                }
                let (from, to) = (lo.min(0.0), hi.max(l));
                let a0 = s.a;
                s.w = (s.w * l + t.w * t.len()) / (l + t.len());
                s.a = [a0[0] + u[0] * from, a0[1] + u[1] * from];
                s.b = [a0[0] + u[0] * to, a0[1] + u[1] * to];
                used[j] = true;
                merged = true;
            }
            next.push(s);
        }
        other = next;
        if !merged {
            break;
        }
    }
    out.extend(other);
    out
}

/// A thick part smaller than this (mm² on the paper) is a knot of ink, not a
/// filled section: it is followed as lines.
const KNOT: f64 = 4.0;

/// Letters of a word are at least this tall (mm on the paper).
const GLYPH_TALL: f64 = 0.7;

/// From a picture to the paths of a page, in mm on the paper.
/// `dpi`: pixels per inch.
///
/// 1. The ink is straightened and cut into pieces that hold together.
/// 2. Stamps and photographs (dense, grainy pieces) are left out; letters
///    side by side make words, kept apart from the drawing.
/// 3. Thick parts (filled wall sections) become fills.
/// 4. The rest is thinned to its middle line and followed: straight
///    pieces at any angle, with the width of the pen.
pub fn vectorize(g: &Gray, dpi: f64, reader: Option<&crate::ocr::Reader>) -> Scan {
    let ink0 = ink(g);
    // Less than 0.1° moves a line by under 2 px across a sheet: left as it is.
    let angle = Some(skew(&ink0)).filter(|a| a.abs() >= 0.1).unwrap_or(0.0);
    let ink = rotate(&ink0, angle);
    drop(ink0);
    let mm = 25.4 / dpi;
    let (w, h) = (ink.w, ink.h);
    let to_mm = |p: [f64; 2]| -> P2 { [p[0] * mm, (h as f64 - p[1]) * mm] };
    let mut out = Scan { raw: Raw { size: [w as f64 * mm, h as f64 * mm], scanned: true, ..Raw::default() }, angle, blots: 0, backdrop: backdrop(&ink, mm) };

    // 1–2. Pieces: dust, blots, letters.
    let (label, blobs) = blobs(&ink);
    let dust = (DUST / mm).max(2.0) as usize;
    let mut skip = vec![false; blobs.len()];
    for (i, b) in blobs.iter().enumerate() {
        let dense = b.n as f64 >= 0.2 * (b.w() * b.h()) as f64;
        let size = b.size() as f64 * mm;
        if b.size() < dust {
            skip[i] = true;
        } else if (4.0..=60.0).contains(&size) && dense && b.edge as f64 >= 0.15 * b.n as f64 && holes(&label, w, b, i as u32 + 1) >= 12 {
            skip[i] = true;
            out.blots += 1;
        }
    }
    let (word_of, upright) = words(&blobs, &skip, mm);

    // 3. Thick parts of the drawing (not of the letters).
    let drawing: Vec<u8> = (0..w * h)
        .map(|i| {
            let l = label[i] as usize;
            (l != 0 && !skip[l - 1] && word_of[l - 1].is_none()) as u8
        })
        .collect();
    let depth = crate::trace::chamfer(&drawing, w, h, true);
    let r3 = (3.0 * FILLED / mm / 2.0).round() as u16;
    let not_core: Vec<u8> = depth.iter().map(|&d| (d < r3) as u8).collect();
    let to_core = crate::trace::chamfer(&not_core, w, h, false);
    let thick: Vec<u8> = (0..w * h).map(|i| (drawing[i] != 0 && to_core[i] <= r3 + 4) as u8).collect();
    let mut thick_ink = Ink { w, h, px: thick };
    for b in runs_joined(&thick_ink, true, 1) {
        let (from, to, lo, hi) = (b.from as f64, b.to as f64, b.lo as f64, b.hi as f64 + 1.0);
        if (to - from) * (hi - lo) * mm * mm < 0.5 {
            continue;
        }
        // A filled section fills its rectangle. A thick stroke at a slant
        // (the slope of a roof drawn heavy, a knot of lines) does not: it
        // is followed as lines instead of becoming a box.
        let (x0, x1, y0, y1) = (b.from, b.to.saturating_sub(1).max(b.from).min(w - 1), b.lo, b.hi.min(h - 1));
        let mut n = 0usize;
        for y in y0..=y1 {
            n += thick_ink.px[y * w + x0..=y * w + x1].iter().filter(|&&p| p != 0).count();
        }
        // A knot of ink a few mm² across (where lines cross or a pen
        // lingered) is not a section either.
        let area = (to - from) * (hi - lo) * mm * mm;
        if (n as f64) < 0.7 * ((x1 - x0 + 1) * (y1 - y0 + 1)) as f64 || area < KNOT {
            for y in y0..=y1 {
                thick_ink.px[y * w + x0..=y * w + x1].fill(0);
            }
            continue;
        }
        let ring = vec![to_mm([from, lo]), to_mm([to, lo]), to_mm([to, hi]), to_mm([from, hi])];
        out.raw.fills.push(Fill { rings: vec![ring], color: crate::pdf::BLACK, pattern: false, order: 0 });
    }

    // 4. Middle lines, of the drawing and of the letters.
    let mut sk: Vec<u8> = (0..w * h)
        .map(|i| {
            let l = label[i] as usize;
            (l != 0 && !skip[l - 1] && thick_ink.px[i] == 0) as u8
        })
        .collect();
    drop(thick_ink);
    let depth_all = {
        let all: Vec<u8> = (0..w * h).map(|i| (label[i] != 0) as u8).collect();
        crate::trace::chamfer(&all, w, h, true)
    };
    crate::trace::thin(&mut sk, w, h);
    let paths = crate::trace::trace(&sk, w, h);
    drop(sk);
    let speck = 0.5 / mm;
    let mut pieces = Vec::new();
    let mut word_strokes: Vec<Vec<Stroke>> = vec![Vec::new(); upright.len()];
    for p in paths {
        let len: f64 = p.pts.windows(2).map(|s| ((s[1][0] - s[0][0]).powi(2) + (s[1][1] - s[0][1]).powi(2)).sqrt()).sum();
        let mut d: Vec<u16> = p.px.iter().map(|&i| depth_all[i]).collect();
        d.sort_unstable();
        let half = d.get(d.len() / 2).map_or(3.0, |&v| v as f64 / 3.0);
        let width = (2.0 * half - 1.0).max(1.0);
        let word = p.px.first().and_then(|&i| word_of[label[i] as usize - 1]);
        let free = p.free.iter().filter(|f| **f).count();
        if word.is_none() {
            // Dust left by thinning, and short spurs at the side of a line.
            if free == 2 && len < speck || free == 1 && len < (1.5 * width).max(4.0) || len < 1.0 {
                continue;
            }
        }
        let mut pts = p.pts.clone();
        // Thinning shortens a loose end by half the pen and a pixel.
        for (k, f) in p.free.iter().enumerate() {
            if !*f || pts.len() < 2 {
                continue;
            }
            let n = pts.len();
            let (end, back) = if k == 0 { (0, 5.min(n - 1)) } else { (n - 1, n - 1 - 5.min(n - 1)) };
            let (dx, dy) = (pts[end][0] - pts[back][0], pts[end][1] - pts[back][1]);
            let l = (dx * dx + dy * dy).sqrt();
            if l > 0.0 {
                let ext = width / 2.0 + 1.0;
                pts[end] = [pts[end][0] + dx / l * ext, pts[end][1] + dy / l * ext];
            }
        }
        let keep = crate::trace::simplify(&pts, 1.2_f64.max(0.1 / mm));
        let mut v: Vec<[f64; 2]> = keep.iter().map(|&i| pts[i]).collect();
        // A corner cut short by thinning: the two sides meet again.
        let mut k = 1;
        while k + 2 < v.len() {
            let short = ((v[k + 1][0] - v[k][0]).powi(2) + (v[k + 1][1] - v[k][1]).powi(2)).sqrt() < (2.5f64).max(width);
            if short {
                if let Some(x) = crate::trace::intersect(v[k - 1], v[k], v[k + 1], v[k + 2]) {
                    let near = ((x[0] - v[k][0]).powi(2) + (x[1] - v[k][1]).powi(2)).sqrt() < 3.0 * width.max(2.0);
                    if near {
                        v[k] = x;
                        v.remove(k + 1);
                        continue;
                    }
                }
            }
            k += 1;
        }
        match word {
            Some(id) => word_strokes[id].push(Stroke { pts: v.iter().map(|&q| to_mm(q)).collect(), closed: false, width: width * mm, color: crate::pdf::BLACK, order: 0 }),
            None => {
                for s in v.windows(2) {
                    let (mut a, mut b) = (s[0], s[1]);
                    // Lines that are straight across the sheet but for a
                    // pixel or two are made exactly so.
                    if (a[1] - b[1]).abs() <= 2.0 && (a[0] - b[0]).abs() > 4.0 {
                        let y = (a[1] + b[1]) / 2.0;
                        a[1] = y;
                        b[1] = y;
                    } else if (a[0] - b[0]).abs() <= 2.0 && (a[1] - b[1]).abs() > 4.0 {
                        let x = (a[0] + b[0]) / 2.0;
                        a[0] = x;
                        b[0] = x;
                    }
                    pieces.push(Piece { a, b, w: width });
                }
            }
        }
    }
    drop(depth_all);
    for p in join_pieces(pieces, 1.5, JOIN_GAP / mm) {
        if p.len() < 1.0 {
            continue;
        }
        out.raw.strokes.push(Stroke { pts: vec![to_mm(p.a), to_mm(p.b)], closed: false, width: p.w * mm, color: crate::pdf::BLACK, order: 0 });
    }
    let mut ids = Vec::new();
    for (id, strokes) in word_strokes.into_iter().enumerate() {
        if strokes.is_empty() {
            continue;
        }
        let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
        for s in &strokes {
            for p in &s.pts {
                lo = [lo[0].min(p[0]), lo[1].min(p[1])];
                hi = [hi[0].max(p[0]), hi[1].max(p[1])];
            }
        }
        out.raw.words.push(Word { strokes, min: lo, max: hi, upright: upright[id], text: None, upward: false });
        ids.push(id);
    }
    // 5. Reading the words, on the straightened picture.
    if let Some(r) = reader.filter(|_| !ids.is_empty()) {
        let mut boxes: Vec<Option<(usize, usize, usize, usize)>> = vec![None; upright.len()];
        for (i, b) in blobs.iter().enumerate() {
            if let Some(id) = word_of[i] {
                let e = boxes[id].get_or_insert((b.x0, b.y0, b.x1, b.y1));
                *e = (e.0.min(b.x0), e.1.min(b.y0), e.2.max(b.x1), e.3.max(b.y1));
            }
        }
        let gray = rotate_gray(g, angle);
        let asks: Vec<crate::ocr::Boxed> = ids
            .iter()
            .map(|&id| {
                let (x0, y0, x1, y1) = boxes[id].unwrap_or_default();
                crate::ocr::Boxed { x0: x0 as f32, y0: y0 as f32, x1: x1 as f32 + 1.0, y1: y1 as f32 + 1.0, upright: upright[id] }
            })
            .collect();
        for (w, got) in out.raw.words.iter_mut().zip(r.read(&gray, &asks)) {
            if let Some(got) = got {
                w.text = Some(got.text);
                w.upward = got.upward;
            }
        }
    }
    out
}

/// The grey picture turned as [`rotate`] turns the ink (paper all round).
fn rotate_gray(g: &Gray, deg: f64) -> Gray {
    if deg.abs() < 0.005 {
        return g.clone();
    }
    let (s, c) = deg.to_radians().sin_cos();
    let (w, h) = (g.w as f64, g.h as f64);
    let nw = (w * c.abs() + h * s.abs()).ceil() as usize;
    let nh = (w * s.abs() + h * c.abs()).ceil() as usize;
    let (cx, cy, ncx, ncy) = (w / 2.0, h / 2.0, nw as f64 / 2.0, nh as f64 / 2.0);
    let mut px = vec![255u8; nw * nh];
    for y in 0..nh {
        let dy = y as f64 + 0.5 - ncy;
        for x in 0..nw {
            let dx = x as f64 + 0.5 - ncx;
            let (sx, sy) = (cx + dx * c - dy * s, cy + dx * s + dy * c);
            if sx >= 0.0 && sy >= 0.0 && sx < w && sy < h {
                px[y * nw + x] = g.px[sy as usize * g.w + sx as usize];
            }
        }
    }
    Gray { w: nw, h: nh, px }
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
        let Scan { raw, angle, .. } = vectorize(&g, 300.0, None);
        assert!(angle.abs() < 0.05, "{angle}");
        assert_eq!(raw.fills.len(), 1, "{:?}", raw.fills);
        assert_eq!(raw.strokes.len(), 2, "{:?}", raw.strokes);
        let line = raw.strokes.iter().find(|s| s.pts[0][1] == s.pts[1][1]).unwrap();
        assert!((line.width - 0.254).abs() < 0.01);
        // From the middle of the corner to the far end: 100 mm less half the pen.
        let len = (line.pts[1][0] - line.pts[0][0]).abs();
        assert!((len - 99.87).abs() < 0.15, "{len} {:?}", raw.strokes);
    }
}
