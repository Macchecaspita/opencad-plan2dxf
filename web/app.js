// SPDX-License-Identifier: GPL-3.0-only
// The page: picks a file, runs the engine (WebAssembly) and shows the result.
import init, { convert, pages, version, load_reader } from "./pkg/plan2dxf_web.js";

const LAYERS = {
  MURI: { color: "#1d1d1b", width: 2, label: "Muri" },
  QUOTE: { color: "#2e8b3d", width: 1, label: "Quote" },
  TESTI: { color: "#b8860b", width: 1, label: "Testi" },
  ALTRO: { color: "#a8a7a2", width: 1, label: "Altro" },
  RETINI: { color: "#d4a017", width: 1, label: "Retini" },
  QUOTE_DA_VERIFICARE: { color: "#c0392b", width: 1, label: "Quote da verificare" },
};
const visible = Object.fromEntries(Object.keys(LAYERS).map((k) => [k, true]));

const $ = (id) => document.getElementById(id);
let bytes = null;
let fileName = "disegno";
let result = null;

function status(text, error = false) {
  $("status").textContent = text;
  $("status").classList.toggle("error", error);
}

async function load(file) {
  fileName = file.name.replace(/\.[^.]+$/, "");
  bytes = new Uint8Array(await file.arrayBuffer());
  $("dropText").textContent = file.name;
  status("Conversione in corso…");
  // Let the page show the message before the engine takes the thread.
  await new Promise((r) => setTimeout(r, 30));
  const n = pages(bytes);
  $("page").innerHTML = "";
  for (let i = 1; i <= Math.max(n, 1); i++) $("page").append(new Option(String(i), String(i)));
  $("page").disabled = n <= 1;
  $("convert").disabled = false;
  run();
}

function run() {
  if (!bytes) return;
  const scale = parseFloat(String($("scale").value).replace(",", ".")) || 0;
  try {
    const dpi = parseFloat(String($("dpi").value).replace(",", ".")) || 0;
    result = convert(bytes, parseInt($("page").value, 10) || 1, scale, $("unit").value, $("adjust").checked, dpi);
  } catch (e) {
    result = null;
    $("download").disabled = true;
    $("notes").innerHTML = "";
    $("conflicts").innerHTML = "";
    status(String(e.message || e), true);
    draw(null);
    return;
  }
  const p = JSON.parse(result.preview);
  status(
    `Linee: ${p.counts.MURI} muri, ${p.counts.QUOTE} quote, ${p.counts.RETINI} retini, ${p.counts.ALTRO} altro\n` +
    `Campiture: ${p.hatchCounts.RETINI} retini colorati, ${p.hatchCounts.MURI} sezioni di muro\n` +
      `Testi: ${p.texts.length} · quote lette: ${p.dimensions}`
  );
  $("notes").innerHTML = "";
  for (const n of p.notes) {
    const li = document.createElement("li");
    li.textContent = n;
    $("notes").append(li);
  }
  $("conflicts").innerHTML = "";
  for (const c of p.report.conflicts) {
    const li = document.createElement("li");
    li.textContent = c[2];
    $("conflicts").append(li);
  }
  if (!$("scale").value && p.report.found) $("scale").placeholder = `auto (${p.report.scale})`;
  $("download").disabled = false;
  draw(p);
}

