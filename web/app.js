// SPDX-License-Identifier: GPL-3.0-only
// The page: opens a sheet, lets the user choose the part to keep and confirm
// the dimensions one by one, then brings the drawing to real size and
// exports it. Everything runs in the browser (the engine in WebAssembly).
import init, { convert, pages, version, load_reader, read_sheet, sheet_backdrop, finish_sheet, set_profile } from "./pkg/plan2dxf_web.js";

const COLOURS = {
  MURI: "#1d1d1b",
  "Muri sottili": "#b36b00",
  SCALE: "#1f7a99",
  QUOTE: "#2e8b3d",
  TESTI: "#9a7b12",
  ALTRO: "#8f8e89",
  RETINI: "#d4a017",
  QUOTE_DA_VERIFICARE: "#c0392b",
};
const DIM = { todo: "#d9822b", ok: "#2e7d32", skip: "#a9a8a3", cur: "#1565c0" };

const $ = (id) => document.getElementById(id);
const canvas = $("canvas");
const ctx = canvas.getContext("2d");

let bytes = null;
let fileName = "disegno";
let sheet = null; // what read_sheet returned
let backdrop = null; // the straightened sheet as a picture
let crop = null; // [x0, y0, x1, y1] on the paper
let dims = []; // {a, b, value, read, state: todo|ok|skip, added}
let cur = -1;
let history = [];
let mode = null; // "crop" | "add"
let picked = [];
let hover = null;
let result = null; // {dxf, cad, p, f}
let step = 1;
const view = { s: 1, ox: 0, oy: 0 };

// ——— Helpers ———————————————————————————————————————————————————————————

function busy(on) {
  $("busy").hidden = !on;
  document.body.style.cursor = on ? "progress" : "";
}

function error(text) {
  $("error").textContent = text || "";
}

/** Runs heavy work after the page has shown the "working" note. */
function later(work) {
  busy(true);
  error("");
  setTimeout(() => {
    try {
      work();
    } catch (e) {
      error(String(e.message || e));
    } finally {
      busy(false);
    }
  }, 30);
}

const fmt = (v) => (v == null || !isFinite(v) ? "" : v.toFixed(2).replace(".", ","));
const parse = (t) => {
  const v = parseFloat(String(t).replace(/m\.?/i, "").replace(",", ".").trim());
  return isFinite(v) && v > 0 ? v : null;
};
const mid = (d) => [(d.a[0] + d.b[0]) / 2, (d.a[1] + d.b[1]) / 2];
const len = (d) => Math.hypot(d.b[0] - d.a[0], d.b[1] - d.a[1]);
const level = (d) => Math.abs(d.b[1] - d.a[1]) <= Math.abs(d.b[0] - d.a[0]);

function download(name, data, type) {
  const a = document.createElement("a");
  a.href = URL.createObjectURL(new Blob([data], { type }));
  a.download = name;
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 1000);
}

// ——— View: world (mm on the paper, or the drawing at real size) to screen ——

const X = (x) => x * view.s + view.ox;
const Y = (y) => view.oy - y * view.s;
const toWorld = (px, py) => [(px - view.ox) / view.s, (view.oy - py) / view.s];

function size() {
  const r = canvas.getBoundingClientRect();
  const dpr = window.devicePixelRatio || 1;
  canvas.width = Math.max(1, r.width * dpr);
  canvas.height = Math.max(1, r.height * dpr);
}

function fitTo(b, share = 0.92) {
  const [x0, y0, x1, y1] = b;
  const w = Math.max(x1 - x0, 1e-6);
  const h = Math.max(y1 - y0, 1e-6);
  view.s = Math.min((canvas.width * share) / w, (canvas.height * share) / h);
  view.ox = canvas.width / 2 - ((x0 + x1) / 2) * view.s;
  view.oy = canvas.height / 2 + ((y0 + y1) / 2) * view.s;
}

function fitAll() {
  if (step === 4 && result) fitTo(result.bounds);
  else if (sheet) fitTo(crop || sheet.bounds);
  draw();
}

