// SPDX-License-Identifier: GPL-3.0-only
//! From the page's paths and texts to lines and texts on layers.
//!
//! First rules, for drawings printed from a CAD:
//! - **walls**: the filled wall sections, and the strokes drawn with the
//!   heaviest pens (clearly heavier than the next pen of the sheet);
//! - **dimensions**: the texts that are a number, the thin straight line
//!   parallel to each just below or above it, the ticks or arrows at its
//!   ends and the extension lines that leave from them;
//! - **hatches**: the coloured fills, and the lines of a pattern (many
//!   short pieces alike, side by side);
//! - **texts**: any other text; **other**: everything else.
//!
//! Every line keeps the width and the colour of its pen, every fill its
//! colour.

// Ordered maps: the same file gives the same drawing every time.
use std::collections::BTreeMap as HashMap;

use crate::model::{cross, dist, dot, sub, Dimension, Drawing, Hatch, Layer, Line, Rgb, Text, P2};
use crate::pdf::Raw;

/// Fills smaller than this (mm² on the paper) are arrowheads and dots, not
/// wall sections.
const MIN_WALL_FILL: f64 = 3.0;
/// The wall pen is at least this much heavier than the next pen of the sheet…
const WALL_PEN_RATIO: f64 = 1.6;
/// …and at least this wide (mm).
const MIN_WALL_PEN: f64 = 0.3;

/// A wall section is filled with black or grey: no darker than this (0 black,
/// 1 white)…
const WALL_FILL_LIGHTNESS: f64 = 0.6;
/// …and with no colour (difference between the strongest and the weakest of
/// red, green and blue, 0–255).
const WALL_FILL_CHROMA: u8 = 40;

/// The pieces of a hatch pattern are short…
const PATTERN_MAX_LEN: f64 = 6.0;
/// …many alike on the sheet…
const PATTERN_MIN_COUNT: usize = 30;
/// …and each has many like it close by.
const PATTERN_NEIGHBOURS: usize = 8;

/// Lightness of a colour, 0 (black) to 1 (white).
fn lightness(c: Rgb) -> f64 {
    (0.2126 * c[0] as f64 + 0.7152 * c[1] as f64 + 0.0722 * c[2] as f64) / 255.0
}

/// Black or grey, dark enough for a wall section.
fn wall_fill_colour(c: Rgb) -> bool {
    let (hi, lo) = (c.iter().max().copied().unwrap_or(0), c.iter().min().copied().unwrap_or(0));
    hi - lo <= WALL_FILL_CHROMA && lightness(c) <= WALL_FILL_LIGHTNESS
}

/// Reads a dimension value: `345`, `3.45`, `3,45`, `12.50`.
pub fn dimension_value(text: &str) -> Option<f64> {
    let t = text.trim();
    let ok = !t.is_empty()
        && t.chars().next()?.is_ascii_digit()
        && t.chars().last()?.is_ascii_digit()
        && t.chars().all(|c| c.is_ascii_digit() || c == '.' || c == ',')
        && t.chars().filter(|c| *c == '.' || *c == ',').count() <= 1;
    if !ok {
        return None;
    }
    t.replace(',', ".").parse().ok()
}

fn polygon_area(ring: &[P2]) -> f64 {
    let n = ring.len();
    (0..n).map(|i| cross(ring[i], ring[(i + 1) % n])).sum::<f64>().abs() / 2.0
}

/// The pens of the sheet: widths carrying at least 5% of the drawn length,
/// widths within 15% of each other counted as one pen. Lightest first.
fn pens(raw: &Raw) -> Vec<f64> {
    let mut w: Vec<(f64, f64)> = raw
        .strokes
        .iter()
        .map(|s| (s.width, s.pts.windows(2).map(|p| dist(p[0], p[1])).sum::<f64>()))
        .filter(|(_, len)| *len > 0.0)
        .collect();
    let total: f64 = w.iter().map(|x| x.1).sum();
    w.sort_by(|a, b| a.0.total_cmp(&b.0));
    // (heaviest width of the group, drawn length)
    let mut groups: Vec<(f64, f64)> = Vec::new();
    for (width, len) in w {
        match groups.last_mut() {
            Some(g) if width <= g.0 * 1.15 + 1e-9 => {
                g.0 = width;
                g.1 += len;
            }
            _ => groups.push((width, len)),
        }
    }
    groups.into_iter().filter(|g| g.1 >= total * 0.05).map(|g| g.0).collect()
}

/// The width from which a stroke is a wall: the heaviest pen of the sheet,
/// when it is clearly heavier than the next one and not a hairline.
fn wall_pen(raw: &Raw) -> Option<f64> {
    let p = pens(raw);
    let (&heaviest, rest) = p.split_last()?;
    let next = *rest.last()?;
    (heaviest >= WALL_PEN_RATIO * next && heaviest >= MIN_WALL_PEN).then_some(heaviest / 1.15)
}

/// A straight piece of a stroke.
struct Seg {
    a: P2,
    b: P2,
    layer: Layer,
    width: f64,
    color: Rgb,
}

