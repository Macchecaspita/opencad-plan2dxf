// SPDX-License-Identifier: GPL-3.0-only
//! Redraws the lines of a scan as a CAD drawing would have them, instead of
//! tracing the ink as it is: lines nearly level or plumb made exactly so,
//! the pieces of one line made one line, lines meant to be in line put on
//! the same coordinate, and the corners and joints of the walls closed.
//! Everything is on the paper, in millimetres, before the drawing is fitted
//! to its dimensions.

use crate::model::{dist, Drawing, Layer, Line, P2};

/// A line within this angle (degrees) of level or plumb is made so.
const SQUARE: f64 = 3.0;
/// Pieces of one line: this far apart across (mm)…
const IN_LINE: f64 = 0.5;
/// …and with at most this gap between them (mm).
const GAP: f64 = 1.2;
/// Lines meant to share a coordinate: this far apart at most (mm).
const ALIGN: f64 = 0.4;
/// A wall stopping this short of (or this far past) another wall it meets
/// is made to meet it exactly (mm).
const JOINT: f64 = 1.5;

/// What [`tidy`] did, for the notes.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Tidied {
    pub squared: usize,
    pub merged: usize,
    pub joined: usize,
    /// Scraps and curls of the pen left out.
    pub dropped: usize,
}

/// A piece of ink no longer than this (mm), alone or hanging from the end
/// of a line, is a scrap or a curl of the pen.
const SCRAP: f64 = 1.2;
/// A loose group of lines this small (mm across) is a scrap.
const SCRAP_GROUP: f64 = 2.0;
/// Any line ending this near another (mm) is made to meet it.
const MEET: f64 = 0.8;

/// The lines tidied are all but the strokes of the words (which are
/// drawn as they are).
fn tidied(l: &Line) -> bool {
    l.layer != Layer::Texts
}

