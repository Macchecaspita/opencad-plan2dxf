// SPDX-License-Identifier: GPL-3.0-only
//! From the paper to real size, following the dimension values.
//!
//! 1. **Scale and unit**: each dimension says how long its line is for real;
//!    the value over the length on the paper gives the scale. The unit
//!    (m, cm, mm) is the one that gives a usual scale (1:50, 1:100…).
//! 2. **Adjustment**: the drawing is stretched along X and along Y, piece by
//!    piece, so that every horizontal and vertical dimension measures its
//!    value. The positions of the dimension ends are found by least squares:
//!    exact when the values agree with each other, the differences spread
//!    out (and reported) when they do not. Between and beyond the dimensions
//!    the drawing keeps the scale.
//! 3. **Conflicts**: the values that the drawing could not be made to match,
//!    and those too far from the rest to be used.

use crate::model::{dist, Conflict, Dimension, Drawing, Layer, Unit};

/// The scales of architectural drawings.
const STANDARD: [f64; 17] = [1.0, 2.0, 5.0, 10.0, 20.0, 25.0, 50.0, 75.0, 100.0, 200.0, 250.0, 500.0, 1000.0, 2000.0, 2500.0, 5000.0, 10000.0];

/// A scale this close to a standard one (2%) is that one.
const SNAP: f64 = 0.02;
/// A dimension this far (15%) from the scale of the others is not used.
const OUTLIER: f64 = 0.15;
/// Two dimension ends closer than this on the paper (mm) are the same.
const SAME_PLACE: f64 = 0.25;

fn nearest_standard(s: f64) -> f64 {
    STANDARD.iter().copied().min_by(|a, b| (s / a).ln().abs().total_cmp(&(s / b).ln().abs())).unwrap_or(s)
}

fn median(mut v: Vec<f64>) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(f64::total_cmp);
    let n = v.len();
    Some(if n % 2 == 1 { v[n / 2] } else { (v[n / 2 - 1] + v[n / 2]) / 2.0 })
}

fn paper_len(d: &Dimension) -> f64 {
    dist(d.a, d.b)
}

/// Digits after the decimal sign of a value as written.
fn decimals(text: &str) -> usize {
    text.rsplit_once(['.', ',']).map_or(0, |(_, d)| d.len())
}

/// The scale and the unit of the values, from the dimensions.
/// `scale` and `unit`, when given, are kept. Returns `(scale, unit, found)`.
pub fn scale_and_unit(dims: &[Dimension], scale: Option<f64>, unit: Option<Unit>) -> Option<(f64, Unit, bool)> {
    let ratio = median(dims.iter().filter(|d| paper_len(d) > 0.5 && d.value > 0.0).map(|d| d.value / paper_len(d)).collect())?;
    let with_decimals = dims.iter().filter(|d| decimals(&d.text) >= 2).count() * 2 > dims.len();
    let big_integers = dims.iter().filter(|d| decimals(&d.text) == 0 && d.value >= 100.0).count() * 2 > dims.len();
    let score = |u: Unit| -> f64 {
        let s = scale.unwrap_or(u.mm() * ratio);
        let off = (u.mm() * ratio / s).ln().abs() + if scale.is_some() { 0.0 } else { (s / nearest_standard(s)).ln().abs() };
        let habit = match u {
            // Italian drawings: metres with two decimals, or centimetres.
            Unit::Metres if big_integers => 1.0,
            Unit::Centimetres if with_decimals => 0.3,
            Unit::Millimetres if with_decimals => 1.0,
            _ => 0.0,
        };
        if !(0.5..=20000.0).contains(&s) { f64::INFINITY } else { off + habit }
    };
    let unit = unit.unwrap_or_else(|| {
        [Unit::Metres, Unit::Centimetres, Unit::Millimetres].into_iter().min_by(|a, b| score(*a).total_cmp(&score(*b))).unwrap_or(Unit::Metres)
    });
    match scale {
        Some(s) => Some((s, unit, false)),
        None => {
            let s = unit.mm() * ratio;
            let std = nearest_standard(s);
            Some((if (s / std).ln().abs() < SNAP { std } else { s }, unit, true))
        }
    }
}

/// A piecewise linear map of one coordinate, paper → real.
#[derive(Debug, Clone)]
pub struct AxisMap {
    /// Positions on the paper, increasing.
    from: Vec<f64>,
    /// Their real positions.
    to: Vec<f64>,
    scale: f64,
}

impl AxisMap {
    pub fn uniform(scale: f64) -> Self {
        AxisMap { from: Vec::new(), to: Vec::new(), scale }
    }

