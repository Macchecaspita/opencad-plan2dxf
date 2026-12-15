# Builds the web page into web/pkg: the engine as WebAssembly plus its JS glue.
# Needs: rustup target wasm32-unknown-unknown (installed by rust-toolchain.toml)
# and wasm-bindgen-cli at the version of wasm-bindgen in Cargo.lock:
#   cargo install wasm-bindgen-cli --version <version> --locked
# To try it: serve the web folder (for example `python -m http.server -d web`)
# and open http://localhost:8000.
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot)
cargo build --release --target wasm32-unknown-unknown -p plan2dxf-web
wasm-bindgen --target web --no-typescript --out-dir web/pkg target/wasm32-unknown-unknown/release/plan2dxf_web.wasm
Write-Host "Pagina pronta in web/"
