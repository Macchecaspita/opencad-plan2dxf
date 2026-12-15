// SPDX-License-Identifier: GPL-3.0-only
//! `plan2dxf disegno.pdf [-o disegno.dxf] [--pagina N] [--scala 100]`

use std::path::PathBuf;
use std::process::ExitCode;

use plan2dxf_core::{to_dxf, Layer, Options};

const HELP: &str = "\
Plan2DXF — dal disegno architettonico al DXF, con muri e quote sui loro layer.

Uso:
  plan2dxf <file> [-o <uscita.dxf>] [--pagina N] [--scala S]

  <file>         PDF vettoriale (le scansioni arriveranno in una prossima versione)
  -o, --output   file DXF da scrivere (predefinito: stesso nome, estensione .dxf)
  -p, --pagina   pagina del PDF, da 1 (predefinita: 1)
  -s, --scala    scala del disegno, per esempio 100 per 1:100; il DXF è in
                 millimetri reali (predefinita: 1, millimetri sulla carta)
";

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let mut input: Option<PathBuf> = None;
    let mut output: Option<PathBuf> = None;
    let mut opt = Options::default();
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
            "-s" | "--scala" | "--scale" => match args.next().and_then(|v| v.replace(',', ".").parse::<f64>().ok()) {
                Some(s) if s > 0.0 => opt.scale = s,
                _ => return fail("--scala vuole un numero maggiore di zero"),
            },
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
    let (dxf, d) = match to_dxf(&bytes, &opt) {
        Ok(r) => r,
        Err(e) => return fail(&e.to_string()),
    };
    let output = output.unwrap_or_else(|| input.with_extension("dxf"));
    if let Err(e) = std::fs::write(&output, dxf) {
        return fail(&format!("{}: {e}", output.display()));
    }
    println!(
        "{} → {}\n  linee: {} su MURI, {} su QUOTE, {} su ALTRO\n  testi: {}, quote lette: {}",
        input.display(),
        output.display(),
        d.count(Layer::Walls),
        d.count(Layer::Dimensions),
        d.count(Layer::Other),
        d.texts.len(),
        d.dimensions.len()
    );
    for n in &d.notes {
        println!("  nota: {n}");
    }
    ExitCode::SUCCESS
}

fn fail(msg: &str) -> ExitCode {
    eprintln!("plan2dxf: {msg}");
    ExitCode::FAILURE
}