    pub fn map(&self, x: f64) -> f64 {
        let n = self.from.len();
        if n == 0 {
            return x * self.scale;
        }
        if x <= self.from[0] {
            return self.to[0] + (x - self.from[0]) * self.scale;
        }
        if x >= self.from[n - 1] {
            return self.to[n - 1] + (x - self.from[n - 1]) * self.scale;
        }
        let k = self.from.partition_point(|&f| f <= x) - 1;
        let t = (x - self.from[k]) / (self.from[k + 1] - self.from[k]);
        self.to[k] + t * (self.to[k + 1] - self.to[k])
    }
}

/// Solves `m x = r` (Gauss with partial pivoting). `m` is n×n.
fn solve(mut m: Vec<Vec<f64>>, mut r: Vec<f64>) -> Option<Vec<f64>> {
    let n = r.len();
    for c in 0..n {
        let p = (c..n).max_by(|&a, &b| m[a][c].abs().total_cmp(&m[b][c].abs()))?;
        if m[p][c].abs() < 1e-12 {
            return None;
        }
        m.swap(c, p);
        r.swap(c, p);
        for i in c + 1..n {
            let f = m[i][c] / m[c][c];
            if f != 0.0 {
                for j in c..n {
                    m[i][j] -= f * m[c][j];
                }
                r[i] -= f * r[c];
            }
        }
    }
    let mut x = vec![0.0; n];
    for i in (0..n).rev() {
        let s: f64 = (i + 1..n).map(|j| m[i][j] * x[j]).sum();
        x[i] = (r[i] - s) / m[i][i];
    }
    Some(x)
}

/// The map of one axis from dimensions along it: `(start, end, real length)`
/// with positions on the paper.
pub fn fit_axis(dims: &[(f64, f64, f64)], scale: f64) -> AxisMap {
    if dims.is_empty() {
        return AxisMap::uniform(scale);
    }
    // The dimension ends, the same place counted once.
    let mut pos: Vec<f64> = dims.iter().flat_map(|d| [d.0, d.1]).collect();
    pos.sort_by(f64::total_cmp);
    let mut from: Vec<f64> = Vec::new();
    let mut members = 0.0;
    for p in pos {
        match from.last_mut() {
            Some(last) if (p - *last).abs() < SAME_PLACE => {
                *last = (*last * members + p) / (members + 1.0);
                members += 1.0;
            }
            _ => {
                from.push(p);
                members = 1.0;
            }
        }
    }
    let idx = |p: f64| -> usize { (0..from.len()).min_by(|&a, &b| (from[a] - p).abs().total_cmp(&(from[b] - p).abs())).unwrap_or(0) };
    let n = from.len();
    let mut m = vec![vec![0.0; n]; n];
    let mut r = vec![0.0; n];
    // Adds the equation  Σ c·X = rhs  with weight w to the normal equations.
    let mut add = |terms: &[(usize, f64)], rhs: f64, w: f64| {
        for &(i, ci) in terms {
            for &(j, cj) in terms {
                m[i][j] += w * ci * cj;
            }
            r[i] += w * ci * rhs;
        }
    };
    for &(a, b, len) in dims {
        let (i, j) = (idx(a), idx(b));
        if i != j {
            let (i, j, len) = if from[i] < from[j] { (i, j, len) } else { (j, i, len) };
            add(&[(j, 1.0), (i, -1.0)], len, 1.0);
        }
    }
    // Where no dimension says otherwise, the scale (weakly).
    for k in 0..n.saturating_sub(1) {
        add(&[(k + 1, 1.0), (k, -1.0)], scale * (from[k + 1] - from[k]), 1e-4);
    }
    // And the drawing stays where it is: the middle end does not move.
    let c = n / 2;
    add(&[(c, 1.0)], scale * from[c], 1.0);
    match solve(m, r) {
        Some(to) => AxisMap { from, to, scale },
        None => AxisMap::uniform(scale),
    }
}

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

/// How much a value may differ from the drawing: the last digit written
/// (1 cm for `3.45` m), at least 5 mm.
fn tolerance(d: &Dimension, unit: Unit) -> f64 {
    let t = (unit.mm() * 10f64.powi(-(decimals(&d.text) as i32))).max(5.0);
    // The thickness of a wall: by hand a centimetre or two off, set right
    // afterwards with the faces of the walls.
    if d.value * unit.mm() < 800.0 {
        t.max(30.0)
    } else {
        t
    }
}

/// Settings of [`apply`].
#[derive(Debug, Clone, Copy, Default)]
pub struct FitOptions {
    /// The scale, if known; otherwise found from the values.
    pub scale: Option<f64>,
    /// The unit of the values, if known; otherwise found.
    pub unit: Option<Unit>,
    /// Adjust the drawing to the values (otherwise only the scale).
    pub adjust: bool,
    /// Read again the values that do not match their line (scans).
    pub reread: bool,
}

