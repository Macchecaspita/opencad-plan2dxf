// SPDX-License-Identifier: GPL-3.0-only
//! Learning from the drawings the user corrected.
//!
//! The user gives a sheet and the drawing they made of it (or corrected).
//! The two are laid one on the other, plan by plan; each line of ours takes
//! the kind of the user's line on it (wall, thin wall, stairs, dimension,
//! other), or "to leave out" when the user has nothing there and the line is
//! a scrap. From these examples a [`Profile`] keeps:
//! - the user's names of the layers and their unit (metres or millimetres);
//! - the thicknesses of their walls;
//! - the examples themselves: for each line a few measures (length, pen,
//!   neighbours…) and its kind. A new line takes the kind of the examples
//!   most like it (nearest neighbours), when they agree.
//!
//! Everything stays on the computer, in a small text file.

use crate::model::{dist, Drawing, Layer, P2};

/// The kinds a line can be given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Walls,
    ThinWalls,
    Stairs,
    Dimensions,
    Other,
    /// A scrap the user left out.
    Drop,
}

impl Kind {
    const ALL: [Kind; 6] = [Kind::Walls, Kind::ThinWalls, Kind::Stairs, Kind::Dimensions, Kind::Other, Kind::Drop];

    fn code(self) -> &'static str {
        match self {
            Kind::Walls => "muri",
            Kind::ThinWalls => "muri_sottili",
            Kind::Stairs => "scale",
            Kind::Dimensions => "quote",
            Kind::Other => "altro",
            Kind::Drop => "togli",
        }
    }

    fn layer(self) -> Option<Layer> {
        match self {
            Kind::Walls => Some(Layer::Walls),
            Kind::ThinWalls => Some(Layer::ThinWalls),
            Kind::Stairs => Some(Layer::Stairs),
            Kind::Dimensions => Some(Layer::Dimensions),
            Kind::Other => Some(Layer::Other),
            Kind::Drop => None,
        }
    }

    fn of(layer: Layer) -> Kind {
        match layer {
            Layer::Walls => Kind::Walls,
            Layer::ThinWalls => Kind::ThinWalls,
            Layer::Stairs => Kind::Stairs,
            Layer::Dimensions | Layer::Check => Kind::Dimensions,
            _ => Kind::Other,
        }
    }
}

/// The measures of a line that its kind is learnt from. On the paper (mm),
/// so that they hold at any scale.
const FEATURES: usize = 8;
type Features = [f64; FEATURES];

/// What has been learnt.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Profile {
    /// The user's drawings are in metres.
    pub metres: Option<bool>,
    /// The user's name for each layer.
    pub names: Vec<(Layer, String)>,
    /// The thicknesses of the user's walls, in mm.
    pub thicknesses: Vec<f64>,
    /// Examples: the measures of a line and its kind.
    pub examples: Vec<(Features, Kind)>,
    /// Sheets learnt from.
    pub sheets: usize,
    /// The user's dimension style: its name, its settings (as the CAD takes
    /// them, a JSON object) and those the CAD may not take.
    pub dim_style: Option<DimStyle>,
}

/// A dimension style learnt from the user's drawing.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DimStyle {
    pub name: String,
    /// Sizes, gaps, decimals: a JSON object.
    pub base: String,
    /// Suppressed extension lines, text style, arrow blocks: a JSON object.
    pub extra: String,
}

/// What a lesson found.
#[derive(Debug, Clone, Default)]
pub struct Lesson {
    /// Plans laid on the user's drawing.
    pub plans: usize,
    /// Lines of ours given a kind (of them, those the user had elsewhere).
    pub labelled: usize,
    pub changed: usize,
    /// Lines the user left out.
    pub dropped: usize,
    /// How many lines of each of our kinds the user had as each kind.
    pub confusion: [[usize; 6]; 6],
    /// The shift found for each plan.
    pub shifts: Vec<P2>,
}

