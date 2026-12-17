// SPDX-License-Identifier: GPL-3.0-only
// Builds dist/plan2dxf.html: the whole program in one file (page, engine in
// WebAssembly, model that reads the values), to open with Edge or Chrome
// without internet and without installing anything.
//
// Before: cargo build --release --target wasm32-unknown-unknown -p plan2dxf-web
//         wasm-bindgen --target web --no-typescript --out-dir web/pkg target/wasm32-unknown-unknown/release/plan2dxf_web.wasm
// Then:   node scripts/build-single.mjs [--senza-modello]
import { readFileSync, writeFileSync, mkdirSync, existsSync } from "node:fs";
import { join, dirname } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const web = join(root, "web");
const withModel = !process.argv.includes("--senza-modello");

let html = readFileSync(join(web, "index.html"), "utf8");
const css = readFileSync(join(web, "style.css"), "utf8");
let glue = readFileSync(join(web, "pkg", "plan2dxf_web.js"), "utf8");
let app = readFileSync(join(web, "app.js"), "utf8");
const wasm = readFileSync(join(web, "pkg", "plan2dxf_web_bg.wasm"));
const modelPath = join(root, "models", "text-recognition.onnx");

// One module: the glue's exports become plain declarations, the page uses them.
glue = glue.replace(/^export \{ initSync, __wbg_init as default \};\s*$/m, "const init = __wbg_init;");
glue = glue.replace(/^export (class|function|const|let) /gm, "$1 ");
app = app.replace(/^import init, \{[^}]*\} from "\.\/pkg\/plan2dxf_web\.js";\s*$/m, "");
if (glue.includes("export ") && /^export /m.test(glue)) throw new Error("export left in the glue");
if (/^import /m.test(app)) throw new Error("import left in the page");

const b64 = (b) => Buffer.from(b).toString("base64");
let data = `<script>window.P2D_WASM="${b64(wasm)}";</script>\n`;
if (withModel && existsSync(modelPath)) data += `<script>window.P2D_MODEL="${b64(readFileSync(modelPath))}";</script>\n`;

html = html.replace('<link rel="stylesheet" href="style.css">', `<style>\n${css}</style>`);
html = html.replace('<script type="module" src="app.js"></script>', `${data}<script type="module">\n${glue}\n${app}\n</script>`);
// The model's licence, as the author asks, in the file itself.
html = html.replace("</footer>", ` · lettura delle quote: modello ocrs (CC BY-SA 4.0, github.com/robertknight/ocrs-models)\n</footer>`);

mkdirSync(join(root, "dist"), { recursive: true });
const out = join(root, "dist", "plan2dxf.html");
writeFileSync(out, html);
console.log(`${out}: ${(html.length / 1e6).toFixed(1)} MB${withModel ? "" : " (senza modello di lettura)"}`);
