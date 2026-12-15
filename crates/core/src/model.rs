// SPDX-License-Identifier: GPL-3.0-only
//! What the engine produces: lines and texts, each on a layer.

/// A point, in millimetres.
pub type P2 = [f64; 2];

/// The layers of the result.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Layer {
    /// Walls: the heaviest pens, and the filled wall sections.
    Walls,
    /// Dimensions: the dimension lines, their ticks and extension lines, and
    /// their values.
    Dimensions,
    /// Any other text.
    Texts,
    /// Everything else (furniture, hatches, frames…).
    Other,
    /// The values of the dimensions the drawing could not be made to match.
    Check,
}

impl Layer {
    pub const ALL: [Layer; 5] = [Layer::Walls, Layer::Dimensions, Layer::Texts, Layer::Other, Layer::Check];

    /// The layer's name in the DXF.
    pub fn name(self) -> &'static str {
        match self {
            Layer::Walls => "MURI",
            Layer::Dimensions => "QUOTE",
            Layer::Texts => "TESTI",
            Layer::Other => "ALTRO",
            Layer::Check => "QUOTE_DA_VERIFICARE",
        }
    }

    /// AutoCAD Color Index of the layer.
    pub fn aci(self) -> i16 {
        match self {
            Layer::Walls => 7,
            Layer::Dimensions => 3,
            Layer::Texts => 2,
            Layer::Other => 8,
            Layer::Check => 1,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub a: P2,
    pub b: P2,
    pub layer: Layer,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Text {
    /// Insertion point: the left end of the baseline.
    pub at: P2,
    pub height: f64,
    /// Degrees, counter-clockwise from the X axis.
    pub angle: f64,
    pub value: String,
    pub layer: Layer,
}

/// A dimension found in the drawing: its line and the value written on it.
#[derive(Debug, Clone, PartialEq)]
pub struct Dimension {
    pub a: P2,
    pub b: P2,
    /// The text as written (for example `3.45`).
    pub text: String,
    /// The text read as a number.
    pub value: f64,
    /// Index of its text in [`Drawing::texts`].
    pub label: usize,
}

/// The unit the dimension values are written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    Metres,
    Centimetres,
    Millimetres,
}

impl Unit {
    /// Millimetres in one unit.
    pub fn mm(self) -> f64 {
        match self {
            Unit::Metres => 1000.0,
            Unit::Centimetres => 10.0,
            Unit::Millimetres => 1.0,
        }
    }

    pub fn symbol(self) -> &'static str {
        match self {
            Unit::Metres => "m",
            Unit::Centimetres => "cm",
            Unit::Millimetres => "mm",
        }
    }

    /// `m`, `cm`, `mm` (also the Italian words).
    pub fn parse(s: &str) -> Option<Unit> {
        match s.trim().to_ascii_lowercase().as_str() {
            "m" | "metri" | "metres" | "meters" => Some(Unit::Metres),
            "cm" | "centimetri" | "centimetres" | "centimeters" => Some(Unit::Centimetres),
            "mm" | "millimetri" | "millimetres" | "millimeters" => Some(Unit::Millimetres),
            _ => None,
        }
    }
}

/// A dimension whose value the drawing could not be made to match.
#[derive(Debug, Clone, PartialEq)]
pub struct Conflict {
    /// The text as written.
    pub text: String,
    /// What the value says, in mm.
    pub expected: f64,
    /// What the drawing measures after the adjustment, in mm.
    pub obtained: f64,
    /// Where it is (middle of the dimension line, in the result).
    pub at: P2,
    /// Left out of the adjustment: too far from the rest to be trusted (a
    /// number read on the wrong line, or a part not drawn to scale).
    pub excluded: bool,
}

/// How the drawing was brought to real size.
#[derive(Debug, Clone, Default)]
pub struct Report {
    /// The scale used (100 for 1:100).
    pub scale: f64,
    /// The scale was found from the dimension values.
    pub scale_found: bool,
    /// The unit the values were read in.
    pub unit: Option<Unit>,
    /// Dimensions used to adjust the drawing.
    pub fitted: usize,
    /// The dimensions that do not match, after the adjustment.
    pub conflicts: Vec<Conflict>,
}

impl Report {
    /// One line for each conflict, for the user.
    pub fn conflict_lines(&self) -> Vec<String> {
        let unit = self.unit.unwrap_or(Unit::Millimetres);
        let digits = match unit {
            Unit::Metres => 2,
            _ => 0,
        };
        let f = |mm: f64| format!("{:.*} {}", digits, mm / unit.mm(), unit.symbol());
        self.conflicts
            .iter()
            .map(|c| {
                let why = if c.excluded { "esclusa: contraddice le altre quote o la scala" } else { "le quote non tornano tra loro" };
                format!("quota {}: nel disegno misura {} invece di {} ({why})", c.text, f(c.obtained), f(c.expected))
            })
            .collect()
    }
}

/// The result of a conversion.
#[derive(Debug, Clone, Default)]
pub struct Drawing {
    pub lines: Vec<Line>,
    pub texts: Vec<Text>,
    pub dimensions: Vec<Dimension>,
    /// Notes for the user (what could not be read, and why).
    pub notes: Vec<String>,
    pub report: Report,
}

impl Drawing {
    /// Lowest and highest corner of everything, if there is anything.
    pub fn bounds(&self) -> Option<(P2, P2)> {
        let pts = self.lines.iter().flat_map(|l| [l.a, l.b]).chain(self.texts.iter().map(|t| t.at));
        let mut it = pts.peekable();
        it.peek()?;
        let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
        for p in it {
            lo = [lo[0].min(p[0]), lo[1].min(p[1])];
            hi = [hi[0].max(p[0]), hi[1].max(p[1])];
        }
        Some((lo, hi))
    }

    /// How many lines are on `layer`.
    pub fn count(&self, layer: Layer) -> usize {
        self.lines.iter().filter(|l| l.layer == layer).count()
    }

    /// Moves every point with `f`; text heights are multiplied by `k`.
    pub fn transform(&mut self, f: impl Fn(P2) -> P2, k: f64) {
        let s = |p: &mut P2| *p = f(*p);
        for l in &mut self.lines {
            s(&mut l.a);
            s(&mut l.b);
        }
        for t in &mut self.texts {
            s(&mut t.at);
            t.height *= k;
        }
        for d in &mut self.dimensions {
            s(&mut d.a);
            s(&mut d.b);
        }
    }
}

pub(crate) fn sub(a: P2, b: P2) -> P2 {
    [a[0] - b[0], a[1] - b[1]]
}

pub(crate) fn dot(a: P2, b: P2) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

pub(crate) fn cross(a: P2, b: P2) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

pub(crate) fn dist(a: P2, b: P2) -> f64 {
    let d = sub(a, b);
    dot(d, d).sqrt()
}
