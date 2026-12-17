// SPDX-License-Identifier: GPL-3.0-only
//! The checks a surveyor makes on a drawing read from a scan.
//!
//! 1. **Values read again**: a value far from what its line measures is read
//!    the other ways the reader may have got it wrong (a "1" that is the tick
//!    of the line, figures that look alike, the comma in the wrong place).
//!    The reading taken is the one that matches the drawing, or that makes
//!    a chain of dimensions add up to its total.
//! 2. **Walls**: a wall a little thicker or thinner than the usual ones
//!    (12, 25, 30, 40 cm…) is brought to the usual thickness, moving the
//!    face that no dimension holds.

use crate::model::{dist, Dimension, Drawing, Layer, Text, Unit, P2};

/// Figures the reader takes for one another.
const LOOK_ALIKE: [(char, char); 8] = [('1', '7'), ('7', '1'), ('3', '8'), ('8', '3'), ('5', '6'), ('6', '5'), ('0', '8'), ('8', '0')];

/// Is the dimension horizontal (0), vertical (1) or neither?
fn axis(d: &Dimension) -> Option<usize> {
    let (dx, dy) = ((d.b[0] - d.a[0]).abs(), (d.b[1] - d.a[1]).abs());
    if dy <= 0.02 * dx {
        Some(0)
    } else if dx <= 0.02 * dy {
        Some(1)
    } else {
        None
    }
}

/// A chain of dimensions on one line and the dimension of its total.
struct Chain {
    members: Vec<usize>,
    total: usize,
}

/// The chains (two or more dimensions end to end on one line) whose whole
/// length is also given by another dimension. On the paper, in mm.
fn chains(dims: &[Dimension]) -> Vec<Chain> {
    chains_at(dims, 1.0)
}

/// [`chains`] on a drawing at scale `k` (1 on the paper).
fn chains_at(dims: &[Dimension], k: f64) -> Vec<Chain> {
    let same = k;
    let mut out = Vec::new();
    for ax in 0..2 {
        let on: Vec<usize> = (0..dims.len()).filter(|&i| axis(&dims[i]) == Some(ax)).collect();
        let span = |i: usize| {
            let (p, q) = (dims[i].a[ax], dims[i].b[ax]);
            (p.min(q), p.max(q))
        };
        let across = |i: usize| (dims[i].a[1 - ax] + dims[i].b[1 - ax]) / 2.0;
        let mut seen: Vec<usize> = Vec::new();
        for &i in &on {
            if seen.contains(&i) {
                continue;
            }
            // The dimensions on this line, end to end.
            let mut line: Vec<usize> = on.iter().copied().filter(|&j| (across(j) - across(i)).abs() < 1.5 * k).collect();
            seen.extend(&line);
            line.sort_by(|&p, &q| span(p).0.total_cmp(&span(q).0));
            let mut runs: Vec<Vec<usize>> = Vec::new();
            for &j in &line {
                match runs.last_mut() {
                    Some(run) if (span(*run.last().unwrap_or(&j)).1 - span(j).0).abs() < same => run.push(j),
                    _ => runs.push(vec![j]),
                }
            }
            // Every stretch of two or more pieces whose length another
            // dimension gives.
            for run in runs.iter().filter(|r| r.len() >= 2) {
                for s in 0..run.len() {
                    for e in s + 2..=run.len() {
                        let part = &run[s..e];
                        let (lo, hi) = (span(part[0]).0, span(part[part.len() - 1]).1);
                        for &t in &on {
                            if !part.contains(&t) && (span(t).0 - lo).abs() < same && (span(t).1 - hi).abs() < same {
                                out.push(Chain { members: part.to_vec(), total: t });
                            }
                        }
                    }
                }
            }
        }
    }
    out
}

