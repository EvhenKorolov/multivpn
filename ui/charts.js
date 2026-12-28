"use strict";
// Небольшой набор графиков на canvas. Каждый рисует себя целиком и возвращает подсказку для точки под курсором.

const $ = (s, root = document) => root.querySelector(s);

/** Создаёт элемент. Текст всегда идёт через textContent: имена профилей приходят из файлов. */
function el(tag, props = {}, ...children) {
  const e = document.createElement(tag);
  for (const [k, v] of Object.entries(props)) {
    if (k === "class") e.className = v;
    else if (k === "hue") e.dataset.hue = v;
    else if (k === "tip") e.dataset.tip = v;
    else e[k] = v;
  }
  e.append(...children.filter((c) => c != null));
  return e;
}

const ink = {};
function readInk() {
  const css = getComputedStyle(document.documentElement);
  for (const k of ["text", "dim", "line", "empty", "card", "good", "warn", "bad"]) ink[k] = css.getPropertyValue(`--${k}`).trim();
  // У стекла карточка прозрачная, а подложка под подписью должна закрывать линии.
  ink.card = css.getPropertyValue("--solid").trim() || ink.card;
  ink.hues = [0, 1, 2, 3, 4, 5].map((i) => css.getPropertyValue(`--h${i}`).trim());
}
const FONT = '12px "Segoe UI Variable Text", "Segoe UI", sans-serif';
const DISPLAY = '"Segoe UI Variable Display", "Segoe UI", sans-serif';

function bytes(n) {
  let i = 0;
  while (n >= 1000 && i < 4) { n /= 1024; i++; }
  return `${num(n, i && n < 100 ? 1 : 0)} ${units.bytes[i]}`;
}
const rate = (n) => `${bytes(n)}/${units.sec}`;
const clock = (t, seconds) => new Date(t).toLocaleTimeString(LANG, { hourCycle: "h23", hour: "2-digit", minute: "2-digit", second: seconds ? "2-digit" : undefined });

function niceBytes(v) {
  const unit = 1024 ** Math.max(0, Math.floor(Math.log(Math.max(v, 1)) / Math.log(1024)));
  return nice(v / unit) * unit;
}
function nice(v) {
  const p = 10 ** Math.floor(Math.log10(Math.max(v, 1e-9)));
  return [1, 2, 5, 10].find((m) => m * p >= v) * p;
}

/** Холст, который помнит курсор и показывает подсказку. draw(g, w, h, mouse) -> {x, y, title, rows} | null */
function chart(draw, label) {
  const c = el("canvas", { role: "img", ariaLabel: label });
  let mouse = null;
  c.paint = () => {
    const w = c.clientWidth, h = c.clientHeight, r = devicePixelRatio;
    if (!w || !h) return;
    if (c.width !== Math.round(w * r) || c.height !== Math.round(h * r)) { c.width = Math.round(w * r); c.height = Math.round(h * r); }
    const g = c.getContext("2d");
    g.setTransform(r, 0, 0, r, 0, 0);
    g.clearRect(0, 0, w, h);
    g.font = FONT;
    const tip = draw(g, w, h, mouse);
    if (mouse) showTip(c, tip);
  };
  c.onpointermove = (e) => { mouse = [e.offsetX, e.offsetY]; c.paint(); };
  c.onpointerleave = () => { mouse = null; showTip(c, null); c.paint(); };
  return c;
}

function showTip(canvas, tip) {
  const t = $("#tip");
  t.hidden = !tip;
  if (!tip) return;
  t.replaceChildren(el("p", { textContent: tip.title }), ...tip.rows.map(([name, value, color]) => {
    const key = el("i", { class: "key" });
    key.style.background = color ?? "transparent";
    return el("div", {}, color ? key : null, name ? `${name} ` : "", el("b", { textContent: value }));
  }));
  const box = canvas.getBoundingClientRect(), w = t.offsetWidth, h = t.offsetHeight;
  const x = box.left + tip.x + 14;
  t.style.left = `${x + w > innerWidth - 8 ? box.left + tip.x - w - 14 : x}px`;
  t.style.top = `${Math.max(8, Math.min(innerHeight - h - 8, box.top + tip.y - h / 2))}px`;
}

