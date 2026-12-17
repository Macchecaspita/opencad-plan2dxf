// SPDX-License-Identifier: GPL-3.0-only
//! Reads the vector content of a PDF page: the stroked and filled paths with
//! their pen widths, and the texts with position, height and angle.
//!
//! Only what a CAD printer writes is interpreted: paths, colours that make a
//! path invisible (white), form XObjects, text. Images are counted, not read
//! (a scanned PDF is an image: see [`Raw::images`]).

use std::collections::HashMap;

use lopdf::content::Content;
use lopdf::{Dictionary, Document, Object, ObjectId};

use crate::model::P2;
use crate::scan::Gray;

/// Millimetres in a PDF point.
pub const MM_PER_PT: f64 = 25.4 / 72.0;

/// A stroked path: one polyline, coordinates in mm on the paper.
#[derive(Debug, Clone, PartialEq)]
pub struct Stroke {
    pub pts: Vec<P2>,
    pub closed: bool,
    /// Pen width in mm on the paper (0 = the thinnest the device can draw).
    pub width: f64,
    /// Pen colour.
    pub color: Rgb,
    /// Order in which it was painted on the page (shared with fills).
    pub order: usize,
}

pub use crate::model::{Rgb, BLACK};

/// A filled area: its outlines, coordinates in mm on the paper.
#[derive(Debug, Clone, PartialEq)]
pub struct Fill {
    pub rings: Vec<Vec<P2>>,
    /// Fill colour (for a pattern, the colour it is drawn with if known,
    /// else grey).
    pub color: Rgb,
    /// Filled with a pattern (a hatch the PDF keeps as a tile), not a colour.
    pub pattern: bool,
    /// Order in which it was painted on the page (shared with strokes).
    pub order: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RawText {
    pub at: P2,
    pub height: f64,
    pub angle: f64,
    pub value: String,
}

/// Writing found in a scan, not yet read: the strokes of a word and its box.
#[derive(Debug, Clone)]
pub struct Word {
    pub strokes: Vec<Stroke>,
    pub min: P2,
    pub max: P2,
    /// Written upright (turned 90°), as the values of vertical dimensions.
    pub upright: bool,
    /// What it says, when it could be read.
    pub text: Option<String>,
    /// Upright writing read from the bottom up (turned anticlockwise).
    pub upward: bool,
}

/// The content of one page.
#[derive(Debug, Clone, Default)]
pub struct Raw {
    pub strokes: Vec<Stroke>,
    pub fills: Vec<Fill>,
    pub texts: Vec<RawText>,
    /// Words of a scan.
    pub words: Vec<Word>,
    /// The content comes from a scan.
    pub scanned: bool,
    /// Images drawn on the page.
    pub images: usize,
    /// The largest image of the page, turned as it is shown and with its
    /// resolution (pixels per inch on the paper): the scan, if the page is one.
    pub scan: Option<(Gray, f64)>,
    /// Why the largest image could not be read, if it could not.
    pub scan_error: Option<String>,
    /// Page size in mm.
    pub size: P2,
}

#[derive(Debug)]
pub enum PdfError {
    /// The file is not a PDF that can be read.
    Unreadable(String),
    /// The PDF has fewer pages.
    NoPage { page: usize, pages: usize },
}

impl std::fmt::Display for PdfError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PdfError::Unreadable(e) => write!(f, "PDF non leggibile: {e}"),
            PdfError::NoPage { page, pages } => write!(f, "il PDF ha {pages} pagine, non c'è la pagina {page}"),
        }
    }
}

/// How many pages the PDF has.
pub fn page_count(bytes: &[u8]) -> Result<usize, PdfError> {
    let doc = Document::load_mem(bytes).map_err(|e| PdfError::Unreadable(e.to_string()))?;
    Ok(doc.get_pages().len())
}