/** Brings the current dimension to the middle, large enough to read. */
function focusDim() {
  const d = dims[cur];
  if (!d) return;
  const [mx, my] = mid(d);
  const want = Math.min(canvas.width, canvas.height) * 0.55;
  view.s = Math.min(Math.max(want / Math.max(len(d), 5), view.s * 0.3), want / 5);
  view.ox = canvas.width / 2 - mx * view.s;
  view.oy = canvas.height / 2 + my * view.s;
}

// ——— Drawing ————————————————————————————————————————————————————————————

function showing() {
  return document.querySelector('input[name="show"]:checked').value;
}

function drawBackdrop(rect, k) {
  if (!backdrop || showing() === "drawing") return;
  const [x0, y0, x1, y1] = rect.map((v) => v * k);
  ctx.globalAlpha = showing() === "both" ? 0.35 : 1;
  ctx.drawImage(backdrop, X(x0), Y(y1), (x1 - x0) * view.s, (y1 - y0) * view.s);
  ctx.globalAlpha = 1;
}

function drawLines(lines, faint) {
  if (showing() === "scan") return;
  const dpr = window.devicePixelRatio || 1;
  const by = new Map();
  for (const l of lines) {
    if (!by.has(l[4])) by.set(l[4], []);
    by.get(l[4]).push(l);
  }
  for (const [layer, ls] of by) {
    ctx.strokeStyle = COLOURS[layer] || "#555";
    ctx.globalAlpha = faint ? 0.55 : 1;
    ctx.lineWidth = (layer === "MURI" ? 1.6 : 1) * dpr;
    ctx.beginPath();
    for (const l of ls) {
      ctx.moveTo(X(l[0]), Y(l[1]));
      ctx.lineTo(X(l[2]), Y(l[3]));
    }
    ctx.stroke();
  }
  ctx.globalAlpha = 1;
}

function drawTexts(texts) {
  if (showing() === "scan") return;
  for (const t of texts) {
    const h = t[2] * view.s;
    if (h < 4) continue;
    ctx.save();
    ctx.translate(X(t[0]), Y(t[1]));
    ctx.rotate((-t[3] * Math.PI) / 180);
    ctx.fillStyle = COLOURS[t[5]] || "#555";
    ctx.font = `${h}px system-ui, sans-serif`;
    ctx.fillText(t[4], 0, 0);
    ctx.restore();
  }
}

function drawDim(d, colour, width, label) {
  const dpr = window.devicePixelRatio || 1;
  const [ax, ay, bx, by] = [X(d.a[0]), Y(d.a[1]), X(d.b[0]), Y(d.b[1])];
  ctx.strokeStyle = colour;
  ctx.fillStyle = colour;
  ctx.lineWidth = width * dpr;
  ctx.beginPath();
  ctx.moveTo(ax, ay);
  ctx.lineTo(bx, by);
  // Ticks at the ends.
  const l = Math.hypot(bx - ax, by - ay) || 1;
  const [nx, ny] = [(-(by - ay) / l) * 7 * dpr, ((bx - ax) / l) * 7 * dpr];
  for (const [x, y] of [[ax, ay], [bx, by]]) {
    ctx.moveTo(x - nx, y - ny);
    ctx.lineTo(x + nx, y + ny);
  }
  ctx.stroke();
  if (label) {
    ctx.save();
    ctx.translate((ax + bx) / 2 - nx * 1.6, (ay + by) / 2 - ny * 1.6);
    let ang = Math.atan2(by - ay, bx - ax);
    if (ang > Math.PI / 2 || ang < -Math.PI / 2) ang += Math.PI;
    ctx.rotate(ang);
    ctx.font = `bold ${13 * dpr}px system-ui, sans-serif`;
    ctx.textAlign = "center";
    ctx.fillText(label, 0, 0);
    ctx.restore();
  }
}