function note(g, w, h, text) {
  g.fillStyle = ink.dim; g.textAlign = "center"; g.textBaseline = "middle";
  const words = text.split(" "), lines = [""];
  for (const word of words) {
    const next = `${lines.at(-1)} ${word}`.trim();
    if (g.measureText(next).width > w - 20) lines.push(word); else lines[lines.length - 1] = next;
  }
  lines.forEach((l, i) => g.fillText(l, w / 2, h / 2 + (i - (lines.length - 1) / 2) * 18));
  return null;
}

/** Линии по времени. series: [{name, color, points: [[t, v|null]]}], разрывы не соединяются. */
function lines(g, w, h, mouse, { series, from, to, fmt, niceMax, floor, fill, empty }) {
  const all = series.flatMap((s) => s.points.filter((p) => p[1] != null && p[0] >= from));
  if (!all.length) return note(g, w, h, empty);
  const max = niceMax(Math.max(floor, ...all.map((p) => p[1]))), top = 16, bottom = h - 20;
  const x = (t) => ((t - from) / (to - from)) * w, y = (v) => bottom - (v / max) * (bottom - top);
  g.lineWidth = 1; g.textBaseline = "bottom"; g.textAlign = "left";
  for (const v of [max, max / 2, 0]) {
    g.strokeStyle = ink.line; g.beginPath(); g.moveTo(0, Math.round(y(v)) + 0.5); g.lineTo(w, Math.round(y(v)) + 0.5); g.stroke();
    if (v) { g.fillStyle = ink.dim; g.fillText(fmt(v), 0, y(v) - 2); }
  }
  g.textBaseline = "alphabetic"; g.fillStyle = ink.dim;
  g.fillText(clock(from), 0, h - 3); g.textAlign = "right"; g.fillText(T("сейчас"), w, h - 3);
  g.save(); g.beginPath(); g.rect(0, 0, w, h); g.clip();
  for (const s of series) {
    const runs = [];
    let run = null, prev = 0;
    for (const [t, v] of s.points) {
      if (v == null || t < from - 3000) { run = null; continue; }
      if (!run || t - prev > (s.gap ?? 3500)) runs.push((run = []));
      run.push([x(t), y(v)]);
      prev = t;
    }
    for (const r of runs) {
      if (fill) {
        g.beginPath(); g.moveTo(r[0][0], bottom); r.forEach((p) => g.lineTo(...p)); g.lineTo(r.at(-1)[0], bottom);
        g.globalAlpha = 0.14; g.fillStyle = s.color; g.fill(); g.globalAlpha = 1;
      }
      g.beginPath(); r.forEach((p) => g.lineTo(...p)); g.strokeStyle = s.color; g.lineWidth = 2; g.lineJoin = "round"; g.stroke();
      if (r.length === 1) { g.beginPath(); g.arc(...r[0], 2, 0, 7); g.fillStyle = s.color; g.fill(); }
    }
  }
  g.restore();
  if (!mouse) return null;
  const t = from + (mouse[0] / w) * (to - from);
  const near = series.map((s) => s.points.reduce((a, p) => (Math.abs(p[0] - t) < Math.abs((a?.[0] ?? -1e15) - t) ? p : a), null));
  const hit = near.filter((p) => p && Math.abs(p[0] - t) < 6000);
  if (!hit.length) return null;
  const at = hit[0][0];
  g.strokeStyle = ink.dim; g.lineWidth = 1; g.beginPath(); g.moveTo(x(at), top); g.lineTo(x(at), bottom); g.stroke();
  const rows = [];
  series.forEach((s, i) => {
    const p = near[i];
    if (!p || Math.abs(p[0] - at) > 1500) return;
    rows.push([s.name, p[1] == null ? T("нет ответа") : fmt(p[1]), s.color]);
    if (p[1] == null) return;
    g.beginPath(); g.arc(x(p[0]), y(p[1]), 5, 0, 7); g.fillStyle = ink.card; g.fill();
    g.beginPath(); g.arc(x(p[0]), y(p[1]), 4, 0, 7); g.fillStyle = s.color; g.fill();
  });
  return { x: x(at), y: h / 2, title: clock(at, true), rows };
}

/** Волна скорости: получение вверх, отправка вниз, столбик делится между сетями. Шкала корневая, чтобы рядом с пиком была видна и слабая активность.
 *  series: [{name, color, points: [[t, rx, tx]]}], marks: [{t, text}] это обрывы. */
