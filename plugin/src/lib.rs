// SPDX-License-Identifier: GPL-3.0-only
//! Plan2DXF for Open CAD Studio: a thin link between the host and the
//! engine (`plan2dxf-core`). The engine does the work; this file only picks
//! the file, sets the scale and puts the result in the drawing.
//!
//! If Open CAD Studio changes or goes away, only this folder is affected:
//! the engine, the command line and the web page carry on.

use std::sync::Mutex;

use ocs_plugin_api::host::codec;
use ocs_plugin_api::dialog::{DialogControl, DialogDef, DialogResponse, DialogValue};
use ocs_plugin_api::host::{BuiltinPlugin, CommandStep, HostApi, InteractiveCommand, LayerConfig, TableOperation};
use ocs_plugin_api::manifest::{ApiVersion, PluginManifest};
use ocs_plugin_api::ribbon::{CadModule, IconKind, ModuleEvent, RibbonGroup, RibbonItem, ToolDef};

use codec::entities::{BoundaryEdge, BoundaryPath, BoundaryPathFlags, Hatch, Line, PolylineEdge, Text};
use codec::{Color, EntityType, LineWeight, Vector2, Vector3};
use plan2dxf_core::model::{lineweight, BLACK};
use plan2dxf_core::{convert, Layer, Options, Rgb};

pub const PLUGIN_ID: &str = "opencad.plan2dxf";

static MANIFEST: PluginManifest = PluginManifest {
    id: PLUGIN_ID,
    name: "Plan2DXF",
    version: env!("CARGO_PKG_VERSION"),
    description: "Imports an architectural drawing (vector PDF or scan) with walls, dimensions and hatches on their own layers, \
                  keeping the colours and widths of the pens. \
                  The same engine also works without Open CAD Studio, in the browser and from the command line.",
    api_version: ApiVersion::CURRENT,
    ribbon_order: 62,
    xdata_apps: &[],
    command_prefixes: &["P2D_"],
};

/// Scale of the drawings to import (100 = 1:100); `None`: found from the
/// dimension values. The result is in real millimetres.
static SCALE: Mutex<Option<f64>> = Mutex::new(None);

/// A PDF of several sheets waiting for the answer of the window: its path
/// and the sheet chosen (`None`: all of them).
static PENDING: Mutex<Option<(String, Option<usize>)>> = Mutex::new(None);

struct Plan2DxfPlugin;

impl BuiltinPlugin for Plan2DxfPlugin {
    fn manifest(&self) -> &'static PluginManifest {
        &MANIFEST
    }

    fn ribbon(&self) -> Box<dyn CadModule> {
        Box::new(Module)
    }

    fn dispatch(&self, host: &mut dyn HostApi, cmd: &str) -> bool {
        let (name, rest) = cmd.split_once(' ').unwrap_or((cmd, ""));
        match name.to_ascii_uppercase().as_str() {
            "P2D_IMPORTA" => import(host, rest.trim().trim_matches('"')),
            "P2D_SCALA" => set_scale(host, rest.trim()),
            "P2D_IMPORTA_SCELTA" => {
                if let Some((path, page)) = PENDING.lock().unwrap_or_else(|e| e.into_inner()).take() {
                    import_pages(host, &path, page);
                }
            }
            _ => return false,
        }
        true
    }
}

fn scale() -> Option<f64> {
    *SCALE.lock().unwrap_or_else(|e| e.into_inner())
}

fn describe(s: Option<f64>) -> String {
    match s {
        Some(s) => format!("1:{s}"),
        None => "ricavata dalle quote".into(),
    }
}

fn set_scale(host: &mut dyn HostApi, arg: &str) {
    let arg = arg.trim_start_matches("1:");
    let new = if arg.eq_ignore_ascii_case("auto") {
        Some(None)
    } else {
        arg.replace(',', ".").parse::<f64>().ok().filter(|s| *s > 0.0).map(Some)
    };
    match new {
        Some(s) => {
            *SCALE.lock().unwrap_or_else(|e| e.into_inner()) = s;
            host.push_info(&format!("P2D_SCALA: i prossimi disegni saranno importati con scala {}.", describe(s)));
        }
        None => host.push_info(&format!(
            "P2D_SCALA: scala attuale {}. Scrivi per esempio «P2D_SCALA 50» per 1:50, oppure «P2D_SCALA AUTO» per ricavarla dalle quote.",
            describe(scale())
        )),
    }
}

fn ensure_layer(host: &mut dyn HostApi, layer: Layer) {
    let name = layer.name();
    if host.document().layers.get(name).is_some() {
        return;
    }
    let config = || LayerConfig { name: name.to_string(), color: Some(codec::types::Color::from_index(layer.aci())), ..Default::default() };
    if host.add_layer(config()).is_none() {
        let _ = host.table_operation(TableOperation::LayerCreate { config: config() });
    }
}