function draw() {
  size();
  ctx.clearRect(0, 0, canvas.width, canvas.height);
  const dpr = window.devicePixelRatio || 1;
  if (step === 4 && result) {
    drawBackdrop(sheet ? sheet.backdrop || [0, 0, 0, 0] : [0, 0, 0, 0], result.f);
    drawLines(result.p.lines, false);
    drawTexts(result.p.texts);
    ctx.strokeStyle = COLOURS.QUOTE_DA_VERIFICARE;
    ctx.lineWidth = 2 * dpr;
    for (const c of result.p.report.conflicts) {
      ctx.beginPath();
      ctx.arc(X(c[0]), Y(c[1]), 12 * dpr, 0, 2 * Math.PI);
      ctx.stroke();
    }
    return;
  }
  if (!sheet) return;
  if (sheet.backdrop) drawBackdrop(sheet.backdrop, 1);
  drawLines(sheet.lines, step === 3);
  if (step === 2) drawTexts(sheet.texts);
  // The part to keep.
  const box = mode === "crop" && picked.length === 1 && hover ? [picked[0][0], picked[0][1], hover[0], hover[1]] : crop;
  if (box) {
    ctx.strokeStyle = "#1565c0";
    ctx.setLineDash([8 * dpr, 6 * dpr]);
    ctx.lineWidth = 2 * dpr;
    ctx.strokeRect(X(Math.min(box[0], box[2])), Y(Math.max(box[1], box[3])), Math.abs(box[2] - box[0]) * view.s, Math.abs(box[3] - box[1]) * view.s);
    ctx.setLineDash([]);
  }
  if (step === 3) {
    dims.forEach((d, i) => {
      if (i === cur) return;
      drawDim(d, DIM[d.state], d.state === "skip" ? 1 : 2, d.state === "skip" ? "" : fmt(d.value));
    });
    if (dims[cur]) {
      const typed = parse($("dimValue").value);
      drawDim(dims[cur], DIM.cur, 4, typed != null ? fmt(typed) : "?");
      ctx.fillStyle = "#fff";
      ctx.strokeStyle = DIM.cur;
      ctx.lineWidth = 2 * dpr;
      for (const p of [dims[cur].a, dims[cur].b]) {
        ctx.beginPath();
        ctx.arc(X(p[0]), Y(p[1]), 5 * dpr, 0, 2 * Math.PI);
        ctx.fill();
        ctx.stroke();
      }
    }
    // A dimension being drawn.
    if (mode === "add" && picked.length === 1 && hover) {
      drawDim({ a: picked[0], b: square(picked[0], hover) }, DIM.cur, 2, "");
    }
  }
  if ((mode === "add" || mode === "crop") && hover) {
    ctx.strokeStyle = DIM.cur;
    ctx.lineWidth = 1.5 * dpr;
    ctx.beginPath();
    ctx.arc(X(hover[0]), Y(hover[1]), 5 * dpr, 0, 2 * Math.PI);
    ctx.stroke();
  }
}

// ——— Steps ——————————————————————————————————————————————————————————————

function go(n) {
  step = n;
  document.querySelectorAll("[data-panel]").forEach((p) => (p.hidden = Number(p.dataset.panel) !== n));
  document.querySelectorAll("#steps button").forEach((b) => b.classList.toggle("on", Number(b.dataset.step) === n));
  mode = null;
  picked = [];
  canvas.classList.remove("pick");
  if (n === 2 && document.querySelector('input[name="area"]:checked').value === "box") startCrop();
  if (n === 3) {
    if (cur < 0) cur = nextTodo(-1);
    showDim();
    return;
  }
  fitAll();
}

function enable(upTo) {
  document.querySelectorAll("#steps button").forEach((b) => (b.disabled = Number(b.dataset.step) > upTo));
}

// 1. Open

async function open(file) {
  fileName = file.name.replace(/\.[^.]+$/, "");
  bytes = new Uint8Array(await file.arrayBuffer());
  $("dropText").textContent = file.name;
  const n = pages(bytes);
  $("page").innerHTML = "";
  for (let i = 1; i <= Math.max(n, 1); i++) $("page").append(new Option(String(i), String(i)));
  $("page").disabled = n <= 1;
  $("read").disabled = false;
  $("auto").disabled = false;
  enable(1);
}