/// The value of a text as written (without the "m"), in `unit`.
fn value_of(rest: &str, said_m: bool, unit: Unit) -> Option<f64> {
    let t = rest.replace(',', ".");
    if t.is_empty() || !t.chars().all(|c| c.is_ascii_digit() || c == '.') || t.matches('.').count() > 1 || t.starts_with('.') || t.ends_with('.') {
        return None;
    }
    let v: f64 = t.parse().ok()?;
    // On a sheet in metres a whole number without the "m" is centimetres.
    Some(if unit == Unit::Metres && !said_m && !t.contains('.') { v / 100.0 } else { v })
}

/// The other ways the reader may have got `rest` wrong.
fn other_readings(rest: &str) -> Vec<String> {
    let c: Vec<char> = rest.chars().collect();
    let mut out = Vec::new();
    // A "1" in front or at the end: the tick of the dimension line.
    if c.len() > 1 && c[0] == '1' && c[1].is_ascii_digit() {
        out.push(c[1..].iter().collect());
    }
    if c.len() > 1 && c[c.len() - 1] == '1' && c[c.len() - 2].is_ascii_digit() {
        out.push(c[..c.len() - 1].iter().collect());
    }
    // One figure taken for another.
    for (i, &ch) in c.iter().enumerate() {
        for &(from, to) in &LOOK_ALIKE {
            if ch == from {
                let mut v = c.clone();
                v[i] = to;
                out.push(v.into_iter().collect());
            }
        }
    }
    // The comma one place off.
    if let Some(at) = c.iter().position(|&ch| ch == ',' || ch == '.') {
        let digits: Vec<char> = c.iter().copied().filter(|ch| ch.is_ascii_digit()).collect();
        for to in [at.wrapping_sub(1), at + 1] {
            if to >= 1 && to < digits.len() {
                let mut v = digits.clone();
                v.insert(to, ',');
                out.push(v.into_iter().collect());
            }
        }
    }
    out.retain(|r| r != rest);
    out
}

/// Reads again the values that do not match their line. `scale` and `unit`
/// as found; the drawing still on the paper. Returns, for each value read
/// again, the text before and after.
pub fn reread(dims: &mut [Dimension], texts: &mut [Text], scale: f64, unit: Unit) -> Vec<(String, String)> {
    let chains = chains(dims);
    let mut done = Vec::new();
    for i in 0..dims.len() {
        let paper = dist(dims[i].a, dims[i].b);
        if paper < 0.5 || dims[i].value <= 0.0 {
            continue;
        }
        let measured = paper * scale / unit.mm();
        let off = |v: f64| (v - measured).abs() / measured;
        if off(dims[i].value) <= 0.06 {
            continue;
        }
        let Some(shown) = texts.get(dims[i].label).map(|t| t.value.clone()) else { continue };
        let (prefix, rest) = match shown.find(|c: char| c.is_ascii_digit()) {
            Some(p) => shown.split_at(p),
            None => continue,
        };
        let said_m = prefix.contains(['m', 'M']);
        // Does the chain add up with this value? (None: no chain to check.)
        let adds_up = |v: f64| -> Option<bool> {
            let tol = 15.0 / unit.mm();
            let mut any = None;
            for c in chains.iter().filter(|c| c.total == i || c.members.contains(&i)) {
                let val = |j: usize| if j == i { v } else { dims[j].value };
                let sum: f64 = c.members.iter().map(|&j| val(j)).sum();
                let ok = (sum - val(c.total)).abs() <= tol;
                any = Some(any.unwrap_or(false) || ok);
            }
            any
        };
        // Already adding up: the drawing is wrong, not the reading.
        if adds_up(dims[i].value) == Some(true) {
            continue;
        }
        let mut best: Option<(f64, String, f64)> = None;
        for r in other_readings(rest) {
            let Some(v) = value_of(&r, said_m, unit) else { continue };
            if v <= 0.0 {
                continue;
            }
            let e = off(v);
            // Matching the drawing closely, or the chain and the drawing
            // roughly.
            let chain = adds_up(v) == Some(true);
            let good = e <= 0.03 || (chain && e <= 0.10);
            let rank = e - if chain { 1.0 } else { 0.0 };
            if good && best.as_ref().is_none_or(|b| rank < b.0) {
                best = Some((rank, r, v));
            }
        }
        if let Some((_, r, v)) = best {
            let new = format!("{prefix}{r}");
            if let Some(t) = texts.get_mut(dims[i].label) {
                t.value = new.clone();
            }
            dims[i].value = v;
            dims[i].text = format!("{v}");
            done.push((shown, new));
        }
    }
    done
}