/// Classifies the content of a page.
pub fn classify(raw: &Raw) -> Drawing {
    let mut d = Drawing::default();
    // In a scan the width of a line is too rough to tell the pens apart:
    // the walls are found as pairs of lines.
    let wall_pen = if raw.scanned { None } else { self::wall_pen(raw) };
    let heavy_exists = wall_pen.is_some();
    let wall_pen = wall_pen.unwrap_or(f64::INFINITY);

    let mut segs: Vec<Seg> = Vec::new();
    for s in &raw.strokes {
        let layer = if s.width >= wall_pen { Layer::Walls } else { Layer::Other };
        let mut pts = s.pts.clone();
        if s.closed && pts.len() > 2 && pts.first() != pts.last() {
            pts.push(pts[0]);
        }
        for p in pts.windows(2) {
            if dist(p[0], p[1]) > 1e-6 {
                segs.push(Seg { a: p[0], b: p[1], layer, width: s.width, color: s.color });
            }
        }
    }
    let mut wall_fills = 0;
    for f in &raw.fills {
        let area: f64 = f.rings.iter().map(|r| polygon_area(r)).sum();
        // A wall section: a large black or grey fill. Its outline is the
        // wall's, so it goes on the wall layer as lines too.
        let wall = !f.pattern && area >= MIN_WALL_FILL && wall_fill_colour(f.color);
        // In a scan a small black fill is a thick stroke (a dot, a blot of
        // ink), not a hatch.
        let layer = if wall {
            Layer::Walls
        } else if raw.scanned && !f.pattern && wall_fill_colour(f.color) {
            Layer::Other
        } else {
            Layer::Hatches
        };
        d.hatches.push(Hatch { rings: f.rings.clone(), color: f.color, layer });
        if !wall {
            continue;
        }
        wall_fills += 1;
        for r in &f.rings {
            for i in 0..r.len() {
                let (a, b) = (r[i], r[(i + 1) % r.len()]);
                if dist(a, b) > 1e-6 {
                    segs.push(Seg { a, b, layer: Layer::Walls, width: 0.0, color: f.color });
                }
            }
        }
    }

    // Dimensions: a number, and a thin line parallel to it close by.
    for t in &raw.texts {
        let Some(value) = dimension_value(&t.value) else {
            d.texts.push(Text { at: t.at, height: t.height, angle: t.angle, value: t.value.clone(), layer: Layer::Texts });
            continue;
        };
        d.texts.push(Text { at: t.at, height: t.height, angle: t.angle, value: t.value.clone(), layer: Layer::Dimensions });
        let dir = [t.angle.to_radians().cos(), t.angle.to_radians().sin()];
        let up = [-dir[1], dir[0]];
        // Middle of the text: about 0.6 of the height for each character.
        let len = t.height * 0.6 * t.value.chars().count() as f64;
        let mid = [t.at[0] + dir[0] * len / 2.0 + up[0] * t.height / 2.0, t.at[1] + dir[1] * len / 2.0 + up[1] * t.height / 2.0];
        let best = segs
            .iter()
            .enumerate()
            .filter(|(_, s)| s.layer != Layer::Walls)
            .filter_map(|(i, s)| {
                let v = sub(s.b, s.a);
                let l = dot(v, v).sqrt();
                // Parallel within 3°, and longer than the text.
                if l < len || cross(v, dir).abs() / l > 0.05 {
                    return None;
                }
                let u = [v[0] / l, v[1] / l];
                let w = sub(mid, s.a);
                let along = dot(w, u);
                let off = cross(u, w).abs();
                (along > 0.0 && along < l && off < 2.0 * t.height).then_some((i, off))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1));
        let Some((i, _)) = best else { continue };
        segs[i].layer = Layer::Dimensions;
        let reach = (t.height * 0.8).max(1.0);
        let (a, b, marks) = span(&segs, i, mid, reach, None);
        for m in marks {
            segs[m].layer = Layer::Dimensions;
        }
        let label = d.texts.len() - 1;
        d.dimensions.push(Dimension { a, b, text: t.value.trim().to_string(), value, label });
    }

    // Words of a scan: the lines they sit on are dimension lines.
    let word_lines = lines_by_words(&mut segs, &raw.words);
    let dimension_lines = word_lines.iter().filter(|v| !v.is_empty()).count();

    let pattern = mark_patterns(&mut segs);
    // No pen for the walls: walls drawn as two lines.
    let paired = if heavy_exists { 0 } else { walls_by_pairs(&mut segs) };
    let valued = dimensions_from_words(&mut segs, &raw.words, &word_lines, &mut d);
    d.lines = segs.into_iter().map(|s| Line { a: s.a, b: s.b, layer: s.layer, width: s.width, color: s.color }).collect();
    // The words of a scan: a text that can be edited where it was read, the
    // strokes as they are where it was not (or a lone mark, likely a scrap).
    let mut written = 0;
    for (k, wd) in raw.words.iter().enumerate() {
        // A value read is a text of its own.
        if valued.contains(&k) {
            continue;
        }
        if let Some(t) = wd.text.as_deref().map(|t| t.trim()).filter(|t| t.chars().filter(|c| c.is_alphanumeric()).count() >= 2 && crate::ocr::worth_writing(t)) {
            d.texts.push(word_text(wd, &crate::ocr::set_right(t), Layer::Texts));
            written += 1;
            continue;
        }
        for s in &wd.strokes {
            for p in s.pts.windows(2) {
                d.lines.push(Line { a: p[0], b: p[1], layer: Layer::Texts, width: s.width, color: s.color });
            }
        }
    }
    if !raw.words.is_empty() {
        d.notes.push(format!(
            "Scritte: {} parole riconosciute; {dimension_lines} stanno su una linea, che va sul layer QUOTE; {} valori di quota letti; {written} altre scritte lette e scritte come testo sul layer TESTI, le restanti disegnate a linee.",
            raw.words.len(),
            valued.len()
        ));
    }
    let coloured = d.hatches.iter().filter(|h| h.layer == Layer::Hatches).count();
    if coloured > 0 || pattern > 0 {
        d.notes.push(format!(
            "Retini sul layer RETINI: {coloured} campiture colorate e {pattern} linee di motivi a tratteggio. Le sezioni dei muri campite di nero o grigio restano su MURI."
        ));
    }

    if raw.strokes.is_empty() && raw.fills.is_empty() && raw.images > 0 {
        d.notes.push("La pagina contiene solo immagini: è una scansione. La lettura delle scansioni arriverà in una prossima versione.".into());
    } else if !heavy_exists && paired > 0 {
        d.notes.push(format!("Nessuna penna è nettamente più pesante delle altre: i muri sono riconosciuti come coppie di linee parallele ({paired} linee su MURI)."));
    } else if !heavy_exists && wall_fills == 0 {
        d.notes.push("Nessuna penna è nettamente più pesante delle altre e nessuna coppia di linee parallele sembra un muro: i muri non sono stati riconosciuti.".into());
    }
    if raw.texts.is_empty() && raw.words.is_empty() && !raw.strokes.is_empty() {
        d.notes.push("Il PDF non contiene testi: probabilmente le scritte sono disegnate a linee. Le quote non si possono leggere senza riconoscimento ottico (prossima versione).".into());
    }
    d
}

/// Puts on the hatch layer the lines of patterns: short pieces of the same
/// length and direction, many on the sheet and many close to each other
/// (the tiles of a roof, the courses of a brick wall, the dots of a sand
/// fill). A few alike (the ticks of the dimensions, the letters of a title)
/// are not a pattern. Returns how many pieces it moved.
fn mark_patterns(segs: &mut [Seg]) -> usize {
    // Direction in steps of 2°, or none for a dot.
    let key = |s: &Seg| -> Option<(i64, i64)> {
        if s.layer != Layer::Other {
            return None;
        }
        let v = sub(s.b, s.a);
        let l = dot(v, v).sqrt();
        if l > PATTERN_MAX_LEN {
            return None;
        }
        let dir = if l < 0.05 { -1 } else { ((v[1].atan2(v[0]).to_degrees().rem_euclid(180.0) / 2.0).round() as i64) % 90 };
        Some(((l / 0.05).round() as i64, dir))
    };
    let mut groups: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for (i, s) in segs.iter().enumerate() {
        if let Some(k) = key(s) {
            groups.entry(k).or_default().push(i);
        }
    }
    let mid = |s: &Seg| [(s.a[0] + s.b[0]) / 2.0, (s.a[1] + s.b[1]) / 2.0];
    let mut marked = Vec::new();
    for ((len, _), members) in groups {
        if members.len() < PATTERN_MIN_COUNT {
            continue;
        }
        let r = (3.0 * len as f64 * 0.05).max(1.5);
        let cell = |p: P2| ((p[0] / r).floor() as i64, (p[1] / r).floor() as i64);
        let mut grid: HashMap<(i64, i64), Vec<P2>> = HashMap::new();
        for &i in &members {
            let p = mid(&segs[i]);
            grid.entry(cell(p)).or_default().push(p);
        }
        for &i in &members {
            let p = mid(&segs[i]);
            let (cx, cy) = cell(p);
            let mut near = 0;
            'count: for gx in cx - 1..=cx + 1 {
                for gy in cy - 1..=cy + 1 {
                    for q in grid.get(&(gx, gy)).into_iter().flatten() {
                        if dist(p, *q) <= r {
                            near += 1;
                            // Itself, and enough others.
                            if near > PATTERN_NEIGHBOURS {
                                break 'count;
                            }
                        }
                    }
                }
            }
            if near > PATTERN_NEIGHBOURS {
                marked.push(i);
            }
        }
    }
    for &i in &marked {
        segs[i].layer = Layer::Hatches;
    }
    // The edges, from the outside in: a few rounds reach the corners.
    let mut n = marked.len();
    for _ in 0..3 {
        let more = pattern_edges(segs);
        n += more;
        if more == 0 {
            break;
        }
    }
    n
}