pub fn tidy(d: &mut Drawing) -> Tidied {
    let mut out = Tidied::default();
    // 1. Level and plumb.
    for l in d.lines.iter_mut().filter(|l| tidied(l)) {
        let (dx, dy) = (l.b[0] - l.a[0], l.b[1] - l.a[1]);
        if dx == 0.0 || dy == 0.0 {
            continue;
        }
        let ang = dy.atan2(dx).to_degrees().rem_euclid(180.0);
        let m = [(l.a[0] + l.b[0]) / 2.0, (l.a[1] + l.b[1]) / 2.0];
        let half = dist(l.a, l.b) / 2.0;
        if ang < SQUARE || ang > 180.0 - SQUARE {
            let s = dx.signum();
            l.a = [m[0] - s * half, m[1]];
            l.b = [m[0] + s * half, m[1]];
            out.squared += 1;
        } else if (ang - 90.0).abs() < SQUARE {
            let s = dy.signum();
            l.a = [m[0], m[1] - s * half];
            l.b = [m[0], m[1] + s * half];
            out.squared += 1;
        }
    }
    // 2 and 3, for level lines and then plumb ones (the other way round).
    for plumb in [false, true] {
        let flip = |p: P2| if plumb { [p[1], p[0]] } else { p };
        let mut level: Vec<usize> = (0..d.lines.len())
            .filter(|&i| {
                let l = &d.lines[i];
                tidied(l) && if plumb { l.a[0] == l.b[0] && l.a[1] != l.b[1] } else { l.a[1] == l.b[1] && l.a[0] != l.b[0] }
            })
            .collect();
        // Turned so the line runs along x: (y, x0, x1).
        let key = |l: &Line| {
            let (a, b) = (flip(l.a), flip(l.b));
            (a[1], a[0].min(b[0]), a[0].max(b[0]))
        };
        // 3. Lines meant to be in line: one coordinate, the mean weighted
        // by length. Grouped by the coordinate, in runs of close values.
        level.sort_by(|&i, &j| key(&d.lines[i]).0.total_cmp(&key(&d.lines[j]).0));
        let mut k = 0;
        while k < level.len() {
            let mut e = k + 1;
            while e < level.len() && key(&d.lines[level[e]]).0 - key(&d.lines[level[e - 1]]).0 <= ALIGN / 2.0 {
                e += 1;
            }
            let group = &level[k..e];
            let span = key(&d.lines[group[e - k - 1]]).0 - key(&d.lines[group[0]]).0;
            if group.len() > 1 && span <= ALIGN {
                let (mut sw, mut sy) = (0.0, 0.0);
                for &i in group {
                    let (y, x0, x1) = key(&d.lines[i]);
                    sw += x1 - x0;
                    sy += y * (x1 - x0);
                }
                let y = sy / sw;
                for &i in group {
                    let l = &mut d.lines[i];
                    if plumb {
                        l.a[0] = y;
                        l.b[0] = y;
                    } else {
                        l.a[1] = y;
                        l.b[1] = y;
                    }
                }
            }
            k = e;
        }
        // 2. The pieces of one line, on one layer, made one line.
        let mut gone = vec![false; d.lines.len()];
        level.sort_by(|&i, &j| {
            let (ki, kj) = (key(&d.lines[i]), key(&d.lines[j]));
            ki.0.total_cmp(&kj.0).then(ki.1.total_cmp(&kj.1))
        });
        for a in 0..level.len() {
            let i = level[a];
            if gone[i] {
                continue;
            }
            loop {
                let (y, mut x0, mut x1) = key(&d.lines[i]);
                let mut grew = false;
                for &j in &level[a + 1..] {
                    // One layer; a piece of a wall left out of its pair is of
                    // the wall.
                    let (li, lj) = (d.lines[i].layer, d.lines[j].layer);
                    let joins = li == lj || matches!((li, lj), (Layer::Walls, Layer::Other) | (Layer::Other, Layer::Walls));
                    if gone[j] || !joins {
                        continue;
                    }
                    let (yj, j0, j1) = key(&d.lines[j]);
                    if yj - y > IN_LINE {
                        break;
                    }
                    if (yj - y).abs() <= IN_LINE && j0 <= x1 + GAP && j1 >= x0 - GAP {
                        if lj == Layer::Walls {
                            d.lines[i].layer = Layer::Walls;
                        }
                        x0 = x0.min(j0);
                        x1 = x1.max(j1);
                        gone[j] = true;
                        grew = true;
                        out.merged += 1;
                    }
                }
                let l = &mut d.lines[i];
                let (a0, b0) = (flip([x0, y]), flip([x1, y]));
                l.a = a0;
                l.b = b0;
                if !grew {
                    break;
                }
            }
        }
        let mut n = 0;
        d.lines.retain(|_| {
            n += 1;
            !gone[n - 1]
        });
    }
    // Scraps: a tiny piece hanging free or from an end, a small loose group.
    out.dropped += drop_scraps(d);
    // 4. The walls meeting each other: an end near another wall (its line
    // or its stretch) moved onto it.
    let walls: Vec<usize> = (0..d.lines.len()).filter(|&i| d.lines[i].layer == Layer::Walls).collect();
    for &i in &walls {
        for end in 0..2 {
            let (la, lb) = (d.lines[i].a, d.lines[i].b);
            let (p, q) = if end == 0 { (la, lb) } else { (lb, la) };
            let plumb = p[0] == q[0];
            let level = p[1] == q[1];
            if !plumb && !level {
                continue;
            }
            // The other walls across this one, near this end.
            let mut best: Option<(f64, P2)> = None;
            for &j in &walls {
                if j == i {
                    continue;
                }
                let m = &d.lines[j];
                let at = if plumb && m.a[1] == m.b[1] {
                    // A level wall: meets at its y.
                    let (x0, x1) = (m.a[0].min(m.b[0]), m.a[0].max(m.b[0]));
                    (p[0] >= x0 - JOINT && p[0] <= x1 + JOINT).then_some([p[0], m.a[1]])
                } else if level && m.a[0] == m.b[0] {
                    let (y0, y1) = (m.a[1].min(m.b[1]), m.a[1].max(m.b[1]));
                    (p[1] >= y0 - JOINT && p[1] <= y1 + JOINT).then_some([m.a[0], p[1]])
                } else {
                    None
                };
                let Some(x) = at else { continue };
                let moved = dist(p, x);
                // Not past the other end, and not onto a wall beyond.
                let toward = (x[0] - q[0]) * (p[0] - q[0]) + (x[1] - q[1]) * (p[1] - q[1]) > 0.0;
                if moved > 0.0 && moved <= JOINT && toward && best.is_none_or(|b| moved < b.0) {
                    best = Some((moved, x));
                }
            }
            // (At a corner both walls move their end: they meet.)
            if let Some((_, x)) = best {
                let l = &mut d.lines[i];
                if end == 0 {
                    l.a = x;
                } else {
                    l.b = x;
                }
                out.joined += 1;
            }
        }
    }
    // 5. Every line (but the strokes of the words) ending near another meets
    // it exactly, moving along its own way.
    out.joined += meet(d, |l| l.layer != Layer::Texts, MEET);
    out
}