/// A dimension measures from the face of a wall: each end of a dimension
/// (the drawing still on the paper, in mm) within `reach` of a wall face
/// across it is moved onto that face, the nearest. Returns how many ends.
pub fn dims_to_walls(d: &mut Drawing, reach: f64) -> usize {
    let mut moved = 0;
    for k in 0..d.dimensions.len() {
        let Some(ax) = axis(&d.dimensions[k]) else { continue };
        let (a, b) = (d.dimensions[k].a, d.dimensions[k].b);
        for end in 0..2 {
            let p = if end == 0 { a } else { b };
            // Faces of walls across the dimension: level ones for a vertical
            // dimension, plumb for a level one.
            // The face of the building rather than a step or a sill beside
            // it: a short face counts as farther.
            let long = 0.3 * dist(a, b);
            let best = d
                .lines
                .iter()
                .filter(|l| matches!(l.layer, Layer::Walls | Layer::ThinWalls) && (l.a[ax] - l.b[ax]).abs() < 0.05 && dist(l.a, l.b) > 3.0)
                .map(|l| (l.a[ax] - p[ax], dist(l.a, l.b) < long))
                .filter(|(g, _)| g.abs() <= reach && g.abs() > 0.02)
                .min_by(|x, y| (x.0.abs() + if x.1 { reach } else { 0.0 }).total_cmp(&(y.0.abs() + if y.1 { reach } else { 0.0 })))
                .map(|x| x.0);
            if let Some(g) = best {
                let dm = &mut d.dimensions[k];
                if end == 0 {
                    dm.a[ax] += g;
                } else {
                    dm.b[ax] += g;
                }
                moved += 1;
            }
        }
    }
    moved
}

/// The chains whose pieces do not add up to their total (more than 1 cm
/// off): the total goes to be checked. Returns a line for each.
pub fn chain_sums(d: &mut Drawing, unit: Unit) -> Vec<String> {
    let mut out = Vec::new();
    let k = d.report.scale * if d.report.in_metres { 0.001 } else { 1.0 };
    for c in chains_at(&d.dimensions, k) {
        // The whole run only: from the first piece to the last.
        let sum: f64 = c.members.iter().map(|&i| d.dimensions[i].value).sum();
        let total = d.dimensions[c.total].value;
        if ((sum - total) * unit.mm()).abs() <= 10.0 {
            continue;
        }
        let parts: Vec<String> = c.members.iter().map(|&i| d.texts.get(d.dimensions[i].label).map_or(String::new(), |t| t.value.clone())).collect();
        let tt = d.texts.get(d.dimensions[c.total].label).map_or(String::new(), |t| t.value.clone());
        let line = format!("{} = {} invece di {tt}", parts.join(" + "), fmt(sum));
        if !out.contains(&line) {
            if let Some(t) = d.texts.get_mut(d.dimensions[c.total].label) {
                t.layer = Layer::Check;
            }
            out.push(line);
        }
    }
    out
}

/// The thickness of the walls once their faces are set: a dimension under
/// 80 cm within 3 cm of its value is right, otherwise to be checked.
pub fn recheck_thickness(d: &mut Drawing, unit: Unit) {
    for k in 0..d.dimensions.len() {
        let m = &d.dimensions[k];
        let want = m.value * unit.mm();
        if want >= 800.0 {
            continue;
        }
        let ok = (dist(m.a, m.b) - want).abs() <= 30.0;
        if let Some(t) = d.texts.get_mut(m.label) {
            t.layer = if ok { Layer::Dimensions } else { Layer::Check };
        }
    }
}