/// The pieces of a pattern cut short by its boundary: short lines with the
/// direction of the pattern lines around them, no longer than they are.
fn pattern_edges(segs: &mut [Seg]) -> usize {
    const R: f64 = 3.0;
    let dir = |s: &Seg| {
        let v = sub(s.b, s.a);
        v[1].atan2(v[0]).rem_euclid(std::f64::consts::PI)
    };
    let mid = |s: &Seg| [(s.a[0] + s.b[0]) / 2.0, (s.a[1] + s.b[1]) / 2.0];
    let cell = |p: P2| ((p[0] / R).floor() as i64, (p[1] / R).floor() as i64);
    let mut grid: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for (i, s) in segs.iter().enumerate() {
        if s.layer == Layer::Hatches {
            grid.entry(cell(mid(s))).or_default().push(i);
        }
    }
    let mut found = Vec::new();
    for (i, s) in segs.iter().enumerate() {
        let len = dist(s.a, s.b);
        if s.layer != Layer::Other || len > PATTERN_MAX_LEN {
            continue;
        }
        let (p, d) = (mid(s), dir(s));
        let (cx, cy) = cell(p);
        let mut alike = 0;
        for gx in cx - 1..=cx + 1 {
            for gy in cy - 1..=cy + 1 {
                for &j in grid.get(&(gx, gy)).into_iter().flatten() {
                    let o = &segs[j];
                    let turn = (dir(o) - d).abs();
                    let turn = turn.min(std::f64::consts::PI - turn);
                    let ol = dist(o.a, o.b);
                    // Dots go with dots.
                    let same = if len < 0.05 { ol < 0.05 } else { turn < 0.07 && ol + 0.05 >= len };
                    if same && dist(mid(o), p) <= R {
                        alike += 1;
                    }
                }
            }
        }
        if alike >= 3 {
            found.push(i);
        }
    }
    for &i in &found {
        segs[i].layer = Layer::Hatches;
    }
    found.len()
}

/// Puts on the dimension layer the lines a scanned word sits on or beside,
/// running its way: the dimension lines, whose values are not read yet.
/// Returns how many words found their line.
fn lines_by_words(segs: &mut [Seg], words: &[crate::pdf::Word]) -> Vec<Vec<usize>> {
    let mut found: Vec<Vec<usize>> = Vec::new();
    // The straight lines, to see what is around a word.
    let lines: Vec<(P2, P2)> = segs.iter().filter(|s| matches!(s.layer, Layer::Other | Layer::Walls)).map(|s| (s.a, s.b)).collect();
    for wd in words {
        let dir = if wd.upright { [0.0, 1.0] } else { [1.0, 0.0] };
        let (th, len) = if wd.upright { (wd.max[0] - wd.min[0], wd.max[1] - wd.min[1]) } else { (wd.max[1] - wd.min[1], wd.max[0] - wd.min[0]) };
        let c = [(wd.min[0] + wd.max[0]) / 2.0, (wd.min[1] + wd.max[1]) / 2.0];
        let mut any: Vec<usize> = Vec::new();
        for (k, s) in segs.iter_mut().enumerate() {
            if s.layer != Layer::Other {
                continue;
            }
            let v = sub(s.b, s.a);
            let l = dot(v, v).sqrt();
            if l < th {
                continue;
            }
            let u = [v[0] / l, v[1] / l];
            // A value written across its line, in a gap of it: the line
            // runs through the word and stops just before it.
            if dot(u, dir).abs() < 0.05 && !wd.upright && len >= 3.0 * th {
                let through = cross(u, sub(c, s.a)).abs() < len / 2.0;
                let at = dot(sub(c, s.a), u);
                // By hand the gap left for a value is wide: as long as the
                // value itself.
                let value = wd.text.as_deref().and_then(crate::ocr::scan_value).is_some();
                let reach = if value { (2.0 * th).max(2.0).max(len) } else { (2.0 * th).max(2.0) };
                if through && at > -th / 2.0 - reach && at < l + th / 2.0 + reach && (at < 0.0 || at > l) {
                        s.layer = Layer::Dimensions;
                    any.push(k);
                }
                continue;
            }
            if cross(v, dir).abs() / l > 0.05 {
                continue;
            }
            // Across: the word on the line or just beside it.
            if cross(u, sub(c, s.a)).abs() > 1.2 * th {
                continue;
            }
            // Along: the line reaches the word.
            let at = dot(sub(c, s.a), u);
            let reach = (2.0 * th).max(2.0);
            let (lo, hi) = (at - len / 2.0 - reach, at + len / 2.0 + reach);
            if hi < 0.0 || lo > l {
                continue;
            }
            // A word beside the line with another line just past it is
            // between two lines (a mark inside a wall, a window): the line is
            // not a dimension line. A word on the line is.
            let side = cross(u, sub(c, s.a));
            if side.abs() >= 0.3 * th {
                let boxed = lines.iter().any(|&(qa, qb)| {
                    let (o1, o2) = (cross(u, sub(qa, s.a)), cross(u, sub(qb, s.a)));
                    let (t1, t2) = (dot(sub(qa, s.a), u), dot(sub(qb, s.a), u));
                    (o1 - o2).abs() < 0.2
                        && o1 * side > 0.0
                        && o1.abs() > side.abs()
                        && o1.abs() <= side.abs() + 2.5 * th
                        && t1.max(t2) > at - len / 2.0
                        && t1.min(t2) < at + len / 2.0
                });
                if boxed {
                    continue;
                }
            }
            s.layer = Layer::Dimensions;
            any.push(k);
        }
        found.push(any);
    }
    // A dimension line broken in pieces (a faint copy, a chain of values):
    // the pieces in line with a dimension line, not far from it, are of it.
    // Middles of the words and their height: a dimension line goes on
    // past the value written in a gap of it.
    let marks: Vec<(P2, f64)> = words
        .iter()
        .map(|w| ([(w.min[0] + w.max[0]) / 2.0, (w.min[1] + w.max[1]) / 2.0], if w.upright { w.max[0] - w.min[0] } else { w.max[1] - w.min[1] }))
        .collect();
    for _ in 0..20 {
        let dims: Vec<(P2, P2)> = segs.iter().filter(|s| s.layer == Layer::Dimensions).map(|s| (s.a, s.b)).collect();
        let mut more = false;
        for s in segs.iter_mut() {
            if s.layer != Layer::Other || dist(s.a, s.b) < 0.5 {
                continue;
            }
            let joined = dims.iter().any(|&(a, b)| {
                let v = sub(b, a);
                let l = dot(v, v).sqrt();
                let u = [v[0] / l, v[1] / l];
                let off = |p: P2| cross(u, sub(p, a)).abs();
                let (t1, t2) = (dot(sub(s.a, a), u), dot(sub(s.b, a), u));
                let gap = (t1.min(t2) - l).max(-t1.max(t2)).max(0.0);
                // The stretch between them, along the dimension line.
                let (g0, g1) = if t1.min(t2) > l { (l, t1.min(t2)) } else { (t1.max(t2), 0.0) };
                let word_between = marks.iter().any(|&(c, th)| {
                    let t = dot(sub(c, a), u);
                    off(c) < 0.6 * th.max(1.0) && t > g0 && t < g1
                });
                off(s.a) < 0.5 && off(s.b) < 0.5 && (gap <= 6.0 || word_between && gap <= 40.0)
            });
            if joined {
                s.layer = Layer::Dimensions;
                more = true;
            }
        }
        if !more {
            break;
        }
    }
    found
}