function wave(g, w, h, mouse, { series, marks, length, empty }) {
  const N = Math.max(30, Math.min(90, Math.floor(w / 8))), size = length / N, end = Math.ceil(Date.now() / size), start = end - N;
  const cells = Array.from({ length: N }, () => series.map(() => [0, 0, 0]));
  series.forEach((s, k) => { for (const [t, rx, tx] of s.points) { const c = cells[Math.floor(t / size) - start]?.[k]; if (c) { c[0] += rx; c[1] += tx; c[2]++; } } });
  for (const cell of cells) for (const c of cell) if (c[2]) { c[0] /= c[2]; c[1] /= c[2]; }
  if (!cells.some((cell) => cell.some((c) => c[2]))) return note(g, w, h, empty);
  const sum = (cell, d) => cell.reduce((a, c) => a + c[d], 0), peak = [0, 1].map((d) => Math.max(...cells.map((c) => sum(c, d))));
  const max = niceBytes(Math.max(2048, ...peak)), top = 6, bottom = h - 20, share = Math.max(0.3, Math.min(0.7, Math.sqrt(peak[0]) / (Math.sqrt(peak[0]) + Math.sqrt(peak[1]) || 1)));
  const mid = Math.round(top + (bottom - top) * share), k = Math.min((mid - top) / Math.sqrt(Math.max(peak[0], 1)), (bottom - mid) / Math.sqrt(Math.max(peak[1], 1))) * 0.96, len = (v) => Math.sqrt(v) * k;
  const step = w / N, bw = Math.max(2, step - 3), hot = mouse ? Math.max(0, Math.min(N - 1, Math.floor(mouse[0] / step))) : -1;
  g.lineWidth = 1; g.strokeStyle = ink.line; g.fillStyle = ink.dim; g.textAlign = "left";
  cells.forEach((cell, i) => {
    g.globalAlpha = hot < 0 || i === hot ? 1 : 0.5;
    for (const [d, dir] of [[0, -1], [1, 1]]) {
      const total = sum(cell, d), full = total ? Math.max(1.5, len(total)) : 0;
      let at = 0;
      cell.forEach((c, n) => {
        const part = total ? (c[d] / total) * full : 0;
        if (part <= 0) return;
        const last = !cell.slice(n + 1).some((x) => x[d] > 0), r = last ? Math.min(bw / 2, part, 3) : 0, y = dir < 0 ? mid - 1 - at - part : mid + 1 + at;
        g.fillStyle = series[n].color; g.beginPath(); g.roundRect(i * step + (step - bw) / 2, y, bw, part, dir < 0 ? [r, r, 0, 0] : [0, 0, r, r]); g.fill();
        at += part;
      });
    }
    g.globalAlpha = 1;
  });
  // Подписи шкалы поверх столбиков, иначе их не прочитать.
  g.strokeStyle = ink.line;
  const lineAt = (y, text, base) => { g.beginPath(); g.moveTo(0, Math.round(y) + 0.5); g.lineTo(w, Math.round(y) + 0.5); g.stroke(); const tw = g.measureText(text).width, ty = base === "bottom" ? y - 11 : y + 11;
    g.fillStyle = ink.card; g.globalAlpha = 0.88; g.beginPath(); g.roundRect(0, ty - 9, tw + 10, 18, 5); g.fill(); g.globalAlpha = 1; g.fillStyle = ink.dim; g.textBaseline = "middle"; g.fillText(text, 5, ty); };
  // Подписи подбираем так, чтобы линия стояла между серединой и пиком.
  for (const [dir, room, arrow] of [[-1, mid - top, "↓"], [1, bottom - mid, "↑"]]) {
    const v = [max, max / 2, max / 4, max / 10, max / 40, max / 100].find((x) => len(x) <= room - 14 && len(x) > 16);
    if (v) lineAt(mid + dir * len(v), `${arrow} ${rate(v)}`, dir < 0 ? "bottom" : "top");
  }
  g.strokeStyle = ink.empty; g.beginPath(); g.moveTo(0, mid + 0.5); g.lineTo(w, mid + 0.5); g.stroke();
  const x = (t) => (t / size - start) * step;
  let near = null;
  for (const m of marks) {
    const at = x(m.t);
    if (at < 0 || at > w) continue;
    g.strokeStyle = ink.bad; g.setLineDash([3, 3]); g.beginPath(); g.moveTo(at, top); g.lineTo(at, bottom); g.stroke(); g.setLineDash([]);
    g.fillStyle = ink.bad; g.beginPath(); g.moveTo(at - 4, top - 4); g.lineTo(at + 4, top - 4); g.lineTo(at, top + 3); g.fill();
    if (mouse && Math.abs(mouse[0] - at) < 8) near = m;
  }
  g.fillStyle = ink.dim; g.textBaseline = "alphabetic"; g.textAlign = "left"; g.fillText(clock(start * size), 0, h - 3);
  g.textAlign = "center"; g.fillText(clock((start + N / 2) * size), w / 2, h - 3);
  g.textAlign = "right"; g.fillText(T("сейчас"), w, h - 3);
  if (hot < 0) return null;
  const rows = series.map((s, n) => [s.name, cells[hot][n], s.color]).filter((r) => r[1][2]).map(([name, c, color]) => [name, `↓ ${rate(c[0])}  ↑ ${rate(c[1])}`, color]);
  if (near) rows.push([near.name, near.text, ink.bad]);
  return rows.length ? { x: (hot + 0.5) * step, y: h / 2, title: clock((start + hot) * size, true), rows } : null;
}