/// The measures of line `i` of `d`, `f` real units per paper mm.
fn features(d: &Drawing, i: usize, f: f64) -> Features {
    let l = &d.lines[i];
    let len = dist(l.a, l.b) / f;
    let (dx, dy) = ((l.b[0] - l.a[0]).abs(), (l.b[1] - l.a[1]).abs());
    let square = if dx.min(dy) <= 0.02 * dx.max(dy) { 1.0 } else { 0.0 };
    // The nearest line alongside, parallel (a wall's other face, a step).
    let u = [(l.b[0] - l.a[0]) / (len * f).max(1e-9), (l.b[1] - l.a[1]) / (len * f).max(1e-9)];
    let mut beside = 20.0f64;
    let mut ends_touching = 0.0f64;
    for (j, m) in d.lines.iter().enumerate() {
        if j == i || m.layer == Layer::Texts {
            continue;
        }
        let w = [m.b[0] - m.a[0], m.b[1] - m.a[1]];
        let wl = (w[0] * w[0] + w[1] * w[1]).sqrt();
        if wl < 1e-9 {
            continue;
        }
        let cross = (u[0] * w[1] - u[1] * w[0]) / wl;
        if cross.abs() < 0.05 {
            let off = ((m.a[0] - l.a[0]) * u[1] - (m.a[1] - l.a[1]) * u[0]).abs() / f;
            let t = |p: P2| ((p[0] - l.a[0]) * u[0] + (p[1] - l.a[1]) * u[1]) / f;
            let (t0, t1) = (t(m.a).min(t(m.b)), t(m.a).max(t(m.b)));
            if off > 0.05 && t1.min(len) - t0.max(0.0) > 0.3 * len.min(t1 - t0) {
                beside = beside.min(off);
            }
        }
        for p in [l.a, l.b] {
            if dist(p, m.a).min(dist(p, m.b)) / f < 0.3 {
                ends_touching += 1.0;
            }
        }
    }
    let layer = Kind::of(l.layer);
    [
        (1.0 + len).ln(),
        square,
        (0.05 + beside).ln(),
        ends_touching.min(4.0) / 2.0,
        l.width * 4.0,
        if layer == Kind::Walls || layer == Kind::ThinWalls { 1.0 } else { 0.0 },
        if layer == Kind::Stairs { 1.0 } else { 0.0 },
        if layer == Kind::Dimensions { 1.0 } else { 0.0 },
    ]
}

/// The kind the user's layer stands for, from its name (else None).
fn kind_of_name(name: &str) -> Option<Kind> {
    let n = name.to_lowercase();
    if n.contains("mur") || n.contains("wall") {
        Some(if n.contains("sottil") || n.contains("thin") || n.contains("tramez") { Kind::ThinWalls } else { Kind::Walls })
    } else if n.contains("scal") || n.contains("stair") || n.contains("gradin") {
        Some(Kind::Stairs)
    } else if n.contains("quot") || n.contains("dim") {
        Some(Kind::Dimensions)
    } else if n.contains("test") || n.contains("text") || n == "defpoints" {
        None
    } else {
        Some(Kind::Other)
    }
}