/// The dimensions of a scan whose values were read: the value becomes a
/// text on the dimension layer and measures the stretch of its line between
/// the marks around it. Values without the "m" before them, on a sheet where
/// others have it, are centimetres (the thickness of the walls). Returns the
/// words used.
fn dimensions_from_words(segs: &mut Vec<Seg>, words: &[crate::pdf::Word], lines: &[Vec<usize>], d: &mut Drawing) -> Vec<usize> {
    use crate::ocr::scan_value;
    let read: Vec<Option<(f64, bool)>> = words.iter().map(|w| w.text.as_deref().and_then(scan_value)).collect();
    let metres = read.iter().flatten().any(|v| v.1);
    // The values a word may be: as read, and without a "1" in front (the
    // tick of the dimension line read as a figure). In metres.
    let value_of = |text: &str| -> Option<(f64, bool)> {
        let (v, m) = scan_value(text)?;
        // Without the "m", on a sheet in metres: a whole number is in
        // centimetres (40, a wall), one with decimals in metres (the "m"
        // not read).
        let decimals = text.contains(['.', ',']) && v.fract() != 0.0;
        Some((if metres && !m && !decimals { v / 100.0 } else { v }, m))
    };
    struct Cand {
        k: usize,
        values: Vec<f64>,
        said_m: bool,
        th: f64,
        // The dimension line, the place of the value along it, its marks.
        a: P2,
        u: P2,
        at: f64,
        marks: Vec<(f64, Option<usize>, bool)>,
        // The stretch between the marks nearest the value (not the faces).
        near: (f64, f64),
    }
    let mut cands: Vec<Cand> = Vec::new();
    for (k, wd) in words.iter().enumerate() {
        let (Some(_), Some(text)) = (read[k], wd.text.as_deref()) else { continue };
        let Some(&first) = lines[k].iter().max_by(|&&i, &&j| dist(segs[i].a, segs[i].b).total_cmp(&dist(segs[j].a, segs[j].b))) else { continue };
        let Some((value, said_m)) = value_of(text) else { continue };
        let mut values = vec![value];
        let core = text.trim_start_matches(|c: char| !c.is_ascii_digit());
        if core.len() > 1 && core.starts_with('1') && core[1..].starts_with(|c: char| c.is_ascii_digit()) {
            if let Some((alt, _)) = value_of(&text.replacen(core, &core[1..], 1)) {
                values.push(alt);
            }
        }
        let th = if wd.upright { wd.max[0] - wd.min[0] } else { wd.max[1] - wd.min[1] };
        let c = [(wd.min[0] + wd.max[0]) / 2.0, (wd.min[1] + wd.max[1]) / 2.0];
        // The whole dimension line: the pieces in line with this one (by
        // hand they are not quite in line).
        let (a, b) = (segs[first].a, segs[first].b);
        let l = dist(a, b);
        let u = [(b[0] - a[0]) / l, (b[1] - a[1]) / l];
        let mut pieces: Vec<(f64, f64)> = segs
            .iter()
            .filter(|s| s.layer == Layer::Dimensions && cross(u, sub(s.a, a)).abs() < 0.8 && cross(u, sub(s.b, a)).abs() < 0.8)
            .map(|s| {
                let (t1, t2) = (dot(sub(s.a, a), u), dot(sub(s.b, a), u));
                (t1.min(t2), t1.max(t2))
            })
            .collect();
        pieces.sort_by(|p, q| p.0.total_cmp(&q.0));
        let at = dot(sub(c, a), u);
        let (mut lo, mut hi) = (at.min(0.0), at.max(l));
        for _ in 0..2 {
            for &(p0, p1) in &pieces {
                if p1 >= lo - 40.0 && p0 <= hi + 40.0 {
                    lo = lo.min(p0);
                    hi = hi.max(p1);
                }
            }
        }
        let pa = [a[0] + u[0] * lo, a[1] + u[1] * lo];
        let pb = [a[0] + u[0] * hi, a[1] + u[1] * hi];
        segs.push(Seg { a: pa, b: pb, layer: Layer::Dimensions, width: 0.0, color: crate::model::BLACK });
        let n = segs.len() - 1;
        let (la, lu, _, marks) = marks_on(segs, n, (th * 0.8).max(1.0), Some(([wd.min[0] - 0.5, wd.min[1] - 0.5], [wd.max[0] + 0.5, wd.max[1] + 0.5])));
        segs.pop();
        let m = at - lo;
        let near_lo = marks.iter().filter(|x| !x.2 && x.0 <= m).map(|x| x.0).fold(0.0, f64::max);
        let near_hi = marks.iter().filter(|x| !x.2 && x.0 >= m).map(|x| x.0).fold(hi - lo, f64::min);
        cands.push(Cand { k, values, said_m, th, a: la, u: lu, at: m, marks, near: (near_lo, near_hi) });
    }
    // The scale, from the values written with their "m" (the surest) on the
    // stretches between their nearest marks: the middle one.
    let mut ratios: Vec<f64> = cands
        .iter()
        .filter(|c| c.said_m)
        .map(|c| c.values[0] * 1000.0 / (c.near.1 - c.near.0).max(1e-9))
        .filter(|r| (20.0..=5000.0).contains(r))
        .collect();
    ratios.sort_by(|p, q| p.total_cmp(q));
    let scale = ratios.get(ratios.len() / 2).copied();
    let mut used = Vec::new();
    for c in &cands {
        let wd = &words[c.k];
        let text = wd.text.as_deref().unwrap_or_default();
        // The stretch the value measures: among the marks around it, the one
        // as long as the value says (a chain across the walls ends on their
        // faces); else the one between the nearest marks.
        let mut pick = (c.near.0, c.near.1, c.values[0]);
        if let Some(scale) = scale {
            let mut best = f64::MAX;
            for (vi, &value) in c.values.iter().enumerate() {
                for (i, p) in c.marks.iter().enumerate() {
                    if p.0 > c.at + c.th {
                        break;
                    }
                    for q in &c.marks[i + 1..] {
                        if q.0 < c.at - c.th {
                            continue;
                        }
                        let paper = q.0 - p.0;
                        if paper < 0.5 {
                            continue;
                        }
                        // Off by this share, a little more for a value read
                        // another way, and for a stretch past other marks.
                        let inside = c.marks.iter().filter(|x| x.0 > p.0 + 0.3 && x.0 < q.0 - 0.3 && !x.2).count();
                        let err = (paper * scale / 1000.0 - value).abs() / value + 0.01 * vi as f64 + 0.005 * inside as f64;
                        if err < best {
                            best = err;
                            pick = (p.0, q.0, value);
                        }
                    }
                }
            }
            if best > 0.05 {
                pick = (c.near.0, c.near.1, c.values[0]);
            }
        }
        let (lo, hi, value) = pick;
        let ea = [c.a[0] + c.u[0] * lo, c.a[1] + c.u[1] * lo];
        let eb = [c.a[0] + c.u[0] * hi, c.a[1] + c.u[1] * hi];
        // A number that is not a dimension (or read wrong) gives a scale no
        // building drawing has (outside 1:20 to 1:5000): it stays drawn.
        if metres {
            let ratio = value * 1000.0 / dist(ea, eb).max(1e-9);
            if !(20.0..=5000.0).contains(&ratio) {
                continue;
            }
        }
        for x in c.marks.iter().filter(|x| (x.0 - lo).abs() < 0.3 || (x.0 - hi).abs() < 0.3) {
            if let Some(i) = x.1 {
                if segs[i].layer == Layer::Other {
                    segs[i].layer = Layer::Dimensions;
                }
            }
        }
        // The text as the value taken (a "1" read for the tick left out).
        let shown = if value == c.values[0] { text.trim_matches(|ch: char| !ch.is_alphanumeric()).to_string() } else {
            let t = text.trim_matches(|ch: char| !ch.is_alphanumeric());
            let core = t.trim_start_matches(|ch: char| !ch.is_ascii_digit());
            t.replacen(core, &core[1..], 1)
        };
        d.texts.push(word_text(wd, &shown, Layer::Dimensions));
        let label = d.texts.len() - 1;
        d.dimensions.push(Dimension { a: ea, b: eb, text: format!("{value}"), value, label });
        used.push(c.k);
    }
    // The thickness of the walls, in centimetres, written inside the wall
    // beside the dimension line (not on it): the stretch of the line between
    // the two faces the value sits between.
    let Some(scale) = scale.filter(|_| metres) else { return used };
    for (k, wd) in words.iter().enumerate() {
        if used.contains(&k) {
            continue;
        }
        let Some(text) = wd.text.as_deref() else { continue };
        let Some((v, false)) = scan_value(text) else { continue };
        if v.fract() != 0.0 || !(5.0..=200.0).contains(&v) {
            continue;
        }
        let th = if wd.upright { wd.max[0] - wd.min[0] } else { wd.max[1] - wd.min[1] };
        let c = [(wd.min[0] + wd.max[0]) / 2.0, (wd.min[1] + wd.max[1]) / 2.0];
        let dir = if wd.upright { [0.0, 1.0] } else { [1.0, 0.0] };
        // The dimension line it belongs to, in line with the word beside it
        // (by hand broken at the wall, where the value is written).
        let along = |p: P2| dot(p, dir);
        let across = |p: P2| cross(dir, p);
        let Some(x0) = segs
            .iter()
            .filter(|s| s.layer == Layer::Dimensions && (across(s.a) - across(s.b)).abs() < 0.3 && dist(s.a, s.b) > th)
            .filter(|s| {
                let (p, q) = (along(s.a).min(along(s.b)), along(s.a).max(along(s.b)));
                along(c) > p - 4.0 * th && along(c) < q + 4.0 * th
            })
            .map(|s| across(s.a))
            .filter(|x| (x - across(c)).abs() < 2.5 * th)
            .min_by(|p, q| (p - across(c)).abs().total_cmp(&(q - across(c)).abs()))
        else {
            continue;
        };
        // The faces of the wall across that line on each side of the word.
        let faces: Vec<f64> = segs
            .iter()
            .filter(|s| matches!(s.layer, Layer::Walls | Layer::Other) && (along(s.a) - along(s.b)).abs() < 0.3)
            .filter(|s| across(s.a).min(across(s.b)) < x0 + 0.5 && across(s.a).max(across(s.b)) > x0 - 0.5)
            .map(|s| along(s.a))
            .collect();
        let mut faces: Vec<f64> = faces.into_iter().filter(|&p| (p - along(c)).abs() < 3.0 * th).collect();
        faces.sort_by(|p, q| p.total_cmp(q));
        faces.dedup_by(|p, q| (*p - *q).abs() < 0.3);
        let ortho = [-dir[1], dir[0]];
        let la = [ortho[0] * x0, ortho[1] * x0];
        // As read, or without a "1" in front (the tick read as a figure).
        let core = text.trim_matches(|ch: char| !ch.is_ascii_digit());
        let mut options = vec![v / 100.0];
        if core.len() > 1 && core.starts_with('1') {
            if let Ok(alt) = core[1..].parse::<f64>() {
                options.push(alt / 100.0);
            }
        }
        // The gap between two faces that the value fits best, near the word.
        let mut best: Option<(f64, f64, f64, f64)> = None;
        for w in faces.windows(2) {
            let (p, q) = (w[0], w[1]);
            if q - p < 0.3 {
                continue;
            }
            let meas = (q - p) * scale / 1000.0;
            let off = if along(c) < p { p - along(c) } else if along(c) > q { along(c) - q } else { 0.0 };
            for &o in &options {
                if (meas - o).abs() > 0.03_f64.max(0.15 * o) {
                    continue;
                }
                let err = (meas - o).abs() / o + 0.1 * off / th;
                if best.is_none_or(|b| err < b.0) {
                    best = Some((err, p, q, o));
                }
            }
        }
        if let Some((_, lo, hi, o)) = best {
            // Walls are 5 cm by 5 cm: a "47" is a "40" read wrong.
            let meas = (hi - lo) * scale / 1000.0;
            let round = (meas * 20.0).round() / 20.0;
            let o = if ((o * 100.0).round() as i64) % 5 != 0 && (round - meas).abs() <= 0.03 { round } else { o };
            push_thickness(d, wd, la, dir, lo, hi, (o * 100.0).round() / 100.0);
            used.push(k);
            continue;
        }
        // Read wrong (a "17" for a "40"): the gap the word sits in, to the
        // nearest 5 cm.
        if core.len() == 2 {
            if let Some(w) = faces.windows(2).find(|w| w[0] <= along(c) && w[1] >= along(c)) {
                let meas = (w[1] - w[0]) * scale / 1000.0;
                let round = (meas * 20.0).round() / 20.0;
                if (0.05..=0.6).contains(&round) && (round - meas).abs() <= 0.03 {
                    push_thickness(d, wd, la, dir, w[0], w[1], round);
                    used.push(k);
                }
            }
        }
    }
    used
}