/// Reads page `page` (from 1).
pub fn read_page(bytes: &[u8], page: usize) -> Result<Raw, PdfError> {
    let doc = Document::load_mem(bytes).map_err(|e| PdfError::Unreadable(e.to_string()))?;
    let pages = doc.get_pages();
    let Some(&id) = pages.get(&(page as u32)) else {
        return Err(PdfError::NoPage { page, pages: pages.len() });
    };
    let mut r = Reader { doc: &doc, out: Raw::default(), fonts: HashMap::new(), largest: 0.0, painted: 0 };
    let page_dict = doc.get_dictionary(id).map_err(|e| PdfError::Unreadable(e.to_string()))?;
    let media = inherited(&doc, page_dict, b"MediaBox").and_then(|o| rect(&doc, o)).unwrap_or([0.0, 0.0, 595.0, 842.0]);
    let rotate = inherited(&doc, page_dict, b"Rotate").and_then(num).unwrap_or(0.0).rem_euclid(360.0);
    // The page as it is shown: origin at the lower left corner of the media
    // box, turned by /Rotate (clockwise).
    let (w, h) = (media[2] - media[0], media[3] - media[1]);
    let shift = [1.0, 0.0, 0.0, 1.0, -media[0], -media[1]];
    let turn = match rotate as i32 {
        90 => [0.0, -1.0, 1.0, 0.0, 0.0, w],
        180 => [-1.0, 0.0, 0.0, -1.0, w, h],
        270 => [0.0, 1.0, -1.0, 0.0, h, 0.0],
        _ => IDENTITY,
    };
    let base = mul(mul(shift, turn), [MM_PER_PT, 0.0, 0.0, MM_PER_PT, 0.0, 0.0]);
    r.out.size = if matches!(rotate as i32, 90 | 270) { [h * MM_PER_PT, w * MM_PER_PT] } else { [w * MM_PER_PT, h * MM_PER_PT] };

    let content = doc.get_page_content(id);
    let resources = page_resources(&doc, id);
    r.run(&content, &resources, base, 0);
    Ok(r.out)
}

// ── Matrices: [a b c d e f], row vectors as in the PDF reference ───────────

type M = [f64; 6];
const IDENTITY: M = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

/// `m` then `n`.
fn mul(m: M, n: M) -> M {
    [
        m[0] * n[0] + m[1] * n[2],
        m[0] * n[1] + m[1] * n[3],
        m[2] * n[0] + m[3] * n[2],
        m[2] * n[1] + m[3] * n[3],
        m[4] * n[0] + m[5] * n[2] + n[4],
        m[4] * n[1] + m[5] * n[3] + n[5],
    ]
}

fn apply(m: M, p: P2) -> P2 {
    [p[0] * m[0] + p[1] * m[2] + m[4], p[0] * m[1] + p[1] * m[3] + m[5]]
}

/// How much `m` stretches lengths (on average over directions).
fn stretch(m: M) -> f64 {
    (m[0] * m[3] - m[1] * m[2]).abs().sqrt()
}

// ── Objects ────────────────────────────────────────────────────────────────

fn num(o: &Object) -> Option<f64> {
    match o {
        Object::Integer(i) => Some(*i as f64),
        Object::Real(f) => Some(*f),
        _ => None,
    }
}

fn deref<'a>(doc: &'a Document, o: &'a Object) -> &'a Object {
    match o {
        Object::Reference(id) => doc.get_object(*id).unwrap_or(o),
        _ => o,
    }
}

fn dict<'a>(doc: &'a Document, o: &'a Object) -> Option<&'a Dictionary> {
    match deref(doc, o) {
        Object::Dictionary(d) => Some(d),
        Object::Stream(s) => Some(&s.dict),
        _ => None,
    }
}

fn rect(doc: &Document, o: &Object) -> Option<[f64; 4]> {
    let Object::Array(a) = deref(doc, o) else { return None };
    let v: Vec<f64> = a.iter().filter_map(|x| num(deref(doc, x))).collect();
    (v.len() == 4).then(|| [v[0].min(v[2]), v[1].min(v[3]), v[0].max(v[2]), v[1].max(v[3])])
}

/// A page attribute, looked for in the page and then in its parents.
fn inherited<'a>(doc: &'a Document, page: &'a Dictionary, key: &[u8]) -> Option<&'a Object> {
    let mut d = page;
    for _ in 0..32 {
        if let Ok(v) = d.get(key) {
            return Some(deref(doc, v));
        }
        d = dict(doc, d.get(b"Parent").ok()?)?;
    }
    None
}

fn page_resources(doc: &Document, id: ObjectId) -> Dictionary {
    let Ok(page) = doc.get_dictionary(id) else { return Dictionary::new() };
    inherited(doc, page, b"Resources").and_then(|o| dict(doc, o)).cloned().unwrap_or_default()
}

