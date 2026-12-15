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
}

impl Layer {
    pub const ALL: [Layer; 4] = [Layer::Walls, Layer::Dimensions, Layer::Texts, Layer::Other];

    /// The layer's name in the DXF.
    pub fn name(self) -> &'static str {
        match self {
            Layer::Walls => "MURI",
            Layer::Dimensions => "QUOTE",
            Layer::Texts => "TESTI",
            Layer::Other => "ALTRO",
        }
    }

    /// AutoCAD Color Index of the layer.
    pub fn aci(self) -> i16 {
        match self {
            Layer::Walls => 7,
            Layer::Dimensions => 3,
            Layer::Texts => 2,
            Layer::Other => 8,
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
}

/// The result of a conversion.
#[derive(Debug, Clone, Default)]
pub struct Drawing {
    pub lines: Vec<Line>,
    pub texts: Vec<Text>,
    pub dimensions: Vec<Dimension>,
    /// Notes for the user (what could not be read, and why).
    pub notes: Vec<String>,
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

    /// Multiplies every coordinate and height by `k`.
    pub fn scale(&mut self, k: f64) {
        let s = |p: &mut P2| {
            p[0] *= k;
            p[1] *= k;
        };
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