/// Learns from sheet `ours` (as converted, at real size) and `theirs`, the
/// lines of the user's drawing of it, with their layers, in the same unit.
/// `f` is real units per paper mm of `ours`.
pub fn learn(p: &mut Profile, ours: &Drawing, theirs: &[(P2, P2, String)], f: f64, metres: bool) -> Lesson {
    let mut lesson = Lesson::default();
    if f <= 0.0 || theirs.is_empty() {
        return lesson;
    }
    // The plans of ours: the walls, in groups apart along X.
    let mut spans: Vec<(f64, f64)> = ours
        .lines
        .iter()
        .filter(|l| matches!(l.layer, Layer::Walls | Layer::ThinWalls))
        .map(|l| (l.a[0].min(l.b[0]), l.a[0].max(l.b[0])))
        .collect();
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut plans: Vec<(f64, f64)> = Vec::new();
    for (lo, hi) in spans {
        match plans.last_mut() {
            Some(g) if lo <= g.1 + 20.0 * f => g.1 = g.1.max(hi),
            _ => plans.push((lo, hi)),
        }
    }
    let mut kinds: Vec<Option<Kind>> = vec![None; ours.lines.len()];
    let mut names: Vec<(Kind, String)> = Vec::new();
    for (x0, x1) in plans {
        let inside: Vec<usize> = (0..ours.lines.len())
            .filter(|&i| {
                let l = &ours.lines[i];
                // Not the texts, nor the dimensions (theirs are dimensions of
                // the CAD, not lines: nothing to learn from).
                !matches!(l.layer, Layer::Texts | Layer::Dimensions | Layer::Check) && l.a[0] >= x0 - 30.0 * f && l.a[0] <= x1 + 30.0 * f
            })
            .collect();
        // Where the plan is in the user's drawing: each long level or plumb
        // wall of ours and each line of theirs as long votes for a shift.
        let bin = 0.5 * f;
        let mut votes: std::collections::BTreeMap<(i64, i64), usize> = std::collections::BTreeMap::new();
        for &i in &inside {
            let l = &ours.lines[i];
            if !matches!(l.layer, Layer::Walls | Layer::ThinWalls) || dist(l.a, l.b) < 15.0 * f {
                continue;
            }
            let lo = if (l.a[0], l.a[1]) < (l.b[0], l.b[1]) { l.a } else { l.b };
            for (a, b, _) in theirs {
                if (dist(*a, *b) - dist(l.a, l.b)).abs() > 0.05 * dist(l.a, l.b) {
                    continue;
                }
                let same_way = ((b[0] - a[0]) * (l.b[1] - l.a[1]) - (b[1] - a[1]) * (l.b[0] - l.a[0])).abs() < 0.02 * dist(*a, *b) * dist(l.a, l.b);
                if !same_way {
                    continue;
                }
                let tlo = if (a[0], a[1]) < (b[0], b[1]) { a } else { b };
                let key = (((tlo[0] - lo[0]) / bin).round() as i64, ((tlo[1] - lo[1]) / bin).round() as i64);
                *votes.entry(key).or_default() += 1;
            }
        }
        let Some((&(kx, ky), &n)) = votes.iter().max_by_key(|(_, n)| **n) else { continue };
        if n < 4 {
            continue;
        }
        let shift = [kx as f64 * bin, ky as f64 * bin];
        lesson.plans += 1;
        lesson.shifts.push(shift);
        // Each line of ours takes the kind of the user's line lying on it.
        for &i in &inside {
            let l = &ours.lines[i];
            let (a, b) = ([l.a[0] + shift[0], l.a[1] + shift[1]], [l.b[0] + shift[0], l.b[1] + shift[1]]);
            let len = dist(a, b);
            if len < 1e-9 {
                continue;
            }
            let u = [(b[0] - a[0]) / len, (b[1] - a[1]) / len];
            let mut best: Option<(f64, &String)> = None;
            let mut anything_near = false;
            for (p, q, layer) in theirs {
                let w = [q[0] - p[0], q[1] - p[1]];
                let wl = (w[0] * w[0] + w[1] * w[1]).sqrt();
                if wl < 1e-9 {
                    continue;
                }
                let off = |r: P2| ((r[0] - a[0]) * u[1] - (r[1] - a[1]) * u[0]).abs();
                let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
                if dist(mid, *p).min(dist(mid, *q)) < 3.0 * f + len {
                    anything_near = true;
                }
                if ((u[0] * w[1] - u[1] * w[0]) / wl).abs() > 0.1 {
                    continue;
                }
                let d0 = off(*p).max(off(*q));
                if d0 > 1.0 * f {
                    continue;
                }
                let t = |r: P2| (r[0] - a[0]) * u[0] + (r[1] - a[1]) * u[1];
                let (t0, t1) = (t(*p).min(t(*q)), t(*p).max(t(*q)));
                let overlap = t1.min(len) - t0.max(0.0);
                if overlap >= 0.5 * len && best.is_none_or(|bb| d0 < bb.0) {
                    best = Some((d0, layer));
                }
            }
            match best {
                Some((_, layer)) => {
                    if let Some(k) = kind_of_name(layer) {
                        kinds[i] = Some(k);
                        if !names.iter().any(|(kk, nn)| *kk == k && nn == layer) {
                            names.push((k, layer.clone()));
                        }
                    }
                }
                // Nothing of the user's there: a scrap they left out (only
                // the short ones: a long line may be in one of their blocks).
                None if len < 3.0 * f && !anything_near => kinds[i] = Some(Kind::Drop),
                None if len < 1.5 * f => kinds[i] = Some(Kind::Drop),
                None => {}
            }
        }
    }
    for (i, k) in kinds.iter().enumerate() {
        let Some(k) = *k else { continue };
        lesson.labelled += 1;
        let pos = |k: Kind| Kind::ALL.iter().position(|kk| *kk == k).unwrap_or(4);
        lesson.confusion[pos(Kind::of(ours.lines[i].layer))][pos(k)] += 1;
        if k == Kind::Drop {
            lesson.dropped += 1;
        } else if k != Kind::of(ours.lines[i].layer) {
            lesson.changed += 1;
        }
        p.examples.push((features(ours, i, f), k));
    }
    if lesson.plans == 0 {
        return lesson;
    }
    // The user's names: the first found for each kind.
    for k in Kind::ALL {
        if let (Some(layer), Some((_, name))) = (k.layer(), names.iter().find(|(kk, _)| *kk == k)) {
            p.names.retain(|(l, _)| *l != layer);
            p.names.push((layer, name.clone()));
        }
    }
    // The thicknesses of the user's walls: faces of walls a wall apart.
    let walls: Vec<&(P2, P2, String)> = theirs.iter().filter(|t| matches!(kind_of_name(&t.2), Some(Kind::Walls | Kind::ThinWalls))).collect();
    let mm = if metres { 1000.0 } else { 1.0 };
    let mut seen: Vec<f64> = Vec::new();
    for ax in 0..2 {
        let faces: Vec<(f64, f64, f64)> = walls
            .iter()
            .filter(|(a, b, _)| (a[ax] - b[ax]).abs() < 1e-3 * dist(*a, *b) && dist(*a, *b) * mm >= 300.0)
            .map(|(a, b, _)| (a[ax], a[1 - ax].min(b[1 - ax]), a[1 - ax].max(b[1 - ax])))
            .collect();
        for &(c, lo, hi) in &faces {
            if let Some(o) = faces.iter().filter(|o| o.0 > c && (o.0 - c) * mm <= 750.0 && (o.0 - c) * mm >= 50.0 && o.2.min(hi) - o.1.max(lo) > 0.3 / mm * 1000.0).min_by(|p, q| p.0.total_cmp(&q.0)) {
                seen.push(((o.0 - c) * mm / 10.0).round() * 10.0);
            }
        }
    }
    // Only those met at least three times (the others are chance).
    for &t in &seen {
        if seen.iter().filter(|x| **x == t).count() >= 3 && !p.thicknesses.contains(&t) {
            p.thicknesses.push(t);
        }
    }
    p.thicknesses.sort_by(f64::total_cmp);
    p.metres = Some(metres);
    p.sheets += 1;
    lesson
}

