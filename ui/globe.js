"use strict";
// Точечный глобус. links: [{hue, name, cc, on}], home: код страны.

function makeGlobe() {
  const c = el("canvas", { id: "globe", role: "img", ariaLabel: T("Глобус со странами VPN-серверов") });
  const RAD = Math.PI / 180, land = Object.entries(WORLD.dots).map(([cc, d]) => {
    const v = [];
    for (let i = 0; i < d.length; i += 2) v.push(vec(d[i], d[i + 1]));
    return [cc, v];
  });
  const names = new Intl.DisplayNames(LANG, { type: "region" });
  let links = [], home = null, lon = -20, lat = 25, aim = [15, 30], drag = null, vel = 0, free = 0;

  function vec(lo, la) { const k = Math.cos(la * RAD); return [k * Math.sin(lo * RAD), Math.sin(la * RAD), k * Math.cos(lo * RAD)]; }

  c.set = (l, h) => {
    links = l; home = h;
    const pts = [h, ...l.map((x) => x.cc)].filter((x) => WORLD.centers[x]).map((x) => vec(...WORLD.centers[x]));
    if (!pts.length) return;
    const m = pts.reduce((a, p) => a.map((v, i) => v + p[i]), [0, 0, 0]);
    aim = [Math.atan2(m[0], m[2]) / RAD, Math.max(-60, Math.min(60, Math.atan2(m[1], Math.hypot(m[0], m[2])) / RAD - 6))];
  };
  c.onpointerdown = (e) => { drag = [e.clientX, e.clientY]; c.setPointerCapture(e.pointerId); };
  c.onpointermove = (e) => {
    if (!drag) return;
    vel = -(e.clientX - drag[0]) * 0.35;
    lon += vel; lat = Math.max(-80, Math.min(80, lat + (e.clientY - drag[1]) * 0.35));
    drag = [e.clientX, e.clientY]; free = performance.now();
  };
  c.onpointerup = c.onpointercancel = () => (drag = null);

  c.paint = (now) => {
    const w = c.clientWidth, h = c.clientHeight, r = devicePixelRatio;
    if (!w) return;
    if (c.width !== Math.round(w * r) || c.height !== Math.round(h * r)) { c.width = Math.round(w * r); c.height = Math.round(h * r); }
    const g = c.getContext("2d"), R = Math.min(w, h) * 0.46, cx = w / 2, cy = h / 2, still = matchMedia("(prefers-reduced-motion: reduce)").matches;
    if (!drag) {
      if (now - free < 4000 && free) { lon += vel; vel *= 0.95; }
      else {
        // Возвращаемся к серверам и слегка покачиваемся.
        const goal = aim[0] + (still ? 0 : Math.sin(now / 5000) * 9), d = ((goal - lon + 540) % 360) - 180;
        lon += d * 0.04; lat += (aim[1] - lat) * 0.04;
      }
    }
    const sl = Math.sin(lon * RAD), cl = Math.cos(lon * RAD), sa = Math.sin(lat * RAD), ca = Math.cos(lat * RAD);
    const turn = ([x, y, z]) => { const x1 = x * cl - z * sl, z1 = x * sl + z * cl; return [x1, y * ca - z1 * sa, y * sa + z1 * ca]; };
    const put = (p) => [cx + p[0] * R, cy - p[1] * R];
    g.setTransform(r, 0, 0, r, 0, 0); g.clearRect(0, 0, w, h);
    g.beginPath(); g.arc(cx, cy, R + 1, 0, 7); g.strokeStyle = ink.line; g.lineWidth = 1; g.stroke();
    const tint = new Map(links.map((l) => [l.cc, l]).sort((a, b) => a[1].on - b[1].on));
    for (const [cc, dots] of land) {
      const l = tint.get(cc);
      g.fillStyle = l ? ink.hues[l.hue] : cc === home ? ink.text : ink.dim;
      for (const d of dots) {
        const p = turn(d);
        if (p[2] < 0) continue;
        const [x, y] = put(p), s = (l || cc === home ? 2.6 : 1.6);
        g.globalAlpha = (0.12 + p[2] * 0.55) * (l || cc === home ? 1.5 : 1);
        g.fillRect(x - s / 2, y - s / 2, s, s);
      }
    }
    g.globalAlpha = 1;
    const from = WORLD.centers[home] && vec(...WORLD.centers[home]), labels = new Map();
    if (from) labels.set(home, [from, T("Вы"), ink.text]);
    links.forEach((l, n) => {
      if (!WORLD.centers[l.cc]) return;
      const to = vec(...WORLD.centers[l.cc]);
      if (l.cc !== home) labels.set(l.cc, [to, names.of(l.cc), l.on || !labels.has(l.cc) ? ink.hues[l.hue] : labels.get(l.cc)[2]]);
      if (!from || l.cc === home) return;
      const w0 = Math.acos(Math.min(1, from[0] * to[0] + from[1] * to[1] + from[2] * to[2])), lift = 0.1 + w0 * 0.18 + n * 0.07;
      const at = (t) => {
        const a = Math.sin((1 - t) * w0) / Math.sin(w0), b = Math.sin(t * w0) / Math.sin(w0), k = 1 + Math.sin(Math.PI * t) * lift;
        return turn(from.map((v, i) => (v * a + to[i] * b) * k));
      };
      g.beginPath(); let pen = false;
      for (let i = 0; i <= 40; i++) { const p = at(i / 40); if (p[2] < 0) { pen = false; continue; } const q = put(p); pen ? g.lineTo(...q) : g.moveTo(...q); pen = true; }
      g.strokeStyle = l.on ? ink.hues[l.hue] : ink.dim; g.globalAlpha = l.on ? 0.95 : 0.35; g.lineWidth = l.on ? 2 : 1; g.setLineDash(l.on ? [] : [3, 4]); g.stroke(); g.setLineDash([]); g.globalAlpha = 1;
      if (l.on && !still) for (let k = 0; k < 3; k++) {
        const p = at((now / 2600 + k / 3 + n * 0.17) % 1);
        if (p[2] > 0) { g.beginPath(); g.arc(...put(p), 2.6, 0, 7); g.fillStyle = ink.text; g.fill(); }
      }
    });
    g.font = `600 ${FONT}`; g.textBaseline = "middle";
    const pins = [...labels.values()].map(([v, text, color]) => { const p = turn(v), [x, y] = put(p); return { p, x, y, text, color, tw: g.measureText(text).width }; }).filter((q) => q.p[2] >= 0.05);
    const mid = pins.reduce((a, q) => a + q.x, 0) / (pins.length || 1);
    for (const q of pins) {
      g.beginPath(); g.arc(q.x, q.y, 6, 0, 7); g.fillStyle = ink.card; g.fill();
      g.beginPath(); g.arc(q.x, q.y, 4.5, 0, 7); g.fillStyle = q.color; g.fill();
    }
    // Подписи соседних стран раздвигаем столбиком, каждую сторону отдельно.
    for (const side of [-1, 1]) {
      const col = pins.filter((q) => (pins.length > 1 && q.x < mid ? -1 : 1) === side).sort((a, b) => a.y - b.y);
      const near = col.length > 1 && col.some((q, i) => i && q.y - col[i - 1].y < 20);
      const edge = side < 0 ? Math.min(...col.map((q) => q.x)) : Math.max(...col.map((q) => q.x)), center = col.reduce((a, q) => a + q.y, 0) / (col.length || 1);
      col.forEach((q, i) => {
        const y = near ? center + (i - (col.length - 1) / 2) * 21 : q.y, x = near ? edge + side * 22 : q.x + side * 10, tx = side < 0 ? x - q.tw : x;
        if (near) { g.strokeStyle = ink.dim; g.lineWidth = 1; g.beginPath(); g.moveTo(q.x + side * 6, q.y); g.lineTo(x - side * 4, y); g.stroke(); }
        g.globalAlpha = 0.85; g.fillStyle = ink.card; g.beginPath(); g.roundRect(tx - 4, y - 10, q.tw + 8, 20, 6); g.fill(); g.globalAlpha = 1;
        g.textAlign = "left"; g.fillStyle = ink.text; g.fillText(q.text, tx, y);
      });
    }
  };
  return c;
}