/// A wall's thickness as a dimension: in centimetres as written, measuring
/// the stretch from `lo` to `hi` along the line at `a`, `u`.
fn push_thickness(d: &mut Drawing, wd: &crate::pdf::Word, a: P2, u: P2, lo: f64, hi: f64, value: f64) {
    let ea = [a[0] + u[0] * lo, a[1] + u[1] * lo];
    let eb = [a[0] + u[0] * hi, a[1] + u[1] * hi];
    let shown = format!("{}", (value * 100.0).round());
    d.texts.push(word_text(wd, &shown, Layer::Dimensions));
    let label = d.texts.len() - 1;
    d.dimensions.push(Dimension { a: ea, b: eb, text: format!("{value}"), value, label });
}

/// A word of a scan as a text: where it is written, turned as it is, as
/// high as its letters.
fn word_text(wd: &crate::pdf::Word, value: &str, layer: Layer) -> Text {
    let th = if wd.upright { wd.max[0] - wd.min[0] } else { wd.max[1] - wd.min[1] };
    let (at, angle) = match (wd.upright, wd.upward) {
        (false, _) => ([wd.min[0], wd.min[1]], 0.0),
        (true, true) => ([wd.max[0], wd.min[1]], 90.0),
        (true, false) => ([wd.min[0], wd.max[1]], 270.0),
    };
    Text { at, height: th * 0.8, angle, value: value.to_string(), layer }
}

