// SPDX-License-Identifier: GPL-3.0-only
//! Plan2DXF for Open CAD Studio: a thin link between the host and the
//! engine (`plan2dxf-core`). The engine does the work; this file only picks
//! the file, sets the scale and puts the result in the drawing.
//!
//! If Open CAD Studio changes or goes away, only this folder is affected:
//! the engine, the command line and the web page carry on.

use std::sync::Mutex;

use ocs_plugin_api::host::codec;
use ocs_plugin_api::host::{BuiltinPlugin, HostApi, LayerConfig, TableOperation};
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
    let scale = scale();
    let d = match convert(&bytes, &Options { scale, reader: reader(), ..Options::default() }) {
        Ok(d) => d,
        Err(e) => {
            host.push_error(&format!("P2D_IMPORTA: {e}."));
            return;
        }
    };
    host.begin_undo_group("Plan2DXF");
    for l in Layer::ALL {
        ensure_layer(host, l);
    }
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
    host.end_undo_group();
    host.set_dirty();
    host.push_info(&format!(
        "P2D_IMPORTA: unità millimetri. Linee: {} su MURI, {} su QUOTE, {} su RETINI, {} su ALTRO; campiture {} su RETINI; testi {}, quote lette {}.",
        d.count(Layer::Walls),
        d.count(Layer::Dimensions),
        d.count(Layer::Hatches),
        d.count(Layer::Other),
        d.hatch_count(Layer::Hatches),
        d.texts.len(),
        d.dimensions.len()
    ));
    for n in &d.notes {
        host.push_info(&format!("P2D_IMPORTA: {n}"));
    }
    for c in d.report.conflict_lines() {
        host.push_info(&format!("P2D_IMPORTA: {c}"));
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