/** Задержка сетей на одной шкале: полоса от лучшей до худшей, точка это сейчас. items: [{name, color, low, high, now}] */
function ranges(g, w, h, mouse, { items, fmt, empty }) {
  if (!items.length) return note(g, w, h, empty);
  const max = nice(Math.max(10, ...items.map((i) => i.high)) * 1.05), bottom = h - 20, step = Math.min(46, bottom / items.length), x = (v) => 5 + (v / max) * (w - 10);
  g.lineWidth = 1; g.textBaseline = "alphabetic";
  for (const [v, align] of [[0, "left"], [max / 2, "center"], [max, "right"]]) {
    g.strokeStyle = ink.line; g.beginPath(); g.moveTo(Math.round(x(v)) + 0.5, 0); g.lineTo(Math.round(x(v)) + 0.5, bottom); g.stroke();
    g.fillStyle = ink.dim; g.textAlign = align; g.fillText(fmt(v), align === "left" ? 0 : align === "right" ? w : x(v), h - 3);
  }
  let tip = null;
  items.forEach((it, i) => {
    const y = i * step + step - 12, a = x(it.low), b = Math.max(x(it.high), a + 6);
    g.fillStyle = ink.card; g.fillRect(0, y - 26, w, 17);
    g.fillStyle = ink.text; g.textAlign = "right"; const value = fmt(it.now), room = w - g.measureText(value).width - 12; g.fillText(value, w, y - 12);
    let name = it.name; while (name.length > 3 && g.measureText(name).width > room) name = `${name.slice(0, -2)}…`;
    g.fillStyle = ink.dim; g.textAlign = "left"; g.fillText(name, 0, y - 12);
    g.globalAlpha = 0.35; g.fillStyle = it.color; g.beginPath(); g.roundRect(a - 3, y - 4, b - a + 6, 8, 4); g.fill(); g.globalAlpha = 1;
    g.fillStyle = ink.card; g.beginPath(); g.arc(x(it.now), y, 7, 0, 7); g.fill();
    g.fillStyle = it.color; g.beginPath(); g.arc(x(it.now), y, 5, 0, 7); g.fill();
    if (mouse && mouse[1] >= i * step && mouse[1] < (i + 1) * step) tip = { x: x(it.now), y, title: it.name, rows: [[T("Сейчас"), fmt(it.now), it.color], [T("Лучшая"), fmt(it.low)], [T("Худшая"), fmt(it.high)]] };
  });
  return tip;
}