/// Moves the ends of the lines `which` picks onto the line nearest to them
/// (within `tol`), along their own way, so that they meet exactly.
fn meet(d: &mut Drawing, which: impl Fn(&Line) -> bool, tol: f64) -> usize {
    let idx: Vec<usize> = (0..d.lines.len()).filter(|&i| which(&d.lines[i])).collect();
    let mut moved = 0;
    for &i in &idx {
        for end in 0..2 {
            let (a, b) = (d.lines[i].a, d.lines[i].b);
            let (p, q) = if end == 0 { (a, b) } else { (b, a) };
            let len = dist(p, q);
            if len < 1e-9 {
                continue;
            }
            let u = [(p[0] - q[0]) / len, (p[1] - q[1]) / len];
            let mut best: Option<(f64, P2)> = None;
            for &j in &idx {
                if j == i {
                    continue;
                }
                let m = &d.lines[j];
                let w = [m.b[0] - m.a[0], m.b[1] - m.a[1]];
                let wl = (w[0] * w[0] + w[1] * w[1]).sqrt();
                if wl < 1e-9 {
                    continue;
                }
                // Already touching: an end on it, or on one of its ends.
                let cr = u[0] * w[1] - u[1] * w[0];
                if (cr / wl).abs() < 0.2 {
                    // Nearly parallel: the ends close together meet.
                    for e in [m.a, m.b] {
                        let g = dist(p, e);
                        if g > 1e-9 && g <= tol && best.is_none_or(|bb| g < bb.0) {
                            // Only an end in line with this one, moved along.
                            let off = ((e[0] - q[0]) * u[1] - (e[1] - q[1]) * u[0]).abs();
                            if off < 0.2 {
                                let t = (e[0] - q[0]) * u[0] + (e[1] - q[1]) * u[0 + 1];
                                best = Some((g, [q[0] + u[0] * t, q[1] + u[1] * t]));
                            }
                        }
                    }
                    continue;
                }
                // Where this line's way meets m's line.
                let t = ((m.a[0] - q[0]) * w[1] - (m.a[1] - q[1]) * w[0]) / cr;
                let x = [q[0] + u[0] * t, q[1] + u[1] * t];
                let g = (t - len).abs();
                if g < 1e-9 || g > tol || t <= 0.0 {
                    continue;
                }
                // On m (or within reach of its ends).
                let s = ((x[0] - m.a[0]) * w[0] + (x[1] - m.a[1]) * w[1]) / (wl * wl);
                if s < -tol / wl || s > 1.0 + tol / wl {
                    continue;
                }
                if best.is_none_or(|bb| g < bb.0) {
                    best = Some((g, x));
                }
            }
            if let Some((_, x)) = best {
                let l = &mut d.lines[i];
                if end == 0 {
                    l.a = x;
                } else {
                    l.b = x;
                }
                moved += 1;
            }
        }
    }
    moved
}