function read() {
  if (!bytes) return;
  later(() => {
    const dpi = parseFloat(String($("dpi").value).replace(",", ".")) || 0;
    sheet = JSON.parse(read_sheet(bytes, parseInt($("page").value, 10) || 1, dpi));
    const png = sheet_backdrop();
    backdrop = null;
    if (png.length) {
      createImageBitmap(new Blob([png], { type: "image/png" })).then((b) => {
        backdrop = b;
        draw();
      });
    }
    crop = null;
    result = null;
    history = [];
    // The proposals from top to bottom, left to right: the level ones
    // first, then the plumb ones.
    dims = sheet.proposals.map((p) => ({ a: [p[0], p[1]], b: [p[2], p[3]], value: p[4] > 0 ? p[4] : null, read: p[5], state: "todo", added: false }));
    dims.sort((p, q) => Number(level(q)) - Number(level(p)) || (level(p) ? mid(q)[1] - mid(p)[1] || mid(p)[0] - mid(q)[0] : mid(p)[0] - mid(q)[0] || mid(q)[1] - mid(p)[1]));
    cur = -1;
    enable(3);
    go(2);
  });
}

function auto() {
  if (!bytes) return;
  later(() => {
    const dpi = parseFloat(String($("dpi").value).replace(",", ".")) || 0;
    const scale = parseFloat(String($("scale").value).replace(",", ".")) || 0;
    const r = convert(bytes, parseInt($("page").value, 10) || 1, scale, "", true, dpi);
    sheet = null;
    backdrop = null;
    showResult(r, false);
  });
}

// 2. The part to keep

function startCrop() {
  mode = "crop";
  picked = [];
  canvas.classList.add("pick");
  $("areaHint").textContent = "Fai clic su un angolo della parte da ricalcare, poi sull'angolo opposto.";
}

function inCrop(d) {
  if (!crop) return true;
  const [x0, x1] = [Math.min(crop[0], crop[2]), Math.max(crop[0], crop[2])];
  const [y0, y1] = [Math.min(crop[1], crop[3]), Math.max(crop[1], crop[3])];
  return [d.a, d.b].every((p) => p[0] >= x0 && p[0] <= x1 && p[1] >= y0 && p[1] <= y1);
}

// 3. The dimensions

function nextTodo(from) {
  for (let k = 1; k <= dims.length; k++) {
    const i = (from + k + dims.length) % dims.length;
    if (dims[i].state === "todo" && inCrop(dims[i])) return i;
  }
  return -1;
}

function showDim() {
  const inside = dims.filter(inCrop);
  const ok = inside.filter((d) => d.state === "ok").length;
  const todo = inside.filter((d) => d.state === "todo").length;
  $("dimCount").textContent = `${inside.length} quote: ${ok} confermate, ${todo} da vedere.`;
  const d = dims[cur];
  $("dimCard").hidden = !d;
  if (d) {
    const n = inside.indexOf(d) + 1;
    const what = d.added ? "aggiunta da te" : d.read ? `letto «${d.read}»` : "senza valore letto";
    $("dimTitle").innerHTML = `Quota <b>${n}</b> di ${inside.length} · ${level(d) ? "orizzontale" : "verticale"} · ${what}`;
    $("dimValue").value = fmt(d.value);
    measureHint();
    focusDim();
    setTimeout(() => $("dimValue").select(), 0);
  } else if (mode !== "add") {
    $("dimHint").textContent = ok ? "Tutte le quote sono state viste. Calcola il disegno, oppure aggiungi una quota." : "Aggiungi almeno una quota per avere il disegno a grandezza reale.";
  }
  $("toResult").disabled = ok === 0;
  chainCheck();
  draw();
}

/** The scale of the confirmed dimensions (metres per paper mm), the middle one. */
function scaleNow() {
  const r = dims.filter((d) => d.state === "ok" && d.value > 0 && len(d) > 3).map((d) => d.value / len(d)).sort((p, q) => p - q);
  return r.length ? r[Math.floor(r.length / 2)] : null;
}

/** How long the current dimension is on the drawing, at the scale of the others. */
function measureHint() {
  const d = dims[cur];
  const k = scaleNow();
  const el = $("dimMeasure");
  if (!d || !k) {
    el.textContent = "";
    return;
  }
  const m = len(d) * k;
  const v = parse($("dimValue").value);
  // Off by more than 5 %, and more than 3 cm (a wall drawn by hand).
  const off = v && Math.abs(m - v) > 0.03 ? Math.abs(m - v) / v : 0;
  el.textContent = `Sul disegno misura ${fmt(m)} m (scala 1:${Math.round(k * 1000)}).` + (off > 0.05 ? " Non torna: sposta gli estremi trascinandoli, o correggi il valore." : "");
  el.classList.toggle("bad", off > 0.05);
}