let shown = null;
function draw(p) {
  shown = p;
  const c = $("canvas");
  const r = c.getBoundingClientRect();
  const dpr = window.devicePixelRatio || 1;
  c.width = Math.max(1, r.width * dpr);
  c.height = Math.max(1, r.height * dpr);
  const g = c.getContext("2d");
  g.clearRect(0, 0, c.width, c.height);
  if (!p || (!p.lines.length && !p.texts.length)) return;
  let [x0, y0, x1, y1] = [Infinity, Infinity, -Infinity, -Infinity];
  const grow = (x, y) => { x0 = Math.min(x0, x); y0 = Math.min(y0, y); x1 = Math.max(x1, x); y1 = Math.max(y1, y); };
  for (const l of p.lines) { grow(l[0], l[1]); grow(l[2], l[3]); }
  for (const h of p.hatches) for (const r of h[0]) for (let i = 0; i < r.length; i += 2) grow(r[i], r[i + 1]);
  for (const t of p.texts) grow(t[0], t[1]);
  const pad = 20 * dpr;
  const k = Math.min((c.width - 2 * pad) / (x1 - x0 || 1), (c.height - 2 * pad) / (y1 - y0 || 1));
  const X = (x) => pad + (x - x0) * k;
  const Y = (y) => c.height - pad - (y - y0) * k;
  const own = $("own-colours").checked;
  // Fills first, under the lines.
  for (const h of p.hatches) {
    if (!visible[h[2]]) continue;
    g.fillStyle = own ? h[1] : LAYERS[h[2]].color;
    if (!own) g.globalAlpha = 0.35;
    g.beginPath();
    for (const r of h[0]) {
      g.moveTo(X(r[0]), Y(r[1]));
      for (let i = 2; i < r.length; i += 2) g.lineTo(X(r[i]), Y(r[i + 1]));
      g.closePath();
    }
    g.fill("evenodd");
    g.globalAlpha = 1;
  }
  for (const name of ["RETINI", "ALTRO", "QUOTE", "MURI"]) {
    if (!visible[name]) continue;
    if (own) {
      // Each pen with its colour and width (width on the paper, at least a pixel).
      const pens = new Map();
      for (const l of p.lines) {
        if (l[4] !== name) continue;
        const key = l[5] + " " + l[6];
        if (!pens.has(key)) pens.set(key, []);
        pens.get(key).push(l);
      }
      for (const [key, ls] of pens) {
        const [colour, width] = key.split(" ");
        g.strokeStyle = colour;
        g.lineWidth = Math.max(1, Number(width) * 2) * dpr;
        g.beginPath();
        for (const l of ls) {
          g.moveTo(X(l[0]), Y(l[1]));
          g.lineTo(X(l[2]), Y(l[3]));
        }
        g.stroke();
      }
      continue;
    }
    g.strokeStyle = LAYERS[name].color;
    g.lineWidth = LAYERS[name].width * dpr;
    g.beginPath();
    for (const l of p.lines) {
      if (l[4] !== name) continue;
      g.moveTo(X(l[0]), Y(l[1]));
      g.lineTo(X(l[2]), Y(l[3]));
    }
    g.stroke();
  }
  for (const t of p.texts) {
    const name = t[5];
    if (!visible[name]) continue;
    const h = t[2] * k;
    if (h < 3 * dpr) continue;
    g.save();
    g.translate(X(t[0]), Y(t[1]));
    g.rotate((-t[3] * Math.PI) / 180);
    g.fillStyle = LAYERS[name].color;
    g.font = `${h}px system-ui, sans-serif`;
    g.fillText(t[4], 0, 0);
    g.restore();
  }
  // The dimensions to check: a red ring around each.
  if (visible.QUOTE_DA_VERIFICARE) {
    g.strokeStyle = LAYERS.QUOTE_DA_VERIFICARE.color;
    g.lineWidth = 2 * dpr;
    for (const c of p.report.conflicts) {
      g.beginPath();
      g.arc(X(c[0]), Y(c[1]), 12 * dpr, 0, 2 * Math.PI);
      g.stroke();
    }
  }
}

function layerToggles() {
  for (const [name, l] of Object.entries(LAYERS)) {
    const lab = document.createElement("label");
    const box = document.createElement("input");
    box.type = "checkbox";
    box.checked = true;
    box.addEventListener("change", () => { visible[name] = box.checked; draw(shown); });
    const sw = document.createElement("span");
    sw.className = "swatch";
    sw.style.background = l.color;
    lab.append(box, sw, `${l.label} (${name})`);
    $("layers").append(lab);
  }
}

async function main() {
  await init();
  // The model that reads the words of scans (about 10 MB, kept by the
  // browser after the first time). Without it scans still convert.
  fetch("models/text-recognition.onnx")
    .then((r) => (r.ok ? r.arrayBuffer() : Promise.reject(r.status)))
    .then((b) => load_reader(new Uint8Array(b)))
    .catch(() => console.warn("Modello per la lettura delle scritte non disponibile."));
  $("version").textContent = version();
  layerToggles();
  $("file").addEventListener("change", (e) => e.target.files[0] && load(e.target.files[0]));
  const drop = $("drop");
  drop.addEventListener("dragover", (e) => { e.preventDefault(); drop.classList.add("over"); });
  drop.addEventListener("dragleave", () => drop.classList.remove("over"));
  drop.addEventListener("drop", (e) => {
    e.preventDefault();
    drop.classList.remove("over");
    if (e.dataTransfer.files[0]) load(e.dataTransfer.files[0]);
  });
  $("convert").addEventListener("click", run);
  $("page").addEventListener("change", run);
  $("scale").addEventListener("change", run);
  $("unit").addEventListener("change", run);
  $("dpi").addEventListener("change", run);
  $("adjust").addEventListener("change", run);
  $("own-colours").addEventListener("change", () => draw(shown));
  $("download").addEventListener("click", () => {
    if (!result) return;
    const blob = new Blob([result.dxf], { type: "application/dxf" });
    const a = document.createElement("a");
    a.href = URL.createObjectURL(blob);
    a.download = `${fileName}.dxf`;
    a.click();
    setTimeout(() => URL.revokeObjectURL(a.href), 1000);
  });
  window.addEventListener("resize", () => draw(shown));
}

main().catch((e) => status(`Impossibile avviare il motore: ${e}`, true));