/// A value as written on a sheet in metres: two decimals, a comma.
fn fmt(v: f64) -> String {
    format!("{v:.2}").replace('.', ",")
}

/// The usual thicknesses of walls, in mm (when the sheet does not say).
pub const THICKNESS: [f64; 7] = [100.0, 150.0, 200.0, 300.0, 400.0, 500.0, 600.0];

/// The two faces of each wall, across axis `ax`: (line, place, reach) of
/// the face and of the face beyond it, and the thickness.
type Face = (usize, f64, f64, f64);
fn wall_pairs(d: &Drawing, ax: usize) -> Vec<(Face, Face)> {
    let faces: Vec<Face> = d
        .lines
        .iter()
        .enumerate()
        .filter(|(_, l)| matches!(l.layer, Layer::Walls | Layer::ThinWalls) && (l.a[ax] - l.b[ax]).abs() < 0.5 && dist(l.a, l.b) >= 300.0)
        .map(|(i, l)| (i, l.a[ax], l.a[1 - ax].min(l.b[1 - ax]), l.a[1 - ax].max(l.b[1 - ax])))
        .collect();
    let mut out = Vec::new();
    for &f in &faces {
        // The other face of the wall: the nearest face beyond, alongside.
        let other = faces
            .iter()
            .filter(|o| o.1 > f.1 + 1.0 && o.1 - f.1 <= 750.0 && o.3.min(f.3) - o.2.max(f.2) >= 300.0)
            .min_by(|p, q| p.1.total_cmp(&q.1));
        if let Some(&o) = other {
            out.push((f, o));
        }
    }
    out
}

/// Brings the walls (the drawing at real size, in mm) to the thicknesses in
/// `usual` (mm), moving the face that no dimension holds, and with it the
/// ends of the lines meeting that face; then puts the faces of the walls
/// up to 15 cm on the thin walls layer. Returns the faces moved and the
/// lines made thin.
pub fn wall_thickness(d: &mut Drawing, usual: &[f64]) -> (usize, usize) {
    let mut moves: Vec<(usize, f64, (f64, f64), f64)> = Vec::new();
    for ax in 0..2 {
        let held = |c: f64| d.dimensions.iter().any(|dm| axis(dm) == Some(ax) && ((dm.a[ax] - c).abs() < 5.0 || (dm.b[ax] - c).abs() < 5.0));
        for ((_, c, lo, hi), (_, c2, lo2, hi2)) in wall_pairs(d, ax) {
            let g = c2 - c;
            let t = usual.iter().copied().min_by(|p, q| (p - g).abs().total_cmp(&(q - g).abs())).unwrap_or(g);
            if (g - t).abs() < 2.0 || (g - t).abs() > 30.0 {
                continue;
            }
            // Move the face no dimension holds (the shorter, if neither is).
            let (from, to, reach) = match (held(c), held(c2)) {
                (true, true) => continue,
                (true, false) => (c2, c + t, (lo2, hi2)),
                (false, true) => (c, c2 - t, (lo, hi)),
                (false, false) if hi2 - lo2 <= hi - lo => (c2, c + t, (lo2, hi2)),
                (false, false) => (c, c2 - t, (lo, hi)),
            };
            if !moves.iter().any(|m| m.0 == ax && (m.1 - from).abs() < 0.5 && m.2 .0 < reach.1 && m.2 .1 > reach.0) {
                moves.push((ax, from, reach, to));
            }
        }
    }
    for &(ax, from, (lo, hi), to) in &moves {
        for l in d.lines.iter_mut().filter(|l| l.layer != Layer::Texts) {
            for p in [&mut l.a, &mut l.b] {
                if (p[ax] - from).abs() < 0.5 && p[1 - ax] >= lo - 100.0 && p[1 - ax] <= hi + 100.0 {
                    p[ax] = to;
                }
            }
        }
    }
    // The thin walls.
    let mut thin = vec![false; d.lines.len()];
    for ax in 0..2 {
        for ((i, c, ..), (j, c2, ..)) in wall_pairs(d, ax) {
            if c2 - c <= 155.0 {
                thin[i] = true;
                thin[j] = true;
            }
        }
    }
    let mut made = 0;
    for (l, t) in d.lines.iter_mut().zip(thin) {
        if t && l.layer == Layer::Walls {
            l.layer = Layer::ThinWalls;
            made += 1;
        }
    }
    (moves.len(), made)
}