/** Неделя по часам: чем ярче клетка, тем больше трафика. cells[день][час], days: [{label, title}] */
function heat(g, w, h, mouse, { days, cells, color, empty }) {
  const max = Math.max(...cells.flat());
  if (!max) return note(g, w, h, empty);
  const left = 28, bottom = h - 20, sx = (w - left) / 24, sy = bottom / days.length;
  let tip = null;
  g.textBaseline = "middle";
  days.forEach((d, r) => {
    g.fillStyle = r === days.length - 1 ? ink.text : ink.dim; g.textAlign = "left"; g.fillText(d.label, 0, (r + 0.5) * sy);
    for (let c = 0; c < 24; c++) {
      const v = cells[r][c], px = left + c * sx, py = r * sy;
      if (v == null) continue; // ещё не наступило
      const cell = () => { g.beginPath(); g.roundRect(px + 1, py + 1.5, sx - 2, sy - 3, 3); };
      g.fillStyle = ink.empty; g.globalAlpha = 0.55; cell(); g.fill();
      if (v) { g.fillStyle = color; g.globalAlpha = 0.18 + 0.82 * Math.sqrt(v / max); cell(); g.fill(); }
      g.globalAlpha = 1;
      if (mouse && mouse[0] >= px && mouse[0] < px + sx && mouse[1] >= py && mouse[1] < py + sy) {
        g.strokeStyle = ink.text; g.lineWidth = 1.5; cell(); g.stroke();
        tip = { x: px + sx / 2, y: py + sy / 2, title: `${d.title}, ${c}:00–${c + 1}:00`, rows: [["", v ? bytes(v) : T("Трафика пока не было"), v ? color : null]] };
      }
    }
  });
  g.fillStyle = ink.dim; g.textBaseline = "alphabetic"; g.textAlign = "center";
  for (const c of [0, 6, 12, 18]) g.fillText(`${c}:00`, Math.max(left + 12, left + (c + 0.5) * sx), h - 3);
  return tip;
}

/** Крошечный график для показателя: line или bars. values: числа или null. */
function mini(g, w, h, { kind, values, color }) {
  const max = Math.max(...values.map((v) => v ?? 0)), step = w / values.length;
  if (kind === "bars") return values.forEach((v, i) => {
    const bh = max && v ? Math.max(2, (v / max) * h) : 2, c = typeof color === "function" ? color(i) : color;
    g.fillStyle = v ? c : ink.empty; g.beginPath(); g.roundRect(i * step, h - bh, Math.max(1.5, step - 1.5), bh, 1); g.fill();
  });
  g.strokeStyle = color; g.lineWidth = 1.5; g.lineJoin = "round"; g.beginPath();
  let on = false;
  values.forEach((v, i) => { if (v == null) { on = false; return; } const p = [(i / (values.length - 1)) * w, h - 2 - (max ? v / max : 0) * (h - 4)]; if (on) g.lineTo(...p); else g.moveTo(...p); on = true; });
  g.stroke();
}

/** Столбцы. items: [{label, title, value, rows}], подсвечен последний или тот, что под курсором. */
function bars(g, w, h, mouse, { items, color, empty }) {
  const max = Math.max(...items.map((i) => i.value));
  if (!max) return note(g, w, h, empty);
  const step = w / items.length, bw = Math.min(22, Math.max(3, step - (step > 12 ? 6 : 2))), top = 22, bottom = h - 20;
  const hot = mouse ? Math.max(0, Math.min(items.length - 1, Math.floor(mouse[0] / step))) : items.length - 1;
  let tip = null, labels = null;
  items.forEach((it, i) => {
    const cx = step * (i + 0.5), bh = it.value ? Math.max(3, (it.value / max) * (bottom - top)) : 0;
    const r = Math.min(4, bw / 2);
    if (it.parts) {
      g.save(); g.beginPath(); g.roundRect(cx - bw / 2, bottom - bh, bw, bh, [r, r, 0, 0]); g.clip(); g.globalAlpha = !mouse || i === hot ? 1 : 0.5;
      let y = bottom;
      for (const p of it.parts) { const ph = (p.value / it.value) * bh; g.fillStyle = p.color; g.fillRect(cx - bw / 2, y - ph, bw, ph > 3 ? ph - 1.5 : ph); y -= ph; }
      g.restore();
      if (!it.value) { g.fillStyle = ink.empty; g.beginPath(); g.roundRect(cx - bw / 2, bottom - 3, bw, 3, 1.5); g.fill(); }
    } else {
      g.fillStyle = i === hot ? color : ink.empty;
      g.beginPath(); g.roundRect(cx - bw / 2, bottom - bh, bw, bh, [r, r, 0, 0]); g.fill();
    }
    if (it.label) { g.fillStyle = i === hot ? ink.text : ink.dim; g.textAlign = "center"; g.textBaseline = "alphabetic"; g.fillText(it.label, cx, h - 3); }
    if (i === hot && it.value) {
      const text = bytes(it.value), half = g.measureText(text).width / 2;
      g.fillStyle = ink.text; g.textAlign = "center"; g.textBaseline = "bottom";
      const tx = Math.max(half, Math.min(w - half, cx));
      labels = () => { g.fillStyle = ink.card; g.globalAlpha = 0.88; g.beginPath(); g.roundRect(tx - half - 4, bottom - bh - 21, half * 2 + 8, 18, 5); g.fill(); g.globalAlpha = 1; g.fillStyle = ink.text; g.textAlign = "center"; g.textBaseline = "bottom"; g.fillText(text, tx, bottom - bh - 4); };
      if (mouse) tip = { x: cx, y: h / 2, title: it.title, rows: it.rows };
    }
  });
  labels?.();
  g.strokeStyle = ink.line; g.lineWidth = 1; g.beginPath(); g.moveTo(0, bottom + 0.5); g.lineTo(w, bottom + 0.5); g.stroke();
  return tip;
}