/// Brings a drawing in paper millimetres to real millimetres.
pub fn apply(d: &mut Drawing, opt: FitOptions) {
    let Some((scale, unit, found)) = scale_and_unit(&d.dimensions, opt.scale, opt.unit) else {
        let scale = opt.scale.unwrap_or(1.0);
        d.transform(|p| [p[0] * scale, p[1] * scale], scale);
        d.report.scale = scale;
        if opt.scale.is_none() {
            d.notes.push("Nessuna quota letta: il disegno resta in millimetri sulla carta. Indica la scala per averlo a grandezza reale.".into());
        }
        return;
    };
    d.report.scale = scale;
    d.report.scale_found = found;
    d.report.unit = Some(unit);
    let reread = if opt.reread { crate::rules::reread(&mut d.dimensions, &mut d.texts, scale, unit) } else { Vec::new() };

    // Too far from the scale of the others: not used.
    let trusted = |dm: &Dimension| ((dm.value * unit.mm()) / (paper_len(dm) * scale)).ln().abs() < OUTLIER;
    // The thickness of a wall (under 80 cm): checked only by how far off
    // it is (the faces of the walls are set to it afterwards).
    let thin = |dm: &Dimension| dm.value * unit.mm() < 800.0;
    let mut excluded: Vec<bool> = d.dimensions.iter().map(|dm| !trusted(dm)).collect();
    let mut maps = [AxisMap::uniform(scale), AxisMap::uniform(scale)];
    if opt.adjust {
        // Fit, then leave out the worst value while it is far off.
        for _ in 0..20 {
            for (ax, map) in maps.iter_mut().enumerate() {
                let along: Vec<(f64, f64, f64)> = d
                    .dimensions
                    .iter()
                    .zip(&excluded)
                    .filter(|(dm, ex)| !**ex && axis(dm) == Some(ax))
                    .map(|(dm, _)| (dm.a[ax], dm.b[ax], dm.value * unit.mm()))
                    .collect();
                *map = fit_axis(&along, scale);
            }
            let worst = d
                .dimensions
                .iter()
                .enumerate()
                .filter(|(i, dm)| !excluded[*i] && axis(dm).is_some())
                .map(|(i, dm)| {
                    let ax = axis(dm).unwrap_or(0);
                    let got = (maps[ax].map(dm.b[ax]) - maps[ax].map(dm.a[ax])).abs();
                    (i, (got - dm.value * unit.mm()).abs() / tolerance(dm, unit))
                })
                .max_by(|a, b| a.1.total_cmp(&b.1));
            match worst {
                Some((i, off)) if off > 5.0 => excluded[i] = true,
                _ => break,
            }
        }
    }

    let k = scale;
    let [mx, my] = maps;
    d.transform(|p| [mx.map(p[0]), my.map(p[1])], k);

    d.report.fitted = if opt.adjust { d.dimensions.iter().zip(&excluded).filter(|(dm, ex)| !**ex && axis(dm).is_some()).count() } else { 0 };
    let excluded: Vec<bool> = d.dimensions.iter().zip(excluded).map(|(dm, ex)| ex && !thin(dm)).collect();
    let mut conflicts = Vec::new();
    for (i, dm) in d.dimensions.iter().enumerate() {
        let expected = dm.value * unit.mm();
        let obtained = dist(dm.a, dm.b);
        let off = (obtained - expected).abs() > tolerance(dm, unit);
        if if thin(dm) { off } else { excluded[i] || off } {
            let at = [(dm.a[0] + dm.b[0]) / 2.0, (dm.a[1] + dm.b[1]) / 2.0];
            conflicts.push((dm.label, Conflict { text: dm.text.clone(), expected, obtained, at, excluded: excluded[i] }));
        }
    }
    for (label, _) in &conflicts {
        if let Some(t) = d.texts.get_mut(*label) {
            t.layer = Layer::Check;
        }
    }
    d.report.conflicts = conflicts.into_iter().map(|c| c.1).collect();

    let how = if found { "ricavata dalle quote" } else { "indicata" };
    let mut note = format!("Scala 1:{} ({how}), quote in {}.", fmt_scale(scale), unit.symbol());
    if opt.adjust {
        note.push_str(&match d.report.fitted {
            1 => " Disegno adattato a 1 quota.".to_string(),
            n => format!(" Disegno adattato a {n} quote."),
        });
    }
    match d.report.conflicts.len() {
        0 => {}
        1 => note.push_str(&format!(" 1 quota da verificare, sul layer {}.", Layer::Check.name())),
        n => note.push_str(&format!(" {n} quote da verificare, sul layer {}.", Layer::Check.name())),
    }
    d.notes.insert(0, note);
    if !reread.is_empty() {
        let list: Vec<String> = reread.iter().map(|(a, b)| format!("«{a}» → «{b}»")).collect();
        d.notes.insert(1, format!("Quote rilette perché non tornavano con il disegno o con la loro catena: {}.", list.join(", ")));
    }
}