/// Closes the walls at the openings (the drawing at real size, in mm): where
/// both faces of a wall end, free (not against another wall), their ends are
/// brought level with each other and joined by a line, as a CAD drawing has
/// them. Returns how many ends.
pub fn close_wall_ends(d: &mut Drawing) -> usize {
    let is_wall = |l: &crate::model::Line| matches!(l.layer, Layer::Walls | Layer::ThinWalls);
    let mut closed = 0;
    for ax in 0..2 {
        for ((i, c, lo, hi), (j, c2, lo2, hi2)) in wall_pairs(d, ax) {
            let g = c2 - c;
            for (e1, e2) in [(lo, lo2), (hi, hi2)] {
                if (e1 - e2).abs() > 300.0_f64.max(g) {
                    continue;
                }
                let p1 = at(ax, c, e1);
                let p2 = at(ax, c2, e2);
                // Against another wall (a corner, a T): not an opening.
                let against = |p: P2, me: usize| {
                    d.lines.iter().enumerate().any(|(k, m)| {
                        k != me && k != i && k != j && is_wall(m) && (m.a[ax] - m.b[ax]).abs() > 0.5 && seg_dist(p, m.a, m.b) < 30.0
                    })
                };
                if against(p1, i) || against(p2, j) {
                    continue;
                }
                // Level with each other: the end further out comes back (the
                // wall ends where its shorter face does).
                let outward = if e1 == lo { e1.max(e2) } else { e1.min(e2) };
                let n1 = at(ax, c, outward);
                let n2 = at(ax, c2, outward);
                for l in d.lines.iter_mut().filter(|l| l.layer != Layer::Texts) {
                    for p in [&mut l.a, &mut l.b] {
                        if dist(*p, p1) < 1.0 {
                            *p = n1;
                        } else if dist(*p, p2) < 1.0 {
                            *p = n2;
                        }
                    }
                }
                // The line closing it.
                let has = d.lines.iter().any(|l| (dist(l.a, n1) < 30.0 && dist(l.b, n2) < 30.0) || (dist(l.a, n2) < 30.0 && dist(l.b, n1) < 30.0));
                if !has {
                    let layer = d.lines[i].layer;
                    d.lines.push(crate::model::Line { width: d.lines[i].width, color: d.lines[i].color, ..crate::model::Line::new(n1, n2, layer) });
                }
                closed += 1;
            }
        }
    }
    closed
}