/// Wall thickness on the paper (mm): from a thin partition at 1:200 to a
/// thick wall at 1:50 (80 cm at 1:100).
const WALL_GAP: (f64, f64) = (0.4, 8.0);
/// Lines shorter than this (mm) are not the side of a wall.
const WALL_SIDE: f64 = 1.5;

/// Walls drawn as two lines, the wall between them left white (as in hand
/// drawings and many scans): pairs of parallel lines facing each other,
/// nothing in between, a wall's thickness apart. A run of three or more
/// lines evenly spaced (the treads of a stair, a hatch) is not a wall.
/// Returns how many lines it moved to the wall layer.
fn walls_by_pairs(segs: &mut [Seg]) -> usize {
    struct L {
        i: usize,
        a: P2,
        u: P2,
        len: f64,
    }
    let lines: Vec<L> = segs
        .iter()
        .enumerate()
        .filter(|(_, s)| matches!(s.layer, Layer::Other | Layer::Walls))
        .filter_map(|(i, s)| {
            let v = sub(s.b, s.a);
            let len = dot(v, v).sqrt();
            (len >= WALL_SIDE).then(|| L { i, a: s.a, u: [v[0] / len, v[1] / len], len })
        })
        .collect();
    // For each line, the lines parallel to it: offset across, stretch along.
    let facing = |p: &L, q: &L| -> Option<(f64, f64, f64)> {
        if cross(p.u, q.u).abs() > 0.02 {
            return None;
        }
        let qb = [q.a[0] + q.u[0] * q.len, q.a[1] + q.u[1] * q.len];
        let (d1, d2) = (cross(p.u, sub(q.a, p.a)), cross(p.u, sub(qb, p.a)));
        if d1 * d2 <= 0.0 {
            return None;
        }
        let (t1, t2) = (dot(sub(q.a, p.a), p.u), dot(sub(qb, p.a), p.u));
        let (lo, hi) = (t1.min(t2).max(0.0), t1.max(t2).min(p.len));
        (hi > lo).then_some(((d1 + d2) / 2.0, lo, hi))
    };
    // Grid of the lines by their middle, to look only nearby.
    let cell = 20.0;
    let mut grid: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for (k, l) in lines.iter().enumerate() {
        let (x0, x1) = (l.a[0].min(l.a[0] + l.u[0] * l.len), l.a[0].max(l.a[0] + l.u[0] * l.len));
        let (y0, y1) = (l.a[1].min(l.a[1] + l.u[1] * l.len), l.a[1].max(l.a[1] + l.u[1] * l.len));
        for gx in ((x0 - WALL_GAP.1) / cell).floor() as i64..=((x1 + WALL_GAP.1) / cell).floor() as i64 {
            for gy in ((y0 - WALL_GAP.1) / cell).floor() as i64..=((y1 + WALL_GAP.1) / cell).floor() as i64 {
                grid.entry((gx, gy)).or_default().push(k);
            }
        }
    }
    let near = |p: &L| -> Vec<usize> {
        let (gx, gy) = ((p.a[0] / cell).floor() as i64, (p.a[1] / cell).floor() as i64);
        let (ex, ey) = (((p.a[0] + p.u[0] * p.len) / cell).floor() as i64, ((p.a[1] + p.u[1] * p.len) / cell).floor() as i64);
        let mut v: Vec<usize> = Vec::new();
        for x in gx.min(ex)..=gx.max(ex) {
            for y in gy.min(ey)..=gy.max(ey) {
                v.extend(grid.get(&(x, y)).into_iter().flatten());
            }
        }
        v.sort_unstable();
        v.dedup();
        v
    };
    // Pairs facing each other: (line, other, gap with its side).
    let mut pairs: Vec<(usize, usize, f64)> = Vec::new();
    for (k, p) in lines.iter().enumerate() {
        let others = near(p);
        for &m in &others {
            if m <= k {
                continue;
            }
            let q = &lines[m];
            let Some((gap, lo, hi)) = facing(p, q) else { continue };
            let ov = hi - lo;
            if !(WALL_GAP.0..=WALL_GAP.1).contains(&gap.abs()) || ov < WALL_SIDE.max(0.3 * p.len.min(q.len)) {
                continue;
            }
            // Nothing in between along the stretch they share.
            let blocked = others.iter().any(|&o| {
                if o == k || o == m {
                    return false;
                }
                let Some((g, l2, h2)) = facing(p, &lines[o]) else { return false };
                g * gap > 0.0 && g.abs() < gap.abs() - 0.1 && h2.min(hi) - l2.max(lo) > 0.3 * ov
            });
            // A filled wall already found has its outline: a line beside it
            // is something else (a dimension, a step).
            let both_lines = segs[p.i].layer == Layer::Other && segs[q.i].layer == Layer::Other;
            if !blocked && both_lines {
                pairs.push((k, m, gap));
            }
        }
    }
    // The side each partner is on, seen from each line, and how far.
    let mut sides: Vec<Vec<(f64, f64)>> = vec![Vec::new(); lines.len()];
    for &(k, m, gap) in &pairs {
        sides[k].push((gap.signum(), gap.abs()));
        let back = cross(lines[m].u, sub(lines[k].a, lines[m].a)).signum();
        sides[m].push((back, gap.abs()));
    }
    let series = |k: usize, side: f64, gap: f64| sides[k].iter().any(|&(s, g)| s != side && g > 0.75 * gap && g < 1.33 * gap);
    let mut moved = 0;
    for &(k, m, gap) in &pairs {
        let back = cross(lines[m].u, sub(lines[k].a, lines[m].a)).signum();
        if series(k, gap.signum(), gap.abs()) || series(m, back, gap.abs()) {
            continue;
        }
        for i in [lines[k].i, lines[m].i] {
            if segs[i].layer != Layer::Walls {
                segs[i].layer = Layer::Walls;
                moved += 1;
            }
        }
    }
    moved
}