fn fmt_scale(s: f64) -> String {
    if (s - s.round()).abs() < 1e-6 { format!("{}", s.round()) } else { format!("{s:.1}") }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Text, P2};

    fn dim(a: P2, b: P2, text: &str, label: usize) -> Dimension {
        Dimension { a, b, text: text.into(), value: text.replace(',', ".").parse().unwrap(), label }
    }

    #[test]
    fn finds_metres_at_1_100() {
        let dims = vec![dim([0.0, 0.0], [34.6, 0.0], "3.45", 0), dim([0.0, 0.0], [0.0, 50.1], "5.00", 1)];
        let (s, u, found) = scale_and_unit(&dims, None, None).unwrap();
        assert_eq!((s, u, found), (100.0, Unit::Metres, true));
    }

    #[test]
    fn finds_centimetres_at_1_50() {
        let dims = vec![dim([0.0, 0.0], [69.0, 0.0], "345", 0), dim([0.0, 0.0], [0.0, 100.0], "500", 1)];
        let (s, u, _) = scale_and_unit(&dims, None, None).unwrap();
        assert_eq!((s, u), (50.0, Unit::Centimetres));
    }

    #[test]
    fn a_reduced_photocopy_keeps_its_own_scale() {
        // 1:100 copied from A3 to A4: 71%.
        let dims = vec![dim([0.0, 0.0], [35.5, 0.0], "5.00", 0), dim([0.0, 0.0], [0.0, 71.0], "10.00", 1)];
        let (s, u, _) = scale_and_unit(&dims, None, None).unwrap();
        assert_eq!(u, Unit::Metres);
        assert!((s - 140.85).abs() < 0.1, "{s}");
    }

    #[test]
    fn the_axis_map_meets_a_chain_and_its_total() {
        // Paper: 0–30–100 at 1:100, drawn a bit wrong. Values: 3.20 + 6.80 = 10.00.
        let map = fit_axis(&[(0.0, 30.0, 3200.0), (30.0, 100.0, 6800.0), (0.0, 100.0, 10000.0)], 100.0);
        assert!((map.map(30.0) - map.map(0.0) - 3200.0).abs() < 0.5);
        assert!((map.map(100.0) - map.map(0.0) - 10000.0).abs() < 0.5);
        // Halfway in a piece: halfway in its real length.
        assert!((map.map(15.0) - map.map(0.0) - 1600.0).abs() < 0.5);
        // Beyond: the scale.
        assert!((map.map(110.0) - map.map(100.0) - 1000.0).abs() < 1e-6);
    }

    #[test]
    fn values_that_disagree_are_reported() {
        // Chain 3.00 + 7.00 but total 10.50: 50 cm cannot be met.
        let mut d = Drawing {
            texts: (0..3).map(|_| Text { at: [0.0, 0.0], height: 2.5, angle: 0.0, value: String::new(), layer: Layer::Dimensions }).collect(),
            dimensions: vec![
                dim([0.0, 0.0], [30.0, 0.0], "3.00", 0),
                dim([30.0, 0.0], [100.0, 0.0], "7.00", 1),
                dim([0.0, -10.0], [100.0, -10.0], "10.50", 2),
            ],
            ..Drawing::default()
        };
        apply(&mut d, FitOptions { adjust: true, ..FitOptions::default() });
        assert_eq!(d.report.scale, 100.0);
        assert!(!d.report.conflicts.is_empty());
        assert!(d.texts.iter().any(|t| t.layer == Layer::Check));
    }

    #[test]
    fn a_plan_drawn_by_eye_gets_the_measured_sizes() {
        // A 4.00 × 3.00 room drawn 42 × 29 mm at 1:100.
        let mut d = Drawing {
            lines: vec![
                crate::model::Line::new([0.0, 0.0], [42.0, 0.0], Layer::Walls),
                crate::model::Line::new([42.0, 0.0], [42.0, 29.0], Layer::Walls),
            ],
            texts: vec![],
            dimensions: vec![dim([0.0, -8.0], [42.0, -8.0], "4.00", 0), dim([50.0, 0.0], [50.0, 29.0], "3.00", 1)],
            ..Drawing::default()
        };
        apply(&mut d, FitOptions { adjust: true, ..FitOptions::default() });
        let w = &d.lines[0];
        assert!((dist(w.a, w.b) - 4000.0).abs() < 0.5, "{w:?}");
        let h = &d.lines[1];
        assert!((dist(h.a, h.b) - 3000.0).abs() < 0.5, "{h:?}");
        assert!(d.report.conflicts.is_empty(), "{:?}", d.report.conflicts);
    }
}