/// The reader of the words of scans: its model next to the plugin, loaded
/// once.
fn reader() -> Option<std::sync::Arc<plan2dxf_core::ocr::Reader>> {
    static READER: std::sync::OnceLock<Option<std::sync::Arc<plan2dxf_core::ocr::Reader>>> = std::sync::OnceLock::new();
    READER
        .get_or_init(|| {
            let dir = std::path::PathBuf::from(std::env::var_os("APPDATA")?).join("OpenCADStudio").join("plugins").join("opencad.plan2dxf");
            let model = std::fs::read(dir.join(plan2dxf_core::ocr::MODEL_FILE)).ok()?;
            plan2dxf_core::ocr::Reader::new(model).ok().map(std::sync::Arc::new)
        })
        .clone()
}

/// Black as colour 7 (black on white, white on black), else the exact colour.
fn colour(c: Rgb) -> Color {
    if c == BLACK { Color::from_index(7) } else { Color::Rgb { r: c[0], g: c[1], b: c[2] } }
}

fn import(host: &mut dyn HostApi, path: &str) {
    if path.is_empty() {
        host.push_error("P2D_IMPORTA: nessun file scelto.");
        return;
    }
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) => {
            host.push_error(&format!("P2D_IMPORTA: {path}: {e}"));
            return;
        }
    };
    let pages = plan2dxf_core::pdf::page_count(&bytes).unwrap_or(0);
    if pages > 1 {
        // Which sheet: asked in a window, answered in P2D_IMPORTA_SCELTA.
        host.start_interactive(Box::new(SheetAsk { path: path.to_string(), pages }));
        return;
    }
    import_pages(host, path, Some(1));
}

/// The window asking which sheet of a PDF to import, or all of them.
struct SheetAsk {
    path: String,
    pages: usize,
}

impl InteractiveCommand for SheetAsk {
    fn prompt(&self) -> String {
        "Plan2DXF: scegli il foglio da importare".into()
    }

    fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
        CommandStep::NeedPoint
    }

    fn modal_dialog(&self) -> Option<DialogDef> {
        let name = std::path::Path::new(&self.path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let mut options = vec!["Tutti i fogli, uno accanto all'altro".to_string()];
        options.extend((1..=self.pages).map(|p| format!("Foglio {p}")));
        Some(
            DialogDef::new("Plan2DXF — quale foglio?")
                .with_control(DialogControl::InfoText {
                    text: format!("Il PDF «{name}» ha {} fogli. Scegli quale vettorializzare, oppure tutti.", self.pages),
                    align_h: None,
                })
                .with_control(DialogControl::Choice { id: "sheet".into(), label: "Foglio".into(), options, default_index: 1 })
                .submit_label("Importa")
                .cancel_label("Annulla")
                .width(460.0),
        )
    }

    fn on_dialog_response(&mut self, response: DialogResponse) -> CommandStep {
        let DialogResponse::Submitted(m) = response else { return CommandStep::Cancel };
        let index = match m.get("sheet") {
            Some(DialogValue::Choice { index, .. }) => *index,
            _ => 1,
        };
        *PENDING.lock().unwrap_or_else(|e| e.into_inner()) = Some((self.path.clone(), (index > 0).then_some(index)));
        CommandStep::Dispatch("P2D_IMPORTA_SCELTA".into())
    }
}

/// Imports sheet `page` of the file, or all its sheets side by side.
fn import_pages(host: &mut dyn HostApi, path: &str, page: Option<usize>) {
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) => {
            host.push_error(&format!("P2D_IMPORTA: {path}: {e}"));
            return;
        }
    };
    let pages: Vec<usize> = match page {
        Some(p) => vec![p],
        None => (1..=plan2dxf_core::pdf::page_count(&bytes).unwrap_or(1).max(1)).collect(),
    };
    let scale = scale();
    host.begin_undo_group("Plan2DXF");
    for l in Layer::ALL {
        ensure_layer(host, l);
    }
    // Each sheet to the right of the one before, a tenth of its width apart.
    let mut next_x: Option<f64> = None;
    for &p in &pages {
        let mut d = match convert(&bytes, &Options { page: p, scale, reader: reader(), ..Options::default() }) {
            Ok(d) => d,
            Err(e) => {
                host.push_error(&format!("P2D_IMPORTA: foglio {p}: {e}."));
                continue;
            }
        };
        let (x0, x1) = extent_x(&d);
        let dx = next_x.map_or(0.0, |n| n - x0);
        shift(&mut d, dx);
        next_x = Some(x1 + dx + (x1 - x0) * 0.1);
        let tag = if pages.len() > 1 { format!("P2D_IMPORTA: foglio {p}: ") } else { "P2D_IMPORTA: ".to_string() };
        add_drawing(host, &d, &tag);
    }
    host.end_undo_group();
    host.set_dirty();
}

