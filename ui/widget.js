"use strict";
// Одна страница на три окна: виджет панели задач, виджет рабочего стола и список сетей над панелью задач.
const kind = win.label;
const root = document.documentElement;
const quiet = () => {};
const toggle = (id) => invoke(active(id) ? "disconnect" : "connect", { id }).catch(quiet);
const WINDOW = 60000;

/** Суммарная скорость всех сетей по секундам. */
function total(key) {
  const sum = new Map();
  for (const list of Object.values(live)) for (const s of list) {
    const t = Math.round(s.t / 1000) * 1000;
    if (t > Date.now() - WINDOW - 5000) sum.set(t, (sum.get(t) ?? 0) + s[key]);
  }
  return [...sum].sort((a, b) => a[0] - b[0]);
}
const speed = (key) => profiles.reduce((a, p) => a + (connected(p.id) ? live[p.id]?.at(-1)?.[key] ?? 0 : 0), 0);
const summary = () => {
  const up = profiles.filter((p) => connected(p.id)).length, down = profiles.filter((p) => phase(p.id) === "reconnecting").length;
  return [up && plural(up, "up"), down && T("{0} восстанавливается", down)].filter(Boolean).join(", ") || T("Отключено");
};

function taskbar() {
  const dots = el("div", { class: "dots" }), down = el("span"), up = el("span");
  down.dataset.dir = "↓"; up.dataset.dir = "↑";
  const spark = chart((g, w, h) => {
    const now = Date.now(), pts = total("rx").map(([t, v], i, a) => [t, v + (total.tx?.[i]?.[1] ?? 0)]);
    const max = Math.max(4096, ...pts.map((p) => p[1])), x = (t) => w - ((now - t) / WINDOW) * w, y = (v) => h - 1.5 - (v / max) * (h - 4);
    g.strokeStyle = ink.empty; g.lineWidth = 1; g.beginPath(); g.moveTo(0, h - 0.5); g.lineTo(w, h - 0.5); g.stroke();
    if (pts.length < 2) return null;
    g.beginPath(); pts.forEach(([t, v]) => g.lineTo(x(t), y(v))); g.strokeStyle = ink.text; g.lineWidth = 1.5; g.lineJoin = "round"; g.stroke();
    g.lineTo(x(pts.at(-1)[0]), h); g.lineTo(x(pts[0][0]), h); g.globalAlpha = 0.18; g.fillStyle = ink.text; g.fill(); g.globalAlpha = 1;
    return null;
  }, "");
  // Когда на панели тесно, программа просит вид поуже: 1 без графика, 2 только точки.
  let level = 0, measured = -1;
  const show = (n) => { level = n; root.dataset.level = n; };
  listen("level", ({ payload }) => { if (payload !== level) { show(payload); spark.paint(); } });
  spark.onpointermove = spark.onpointerleave = null;
  const bar = el("div", { class: "strip-bar" }, dots, spark, el("div", { class: "speed" }, down, up));
  bar.onclick = () => invoke("toggle_flyout");
  document.body.append(bar);
  return () => {
    dots.replaceChildren(...profiles.slice(0, 8).map((p) => el("i", { class: statusClass(p.id) })));
    total.tx = total("tx");
    down.textContent = rate(speed("rx")); up.textContent = rate(speed("tx"));
    bar.title = `MultiVPN: ${summary()}`;
    if (measured !== profiles.length) {
      measured = profiles.length;
      const now = level, widths = [0, 1, 2].map((n) => { show(n); return bar.offsetWidth; });
      show(now);
      invoke("levels", { widths });
    }
    spark.paint();
  };
}