fn names(o: &[Object]) -> Option<&[u8]> {
    match o.first()? {
        Object::Name(n) => Some(n),
        _ => None,
    }
}

// ── Fonts: from the bytes of a string to text ──────────────────────────────

#[derive(Default, Clone)]
struct Font {
    /// Two bytes a code (Type0 fonts).
    wide: bool,
    /// From the font's ToUnicode map.
    map: HashMap<u32, String>,
}

impl Font {
    fn decode(&self, bytes: &[u8]) -> String {
        let mut s = String::new();
        let codes: Vec<u32> = if self.wide {
            bytes.chunks(2).map(|c| ((c[0] as u32) << 8) | *c.get(1).unwrap_or(&0) as u32).collect()
        } else {
            bytes.iter().map(|&b| b as u32).collect()
        };
        for c in codes {
            match self.map.get(&c) {
                Some(t) => s.push_str(t),
                // Without a map: Latin-1, which matches WinAnsi for digits,
                // letters and the usual signs.
                None if !self.wide => s.push(char::from_u32(c).unwrap_or('?')),
                None => {}
            }
        }
        s
    }
}

fn read_font(doc: &Document, d: &Dictionary) -> Font {
    let wide = matches!(d.get(b"Subtype").map(|o| deref(doc, o)), Ok(Object::Name(n)) if n == b"Type0");
    let mut map = HashMap::new();
    if let Ok(Object::Stream(s)) = d.get(b"ToUnicode").map(|o| deref(doc, o)) {
        if let Ok(data) = s.decompressed_content() {
            map = parse_cmap(&data);
        }
    }
    Font { wide, map }
}

/// The `bfchar` and `bfrange` entries of a ToUnicode CMap.
fn parse_cmap(data: &[u8]) -> HashMap<u32, String> {
    let text = String::from_utf8_lossy(data);
    let mut map = HashMap::new();
    let hex = |t: &str| -> Option<Vec<u8>> {
        let t = t.trim_matches(|c| c == '<' || c == '>');
        (0..t.len()).step_by(2).map(|i| u8::from_str_radix(t.get(i..i + 2)?, 16).ok()).collect()
    };
    let code = |t: &str| hex(t).map(|b| b.iter().fold(0u32, |a, &x| (a << 8) | x as u32));
    let unicode = |b: &[u8]| -> String {
        let units: Vec<u16> = b.chunks(2).map(|c| ((c[0] as u16) << 8) | *c.get(1).unwrap_or(&0) as u16).collect();
        String::from_utf16_lossy(&units)
    };
    // Tokens: <hex> and [ ] and words.
    let mut tokens = Vec::new();
    let mut rest = text.as_ref();
    while let Some(i) = rest.find(|c: char| c == '<' || c == '[' || c == ']' || c.is_alphabetic()) {
        rest = &rest[i..];
        if rest.starts_with("<<") {
            rest = &rest[2..];
        } else if rest.starts_with('<') {
            let end = rest.find('>').unwrap_or(rest.len() - 1);
            tokens.push(&rest[..=end]);
            rest = &rest[end + 1..];
        } else if rest.starts_with('[') || rest.starts_with(']') {
            tokens.push(&rest[..1]);
            rest = &rest[1..];
        } else {
            let end = rest.find(|c: char| !c.is_alphanumeric()).unwrap_or(rest.len());
            tokens.push(&rest[..end]);
            rest = &rest[end..];
        }
    }
    let mut i = 0;
    let mut mode = "";
    while i < tokens.len() {
        let t = tokens[i];
        match t {
            "beginbfchar" | "beginbfrange" => mode = t,
            "endbfchar" | "endbfrange" => mode = "",
            _ if mode == "beginbfchar" && t.starts_with('<') && i + 1 < tokens.len() => {
                if let (Some(c), Some(u)) = (code(t), hex(tokens[i + 1])) {
                    map.insert(c, unicode(&u));
                }
                i += 1;
            }
            _ if mode == "beginbfrange" && t.starts_with('<') && i + 2 < tokens.len() => {
                let (lo, hi) = (code(t), code(tokens[i + 1]));
                if tokens[i + 2] == "[" {
                    let mut j = i + 3;
                    let mut c = lo.unwrap_or(0);
                    while j < tokens.len() && tokens[j] != "]" {
                        if let Some(u) = hex(tokens[j]) {
                            map.insert(c, unicode(&u));
                        }
                        c += 1;
                        j += 1;
                    }
                    i = j;
                } else if let (Some(lo), Some(hi), Some(u)) = (lo, hi, hex(tokens[i + 2])) {
                    let first = unicode(&u);
                    let mut chars: Vec<char> = first.chars().collect();
                    for c in lo..=hi.min(lo + 0xFFFF) {
                        map.insert(c, chars.iter().collect());
                        if let Some(last) = chars.last_mut() {
                            *last = char::from_u32(*last as u32 + 1).unwrap_or(*last);
                        }
                    }
                    i += 2;
                }
            }
            _ => {}
        }
        i += 1;
    }
    map
}