/// From the left to the right of everything drawn.
fn extent_x(d: &plan2dxf_core::Drawing) -> (f64, f64) {
    let xs = d
        .lines
        .iter()
        .flat_map(|l| [l.a[0], l.b[0]])
        .chain(d.hatches.iter().flat_map(|h| h.rings.iter().flatten().map(|p| p[0])))
        .chain(d.texts.iter().map(|t| t.at[0]));
    let (lo, hi) = xs.fold((f64::MAX, f64::MIN), |(lo, hi), x| (lo.min(x), hi.max(x)));
    if lo > hi { (0.0, 0.0) } else { (lo, hi) }
}

fn shift(d: &mut plan2dxf_core::Drawing, dx: f64) {
    if dx == 0.0 {
        return;
    }
    for l in &mut d.lines {
        l.a[0] += dx;
        l.b[0] += dx;
    }
    for h in &mut d.hatches {
        for p in h.rings.iter_mut().flatten() {
            p[0] += dx;
        }
    }
    for t in &mut d.texts {
        t.at[0] += dx;
    }
}

fn add_drawing(host: &mut dyn HostApi, d: &plan2dxf_core::Drawing, tag: &str) {
    let mut ents: Vec<EntityType> = Vec::with_capacity(d.hatches.len() + d.lines.len() + d.texts.len());
    // Fills first: the lines are drawn over them.
    for h in &d.hatches {
        let mut e = Hatch::solid();
        for (i, r) in h.rings.iter().filter(|r| r.len() >= 3).enumerate() {
            let mut flags = BoundaryPathFlags::new();
            flags.set_polyline(true);
            flags.set_external(i == 0);
            let mut path = BoundaryPath::with_flags(flags);
            path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(r.iter().map(|p| Vector2::new(p[0], p[1])).collect(), true)));
            e.add_path(path);
        }
        if !e.has_paths() {
            continue;
        }
        e.common.layer = h.layer.name().to_string();
        e.common.color = colour(h.color);
        ents.push(EntityType::Hatch(Box::new(e)));
    }
    for l in &d.lines {
        let mut e = Line::new();
        e.start = Vector3::new(l.a[0], l.a[1], 0.0);
        e.end = Vector3::new(l.b[0], l.b[1], 0.0);
        e.common.layer = l.layer.name().to_string();
        e.common.color = colour(l.color);
        e.common.line_weight = LineWeight::Value(lineweight(l.width));
        ents.push(EntityType::Line(e));
    }
    for t in &d.texts {
        let mut e = Text::with_value(t.value.clone(), Vector3::new(t.at[0], t.at[1], 0.0)).with_height(t.height);
        e.rotation = t.angle.to_radians();
        e.common.layer = t.layer.name().to_string();
        ents.push(EntityType::Text(e));
    }
    host.add_entities(ents);
    host.push_info(&format!(
        "{tag}unità millimetri. Linee: {} su MURI, {} su QUOTE, {} su RETINI, {} su ALTRO; campiture {} su RETINI; testi {}, quote lette {}.",
        d.count(Layer::Walls),
        d.count(Layer::Dimensions),
        d.count(Layer::Hatches),
        d.count(Layer::Other),
        d.hatch_count(Layer::Hatches),
        d.texts.len(),
        d.dimensions.len()
    ));
    for n in &d.notes {
        host.push_info(&format!("{tag}{n}"));
    }
    for c in d.report.conflict_lines() {
        host.push_info(&format!("{tag}{c}"));
    }
}

// ── Ribbon ──────────────────────────────────────────────────────────────────

struct Module;

impl CadModule for Module {
    fn id(&self) -> &'static str {
        "plan2dxf"
    }

    fn title(&self) -> &'static str {
        "Plan2DXF"
    }

    fn ribbon_groups(&self) -> &[RibbonGroup] {
        static GROUPS: std::sync::OnceLock<Vec<RibbonGroup>> = std::sync::OnceLock::new();
        GROUPS.get_or_init(|| {
            vec![RibbonGroup {
                title: "Importa",
                tools: vec![
                    RibbonItem::LargeTool(ToolDef {
                        id: "P2D_IMPORTA",
                        label: "Importa disegno",
                        icon: IconKind::Svg(include_bytes!("../icons/import.svg")),
                        event: ModuleEvent::PluginFileDialog {
                            command: "P2D_IMPORTA".to_string(),
                            title: "Scegli il disegno da importare".to_string(),
                            filter_name: "Disegni".to_string(),
                            extensions: ["pdf", "png", "jpg", "jpeg", "tif", "tiff"].iter().map(|e| e.to_string()).collect(),
                        },
                    }),
                    RibbonItem::LargeTool(ToolDef {
                        id: "P2D_SCALA",
                        label: "Scala",
                        icon: IconKind::Svg(include_bytes!("../icons/scale.svg")),
                        event: ModuleEvent::Command("P2D_SCALA".to_string()),
                    }),
                ],
            }]
        })
    }
}

ocs_plugin_api::export_plugin!(Plan2DxfPlugin);