function confirm() {
  const d = dims[cur];
  if (!d) return;
  const v = parse($("dimValue").value);
  if (v == null) {
    error("Scrivi la misura in metri, per esempio 4,30.");
    return;
  }
  error("");
  history.push({ i: cur, state: d.state, value: d.value });
  d.value = v;
  d.state = "ok";
  cur = nextTodo(cur);
  showDim();
}

function skip() {
  const d = dims[cur];
  if (!d) return;
  history.push({ i: cur, state: d.state, value: d.value });
  d.state = "skip";
  cur = nextTodo(cur);
  showDim();
}

function back() {
  const inside = dims.map((d, i) => [d, i]).filter(([d]) => inCrop(d));
  if (!inside.length) return;
  const at = inside.findIndex(([, i]) => i === cur);
  const k = at < 0 ? inside.length - 1 : (at - 1 + inside.length) % inside.length;
  cur = inside[k][1];
  showDim();
}

function undo() {
  if (mode) {
    mode = null;
    picked = [];
    canvas.classList.remove("pick");
    showDim();
    return;
  }
  const h = history.pop();
  if (!h) return;
  if (h.added) {
    dims.splice(h.i, 1);
    cur = nextTodo(-1);
  } else {
    dims[h.i].state = h.state;
    dims[h.i].value = h.value;
    if (h.a) {
      dims[h.i].a = h.a;
      dims[h.i].b = h.b;
    }
    cur = h.i;
  }
  showDim();
}

function startAdd() {
  mode = "add";
  picked = [];
  canvas.classList.add("pick");
  $("dimCard").hidden = true;
  $("dimHint").textContent = "Fai clic sui due estremi della quota (si agganciano agli spigoli dei muri). Tieni premuto Maiusc per una quota obliqua. Esc per annullare.";
  draw();
}

/** The end of a dimension level or plumb with its start (Shift: as it is). */
let shift = false;
function square(a, b) {
  if (shift) return b;
  return Math.abs(b[0] - a[0]) >= Math.abs(b[1] - a[1]) ? [b[0], a[1]] : [a[0], b[1]];
}

/** The point under the mouse, caught by the nearest end of a line. */
function snap(p) {
  if (!sheet) return p;
  const reach = 10 / view.s;
  let best = null;
  let bd = reach;
  for (const l of sheet.lines) {
    if (l[4] === "TESTI") continue;
    for (const q of [[l[0], l[1]], [l[2], l[3]]]) {
      const dd = Math.hypot(q[0] - p[0], q[1] - p[1]);
      if (dd < bd) {
        bd = dd;
        best = q;
      }
    }
  }
  return best || p;
}

/** Chains of confirmed dimensions whose pieces do not add up to their total. */
function chainCheck() {
  const ok = dims.filter((d) => d.state === "ok" && inCrop(d));
  const out = [];
  for (const lv of [true, false]) {
    const ax = lv ? 0 : 1;
    const on = ok.filter((d) => level(d) === lv);
    const span = (d) => [Math.min(d.a[ax], d.b[ax]), Math.max(d.a[ax], d.b[ax])];
    const across = (d) => (d.a[1 - ax] + d.b[1 - ax]) / 2;
    const seen = new Set();
    for (const d of on) {
      if (seen.has(d)) continue;
      const line = on.filter((e) => Math.abs(across(e) - across(d)) < 2).sort((p, q) => span(p)[0] - span(q)[0]);
      line.forEach((e) => seen.add(e));
      // Runs end to end.
      let run = [];
      const runs = [];
      for (const e of line) {
        if (run.length && Math.abs(span(run[run.length - 1])[1] - span(e)[0]) < 1.5) run.push(e);
        else {
          if (run.length > 1) runs.push(run);
          run = [e];
        }
      }
      if (run.length > 1) runs.push(run);
      for (const r of runs) {
        const [lo, hi] = [span(r[0])[0], span(r[r.length - 1])[1]];
        for (const t of on) {
          if (r.includes(t)) continue;
          const [tl, th] = span(t);
          if (Math.abs(tl - lo) < 1.5 && Math.abs(th - hi) < 1.5) {
            const sum = r.reduce((s, e) => s + e.value, 0);
            if (Math.abs(sum - t.value) > 0.005) out.push(`${r.map((e) => fmt(e.value)).join(" + ")} = ${fmt(sum)}, ma il totale dice ${fmt(t.value)}`);
          }
        }
      }
    }
  }
  $("chains").innerHTML = "";
  for (const t of out) {
    const li = document.createElement("li");
    li.textContent = t;
    $("chains").append(li);
  }
}