// ── The content stream ─────────────────────────────────────────────────────

#[derive(Clone)]
struct State {
    ctm: M,
    width: f64,
    /// The fill colour is white (the path is a mask, not a drawing).
    fill_white: bool,
    stroke_white: bool,
    fill: Rgb,
    stroke: Rgb,
    /// The fill colour is a pattern.
    fill_pattern: bool,
    font_size: f64,
    leading: f64,
    h_scale: f64,
    rise: f64,
}

impl Default for State {
    fn default() -> Self {
        State { ctm: IDENTITY, width: 1.0, fill_white: false, stroke_white: false, fill: BLACK, stroke: BLACK, fill_pattern: false, font_size: 0.0, leading: 0.0, h_scale: 1.0, rise: 0.0 }
    }
}

struct Reader<'a> {
    doc: &'a Document,
    out: Raw,
    fonts: HashMap<ObjectId, Font>,
    /// Paths painted so far.
    painted: usize,
    /// Area (mm²) of the largest image read so far.
    largest: f64,
}

/// Is a colour given by these operands white?
fn white(ops: &[Object]) -> bool {
    let v: Vec<f64> = ops.iter().filter_map(num).collect();
    match v.len() {
        1 | 3 => v.iter().all(|&x| x >= 0.999),
        4 => v.iter().all(|&x| x <= 0.001),
        _ => false,
    }
}

/// The colour given by these operands: grey, RGB or CMYK by their number.
/// `None` for a pattern (a name) or anything else.
fn rgb(ops: &[Object]) -> Option<Rgb> {
    if ops.iter().any(|o| matches!(o, Object::Name(_))) {
        return None;
    }
    let v: Vec<f64> = ops.iter().filter_map(num).map(|x| x.clamp(0.0, 1.0)).collect();
    let b = |x: f64| (x * 255.0).round() as u8;
    match v.len() {
        1 => Some([b(v[0]); 3]),
        3 => Some([b(v[0]), b(v[1]), b(v[2])]),
        4 => {
            let k = 1.0 - v[3];
            Some([b((1.0 - v[0]) * k), b((1.0 - v[1]) * k), b((1.0 - v[2]) * k)])
        }
        _ => None,
    }
}