/// What a dimension measures: the stretch of the dimension line `segs[line]`
/// between the two marks around the text's middle `mid`.
///
/// Marks are where ticks, arrows or extension lines meet the line, and its
/// ends. So a chain of dimensions drawn as one long line gives each value
/// its own piece, and a line drawn a little past its ticks (as AutoCAD does
/// with architectural ticks) measures between the ticks.
///
/// Returns the two ends and the segments that make the marks.
fn span(segs: &[Seg], line: usize, mid: P2, reach: f64, skip: Option<(P2, P2)>) -> (P2, P2, Vec<usize>) {
    let (a, u, len, all) = marks_on(segs, line, reach, skip);
    // The faces of the walls only when the value asks for them (see
    // dimensions_from_words).
    let marks: Vec<(f64, Option<usize>)> = all.iter().filter(|x| !x.2).map(|x| (x.0, x.1)).collect();
    let m = dot(sub(mid, a), u).clamp(0.0, len);
    let lo = marks.iter().filter(|x| x.0 <= m).map(|x| x.0).fold(0.0, f64::max);
    let hi = marks.iter().filter(|x| x.0 >= m).map(|x| x.0).fold(len, f64::min);
    // The marks at both ends of the piece (and at the same place).
    let used = marks.iter().filter(|x| (x.0 - lo).abs() < 0.3 || (x.0 - hi).abs() < 0.3).filter_map(|x| x.1).collect();
    let at = |t: f64| [a[0] + u[0] * t, a[1] + u[1] * t];
    (at(lo), at(hi), used)
}