function saveDims() {
  const data = { file: fileName, page: parseInt($("page").value, 10) || 1, crop, dims: dims.map((d) => ({ a: d.a, b: d.b, value: d.value, read: d.read, state: d.state, added: d.added })) };
  download(`${fileName}-quote.json`, JSON.stringify(data, null, 1), "application/json");
}

async function loadDims(file) {
  try {
    const data = JSON.parse(await file.text());
    dims = data.dims;
    crop = data.crop;
    history = [];
    cur = nextTodo(-1);
    showDim();
  } catch (e) {
    error(`File delle quote non leggibile: ${e.message || e}`);
  }
}

// 4. The result

function finish() {
  const ok = dims.filter((d) => d.state === "ok" && inCrop(d));
  if (!ok.length) return;
  later(() => {
    const given = new Float64Array(ok.flatMap((d) => [d.a[0], d.a[1], d.b[0], d.b[1], d.value]));
    const box = new Float64Array(crop ? crop : []);
    const r = finish_sheet(given, box, 0, $("metres").checked);
    showResult(r, true);
  });
}

function showResult(r, guided) {
  const p = JSON.parse(r.preview);
  let [x0, y0, x1, y1] = [Infinity, Infinity, -Infinity, -Infinity];
  for (const l of p.lines) {
    x0 = Math.min(x0, l[0], l[2]);
    y0 = Math.min(y0, l[1], l[3]);
    x1 = Math.max(x1, l[0], l[2]);
    y1 = Math.max(y1, l[1], l[3]);
  }
  const metres = guided ? $("metres").checked : false;
  result = { dxf: r.dxf, cad: r.cad, p, f: p.report.scale * (metres ? 0.001 : 1), bounds: [x0, y0, x1, y1] };
  const c = p.counts;
  $("status").textContent =
    `Scala 1:${Math.round(p.report.scale)}${p.report.found ? " (dalle quote)" : ""} · ${metres ? "metri" : "millimetri"}\n` +
    `Linee: ${c.MURI} muri, ${c["Muri sottili"] || 0} muri sottili, ${c.SCALE || 0} scale, ${c.QUOTE} quote, ${c.ALTRO} altro\n` +
    `Quote: ${p.dimensions}, adattate ${p.report.fitted}`;
  $("conflicts").innerHTML = "";
  for (const k of p.report.conflicts) {
    const li = document.createElement("li");
    li.textContent = k[2];
    $("conflicts").append(li);
  }
  $("notes").innerHTML = "";
  for (const n of p.notes) {
    const li = document.createElement("li");
    li.textContent = n;
    $("notes").append(li);
  }
  $("downloadCad").disabled = !r.cad;
  enable(sheet ? 4 : 1);
  $("steps").querySelector('[data-step="4"]').disabled = false;
  go(4);
}

// ——— Mouse and keys ——————————————————————————————————————————————————————

function mouse(e) {
  const r = canvas.getBoundingClientRect();
  const dpr = window.devicePixelRatio || 1;
  return toWorld((e.clientX - r.left) * dpr, (e.clientY - r.top) * dpr);
}