impl Reader<'_> {
    fn font(&mut self, resources: &Dictionary, name: &[u8]) -> Font {
        let doc = self.doc;
        let Some(fonts) = resources.get(b"Font").ok().and_then(|o| dict(doc, o)) else { return Font::default() };
        let Ok(o) = fonts.get(name) else { return Font::default() };
        let key = match o {
            Object::Reference(id) => *id,
            _ => (0, 0),
        };
        if key != (0, 0) {
            if let Some(f) = self.fonts.get(&key) {
                return f.clone();
            }
        }
        let f = dict(doc, o).map(|d| read_font(doc, d)).unwrap_or_default();
        if key != (0, 0) {
            self.fonts.insert(key, f.clone());
        }
        f
    }

    fn run(&mut self, content: &[u8], resources: &Dictionary, ctm: M, depth: usize) {
        if depth > 16 {
            return;
        }
        let Ok(content) = Content::decode(content) else { return };
        let mut st = State { ctm, ..State::default() };
        let mut stack: Vec<State> = Vec::new();
        // The path being built, already on the paper.
        let mut path: Vec<(Vec<P2>, bool)> = Vec::new();
        let mut cur: P2 = [0.0, 0.0];
        let mut tm = IDENTITY;
        let mut tlm = IDENTITY;
        let mut font = Font::default();

        for op in &content.operations {
            let o = &op.operands;
            let n = |i: usize| o.get(i).and_then(num).unwrap_or(0.0);
            let to_paper = |st: &State, x: f64, y: f64| apply(st.ctm, [x, y]);
            match op.operator.as_str() {
                "q" => stack.push(st.clone()),
                "Q" => {
                    if let Some(s) = stack.pop() {
                        st = s;
                    }
                }
                "cm" => st.ctm = mul([n(0), n(1), n(2), n(3), n(4), n(5)], st.ctm),
                "w" => st.width = n(0),
                "g" | "rg" | "k" | "sc" | "scn" => {
                    st.fill_white = white(o);
                    match rgb(o) {
                        Some(c) => {
                            st.fill = c;
                            st.fill_pattern = false;
                        }
                        None => {
                            st.fill_pattern = true;
                            st.fill = [128, 128, 128];
                        }
                    }
                }
                "G" | "RG" | "K" | "SC" | "SCN" => {
                    st.stroke_white = white(o);
                    if let Some(c) = rgb(o) {
                        st.stroke = c;
                    }
                }
                // A new colour space: its initial colour is black.
                "cs" => {
                    st.fill = BLACK;
                    st.fill_white = false;
                    st.fill_pattern = names(o) == Some(b"Pattern".as_slice());
                }
                "CS" => {
                    st.stroke = BLACK;
                    st.stroke_white = false;
                }
                // Path construction.
                "m" => {
                    cur = [n(0), n(1)];
                    path.push((vec![to_paper(&st, n(0), n(1))], false));
                }
                "l" => {
                    cur = [n(0), n(1)];
                    let p = to_paper(&st, n(0), n(1));
                    match path.last_mut() {
                        Some((pts, false)) => pts.push(p),
                        _ => path.push((vec![p], false)),
                    }
                }
                "c" | "v" | "y" => {
                    let (c1, c2, end) = match op.operator.as_str() {
                        "c" => ([n(0), n(1)], [n(2), n(3)], [n(4), n(5)]),
                        "v" => (cur, [n(0), n(1)], [n(2), n(3)]),
                        _ => ([n(0), n(1)], [n(2), n(3)], [n(2), n(3)]),
                    };
                    let p0 = cur;
                    // Eight chords: enough for the arcs of doors and fixtures.
                    let pts: Vec<P2> = (1..=8)
                        .map(|i| {
                            let t = i as f64 / 8.0;
                            let u = 1.0 - t;
                            let b = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
                            let x = b[0] * p0[0] + b[1] * c1[0] + b[2] * c2[0] + b[3] * end[0];
                            let y = b[0] * p0[1] + b[1] * c1[1] + b[2] * c2[1] + b[3] * end[1];
                            to_paper(&st, x, y)
                        })
                        .collect();
                    cur = end;
                    match path.last_mut() {
                        Some((v, false)) => v.extend(pts),
                        _ => path.push((pts, false)),
                    }
                }
                "h" => {
                    if let Some((_, closed)) = path.last_mut() {
                        *closed = true;
                    }
                }
                "re" => {
                    let (x, y, w, h) = (n(0), n(1), n(2), n(3));
                    let pts = [[x, y], [x + w, y], [x + w, y + h], [x, y + h]].iter().map(|p| to_paper(&st, p[0], p[1])).collect();
                    path.push((pts, true));
                    cur = [x, y];
                }
                // Path painting.
                "S" | "s" | "f" | "F" | "f*" | "B" | "B*" | "b" | "b*" | "n" => {
                    let opn = op.operator.as_str();
                    let close = matches!(opn, "s" | "b" | "b*");
                    let stroke = matches!(opn, "S" | "s" | "B" | "B*" | "b" | "b*") && !st.stroke_white;
                    let fill = matches!(opn, "f" | "F" | "f*" | "B" | "B*" | "b" | "b*") && !st.fill_white;
                    let width = st.width * stretch(st.ctm);
                    self.painted += 1;
                    if stroke {
                        for (pts, closed) in &path {
                            if pts.len() >= 2 {
                                self.out.strokes.push(Stroke { pts: pts.clone(), closed: *closed || close, width, color: st.stroke, order: self.painted });
                            }
                        }
                    }
                    if fill {
                        let rings: Vec<Vec<P2>> = path.iter().filter(|(p, _)| p.len() >= 3).map(|(p, _)| p.clone()).collect();
                        if !rings.is_empty() {
                            self.out.fills.push(Fill { rings, color: st.fill, pattern: st.fill_pattern, order: self.painted });
                        }
                    }
                    path.clear();
                }
                // Text.
                "BT" => {
                    tm = IDENTITY;
                    tlm = IDENTITY;
                }
                "Tf" => {
                    if let Some(name) = names(o) {
                        font = self.font(resources, name);
                    }
                    st.font_size = n(1);
                }
                "TL" => st.leading = n(0),
                "Tz" => st.h_scale = n(0) / 100.0,
                "Ts" => st.rise = n(0),
                "Td" | "TD" => {
                    if op.operator == "TD" {
                        st.leading = -n(1);
                    }
                    tlm = mul([1.0, 0.0, 0.0, 1.0, n(0), n(1)], tlm);
                    tm = tlm;
                }
                "Tm" => {
                    tlm = [n(0), n(1), n(2), n(3), n(4), n(5)];
                    tm = tlm;
                }
                "T*" => {
                    tlm = mul([1.0, 0.0, 0.0, 1.0, 0.0, -st.leading], tlm);
                    tm = tlm;
                }
                "Tj" | "TJ" | "'" | "\"" => {
                    if op.operator != "Tj" && op.operator != "TJ" {
                        tlm = mul([1.0, 0.0, 0.0, 1.0, 0.0, -st.leading], tlm);
                        tm = tlm;
                    }
                    let mut value = String::new();
                    for x in o {
                        match x {
                            Object::String(b, _) => value.push_str(&font.decode(b)),
                            Object::Array(items) => {
                                for it in items {
                                    match it {
                                        Object::String(b, _) => value.push_str(&font.decode(b)),
                                        // A wide gap between letters is a space.
                                        it if num(it).is_some_and(|k| k < -200.0) => value.push(' '),
                                        _ => {}
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                    let value = value.trim().to_string();
                    if !value.is_empty() {
                        let trm = mul(mul([st.font_size * st.h_scale, 0.0, 0.0, st.font_size, 0.0, st.rise], tm), st.ctm);
                        let at = [trm[4], trm[5]];
                        let height = (trm[2] * trm[2] + trm[3] * trm[3]).sqrt();
                        let angle = trm[1].atan2(trm[0]).to_degrees();
                        self.out.texts.push(RawText { at, height, angle, value });
                    }
                }
                // Forms and images.
                "Do" => {
                    let Some(name) = names(o) else { continue };
                    let doc = self.doc;
                    let Some(xobjects) = resources.get(b"XObject").ok().and_then(|x| dict(doc, x)) else { continue };
                    let Some(Object::Stream(s)) = xobjects.get(name).ok().map(|x| deref(doc, x)) else { continue };
                    match s.dict.get(b"Subtype") {
                        Ok(Object::Name(t)) if t == b"Form" => {
                            let m = match s.dict.get(b"Matrix").map(|x| deref(doc, x)) {
                                Ok(Object::Array(a)) if a.len() == 6 => {
                                    let v: Vec<f64> = a.iter().map(|x| num(deref(doc, x)).unwrap_or(0.0)).collect();
                                    [v[0], v[1], v[2], v[3], v[4], v[5]]
                                }
                                _ => IDENTITY,
                            };
                            let res = s.dict.get(b"Resources").ok().and_then(|x| dict(doc, x)).cloned().unwrap_or_else(|| resources.clone());
                            if let Ok(data) = s.decompressed_content() {
                                self.run(&data, &res, mul(m, st.ctm), depth + 1);
                            }
                        }
                        Ok(Object::Name(t)) if t == b"Image" => {
                            self.out.images += 1;
                            let m = st.ctm;
                            let area = (m[0] * m[3] - m[1] * m[2]).abs();
                            if area > self.largest {
                                self.largest = area;
                                match image_gray(doc, s) {
                                    Ok(g) => {
                                        self.out.scan = Some(place(&g, m));
                                        self.out.scan_error = None;
                                    }
                                    Err(e) => {
                                        self.out.scan = None;
                                        self.out.scan_error = Some(e);
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                }
                "BI" => self.out.images += 1,
                _ => {}
            }
        }
    }
}

// ── Images (scanned pages) ──────────────────────────────────────────────────

fn filters(doc: &Document, d: &Dictionary) -> Vec<Vec<u8>> {
    match d.get(b"Filter").map(|o| deref(doc, o)) {
        Ok(Object::Name(n)) => vec![n.clone()],
        Ok(Object::Array(a)) => a.iter().filter_map(|o| if let Object::Name(n) = deref(doc, o) { Some(n.clone()) } else { None }).collect(),
        _ => Vec::new(),
    }
}

fn int(doc: &Document, d: &Dictionary, key: &[u8]) -> Option<i64> {
    d.get(key).ok().and_then(|o| num(deref(doc, o))).map(|v| v as i64)
}

/// The pixels of an image XObject, in grey.
fn image_gray(doc: &Document, s: &lopdf::Stream) -> Result<Gray, String> {
    let d = &s.dict;
    let w = int(doc, d, b"Width").unwrap_or(0).max(0) as usize;
    let h = int(doc, d, b"Height").unwrap_or(0).max(0) as usize;
    if w == 0 || h == 0 {
        return Err("immagine senza dimensioni".into());
    }
    let f = filters(doc, d);
    let last = f.last().map(|n| n.as_slice());
    let params = d.get(b"DecodeParms").ok().map(|o| deref(doc, o)).and_then(|o| match o {
        Object::Dictionary(p) => Some(p.clone()),
        Object::Array(a) => a.last().and_then(|x| dict(doc, x)).cloned(),
        _ => None,
    });
    // Decode [1 0]: the samples are the other way round.
    let inverted = matches!(d.get(b"Decode").map(|o| deref(doc, o)), Ok(Object::Array(a)) if a.first().and_then(num) == Some(1.0));
    let mask = matches!(d.get(b"ImageMask").map(|o| deref(doc, o)), Ok(Object::Boolean(true)));
    match last {
        Some(b"DCTDecode") if f.len() == 1 => {
            let img = image::load_from_memory_with_format(&s.content, image::ImageFormat::Jpeg).map_err(|e| e.to_string())?;
            let g = img.into_luma8();
            let mut px = g.into_raw();
            if inverted {
                px.iter_mut().for_each(|v| *v = 255 - *v);
            }
            Ok(Gray { w, h, px })
        }
        Some(b"CCITTFaxDecode") if f.len() == 1 => {
            let p = params.unwrap_or_default();
            let k = int(doc, &p, b"K").unwrap_or(0);
            let cols = int(doc, &p, b"Columns").unwrap_or(1728).max(1) as u32;
            let mut px = Vec::with_capacity(w * h);
            let mut line = |t: &[u32]| {
                px.extend(fax::decoder::pels(t, cols).take(w).map(|c| if matches!(c, fax::Color::Black) { 0u8 } else { 255u8 }));
            };
            let ok = if k < 0 {
                fax::decoder::decode_g4(s.content.iter().copied(), cols, Some(h as u32), &mut line)
            } else {
                fax::decoder::decode_g3(s.content.iter().copied(), &mut line)
            };
            if ok.is_none() && px.is_empty() {
                return Err("immagine fax (CCITT) non leggibile".into());
            }
            px.resize(w * h, 255);
            if inverted {
                px.iter_mut().for_each(|v| *v = 255 - *v);
            }
            Ok(Gray { w, h, px })
        }
        Some(b"JBIG2Decode") => Err("immagine JBIG2: formato non ancora supportato".into()),
        Some(b"JPXDecode") => Err("immagine JPEG 2000: formato non ancora supportato".into()),
        _ => {
            let data = s.decompressed_content().unwrap_or_else(|_| s.content.clone());
            let bpc = if mask { 1 } else { int(doc, d, b"BitsPerComponent").unwrap_or(8) as usize };
            if !matches!(bpc, 1 | 8) {
                return Err(format!("immagine a {bpc} bit per componente: non ancora supportata"));
            }
            // Components: whatever makes the rows fill the data.
            let n = [1usize, 3, 4].into_iter().find(|&n| (w * n * bpc).div_ceil(8) * h <= data.len() && (w * n * bpc).div_ceil(8) * h * 2 > data.len()).ok_or("immagine con dati incompleti")?;
            let row = (w * n * bpc).div_ceil(8);
            let mut px = vec![255u8; w * h];
            for y in 0..h {
                let r = &data[y * row..(y + 1) * row];
                for x in 0..w {
                    px[y * w + x] = if bpc == 1 {
                        let bit = (r[x / 8] >> (7 - x % 8)) & 1;
                        // Grey: 1 is white. Image mask: 0 paints.
                        if bit == 1 { 255 } else { 0 }
                    } else {
                        match n {
                            1 => r[x],
                            3 => ((r[3 * x] as u32 * 30 + r[3 * x + 1] as u32 * 59 + r[3 * x + 2] as u32 * 11) / 100) as u8,
                            _ => {
                                let (c, m, yy, kk) = (r[4 * x] as u32, r[4 * x + 1] as u32, r[4 * x + 2] as u32, r[4 * x + 3] as u32);
                                (255 - ((c * 30 + m * 59 + yy * 11) / 100 + kk).min(255)) as u8
                            }
                        }
                    };
                }
            }
            if inverted {
                px.iter_mut().for_each(|v| *v = 255 - *v);
            }
            Ok(Gray { w, h, px })
        }
    }
}

/// The image as it is shown on the page (turned or mirrored by its matrix
/// `m`, in mm), and its resolution in pixels per inch.
fn place(g: &Gray, m: M) -> (Gray, f64) {
    let uw = (m[0] * m[0] + m[1] * m[1]).sqrt();
    let dpi = g.w as f64 / (uw / 25.4);
    // Upright and not mirrored: as it is.
    if m[1].abs() < 1e-9 && m[2].abs() < 1e-9 && m[0] > 0.0 && m[3] > 0.0 {
        return (g.clone(), dpi);
    }
    let corners = [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0]].map(|[u, v]| apply(m, [u, v]));
    let (x0, x1) = corners.iter().fold((f64::MAX, f64::MIN), |a, c| (a.0.min(c[0]), a.1.max(c[0])));
    let (y0, y1) = corners.iter().fold((f64::MAX, f64::MIN), |a, c| (a.0.min(c[1]), a.1.max(c[1])));
    // Pixels per mm, as along the image's own width.
    let k = g.w as f64 / uw;
    let (w, h) = (((x1 - x0) * k).round().max(1.0) as usize, ((y1 - y0) * k).round().max(1.0) as usize);
    let det = m[0] * m[3] - m[1] * m[2];
    let mut px = vec![255u8; w * h];
    for y in 0..h {
        for x in 0..w {
            let p = [x0 + (x as f64 + 0.5) / k - m[4], y1 - (y as f64 + 0.5) / k - m[5]];
            // (u, v) with u·(m0, m1) + v·(m2, m3) = p.
            let u = (p[0] * m[3] - p[1] * m[2]) / det;
            let v = (m[0] * p[1] - m[1] * p[0]) / det;
            if (0.0..1.0).contains(&u) && (0.0..1.0).contains(&v) {
                let (i, j) = ((u * g.w as f64) as usize, ((1.0 - v) * g.h as f64) as usize);
                px[y * w + x] = g.px[j.min(g.h - 1) * g.w + i.min(g.w - 1)];
            }
        }
    }
    (Gray { w, h, px }, dpi)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cmap_bfchar_and_bfrange() {
        let cmap = b"begincmap\n2 beginbfchar\n<0003> <0020>\n<0011> <002E>\nendbfchar\n1 beginbfrange\n<0013> <001C> <0030>\nendbfrange\nendcmap";
        let m = parse_cmap(cmap);
        assert_eq!(m[&0x03], " ");
        assert_eq!(m[&0x11], ".");
        assert_eq!(m[&0x13], "0");
        assert_eq!(m[&0x1C], "9");
    }

    #[test]
    fn matrices_compose_like_the_pdf_reference() {
        // Translate then scale: a point at the origin ends at (20, 40).
        let m = mul([1.0, 0.0, 0.0, 1.0, 10.0, 20.0], [2.0, 0.0, 0.0, 2.0, 0.0, 0.0]);
        assert_eq!(apply(m, [0.0, 0.0]), [20.0, 40.0]);
    }
}