/** Кольцо из штрихов: доли целого. parts: [{name, color, value}] */
function ring(g, w, h, mouse, { parts, caption, empty }) {
  const total = parts.reduce((a, p) => a + p.value, 0);
  if (!total) return note(g, w, h, empty);
  const N = 96, R = Math.min(w, h) / 2 - 10, cx = w / 2, cy = h / 2;
  const shown = parts.filter((p) => p.value > 0), counts = shown.map((p) => Math.max(1, Math.round((p.value / total) * N)));
  counts[counts.indexOf(Math.max(...counts))] += N - counts.reduce((a, b) => a + b, 0);
  let hot = -1;
  if (mouse) {
    const dx = mouse[0] - cx, dy = mouse[1] - cy, d = Math.hypot(dx, dy);
    if (d > R * 0.5 && d < R + 14) hot = Math.floor((((Math.atan2(dy, dx) + Math.PI / 2 + 2 * Math.PI) % (2 * Math.PI)) / (2 * Math.PI)) * N);
  }
  let tick = 0, tip = null;
  shown.forEach((p, k) => {
    const own = hot >= tick && hot < tick + counts[k];
    if (own) tip = { x: mouse[0], y: mouse[1], title: p.name, rows: [["", `${bytes(p.value)}, ${Math.round((p.value / total) * 100)}%`, p.color]] };
    for (let i = 0; i < counts[k]; i++, tick++) {
      if (shown.length > 1 && i === counts[k] - 1 && counts[k] > 2) continue; // просвет между частями
      const a = (tick / N) * 2 * Math.PI - Math.PI / 2, reach = hot < 0 ? 0 : Math.max(0, 1 - Math.min(Math.abs(tick - hot), N - Math.abs(tick - hot)) / 6);
      const r0 = R * 0.74, r1 = R * 0.94 + reach * 9;
      g.strokeStyle = p.color; g.globalAlpha = hot < 0 || own ? 1 : 0.45; g.lineWidth = 2.4; g.lineCap = "round";
      g.beginPath(); g.moveTo(cx + Math.cos(a) * r0, cy + Math.sin(a) * r0); g.lineTo(cx + Math.cos(a) * r1, cy + Math.sin(a) * r1); g.stroke();
    }
  });
  g.globalAlpha = 1; g.textAlign = "center"; g.textBaseline = "middle"; g.fillStyle = ink.text;
  g.font = `600 21px ${DISPLAY}`; g.fillText(bytes(total), cx, cy - 6);
  g.font = FONT; g.fillStyle = ink.dim; g.fillText(caption, cx, cy + 14);
  return tip;
}

/** Состояние за десять минут: [цвет, размер, подпись]. Обрыв отличается и размером, не только цветом. */
function slotLook(slot) {
  if (!slot) return [ink.empty, 0.45, T("не подключено")];
  const [up, down] = slot;
  if (!down) return [ink.good, 0.75, T("без обрывов")];
  return [up > down ? ink.warn : ink.bad, 1, T("обрыв {0}", span(down * 1000))];
}