let pan = null;
let drag = null; // which end of the current dimension: "a" | "b"
canvas.addEventListener("mousedown", (e) => {
  if (e.button === 1) {
    e.preventDefault();
    pan = [e.clientX, e.clientY, view.ox, view.oy];
    return;
  }
  if (e.button !== 0) return;
  // An end of the current dimension: dragged.
  if (step === 3 && !mode && dims[cur]) {
    const q = mouse(e);
    const d = dims[cur];
    for (const end of ["a", "b"]) {
      if (Math.hypot(d[end][0] - q[0], d[end][1] - q[1]) < 9 / view.s) {
        history.push({ i: cur, state: d.state, value: d.value, a: d.a.slice(), b: d.b.slice() });
        drag = end;
        return;
      }
    }
  }
  const p = mode === "add" ? snap(mouse(e)) : mouse(e);
  if (mode === "crop") {
    picked.push(p);
    if (picked.length === 2) {
      crop = [picked[0][0], picked[0][1], picked[1][0], picked[1][1]];
      mode = null;
      picked = [];
      canvas.classList.remove("pick");
      $("areaHint").textContent = "Parte scelta. Puoi indicarla di nuovo scegliendo ancora «Indica due angoli».";
    }
    draw();
  } else if (mode === "add") {
    picked.push(picked.length ? square(picked[0], p) : p);
    if (picked.length === 2) {
      dims.push({ a: picked[0], b: picked[1], value: null, read: "", state: "todo", added: true });
      history.push({ i: dims.length - 1, added: true });
      cur = dims.length - 1;
      mode = null;
      picked = [];
      canvas.classList.remove("pick");
      $("dimHint").textContent = "Scrivi la misura della quota appena disegnata e premi Invio.";
      showDim();
    } else draw();
  } else if (step === 3) {
    // A click near a dimension: that one.
    const q = mouse(e);
    let best = -1;
    let bd = 12 / view.s;
    dims.forEach((d, i) => {
      const [mx, my] = mid(d);
      const dd = Math.hypot(mx - q[0], my - q[1]);
      if (dd < bd && inCrop(d)) {
        bd = dd;
        best = i;
      }
    });
    if (best >= 0) {
      cur = best;
      showDim();
    }
  }
});
window.addEventListener("mousemove", (e) => {
  if (drag && dims[cur]) {
    const d = dims[cur];
    const p = snap(mouse(e));
    // Along the dimension only: a level one stays level.
    const other = drag === "a" ? d.b : d.a;
    d[drag] = shift ? p : level(d) ? [p[0], other[1]] : [other[0], p[1]];
    measureHint();
    draw();
    return;
  }
  if (pan) {
    const dpr = window.devicePixelRatio || 1;
    view.ox = pan[2] + (e.clientX - pan[0]) * dpr;
    view.oy = pan[3] + (e.clientY - pan[1]) * dpr;
    draw();
    return;
  }
  if (mode && e.target === canvas) {
    hover = mode === "add" ? snap(mouse(e)) : mouse(e);
    draw();
  }
});
window.addEventListener("mouseup", () => {
  pan = null;
  if (drag) {
    drag = null;
    chainCheck();
  }
});
canvas.addEventListener("wheel", (e) => {
  e.preventDefault();
  const r = canvas.getBoundingClientRect();
  const dpr = window.devicePixelRatio || 1;
  const [px, py] = [(e.clientX - r.left) * dpr, (e.clientY - r.top) * dpr];
  const k = Math.exp(-e.deltaY * 0.0015);
  view.ox = px - (px - view.ox) * k;
  view.oy = py - (py - view.oy) * k;
  view.s *= k;
  draw();
}, { passive: false });
canvas.addEventListener("contextmenu", (e) => {
  e.preventDefault();
  if (step === 3) undo();
  else if (mode) {
    mode = null;
    picked = [];
    canvas.classList.remove("pick");
    draw();
  }
});
window.addEventListener("keydown", (e) => {
  shift = e.shiftKey;
  if (step !== 3) return;
  if (e.key === "Enter" && dims[cur]) {
    e.preventDefault();
    confirm();
  } else if (e.key === "Escape") undo();
});
window.addEventListener("keyup", (e) => (shift = e.shiftKey));

// ——— Start ——————————————————————————————————————————————————————————————

async function loadModel() {
  // Embedded in the single-file page, else next to it (about 10 MB, kept by
  // the browser after the first time). Without it the values are not read:
  // the user writes them.
  try {
    let b = window.P2D_MODEL ? Uint8Array.from(atob(window.P2D_MODEL), (c) => c.charCodeAt(0)) : null;
    if (!b) {
      const r = await fetch("models/text-recognition.onnx");
      if (!r.ok) throw r.status;
      b = new Uint8Array(await r.arrayBuffer());
    }
    load_reader(b);
  } catch {
    console.warn("Modello per la lettura delle scritte non disponibile: i valori delle quote vanno scritti a mano.");
  }
}