/// Gives each line the kind the examples most like it say, when at least
/// five of the seven nearest agree; and the layers the user's names. `f` is
/// real units per paper mm. Returns how many lines changed or went.
pub fn apply(p: &Profile, d: &mut Drawing, f: f64) -> usize {
    d.names = p.names.clone();
    if p.examples.len() < 20 || f <= 0.0 {
        return 0;
    }
    let mut out: Vec<Option<Kind>> = vec![None; d.lines.len()];
    for (i, slot) in out.iter_mut().enumerate() {
        if matches!(d.lines[i].layer, Layer::Texts | Layer::Hatches | Layer::Check | Layer::Dimensions) {
            continue;
        }
        let x = features(d, i, f);
        let mut near: Vec<(f64, Kind)> = p.examples.iter().map(|(e, k)| (e.iter().zip(&x).map(|(a, b)| (a - b) * (a - b)).sum::<f64>(), *k)).collect();
        let k = 7.min(near.len());
        near.select_nth_unstable_by(k - 1, |a, b| a.0.total_cmp(&b.0));
        let mut counts = [0usize; 6];
        for (_, kind) in &near[..k] {
            counts[Kind::ALL.iter().position(|kk| kk == kind).unwrap_or(4)] += 1;
        }
        let (best, n) = counts.iter().enumerate().max_by_key(|(_, n)| **n).map(|(j, n)| (Kind::ALL[j], *n)).unwrap_or((Kind::Other, 0));
        // A line joining two others (a wall's end, a jamb) is never left out.
        if best == Kind::Drop && x[3] >= 1.0 {
            continue;
        }
        if n >= 5 && best != Kind::of(d.lines[i].layer) {
            *slot = Some(best);
        }
    }
    let mut changed = 0;
    let mut keep = Vec::with_capacity(d.lines.len());
    for (mut l, k) in d.lines.drain(..).zip(out) {
        match k {
            Some(Kind::Drop) => changed += 1,
            Some(k) => {
                if let Some(layer) = k.layer() {
                    l.layer = layer;
                }
                changed += 1;
                keep.push(l);
            }
            None => keep.push(l),
        }
    }
    d.lines = keep;
    changed
}

impl Profile {
    /// The profile as text, to be kept in a file.
    pub fn to_text(&self) -> String {
        let mut s = String::from("# Plan2DXF: cosa ha imparato dai disegni corretti.\n");
        if let Some(m) = self.metres {
            s.push_str(&format!("metri {}\n", if m { "si" } else { "no" }));
        }
        s.push_str(&format!("fogli {}\n", self.sheets));
        for (l, n) in &self.names {
            s.push_str(&format!("layer {} {}\n", l.name(), n));
        }
        if !self.thicknesses.is_empty() {
            let t: Vec<String> = self.thicknesses.iter().map(|t| format!("{t}")).collect();
            s.push_str(&format!("spessori {}\n", t.join(" ")));
        }
        if let Some(st) = &self.dim_style {
            s.push_str(&format!("stile_quote {}\nstile_quote_base {}\nstile_quote_extra {}\n", st.name, st.base, st.extra));
        }
        for (e, k) in &self.examples {
            let v: Vec<String> = e.iter().map(|x| format!("{x:.4}")).collect();
            s.push_str(&format!("esempio {} {}\n", k.code(), v.join(" ")));
        }
        s
    }