/** Сутки точками: столбец это час, строка это десять минут. */
function dayGrid(g, w, h, mouse, slots) {
  const now = Math.floor(Date.now() / 600000), start = Math.floor(Date.now() / 3600000) * 6 - 23 * 6;
  const bottom = h - 20, sx = w / 24, sy = bottom / 6, r = Math.min(sx, sy) / 2 - 1.5;
  let tip = null;
  for (let i = 0; i < 144; i++) {
    const slot = start + i;
    if (slot > now) break;
    const cx = sx * (Math.floor(i / 6) + 0.5), cy = sy * ((i % 6) + 0.5), [color, size, text] = slotLook(slots?.[slot]);
    const hot = mouse && Math.abs(mouse[0] - cx) <= sx / 2 && Math.abs(mouse[1] - cy) <= sy / 2;
    g.fillStyle = color; g.beginPath(); g.arc(cx, cy, Math.max(1.5, r * size), 0, 7); g.fill();
    if (hot) {
      g.strokeStyle = ink.text; g.lineWidth = 1.5; g.beginPath(); g.arc(cx, cy, r + 1.5, 0, 7); g.stroke();
      tip = { x: cx, y: cy, title: `${clock(slot * 600000)}–${clock((slot + 1) * 600000)}`, rows: [["", text, color]] };
    }
  }
  g.fillStyle = ink.dim; g.textBaseline = "alphabetic"; g.textAlign = "center";
  for (let c = 0; c < 24; c += 6) g.fillText(clock((start + c * 6) * 600000), Math.max(16, sx * (c + 0.5)), h - 3);
  return tip;
}

/** Те же сутки одной строкой, по полчаса на деление. */
function dayStrip(g, w, h, mouse, slots) {
  const end = Math.floor(Date.now() / 1800000), step = w / 48;
  let tip = null;
  for (let i = 0; i < 48; i++) {
    const half = end - 47 + i, three = [0, 1, 2].map((k) => slots?.[half * 3 + k]).filter(Boolean);
    const sum = three.length ? three.reduce((a, s) => [a[0] + s[0], a[1] + s[1]], [0, 0]) : null;
    const [color, size, text] = slotLook(sum), bh = h * (0.25 + size * 0.6);
    g.fillStyle = color; g.beginPath(); g.roundRect(i * step + 1, (h - bh) / 2, step - 2, bh, 3); g.fill();
    if (mouse && Math.floor(mouse[0] / step) === i) tip = { x: (i + 0.5) * step, y: h / 2, title: `${clock(half * 1800000)}–${clock((half + 1) * 1800000)}`, rows: [["", text, color]] };
  }
  return tip;
}

/** Кольцо из точек вокруг состояния подключения. */
function dotRing(g, w, h, { color, progress, busy, big, small }) {
  const N = 48, R = w / 2 - 9, spin = (performance.now() / 1600) % 1;
  for (let i = 0; i < N; i++) {
    const a = (i / N) * 2 * Math.PI - Math.PI / 2, lit = i / N < progress;
    const tail = busy ? (spin - i / N + 1) % 1 : 1, glow = busy && tail < 0.25 ? 1 - tail * 4 : 0;
    g.fillStyle = lit || glow ? color : ink.empty; g.globalAlpha = lit ? 1 : glow ? 0.25 + glow * 0.75 : 1;
    g.beginPath(); g.arc(w / 2 + Math.cos(a) * R, h / 2 + Math.sin(a) * R, 2.4 + glow * 2, 0, 7); g.fill();
  }
  g.globalAlpha = 1; g.textAlign = "center"; g.textBaseline = "middle";
  g.fillStyle = ink.text; g.font = `600 ${big.length > 7 ? 24 : 30}px ${DISPLAY}`; g.fillText(big, w / 2, h / 2 - 6);
  g.fillStyle = ink.dim; g.font = FONT; g.fillText(small, w / 2, h / 2 + 19);
}

/** Длительность словами. */
function span(ms) {
  const s = Math.round(ms / 1000);
  if (s < 60) return `${s} ${units.sec}`;
  if (s < 3600) return `${Math.floor(s / 60)} ${units.min} ${s % 60 ? `${s % 60} ${units.sec}` : ""}`.trim();
  return `${Math.floor(s / 3600)} ${units.hour} ${Math.floor(s / 60) % 60} ${units.min}`;
}
