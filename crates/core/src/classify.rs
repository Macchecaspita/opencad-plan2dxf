// SPDX-License-Identifier: GPL-3.0-only
//! From the page's paths and texts to lines and texts on layers.
//!
//! First rules, for drawings printed from a CAD:
//! - **walls**: the filled wall sections, and the strokes drawn with the
//!   heaviest pens (clearly heavier than the next pen of the sheet);
//! - **dimensions**: the texts that are a number, the thin straight line
//!   parallel to each just below or above it, the ticks or arrows at its
//!   ends and the extension lines that leave from them;
//! - **texts**: any other text; **other**: everything else.

use crate::model::{cross, dist, dot, sub, Dimension, Drawing, Layer, Line, Text, P2};
use crate::pdf::Raw;

/// Fills smaller than this (mm² on the paper) are arrowheads and dots, not
/// wall sections.
const MIN_WALL_FILL: f64 = 3.0;
/// The wall pen is at least this much heavier than the next pen of the sheet…
const WALL_PEN_RATIO: f64 = 1.6;
/// …and at least this wide (mm).
const MIN_WALL_PEN: f64 = 0.3;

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
}

/// Classifies the content of a page.
pub fn classify(raw: &Raw) -> Drawing {
    let mut d = Drawing::default();
    let wall_pen = self::wall_pen(raw);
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
                segs.push(Seg { a: p[0], b: p[1], layer });
            }
        }
    }
    let mut wall_fills = 0;
    for f in &raw.fills {
        let area: f64 = f.rings.iter().map(|r| polygon_area(r)).sum();
        if area < MIN_WALL_FILL {
            continue;
        }
        wall_fills += 1;
        for r in &f.rings {
            for i in 0..r.len() {
                let (a, b) = (r[i], r[(i + 1) % r.len()]);
                if dist(a, b) > 1e-6 {
                    segs.push(Seg { a, b, layer: Layer::Walls });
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
        let (a, b) = (segs[i].a, segs[i].b);
        d.dimensions.push(Dimension { a, b, text: t.value.trim().to_string(), value });
        // Ticks, arrows and extension lines: thin pieces touching the ends.
        let reach = (t.height * 0.8).max(1.0);
        for s in segs.iter_mut().filter(|s| s.layer == Layer::Other) {
            let touches = [a, b].iter().any(|e| dist(s.a, *e) < reach || dist(s.b, *e) < reach || point_seg(*e, s.a, s.b) < 0.05);
            let short = dist(s.a, s.b) < 3.0 * reach;
            let v = sub(b, a);
            let w = sub(s.b, s.a);
            let across = cross(v, w).abs() / (dot(v, v).sqrt() * dot(w, w).sqrt()).max(1e-9) > 0.95;
            if touches && (short || across) {
                s.layer = Layer::Dimensions;
            }
        }
    }

    d.lines = segs.into_iter().map(|s| Line { a: s.a, b: s.b, layer: s.layer }).collect();

    if raw.strokes.is_empty() && raw.fills.is_empty() && raw.images > 0 {
        d.notes.push("La pagina contiene solo immagini: è una scansione. La lettura delle scansioni arriverà in una prossima versione.".into());
    } else if !heavy_exists && wall_fills == 0 {
        d.notes.push("Nessuna penna è nettamente più pesante delle altre: i muri non si distinguono dalla penna. Il riconoscimento delle coppie di linee parallele arriverà in una prossima versione.".into());
    }
    if raw.texts.is_empty() && !raw.strokes.is_empty() {
        d.notes.push("Il PDF non contiene testi: probabilmente le scritte sono disegnate a linee. Le quote non si possono leggere senza riconoscimento ottico (prossima versione).".into());
    }
    d
}

/// Distance of `p` from the segment `a`–`b`.
fn point_seg(p: P2, a: P2, b: P2) -> f64 {
    let v = sub(b, a);
    let l2 = dot(v, v);
    if l2 == 0.0 {
        return dist(p, a);
    }
    let t = (dot(sub(p, a), v) / l2).clamp(0.0, 1.0);
    dist(p, [a[0] + v[0] * t, a[1] + v[1] * t])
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
        Stroke { pts: vec![a, b], closed: false, width }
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
            fills: vec![Fill { rings: vec![vec![[0.0, 0.0], [1.0, 0.0], [0.5, 1.0]]] }],
            texts: vec![
                RawText { at: [45.0, -9.0], height: 2.5, angle: 0.0, value: "5.00".into() },
                RawText { at: [12.0, 14.0], height: 2.5, angle: 0.0, value: "WC".into() },
            ],
            images: 0,
            size: [420.0, 297.0],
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
    fn a_filled_wall_section_is_a_wall() {
        let raw = Raw {
            strokes: vec![stroke([0.0, 50.0], [10.0, 50.0], 0.25)],
            fills: vec![Fill { rings: vec![vec![[0.0, 0.0], [100.0, 0.0], [100.0, 3.0], [0.0, 3.0]]] }],
            ..Raw::default()
        };
        let d = classify(&raw);
        assert_eq!(d.count(Layer::Walls), 4);
        assert_eq!(d.count(Layer::Other), 1);
    }
}