/// Leaves out the scraps on the other layer: tiny pieces hanging free or
/// from the end of another line (a curl of the pen), and small loose
/// groups of lines touching nothing else. Returns how many lines.
fn drop_scraps(d: &mut Drawing) -> usize {
    let n = d.lines.len();
    let near = |p: P2, l: &Line| {
        let w = [l.b[0] - l.a[0], l.b[1] - l.a[1]];
        let wl2 = w[0] * w[0] + w[1] * w[1];
        let t = if wl2 > 0.0 { (((p[0] - l.a[0]) * w[0] + (p[1] - l.a[1]) * w[1]) / wl2).clamp(0.0, 1.0) } else { 0.0 };
        dist(p, [l.a[0] + w[0] * t, l.a[1] + w[1] * t])
    };
    // Groups of lines touching each other (union of touching lines).
    let mut parent: Vec<usize> = (0..n).collect();
    fn root(p: &mut [usize], mut i: usize) -> usize {
        while p[i] != i {
            p[i] = p[p[i]];
            i = p[i];
        }
        i
    }
    let lines = &d.lines;
    // A grid of the ends, to look only nearby.
    let cell = 5.0;
    let mut grid: std::collections::BTreeMap<(i64, i64), Vec<usize>> = std::collections::BTreeMap::new();
    for (i, l) in lines.iter().enumerate() {
        let (x0, x1) = (l.a[0].min(l.b[0]), l.a[0].max(l.b[0]));
        let (y0, y1) = (l.a[1].min(l.b[1]), l.a[1].max(l.b[1]));
        for gx in ((x0 / cell).floor() as i64)..=((x1 / cell).floor() as i64) {
            for gy in ((y0 / cell).floor() as i64)..=((y1 / cell).floor() as i64) {
                grid.entry((gx, gy)).or_default().push(i);
            }
        }
    }
    for (i, l) in lines.iter().enumerate() {
        for p in [l.a, l.b] {
            let key = ((p[0] / cell).floor() as i64, (p[1] / cell).floor() as i64);
            for gx in key.0 - 1..=key.0 + 1 {
                for gy in key.1 - 1..=key.1 + 1 {
                    for &j in grid.get(&(gx, gy)).map(|v| v.as_slice()).unwrap_or(&[]) {
                        if j != i && near(p, &lines[j]) < 0.3 {
                            let (ri, rj) = (root(&mut parent, i), root(&mut parent, j));
                            parent[ri] = rj;
                        }
                    }
                }
            }
        }
    }
    let mut groups: std::collections::BTreeMap<usize, Vec<usize>> = std::collections::BTreeMap::new();
    for i in 0..n {
        let r = root(&mut parent, i);
        groups.entry(r).or_default().push(i);
    }
    let mut gone = vec![false; n];
    for g in groups.values() {
        if g.iter().any(|&i| lines[i].layer != Layer::Other) {
            // Tied to a wall or a dimension: only its curls go (and the
            // little bevels of the hand at the corners of the walls, which
            // then meet square).
            for &i in g {
                let l = &lines[i];
                let skew = l.a[0] != l.b[0] && l.a[1] != l.b[1];
                if matches!(l.layer, Layer::Other | Layer::Walls) && skew && dist(l.a, l.b) <= SCRAP {
                    gone[i] = true;
                }
            }
            continue;
        }
        let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for &i in g {
            for p in [lines[i].a, lines[i].b] {
                x0 = x0.min(p[0]);
                x1 = x1.max(p[0]);
                y0 = y0.min(p[1]);
                y1 = y1.max(p[1]);
            }
        }
        if (x1 - x0).hypot(y1 - y0) <= SCRAP_GROUP {
            for &i in g {
                gone[i] = true;
            }
        }
    }
    let dropped = gone.iter().filter(|g| **g).count();
    let mut k = 0;
    d.lines.retain(|_| {
        k += 1;
        !gone[k - 1]
    });
    dropped
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::BLACK;

    fn line(a: P2, b: P2, layer: Layer) -> Line {
        Line { a, b, layer, width: 0.0, color: BLACK }
    }

    #[test]
    fn a_traced_wall_is_redrawn_straight_whole_and_closed() {
        let mut d = Drawing::default();
        // A level wall traced in two pieces, a little out of line and askew…
        d.lines.push(line([0.0, 0.0], [40.0, 0.3], Layer::Walls));
        d.lines.push(line([40.8, 0.1], [99.2, 0.2], Layer::Walls));
        // …and a plumb wall stopping short of it.
        d.lines.push(line([100.0, 1.0], [100.2, 60.0], Layer::Walls));
        let t = tidy(&mut d);
        assert_eq!(d.lines.len(), 2, "{:?}", d.lines);
        let level = d.lines.iter().find(|l| l.a[1] == l.b[1]).unwrap();
        let plumb = d.lines.iter().find(|l| l.a[0] == l.b[0]).unwrap();
        // They meet at the corner.
        let ends = |l: &Line| [l.a, l.b];
        assert!(ends(level).iter().any(|p| ends(plumb).iter().any(|q| dist(*p, *q) < 1e-9)), "{level:?} {plumb:?}");
        assert!(t.squared >= 2 && t.merged == 1 && t.joined >= 1, "{t:?}");
    }
}