/** The profile learnt by the plugin with Impara: kept by the browser. */
function useProfile(text, keep) {
  let info = "";
  try {
    info = set_profile(text || "");
  } catch (e) {
    error("Profilo non valido: " + e);
    return;
  }
  if (keep) {
    try {
      text ? localStorage.setItem("p2d-profile", text) : localStorage.removeItem("p2d-profile");
    } catch {}
  }
  const p = info ? JSON.parse(info) : null;
  $("profileInfo").textContent = p
    ? `Imparato da ${p.sheets} fogli, ${p.examples} esempi` +
      (p.names.length ? ` · layer ${p.names.join(", ")}` : "") +
      (p.thicknesses.length ? ` · spessori ${p.thicknesses.map((t) => Math.round(t / 10)).join(", ")} cm` : "") +
      (p.style ? ` · quote ${p.style}` : "") + "."
    : "Nessun profilo: il disegno usa le regole di base.";
  $("profileDrop").hidden = !p;
  $("profileState").textContent = p ? "attivo" : "nessuno";
  if (p && p.metres != null) $("metres").checked = p.metres;
}

async function main() {
  await init(window.P2D_WASM ? { module_or_path: Uint8Array.from(atob(window.P2D_WASM), (c) => c.charCodeAt(0)) } : undefined);
  $("version").textContent = version();
  loadModel();
  try {
    useProfile(localStorage.getItem("p2d-profile"), false);
  } catch {
    useProfile("", false);
  }
  $("profileFile").addEventListener("change", async (e) => {
    const f = e.target.files[0];
    if (f) useProfile(await f.text(), true);
    e.target.value = "";
  });
  $("profileDrop").addEventListener("click", () => useProfile("", true));
  $("file").addEventListener("change", (e) => e.target.files[0] && open(e.target.files[0]));
  const drop = $("drop");
  drop.addEventListener("dragover", (e) => {
    e.preventDefault();
    drop.classList.add("over");
  });
  drop.addEventListener("dragleave", () => drop.classList.remove("over"));
  drop.addEventListener("drop", (e) => {
    e.preventDefault();
    drop.classList.remove("over");
    if (e.dataTransfer.files[0]) open(e.dataTransfer.files[0]);
  });
  $("read").addEventListener("click", read);
  $("auto").addEventListener("click", auto);
  document.querySelectorAll("#steps button").forEach((b) => b.addEventListener("click", () => go(Number(b.dataset.step))));
  document.querySelectorAll('input[name="area"]').forEach((r) =>
    r.addEventListener("change", () => {
      if (r.value === "box" && r.checked) startCrop();
      if (r.value === "all" && r.checked) {
        crop = null;
        mode = null;
        canvas.classList.remove("pick");
        fitAll();
      }
    })
  );
  $("toDims").addEventListener("click", () => {
    cur = nextTodo(-1);
    go(3);
  });
  $("dimOk").addEventListener("click", confirm);
  $("dimSkip").addEventListener("click", skip);
  $("dimBack").addEventListener("click", back);
  $("dimAdd").addEventListener("click", startAdd);
  $("dimValue").addEventListener("input", () => {
    measureHint();
    draw();
  });
  $("toResult").addEventListener("click", finish);
  $("saveDims").addEventListener("click", saveDims);
  $("loadDims").addEventListener("change", (e) => e.target.files[0] && loadDims(e.target.files[0]));
  $("metres").addEventListener("change", finish);
  $("download").addEventListener("click", () => result && download(`${fileName}.dxf`, result.dxf, "application/dxf"));
  $("downloadCad").addEventListener("click", () => result && result.cad && download(`${fileName}.p2d`, result.cad, "text/plain"));
  $("fit").addEventListener("click", fitAll);
  document.querySelectorAll('input[name="show"]').forEach((r) => r.addEventListener("change", draw));
  window.addEventListener("resize", draw);
  draw();
}

// For checking the page from the browser console.
window.plan2dxf = { state: () => ({ dims, crop, cur, step }) };

main().catch((e) => error(`Impossibile avviare il motore: ${e}`));
