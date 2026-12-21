// SPDX-License-Identifier: GPL-3.0-only
//! `plan2dxf disegno.pdf [-o disegno.dxf] [--pagina N] [--scala 100] [--unita m] [--solo-scala] [--metri] [--dpi 300]`

use std::path::PathBuf;
use std::process::ExitCode;

use plan2dxf_core::{to_dxf, Layer, Options, Unit};

const HELP: &str = "\
Plan2DXF — dal disegno architettonico al DXF, con muri e quote sui loro layer.

Uso:
  plan2dxf <file> [-o <uscita.dxf>] [--pagina N] [--scala S] [--unita U] [--solo-scala] [--metri] [--profilo F] [--dpi D]

  <file>          PDF vettoriale, PDF scansionato, JPG, PNG o TIFF
  -o, --output    file DXF da scrivere (predefinito: stesso nome, estensione .dxf);
                  con estensione .p2d: il file per il comando P2DXF di ProgeCAD e IntelliCAD
  -p, --pagina    pagina del PDF, da 1 (predefinita: 1)
  -s, --scala     scala del disegno, per esempio 100 per 1:100
                  (predefinita: ricavata dai valori delle quote)
  -u, --unita     unità dei valori delle quote: m, cm o mm
                  (predefinita: ricavata dai valori)
  --solo-scala    porta il disegno in scala senza adattarlo alle quote
  --metri         disegno in metri invece che in millimetri
  --profilo F     usa quanto imparato dai disegni corretti (plan2dxf-profilo.txt di PDF Tools)
  --dpi           risoluzione della scansione (predefinita: quella scritta nel
                  file, altrimenti 300)
  --modello       file text-recognition.onnx per leggere le scritte delle
                  scansioni (predefinito: cercato nella cartella models/
                  accanto al programma o nella cartella corrente)

Il DXF è in millimetri reali. Le quote che il disegno non riesce a rispettare
finiscono sul layer QUOTE_DA_VERIFICARE e vengono elencate qui.
";

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let mut input: Option<PathBuf> = None;
    let mut output: Option<PathBuf> = None;
    let mut opt = Options::default();
    let mut model: Option<PathBuf> = None;
    while let Some(a) = args.next() {
        match a.as_str() {
            "-h" | "--help" | "--aiuto" => {
                print!("{HELP}");
                return ExitCode::SUCCESS;
            }
            "-V" | "--version" => {
                println!("plan2dxf {}", env!("CARGO_PKG_VERSION"));
                return ExitCode::SUCCESS;
            }
            "-o" | "--output" => output = args.next().map(PathBuf::from),
            "-p" | "--pagina" | "--page" => match args.next().and_then(|v| v.parse().ok()) {
                Some(p) if p >= 1 => opt.page = p,
                _ => return fail("--pagina vuole un numero da 1 in su"),
            },
            "-s" | "--scala" | "--scale" => match args.next().and_then(|v| v.trim_start_matches("1:").replace(',', ".").parse::<f64>().ok()) {
                Some(s) if s > 0.0 => opt.scale = Some(s),
                _ => return fail("--scala vuole un numero maggiore di zero"),
            },
            "-u" | "--unita" | "--unità" | "--unit" => match args.next().as_deref().and_then(Unit::parse) {
                Some(u) => opt.unit = Some(u),
                None => return fail("--unita vuole m, cm o mm"),
            },
            "--solo-scala" | "--scale-only" => opt.adjust = false,
            "--metri" | "--metres" => opt.metres = true,
            "--profilo" | "--profile" => match args.next().and_then(|f| std::fs::read_to_string(f).ok()) {
                Some(t) => opt.profile = Some(std::sync::Arc::new(plan2dxf_core::learn::Profile::from_text(&t))),
                None => return fail("--profilo vuole il file di quanto imparato (plan2dxf-profilo.txt)"),
            },
            "--dpi" => match args.next().and_then(|v| v.replace(',', ".").parse::<f64>().ok()) {
                Some(d) if d > 0.0 => opt.dpi = Some(d),
                _ => return fail("--dpi vuole un numero maggiore di zero"),
            },
            "--modello" | "--model" => model = args.next().map(PathBuf::from),
            _ if a.starts_with('-') => return fail(&format!("opzione sconosciuta: {a}")),
            _ => input = Some(PathBuf::from(a)),
        }
    }
    let Some(input) = input else {
        eprint!("{HELP}");
        return ExitCode::from(2);
    };
    let bytes = match std::fs::read(&input) {
        Ok(b) => b,
        Err(e) => return fail(&format!("{}: {e}", input.display())),
    };
    // The reading model: given, or next to the program, or here.
    let model = model.or_else(|| {
        let exe = std::env::current_exe().ok()?;
        let dir = exe.parent()?;
        [dir.join("models"), dir.to_path_buf(), PathBuf::from("models")]
            .into_iter()
            .map(|d| d.join(plan2dxf_core::ocr::MODEL_FILE))
            .find(|p| p.is_file())
    });
    if let Some(m) = model {
        match std::fs::read(&m).map_err(|e| e.to_string()).and_then(plan2dxf_core::ocr::Reader::new) {
            Ok(r) => opt.reader = Some(std::sync::Arc::new(r)),
            Err(e) => eprintln!("  modello {} non caricato: {e}", m.display()),
        }
    }
    let (dxf, d) = match to_dxf(&bytes, &opt) {
        Ok(r) => r,
        Err(e) => return fail(&e.to_string()),
    };
    let output = output.unwrap_or_else(|| input.with_extension("dxf"));
    let p2d = std::path::Path::new(&output).extension().is_some_and(|e| e.eq_ignore_ascii_case("p2d"));
    let dxf = if p2d { plan2dxf_core::cad::write(&d) } else { dxf };
    if let Err(e) = std::fs::write(&output, dxf) {
        return fail(&format!("{}: {e}", output.display()));
    }
    println!(
        "{} → {}\n  linee: {} su MURI, {} su QUOTE, {} su RETINI, {} su ALTRO\n  campiture: {} su RETINI, {} su MURI\n  testi: {}, quote lette: {}",
        input.display(),
        output.display(),
        d.count(Layer::Walls),
        d.count(Layer::Dimensions),
        d.count(Layer::Hatches),
        d.count(Layer::Other),
        d.hatch_count(Layer::Hatches),
        d.hatch_count(Layer::Walls),
        d.texts.len(),
        d.dimensions.len()
    );
    for n in &d.notes {
        println!("  {n}");
    }
    for c in d.report.conflict_lines() {
        println!("  - {c}");
    }
    ExitCode::SUCCESS
}

fn fail(msg: &str) -> ExitCode {
    eprintln!("plan2dxf: {msg}");
    ExitCode::FAILURE
}