/// The other face of a wall left on the other layer: a long line (2 m or
/// more) beside a wall face, a wall's thickness away (5 to 60 cm), along
/// most of its length, with nothing between them. At real size, in mm.
/// Returns how many lines became walls.
pub fn wall_partners(d: &mut Drawing) -> usize {
    let mut made = Vec::new();
    for ax in 0..2 {
        let plumb = |l: &crate::model::Line| (l.a[ax] - l.b[ax]).abs() < 0.5;
        let span = |l: &crate::model::Line| (l.a[1 - ax].min(l.b[1 - ax]), l.a[1 - ax].max(l.b[1 - ax]));
        for (i, l) in d.lines.iter().enumerate() {
            if !matches!(l.layer, Layer::Other | Layer::Dimensions) || !plumb(l) || dist(l.a, l.b) < 2000.0 {
                continue;
            }
            // A line on the dimensions layer that no dimension runs along is
            // the face of a wall the extension lines touch.
            if l.layer == Layer::Dimensions
                && d.dimensions.iter().any(|m| (m.a[ax] - l.a[ax]).abs() < 50.0 && (m.b[ax] - l.a[ax]).abs() < 50.0)
            {
                continue;
            }
            let (lo, hi) = span(l);
            let c = l.a[ax];
            // The nearest line alongside, on each side.
            let mut nearest: Option<(f64, Layer)> = None;
            for m in d.lines.iter().filter(|m| plumb(m) && !matches!(m.layer, Layer::Texts | Layer::Dimensions | Layer::Check)) {
                let (mlo, mhi) = span(m);
                let g = (m.a[ax] - c).abs();
                if g < 1.0 || mhi.min(hi) - mlo.max(lo) < 0.6 * (hi - lo).min(mhi - mlo) {
                    continue;
                }
                if nearest.is_none_or(|n| g < n.0) {
                    nearest = Some((g, m.layer));
                }
            }
            if let Some((g, Layer::Walls | Layer::ThinWalls)) = nearest {
                if (50.0..=600.0).contains(&g) {
                    made.push(i);
                }
            }
        }
    }
    for &i in &made {
        d.lines[i].layer = Layer::Walls;
    }
    made.len()
}

/// The corners cut by the tracing: a short slanting line (up to `reach` mm)
/// from the end of a plumb line to the end of a level one is taken out, and
/// the two lines meet square. At real size. Returns how many corners.
pub fn square_corners(d: &mut Drawing, reach: f64) -> usize {
    let n = d.lines.len();
    let mut gone = vec![false; n];
    let mut done = 0;
    for s in 0..n {
        let sl = &d.lines[s];
        let (dx, dy) = ((sl.b[0] - sl.a[0]).abs(), (sl.b[1] - sl.a[1]).abs());
        let len = dist(sl.a, sl.b);
        if gone[s] || matches!(sl.layer, Layer::Texts | Layer::Dimensions | Layer::Check) || len > reach || dx.min(dy) < 0.5 {
            continue;
        }
        let (pa, pb) = (sl.a, sl.b);
        // The line ending at `p`, plumb (ax = 0) or level (ax = 1).
        let ending = |p: P2, ax: usize| {
            (0..n).find(|&k| {
                let l = &d.lines[k];
                k != s && !gone[k] && l.layer != Layer::Texts && (l.a[ax] - l.b[ax]).abs() < 0.5 && dist(l.a, l.b) > len && (dist(l.a, p) < 5.0 || dist(l.b, p) < 5.0)
            })
        };
        for (p, q) in [(pa, pb), (pb, pa)] {
            let (Some(v), Some(h)) = (ending(p, 0), ending(q, 1)) else { continue };
            let corner = [d.lines[v].a[0], d.lines[h].a[1]];
            for (k, e) in [(v, p), (h, q)] {
                let l = &mut d.lines[k];
                if dist(l.a, e) < 5.0 {
                    l.a = corner;
                } else {
                    l.b = corner;
                }
            }
            gone[s] = true;
            done += 1;
            break;
        }
    }
    let mut k = 0;
    d.lines.retain(|_| {
        k += 1;
        !gone[k - 1]
    });
    done
}

/// The point at `c` across axis `ax` and `e` along the other.
fn at(ax: usize, c: f64, e: f64) -> P2 {
    if ax == 0 { [c, e] } else { [e, c] }
}

fn seg_dist(p: P2, a: P2, b: P2) -> f64 {
    let w = [b[0] - a[0], b[1] - a[1]];
    let l2 = w[0] * w[0] + w[1] * w[1];
    let t = if l2 > 0.0 { (((p[0] - a[0]) * w[0] + (p[1] - a[1]) * w[1]) / l2).clamp(0.0, 1.0) } else { 0.0 };
    dist(p, [a[0] + w[0] * t, a[1] + w[1] * t])
}