/// The marks along dimension line `line`: its start, its direction, its
/// length, and each mark's place along it, its segment and whether it is
/// only the face of a wall crossing the line (in a scan).
fn marks_on(segs: &[Seg], line: usize, reach: f64, skip: Option<(P2, P2)>) -> (P2, P2, f64, Vec<(f64, Option<usize>, bool)>) {
    let (a, b) = (segs[line].a, segs[line].b);
    let v = sub(b, a);
    let len = dot(v, v).sqrt();
    let u = [v[0] / len, v[1] / len];
    // Position along the line, and the segment making the mark.
    let mut marks: Vec<(f64, Option<usize>, bool)> = vec![(0.0, None, false), (len, None, false)];
    for (k, s) in segs.iter().enumerate() {
        if k == line {
            continue;
        }
        let w = sub(s.b, s.a);
        let wl = dot(w, w).sqrt();
        let sin = cross(u, w) / wl;
        if wl < 1e-9 || sin.abs() < 0.5 {
            continue;
        }
        // Where the segment's line meets the dimension line.
        let ha = cross(u, sub(s.a, a));
        let hb = cross(u, sub(s.b, a));
        let t = ha / (ha - hb);
        let p = [s.a[0] + w[0] * t, s.a[1] + w[1] * t];
        let along = dot(sub(p, a), u);
        if along < -reach || along > len + reach {
            continue;
        }
        // Not the strokes of the value itself.
        if skip.is_some_and(|(lo, hi)| p[0] > lo[0] && p[0] < hi[0] && p[1] > lo[1] && p[1] < hi[1]) {
            continue;
        }
        // In a scan a tick crosses the line: a short stroke ending on it is
        // a hook of the hand (at the end of a piece), not a mark.
        let crossing = if skip.is_some() { (0.15..=0.85).contains(&t) } else { (-0.2..=1.2).contains(&t) };
        let tick = wl < 3.0 * reach && crossing;
        // An extension line ends near the dimension line (or just past it).
        // (In a scan, not a curl of the pen: an extension line is not tiny.)
        let extension = s.layer != Layer::Walls
            && sin.abs() > 0.95
            && ha.abs().min(hb.abs()) < 2.0 * reach
            && (-0.2..=1.2).contains(&t)
            && (skip.is_none() || wl >= reach.min(1.2));
        // In a scan the chains inside the house run across the walls: the
        // face of a wall crossing the line is where a stretch ends.
        let face = skip.is_some() && s.layer == Layer::Walls && sin.abs() > 0.95 && (0.0..=1.0).contains(&t);
        if tick || extension || face {
            marks.push((along.clamp(0.0, len), Some(k), !(tick || extension)));
        }
    }
    marks.sort_by(|p, q| p.0.total_cmp(&q.0));
    (a, u, len, marks)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pdf::{Fill, RawText, Stroke};

    #[test]
    fn reads_dimension_values() {
        assert_eq!(dimension_value("3.45"), Some(3.45));
        assert_eq!(dimension_value(" 3,45 "), Some(3.45));
        assert_eq!(dimension_value("345"), Some(345.0));
        assert_eq!(dimension_value("Cucina"), None);
        assert_eq!(dimension_value("1.2.3"), None);
        assert_eq!(dimension_value("h 2.70"), None);
    }

    fn stroke(a: P2, b: P2, width: f64) -> Stroke {
        Stroke { pts: vec![a, b], closed: false, width, color: crate::pdf::BLACK, order: 0 }
    }

    #[test]
    fn heavy_pens_are_walls_and_numbers_get_their_line() {
        let raw = Raw {
            strokes: vec![
                // Walls, heavy pen.
                stroke([0.0, 0.0], [100.0, 0.0], 0.7),
                stroke([0.0, 3.0], [100.0, 3.0], 0.7),
                // Thin furniture.
                stroke([10.0, 10.0], [20.0, 10.0], 0.18),
                stroke([10.0, 10.0], [10.0, 20.0], 0.18),
                stroke([20.0, 10.0], [20.0, 20.0], 0.18),
                stroke([10.0, 20.0], [20.0, 20.0], 0.18),
                // Dimension line under the wall, ticks, extension lines.
                stroke([0.0, -10.0], [100.0, -10.0], 0.18),
                stroke([-1.0, -11.0], [1.0, -9.0], 0.18),
                stroke([99.0, -11.0], [101.0, -9.0], 0.18),
                stroke([0.0, -12.0], [0.0, -1.0], 0.18),
                stroke([100.0, -12.0], [100.0, -1.0], 0.18),
            ],
            fills: vec![Fill { rings: vec![vec![[0.0, 0.0], [1.0, 0.0], [0.5, 1.0]]], color: crate::pdf::BLACK, pattern: false, order: 0 }],
            texts: vec![
                RawText { at: [45.0, -9.0], height: 2.5, angle: 0.0, value: "5.00".into() },
                RawText { at: [12.0, 14.0], height: 2.5, angle: 0.0, value: "WC".into() },
            ],
            images: 0,
            size: [420.0, 297.0],
            ..Raw::default()
        };
        let d = classify(&raw);
        assert_eq!(d.count(Layer::Walls), 2);
        assert_eq!(d.count(Layer::Dimensions), 5);
        assert_eq!(d.count(Layer::Other), 4);
        assert_eq!(d.dimensions.len(), 1);
        assert_eq!(d.dimensions[0].value, 5.0);
        assert_eq!(d.texts.iter().filter(|t| t.layer == Layer::Texts).count(), 1);
    }

    #[test]
    fn a_chain_on_one_line_gives_each_value_its_piece() {
        // One dimension line from -1.5 to 101.5 (drawn past its ticks), ticks
        // and extension lines at 0, 30 and 100; "3.00" and "7.00" on it.
        let mut strokes = vec![stroke([-1.5, 0.0], [101.5, 0.0], 0.18)];
        for x in [0.0, 30.0, 100.0] {
            strokes.push(stroke([x - 1.0, -1.0], [x + 1.0, 1.0], 0.5));
            strokes.push(stroke([x, -2.0], [x, 12.0], 0.18));
        }
        let raw = Raw {
            strokes,
            texts: vec![
                RawText { at: [12.0, 1.0], height: 2.5, angle: 0.0, value: "3.00".into() },
                RawText { at: [62.0, 1.0], height: 2.5, angle: 0.0, value: "7.00".into() },
            ],
            ..Raw::default()
        };
        let d = classify(&raw);
        assert_eq!(d.dimensions.len(), 2);
        let ends = |i: usize| (d.dimensions[i].a[0], d.dimensions[i].b[0]);
        assert_eq!(ends(0), (0.0, 30.0));
        assert_eq!(ends(1), (30.0, 100.0));
        assert_eq!(d.count(Layer::Dimensions), 7);
    }

    #[test]
    fn a_filled_wall_section_is_a_wall() {
        let raw = Raw {
            strokes: vec![stroke([0.0, 50.0], [10.0, 50.0], 0.25)],
            fills: vec![Fill { rings: vec![vec![[0.0, 0.0], [100.0, 0.0], [100.0, 3.0], [0.0, 3.0]]], color: crate::pdf::BLACK, pattern: false, order: 0 }],
            ..Raw::default()
        };
        let d = classify(&raw);
        assert_eq!(d.count(Layer::Walls), 4);
        assert_eq!(d.count(Layer::Other), 1);
    }

    fn fill(color: crate::model::Rgb, w: f64, h: f64) -> Fill {
        Fill { rings: vec![vec![[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]]], color, pattern: false, order: 0 }
    }

    #[test]
    fn coloured_fills_are_hatches_and_grey_ones_walls() {
        let raw = Raw { fills: vec![fill([254, 232, 165], 50.0, 30.0), fill([128, 128, 128], 100.0, 3.0), fill([0, 0, 0], 1.0, 1.0)], ..Raw::default() };
        let d = classify(&raw);
        assert_eq!(d.hatch_count(Layer::Hatches), 2, "{:?}", d.hatches);
        assert_eq!(d.hatch_count(Layer::Walls), 1);
        assert_eq!(d.hatches[0].color, [254, 232, 165]);
        // Only the wall section has its outline on MURI.
        assert_eq!(d.count(Layer::Walls), 4);
    }

    #[test]
    fn a_pattern_is_many_short_lines_alike_side_by_side() {
        let mut strokes = Vec::new();
        // A brick pattern: 12 × 10 strokes 2 mm long, 1 mm apart…
        for i in 0..12 {
            for j in 0..10 {
                let (x, y) = (i as f64 * 2.5, 100.0 + j as f64);
                strokes.push(stroke([x, y], [x + 2.0, y], 0.18));
            }
        }
        // …and the ticks of 40 dimensions, alike but 10 mm apart.
        for i in 0..40 {
            let x = i as f64 * 10.0;
            strokes.push(stroke([x - 0.5, -0.5], [x + 0.5, 0.5], 0.18));
        }
        let d = classify(&Raw { strokes, ..Raw::default() });
        assert_eq!(d.count(Layer::Hatches), 120);
        assert_eq!(d.count(Layer::Other), 40);
    }

    #[test]
    fn walls_drawn_as_two_lines_but_not_the_treads_of_a_stair() {
        let mut strokes = vec![
            // A wall 3 mm thick, 40 mm long.
            stroke([0.0, 0.0], [40.0, 0.0], 0.2),
            stroke([0.0, 3.0], [40.0, 3.0], 0.2),
        ];
        // Six treads 3 mm apart, far from the wall.
        for k in 0..6 {
            let y = 50.0 + 3.0 * k as f64;
            strokes.push(stroke([0.0, y], [12.0, y], 0.2));
        }
        let raw = Raw { strokes, scanned: true, ..Raw::default() };
        let d = classify(&raw);
        assert_eq!(d.count(Layer::Walls), 2, "{:?}", d.lines);
        assert_eq!(d.count(Layer::Other), 6);
    }

    #[test]
    fn lines_keep_the_pen() {
        let raw = Raw { strokes: vec![Stroke { color: [200, 10, 10], ..stroke([0.0, 0.0], [10.0, 0.0], 0.35) }], ..Raw::default() };
        let d = classify(&raw);
        assert_eq!(d.lines[0].color, [200, 10, 10]);
        assert_eq!(d.lines[0].width, 0.35);
    }
}