function panel() {
  const state = el("span"), list = el("div", { class: "list" }), sum = el("div", { class: "sum" });
  const graph = chart((g, w, h, m) => lines(g, w, h, m, {
    series: [{ name: T("Отправка"), color: ink.dim, points: total("tx") }, { name: T("Получение"), color: ink.hues[0], points: total("rx") }],
    from: Date.now() - WINDOW, to: Date.now(), fmt: rate, niceMax: niceBytes, floor: 2048, fill: true, empty: T("Включите подключение, и здесь появится скорость"),
  }), T("Скорость"));
  const head = el("header", {}, el("b", { textContent: "MultiVPN" }), state);
  if (kind === "desktop") head.dataset.tauriDragRegion = "";
  const open = el("button", { class: "quiet", textContent: T("Открыть MultiVPN") }), off = el("button", { class: "quiet", textContent: T("Отключить все") });
  open.onclick = () => invoke("open_main", { id: null });
  off.onclick = () => invoke("disconnect_all").catch(quiet);
  const box = el("div", { class: "box" }, head, list, el("div", { class: "now" }, graph), sum, el("footer", {}, open, off));
  document.body.append(box);

  let shown = "", items = [];
  return () => {
    const key = JSON.stringify(profiles.map((p) => [p.id, p.name]));
    if (key !== shown) {
      shown = key;
      items = profiles.map((p) => {
        const [name, sub] = split(p), sw = el("input", { type: "checkbox", className: "switch", ariaLabel: T("Подключить {0}", name) }), text = el("span");
        const e = el("div", { class: "item", hue: hue(p.id) }, el("div", { class: "ico", textContent: initials(name) }), el("div", { class: "txt" }, el("b", { textContent: name }), text), sw);
        sw.onclick = (k) => { k.stopPropagation(); k.preventDefault(); toggle(p.id); };
        e.onclick = () => invoke("open_main", { id: p.id });
        return { id: p.id, sub, e, text, sw };
      });
      list.replaceChildren(...(items.length ? items.map((i) => i.e) : [el("p", { class: "dim", textContent: T("Профили не найдены") })]));
    }
    for (const { id, sub, e, text, sw } of items) {
      for (const c of ["on", "bad", "busy"]) e.classList.toggle(c, statusClass(id) === c);
      text.textContent = status(id) ?? sub;
      setTimeout(() => (sw.checked = active(id) && phase(id) !== "disconnecting"));
    }
    state.textContent = summary();
    off.disabled = !profiles.some((p) => active(p.id));
    sum.replaceChildren(...[["↓", "rx"], ["↑", "tx"]].map(([a, k]) => el("span", {}, `${a} `, el("b", { class: "num", textContent: rate(speed(k)) }))));
    graph.paint();
  };
}

(async () => {
  root.classList.add(kind === "taskbar" ? "taskbar" : "panel");
  await loadPrefs();
  const theme = async () => {
    if (kind === "taskbar") root.classList.toggle("light", await invoke("taskbar_light"));
    readInk();
  };
  await theme();
  const draw = kind === "taskbar" ? taskbar() : panel();
  const main = document.body.lastElementChild;
  let size = "";
  // Окно подстраивается под содержимое.
  const fit = () => {
    if (kind === "taskbar") return;
    const w = main.offsetWidth, h = main.offsetHeight;
    if (size === `${w}x${h}`) return;
    size = `${w}x${h}`;
    invoke("fit", { width: w, height: h });
  };
  async function refresh() {
    sessions = new Map((await invoke("snapshot")).sessions.map((s) => [s.id, s]));
    draw(); fit();
  }
  async function reload() { profiles = await invoke("list_profiles"); await pullLive(); await refresh(); }
  // Спрятанный список ничего не рисует, при показе догоняет.
  let ticks = 0;
  const seen = async () => kind !== "flyout" || (await win.isVisible());
  setInterval(async () => {
    if (!(await seen())) return;
    await pullLive();
    if (ticks++ % 10 === 0) { await theme(); profiles = await invoke("list_profiles"); }
    draw(); fit();
  }, 1000);
  listen("changed", async () => { if (await seen()) refresh(); });
  listen("vpn-event", reload);
  window.addEventListener("focus", reload);
  await reload();
})();