/// The steps of the stairs (the drawing at real size, in mm): four or more
/// lines alike, side by side, a step apart (20 to 40 cm), as long as a
/// flight is wide (70 to 160 cm). They go on the stairs layer. Returns how
/// many.
pub fn stairs(d: &mut Drawing) -> usize {
    let mut made = vec![false; d.lines.len()];
    for ax in 0..2 {
        // Lines across axis `ax` (level when ax = 1), with their place and
        // reach.
        let mut ls: Vec<(usize, f64, f64, f64)> = d
            .lines
            .iter()
            .enumerate()
            .filter(|(_, l)| matches!(l.layer, Layer::Other | Layer::Walls | Layer::ThinWalls) && (l.a[ax] - l.b[ax]).abs() < 0.5)
            .map(|(i, l)| (i, l.a[ax], l.a[1 - ax].min(l.b[1 - ax]), l.a[1 - ax].max(l.b[1 - ax])))
            .filter(|t| (700.0..=1600.0).contains(&(t.3 - t.2)))
            .collect();
        ls.sort_by(|p, q| p.1.total_cmp(&q.1));
        let mut used = vec![false; ls.len()];
        for s in 0..ls.len() {
            if used[s] {
                continue;
            }
            // A run of lines alike, one step after the other.
            let mut run = vec![s];
            let mut step: Option<f64> = None;
            for k in s + 1..ls.len() {
                let last = ls[*run.last().unwrap_or(&s)];
                let o = ls[k];
                let g = o.1 - last.1;
                if g < 1.0 {
                    continue;
                }
                if g > 420.0 {
                    break;
                }
                let alike = (o.2 - last.2).abs() < 100.0 && (o.3 - last.3).abs() < 100.0;
                let even = step.is_none_or(|st| (g - st).abs() < 0.15 * st);
                if alike && (200.0..=400.0).contains(&g) && even {
                    step = Some(step.map_or(g, |st| (st + g) / 2.0));
                    run.push(k);
                }
            }
            if run.len() >= 4 {
                for &k in &run {
                    used[k] = true;
                    made[ls[k].0] = true;
                }
            }
        }
    }
    let mut n = 0;
    for (l, m) in d.lines.iter_mut().zip(made) {
        if m {
            l.layer = Layer::Stairs;
            n += 1;
        }
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Line;

    fn dim(a: P2, b: P2, value: f64, label: usize) -> Dimension {
        Dimension { a, b, text: format!("{value}"), value, label }
    }

    fn text(v: &str) -> Text {
        Text { at: [0.0, 0.0], height: 2.5, angle: 0.0, value: v.into(), layer: Layer::Dimensions }
    }

    #[test]
    fn a_tick_read_as_a_one_is_left_out() {
        // 1:100, in metres: "11,40" on a line 14 mm long is 1,40.
        let mut dims = vec![dim([0.0, 0.0], [14.0, 0.0], 11.4, 0)];
        let mut texts = vec![text("11,40")];
        let done = reread(&mut dims, &mut texts, 100.0, Unit::Metres);
        assert_eq!(done, vec![("11,40".to_string(), "1,40".to_string())]);
        assert_eq!(dims[0].value, 1.4);
        assert_eq!(texts[0].value, "1,40");
    }

    #[test]
    fn the_chain_says_which_reading() {
        // 3,00 + 7,00 = 10,00, the 7 read as 1 and drawn a bit short (6.6 m).
        let mut dims = vec![dim([0.0, 0.0], [30.0, 0.0], 3.0, 0), dim([30.0, 0.0], [96.0, 0.0], 1.0, 1), dim([0.0, -8.0], [96.0, -8.0], 10.0, 2)];
        let mut texts = vec![text("m.3,00"), text("m.1,00"), text("m.10,00")];
        let done = reread(&mut dims, &mut texts, 100.0, Unit::Metres);
        assert_eq!(done, vec![("m.1,00".to_string(), "m.7,00".to_string())]);
    }

    #[test]
    fn a_value_far_from_any_reading_stays() {
        let mut dims = vec![dim([0.0, 0.0], [47.0, 0.0], 1.4, 0)];
        let mut texts = vec![text("1,40")];
        assert!(reread(&mut dims, &mut texts, 100.0, Unit::Metres).is_empty());
        assert_eq!(dims[0].value, 1.4);
    }

    #[test]
    fn a_wall_drawn_38_cm_becomes_40() {
        // Faces at x = 0 (held by a dimension) and x = 380; a partition
        // meets the inner face.
        let mut d = Drawing {
            lines: vec![
                Line::new([0.0, 0.0], [0.0, 3000.0], Layer::Walls),
                Line::new([380.0, 0.0], [380.0, 3000.0], Layer::Walls),
                Line::new([380.0, 1500.0], [2000.0, 1500.0], Layer::Walls),
            ],
            dimensions: vec![dim([0.0, -500.0], [4000.0, -500.0], 4.0, 0)],
            ..Drawing::default()
        };
        assert_eq!(wall_thickness(&mut d, &THICKNESS).0, 1);
        assert_eq!(d.lines[0].a[0], 0.0);
        assert_eq!((d.lines[1].a[0], d.lines[1].b[0]), (400.0, 400.0));
        assert_eq!(d.lines[2].a[0], 400.0);
    }

    #[test]
    fn a_cut_corner_is_made_square_and_the_outer_face_is_a_wall() {
        let mut d = Drawing {
            lines: vec![
                Line::new([0.0, 0.0], [0.0, 4950.0], Layer::Other),
                Line::new([400.0, 0.0], [400.0, 4600.0], Layer::Walls),
                Line::new([0.0, 4950.0], [400.0, 5000.0], Layer::Other),
                Line::new([400.0, 5000.0], [4000.0, 5000.0], Layer::Walls),
            ],
            ..Drawing::default()
        };
        assert_eq!(square_corners(&mut d, 600.0), 1);
        assert_eq!(d.lines.len(), 3);
        assert_eq!(d.lines[0].b, [0.0, 5000.0]);
        assert_eq!(d.lines[2].a, [0.0, 5000.0]);
        assert_eq!(wall_partners(&mut d), 1);
        assert_eq!(d.lines[0].layer, Layer::Walls);
    }

    #[test]
    fn a_wall_at_a_door_is_closed_square() {
        // A wall 10 cm thick ending at a door, its faces ending 6 cm apart.
        let mut d = Drawing {
            lines: vec![Line::new([0.0, 0.0], [0.0, 2000.0], Layer::ThinWalls), Line::new([100.0, 0.0], [100.0, 2060.0], Layer::ThinWalls)],
            ..Drawing::default()
        };
        assert_eq!(close_wall_ends(&mut d), 2);
        assert_eq!(d.lines[1].b, [100.0, 2000.0]);
        assert!(d.lines.iter().any(|l| l.a == [0.0, 2000.0] && l.b == [100.0, 2000.0]));
    }

    #[test]
    fn a_partition_is_thin_and_steps_are_stairs() {
        let mut d = Drawing {
            lines: vec![Line::new([0.0, 0.0], [0.0, 3000.0], Layer::Walls), Line::new([100.0, 0.0], [100.0, 3000.0], Layer::Walls)],
            ..Drawing::default()
        };
        for k in 0..6 {
            let y = 5000.0 + 300.0 * f64::from(k);
            d.lines.push(Line::new([1000.0, y], [2000.0, y], Layer::Other));
        }
        assert_eq!(wall_thickness(&mut d, &THICKNESS).1, 2);
        assert_eq!(d.lines[0].layer, Layer::ThinWalls);
        assert_eq!(stairs(&mut d), 6);
        assert!(d.lines[2..].iter().all(|l| l.layer == Layer::Stairs));
    }
}