    /// Reads a profile written by [`Profile::to_text`].
    pub fn from_text(text: &str) -> Profile {
        let mut p = Profile::default();
        for line in text.lines() {
            let mut w = line.split_whitespace();
            match w.next() {
                Some("metri") => p.metres = w.next().map(|v| v == "si"),
                Some("fogli") => p.sheets = w.next().and_then(|v| v.parse().ok()).unwrap_or(0),
                Some("layer") => {
                    let rest: Vec<&str> = w.collect();
                    // Our name may have spaces ("Muri sottili"): match from the front.
                    let joined = rest.join(" ");
                    if let Some(l) = Layer::ALL.iter().find(|l| joined.starts_with(&format!("{} ", l.name()))) {
                        p.names.push((*l, joined[l.name().len() + 1..].to_string()));
                    }
                }
                Some("spessori") => p.thicknesses = w.filter_map(|v| v.parse().ok()).collect(),
                Some("stile_quote") => p.dim_style = Some(DimStyle { name: line["stile_quote".len()..].trim().to_string(), ..DimStyle::default() }),
                Some("stile_quote_base") => {
                    if let Some(st) = p.dim_style.as_mut() {
                        st.base = line["stile_quote_base".len()..].trim().to_string();
                    }
                }
                Some("stile_quote_extra") => {
                    if let Some(st) = p.dim_style.as_mut() {
                        st.extra = line["stile_quote_extra".len()..].trim().to_string();
                    }
                }
                Some("esempio") => {
                    let Some(k) = w.next().and_then(|c| Kind::ALL.iter().copied().find(|k| k.code() == c)) else { continue };
                    let v: Vec<f64> = w.filter_map(|x| x.parse().ok()).collect();
                    if v.len() == FEATURES {
                        let mut e = [0.0; FEATURES];
                        e.copy_from_slice(&v);
                        p.examples.push((e, k));
                    }
                }
                _ => {}
            }
        }
        p
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Line;

    fn room(dx: f64, layer: Layer) -> Vec<Line> {
        // A room 4 × 3 m with walls 30 cm, at 1:100 (f = 100 mm per paper mm).
        let r = |a: P2, b: P2| Line::new([a[0] + dx, a[1]], [b[0] + dx, b[1]], layer);
        vec![
            r([0.0, 0.0], [4000.0, 0.0]),
            r([0.0, 300.0], [4000.0, 300.0]),
            r([0.0, 3000.0], [4000.0, 3000.0]),
            r([0.0, 3300.0], [4000.0, 3300.0]),
            r([0.0, 0.0], [0.0, 3300.0]),
            r([300.0, 300.0], [300.0, 3000.0]),
            r([4000.0, 0.0], [4000.0, 3300.0]),
            r([3700.0, 300.0], [3700.0, 3000.0]),
        ]
    }

    #[test]
    fn learns_names_thickness_and_scraps_and_applies_them() {
        let mut ours = Drawing { lines: room(0.0, Layer::Walls), ..Drawing::default() };
        // A scrap the user did not draw.
        ours.lines.push(Line::new([2000.0, 1500.0], [2060.0, 1540.0], Layer::Other));
        // The user's drawing: the same room 10 m to the right, on "MURI_EST".
        let theirs: Vec<(P2, P2, String)> = room(10000.0, Layer::Walls).iter().map(|l| (l.a, l.b, "MURI_EST".to_string())).collect();
        let mut p = Profile::default();
        let lesson = learn(&mut p, &ours, &theirs, 100.0, false);
        assert_eq!(lesson.plans, 1);
        assert_eq!(lesson.dropped, 1);
        assert_eq!(p.names, vec![(Layer::Walls, "MURI_EST".to_string())]);
        assert_eq!(p.thicknesses, vec![300.0]);
        // Kept and read back.
        let back = Profile::from_text(&p.to_text());
        assert_eq!(back.names, p.names);
        assert_eq!(back.thicknesses, p.thicknesses);
        assert_eq!(back.examples.len(), p.examples.len());
        // Applied: the names, and (with enough examples) the scrap goes.
        let mut many = p.clone();
        for _ in 0..4 {
            learn(&mut many, &ours, &theirs, 100.0, false);
        }
        let mut d = ours.clone();
        apply(&many, &mut d, 100.0);
        assert_eq!(d.layer_name(Layer::Walls), "MURI_EST");
        assert_eq!(d.lines.len(), 8);
    }
}
