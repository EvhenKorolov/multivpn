"use strict";
let conflicts = [], history = {}, home = null;
let selected = sessionStorage.page || null; // null это обзор, "settings" настройки, "news" история выпусков, "check" проверка скорости
/** Подробное состояние для страницы профиля. */
function story(id) {
  const s = session(id), p = profile(id);
  if (phase(id) === "failed") return core(s.error);
  if (phase(id) === "reconnecting") {
    const wait = s.retry_at ? T("Попытка через {0} с.", Math.max(0, Math.ceil((s.retry_at - Date.now()) / 1000))) : STEP_TEXT[s.step] ? `${T(STEP_TEXT[s.step])}.` : T("Подключаюсь снова.");
    return s.offline ? T("Нет интернета. Подключусь сам, как только он появится.") : `${core(s.reason ?? "Связь прервалась")}. ${wait}`;
  }
  if (connected(id)) return s.error ? core(s.error) : T("Подключено к {0}", s.server);
  if (active(id)) return [status(id), core(s.error)].filter(Boolean).join(". ");
  return `${T(SOURCES[p.source])}, ${p.remotes.join(", ")}`;
}

const fail = (e) => toasts.add({ text: core(String(e)) });
const call = (cmd, args) => invoke(cmd, args).catch((e) => { fail(e); throw e; });
const quiet = () => {};
const toggle = (id) => call(active(id) ? "disconnect" : "connect", { id }).catch(quiet);

/* ---------- Боковая панель ---------- */


function buildNav() {
  const item = (id, ico, txt, ...rest) => {
    const e = el("div", { class: "item", tabIndex: 0, ...(id ? { hue: hue(id) } : {}) }, ico, txt, ...rest);
    e.onclick = () => select(id);
    e.onkeydown = (k) => { if (k.target === e && k.key === "Enter") select(id); };
    e.dataset.id = id ?? "";
    return e;
  };
  const icon = el("div", { class: "ico" });
  icon.innerHTML = '<svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="8.5"/><path d="M3.5 12h17M12 3.5c5 5.5 5 11.500 0 17M12 3.500c-5 5.500-5 11.500 0 17"/></svg>';
  const first = item(null, icon, el("div", { class: "txt" }, el("b", { textContent: T("Обзор") })));
  first.classList.add("home");
  $("#nav").replaceChildren(first, el("div", { class: "sep" }), ...profiles.map((p) => {
    const [name, sub] = split(p), sw = el("input", { type: "checkbox", className: "switch", ariaLabel: T("Подключить {0}", name) });
    sw.onclick = (e) => { e.stopPropagation(); e.preventDefault(); toggle(p.id); };
    return item(p.id, el("div", { class: "ico", textContent: initials(name) }), el("div", { class: "txt" }, el("b", { textContent: name }), el("span", { textContent: sub })), sw);
  }));
  if (!profiles.length) $("#nav").append(el("p", { class: "dim", textContent: T("Профили не найдены") }));
}
function drawNav() {
  for (const e of $("#nav").querySelectorAll(".item")) {
    const id = e.dataset.id || null;
    e.classList.toggle("sel", id === selected);
    if (!id) continue;
    for (const c of ["on", "bad", "busy"]) e.classList.toggle(c, statusClass(id) === c);
    $(".txt span", e).textContent = status(id) ?? split(profile(id))[1];
    // setTimeout: после preventDefault браузер сам откатывает галочку в конце обработки клика.
    setTimeout(() => ($(".switch", e).checked = active(id) && phase(id) !== "disconnecting"));
  }
  const up = profiles.filter((p) => connected(p.id)).length, down = profiles.filter((p) => phase(p.id) === "reconnecting").length;
  $("#count").textContent = [up && plural(up, "up"), down && T("{0} восстанавливается", down)].filter(Boolean).join(", ");
  $("#arrange").hidden = selected !== null;
  $("#arrange").title = T("Настроить панели");
  $("#prefs").classList.toggle("sel", selected === "settings");
  $("#news").classList.toggle("sel", selected === "news");
  $("#news").classList.toggle("fresh", !!prefs.version && localStorage.news !== prefs.version);
  $("#off").disabled = !profiles.some((p) => active(p.id));
}

// Одна подсказка на всю свёрнутую панель: она скользит от иконки к иконке.
$("#side").addEventListener("pointerover", (e) => {
  const target = e.target.closest(".item, .tools button"), tip = $("#railtip");
  tip.hidden = !target || !document.body.classList.contains("rail");
  if (tip.hidden) return;
  const id = target.dataset.id;
  tip.replaceChildren(target.dataset.tip ?? (id ? split(profile(id))[0] : T("Обзор")), id ? el("span", { textContent: status(id) ?? T("Отключено") }) : "");
  const box = target.getBoundingClientRect();
  tip.style.transform = `translateY(${box.top + box.height / 2 - tip.offsetHeight / 2}px)`;
});
$("#side").addEventListener("pointerleave", () => ($("#railtip").hidden = true));

/* ---------- Карточки ---------- */

function flip(front, back, cls = "") {
  const root = el("div", { class: `flip ${cls}` }), inner = el("div");
  for (const [side, f] of [["front", front], ["back", back]]) {
    const turn = el("button", { class: "turn", ariaLabel: T("Показать: {0}", (side === "front" ? back : front).title), title: (side === "front" ? back : front).title });
    turn.innerHTML = '<svg viewBox="0 0 16 16"><path d="M2.500 6.500A6 6 0 0 1 13 5M13 1.800V5H9.800M13.500 9.500A6 6 0 0 1 3 11M3 14.200V11h3.200"/></svg>';
    turn.onclick = () => root.classList.toggle("turned");
    inner.append(el("section", { class: `card face ${side}` },
      el("header", {}, el("div", {}, el("h3", { textContent: f.title }), (f.sub = el("p", { textContent: f.hint ?? "" }))), turn), f.body, f.legend));
  }
  root.append(inner);
  return root;
}
const legend = () => el("div", { class: "legend" });
const legendItem = (h, name, value) => el("span", { ...(h == null ? {} : { hue: h }) }, el("i", { class: "key" }), `${name} `, value ? el("b", { class: "num", textContent: value }) : null);

/** Через сеть идут только служебные пакеты: меньше 8 КБ за последние 8 секунд. */
const resting = (id) => (live[id] ?? []).slice(-8).reduce((a, s) => a + s.rx + s.tx, 0) < 8192;
const RESTING = "Через этот VPN сейчас ничего не передаётся";
const rateItem = (id) => el("span", { hue: hue(id) }, el("i", { class: "key" }), el("span", { class: "name", textContent: title(id), title: title(id) }),
  ...(connected(id) && resting(id) ? [el("span", { class: "rest", textContent: T("простаивает"), title: T(RESTING) })] : connected(id) ? [["↓", "rx"], ["↑", "tx"]].map(([a, k]) => el("b", { class: "num", textContent: `${a} ${rate(last(id, k))}` })) : []));

const points = (id, f) => (live[id] ?? []).map((s) => [s.t, f(s)]);
const WINDOW = 5 * 60000;
const last = (id, key) => (connected(id) ? live[id]?.at(-1)?.[key] ?? 0 : 0);

/** Столбец графика: сколько прошло через каждую сеть за перечисленные часы. */
function column(ids, hours, label, caption) {
  const parts = ids.map((id) => ({ name: title(id), color: color(id), sum: hours.reduce((a, hr) => { const v = history[id]?.hours?.[hr]; return v ? [a[0] + v[0], a[1] + v[1]] : a; }, [0, 0]) }))
    .map((p) => ({ ...p, value: p.sum[0] + p.sum[1] })).filter((p) => p.value);
  const value = parts.reduce((a, p) => a + p.value, 0);
  const rows = ids.length === 1 ? parts.flatMap((p) => [[T("Получено"), bytes(p.sum[0])], [T("Отправлено"), bytes(p.sum[1])]]) : parts.map((p) => [p.name, `↓ ${bytes(p.sum[0])}  ↑ ${bytes(p.sum[1])}`, p.color]);
  return { label, title: caption, value, parts, rows };
}
const hourOf = (d) => Math.floor(d.getTime() / 3600000);
/** Две недели, а пока история короче, то неделя. */
function dayItems(ids) {
  const first = Math.min(...ids.flatMap((id) => Object.keys(history[id]?.hours ?? {}).map(Number))), n = Date.now() / 3600000 - first > 168 ? 14 : 7;
  return Array.from({ length: n }, (_, i) => {
    const d = new Date(); d.setHours(0, 0, 0, 0); d.setDate(d.getDate() - n + 1 + i);
    const next = new Date(d); next.setDate(d.getDate() + 1);
    const hours = Array.from({ length: hourOf(next) - hourOf(d) }, (_, k) => hourOf(d) + k);
    const label = n === 7 ? d.toLocaleDateString(LANG, { weekday: "short" }) : i % 2 ? String(d.getDate()) : "";
    return column(ids, hours, label, d.toLocaleDateString(LANG, { day: "numeric", month: "long", weekday: "short" }));
  });
}
function hourItems(ids) {
  const now = Math.floor(Date.now() / 3600000);
  return Array.from({ length: 24 }, (_, i) => {
    const hr = now - 23 + i;
    return column(ids, [hr], i % 6 === 5 ? clock(hr * 3600000) : "", `${clock(hr * 3600000)}–${clock((hr + 1) * 3600000)}`);
  });
}
function week(ids) {
  const now = Date.now(), days = [], cells = [];
  for (let i = 6; i >= 0; i--) {
    const d = new Date(); d.setHours(0, 0, 0, 0); d.setDate(d.getDate() - i);
    days.push({ label: d.toLocaleDateString(LANG, { weekday: "short" }), title: d.toLocaleDateString(LANG, { day: "numeric", month: "long" }) });
    cells.push(Array.from({ length: 24 }, (_, h) => { const t = new Date(d); t.setHours(h); return t > now ? null : ids.reduce((a, id) => { const v = history[id]?.hours?.[hourOf(t)]; return v ? a + v[0] + v[1] : a; }, 0); }));
  }
  return { days, cells };
}
const NO_TRAFFIC = "Трафика пока не было";

/** Доля времени на связи за сутки. */
function availability(id) {
  const from = Math.floor(Date.now() / 600000) - 143;
  const [up, down] = Object.entries(history[id]?.slots ?? {}).filter(([k]) => +k >= from).reduce((a, [, s]) => [a[0] + s[0], a[1] + s[1]], [0, 0]);
  if (!up && !down) return null;
  const pct = (up / (up + down)) * 100;
  return `${num(down ? Math.min(99.9, pct) : pct)}%`;
}

/** Показатели за сутки по всем сетям сразу. */
function dayStats(ids) {
  const hour = Math.floor(Date.now() / 3600000), slot = Math.floor(Date.now() / 600000);
  const traffic = (from) => Array.from({ length: 24 }, (_, i) => ids.reduce((a, id) => { const v = history[id]?.hours?.[hour - from - 23 + i]; return v ? a + v[0] + v[1] : a; }, 0));
  const link = Array.from({ length: 24 }, (_, i) => {
    const sum = [0, 0];
    for (const id of ids) for (let k = 0; k < 6; k++) { const v = history[id]?.slots?.[slot - 143 + i * 6 + k]; if (v) { sum[0] += v[0]; sum[1] += v[1]; } }
    return sum;
  });
  const total = (list) => list.reduce((a, b) => a + b, 0);
  return { hours: traffic(0), today: total(traffic(0)), before: total(traffic(24)), link, up: total(link.map((l) => l[0])), down: total(link.map((l) => l[1])),
    drops: ids.flatMap((id) => history[id]?.events ?? []).filter((e) => e.kind === "drop" && e.t > Date.now() - 86400000).length };
}
function tile(name, options) {
  const big = el("div", { class: "big num" }), small = el("p"), c = chart((g, w, h) => { mini(g, w, h, options()); return null; }, name);
  c.onpointermove = c.onpointerleave = null;
  return { root: el("section", { class: "card tile" }, el("h3", { textContent: name }), big, c, small), set(a, b) { big.textContent = a; small.textContent = small.title = b; c.paint(); } };
}

function eventList(ids, n) {
  const all = ids.flatMap((id) => (history[id]?.events ?? []).map((e) => ({ ...e, id }))).sort((a, b) => b.t - a.t).slice(0, n);
  if (!all.length) return [el("li", { class: "dim" }, "", T("Событий пока нет"))];
  return all.map((e) => {
    const bad = e.kind === "drop" || e.kind === "fail", d = new Date(e.t), today = d.toDateString() === new Date().toDateString();
    return el("li", {}, el("span", { class: `mark ${bad ? "bad" : "good"}`, textContent: bad ? "!" : "✓" }),
      el("div", {}, core(e.text), e.gap ? T(", перерыв {0}", span(e.gap)) : "", ids.length > 1 ? el("small", { textContent: `  ${title(e.id)}` }) : null),
      el("time", { class: "num", textContent: `${today ? "" : `${d.toLocaleDateString(LANG, { day: "numeric", month: "short" })} `}${clock(e.t, true)}` }));
  });
}

/* ---------- Страницы ---------- */

let page = null; // { draw(), frame(now) }

/** Строка сети в шапке обзора. Живёт, пока состав сетей не изменился, обновляются только цифры. */
function netRow(id) {
  const spark = chart((g, w, h) => {
    const now = Math.floor(Date.now() / 1000), at = new Map((live[id] ?? []).slice(-70).map((s) => [Math.floor(s.t / 1000), s.rx + s.tx]));
    mini(g, w, h, { kind: "line", values: Array.from({ length: 60 }, (_, i) => at.get(now - 60 + i) ?? 0), color: color(id) });
  }, T("Скорость"));
  const cells = Object.fromEntries(["Получение", "Отправка", "Задержка", "На связи"].map((k) => [k, el("dd", { class: "num" })]));
  const nets = el("div", { class: "nets" }), ip = el("button", { class: "ip", title: T("Скопировать адрес") }), note = el("p");
  const facts = el("dl", {}, ...Object.entries(cells).map(([k, dd]) => el("div", { title: T(k) }, el("dt", { textContent: T(k) }), dd)));
  const links = linkBar(id), foot = el("div", { class: "foot" }, nets, ip, links.root);
  let shown = "", copied = 0;
  ip.onclick = async (e) => {
    e.stopPropagation();
    try { await navigator.clipboard.writeText(session(id).ip); copied = Date.now(); draw(); } catch (x) { fail(x); }
  };
  const root = el("div", { class: "route", hue: hue(id), onclick: () => select(id) },
    el("i", { class: "key" }), el("b", { textContent: title(id), title: profile(id).name }), facts, spark, note, foot);
  function draw() {
    const s = session(id), on = connected(id);
    links.draw();
    facts.hidden = spark.hidden = nets.hidden = !on; note.hidden = on;
    if (!on) { note.textContent = story(id); ip.hidden = true; return; }
    const rest = resting(id), rx = cells["Получение"], tx = cells["Отправка"];
    rx.textContent = rest ? T("простаивает") : `↓ ${rate(last(id, "rx"))}`;
    tx.textContent = rest ? "" : `↑ ${rate(last(id, "tx"))}`;
    rx.classList.toggle("rest", rest);
    rx.parentElement.title = T(rest ? RESTING : "Получение");
    cells["Задержка"].textContent = s.ping == null ? "–" : `${Math.round(s.ping)} ${units.ms}`;
    cells["На связи"].textContent = uptime(Date.now() - s.since);
    const chips = netChips(s);
    if (shown !== chips.textContent) { shown = chips.textContent; nets.replaceChildren(...chips.childNodes); }
    ip.hidden = !s.ip;
    ip.textContent = Date.now() - copied < 1500 ? T("Скопировано") : T("Ваш адрес {0}", s.ip);
    spark.paint();
  }
  return { root, draw };
}

/** Когда ничего не включено, на том же месте недавние сети. */
function recentRow(id) {
  const h = history[id], month = Object.entries(h?.hours ?? {}).filter(([k]) => +k > Date.now() / 3600000 - 720).reduce((a, [, v]) => a + v[0] + v[1], 0);
  const when = new Date(h.events.at(-1).t).toLocaleString(LANG, { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" });
  const go = el("button", { textContent: T("Подключить") }), links = linkBar(id, { add: false });
  go.onclick = (e) => { e.stopPropagation(); toggle(id); };
  const root = el("div", { class: "route recent", hue: hue(id), onclick: () => select(id) },
    el("i", { class: "key" }), el("div", {}, el("b", { textContent: title(id), title: profile(id).name }), el("p", { textContent: `${T("Последний раз {0}", when)}${month ? `, ${bytes(month)} ${T("за 30 дней")}` : ""}` }), links.root), go);
  return { root, draw: links.draw };
}

function overview() {
  const ids = () => profiles.map((p) => p.id), used = () => ids().filter((id) => live[id]?.length || history[id]);
  const h1 = el("h1"), sub = el("p"), routes = el("div"), globe = makeGlobe(), notes = el("div");
  const seen = () => ids().filter((id) => live[id]?.length);
  let length = WINDOW;
  const speed = chart((g, w, h, m) => wave(g, w, h, m, {
    series: seen().map((id) => ({ name: title(id), color: color(id), points: (live[id] ?? []).filter((s) => s.t > Date.now() - length).map((s) => [s.t, s.rx, s.tx]) })),
    marks: ids().flatMap((id) => (history[id]?.events ?? []).filter((e) => e.kind === "drop").map((e) => ({ t: e.t, text: core(e.text), name: title(id) }))),
    length, empty: T("Включите подключение, и здесь появится скорость"),
  }), T("Скорость")), speedLegend = el("div", { class: "legend rates" });
  const spans = el("div", { class: "seg", role: "radiogroup" }, ...[1, 5, 15].map((n) => {
    const b = el("button", { textContent: `${n} ${units.min}`, role: "radio", ariaChecked: String(n * 60000 === length) });
    b.onclick = () => { length = n * 60000; for (const x of spans.children) x.ariaChecked = String(x === b); speed.paint(); };
    return b;
  }));
  const gauge = el("button", { class: "turn", title: T("Проверка скорости"), ariaLabel: T("Проверка скорости") });
  gauge.innerHTML = '<svg viewBox="0 0 16 16"><path d="M2.700 12.500a6.500 6.500 0 1 1 10.600 0M8 9l3-3.500"/></svg>';
  gauge.onclick = () => select("check");
  const recent = (id) => (live[id] ?? []).filter((s) => s.t > Date.now() - WINDOW && s.ping != null).map((s) => s.ping);
  const latencies = () => ids().filter((id) => connected(id) && recent(id).length).map((id) => { const v = recent(id); return { name: title(id), color: color(id), low: Math.min(...v), high: Math.max(...v), now: v.at(-1) }; });
  const latency = chart((g, w, h, m) => ranges(g, w, h, m, { items: latencies(), fmt: (v) => `${Math.round(v)} ${units.ms}`, empty: T(ids().some(connected) ? "Измеряю" : "Задержка появится после подключения") }), T("Задержка"));
  const totals = (key) => { const now = Math.floor(Date.now() / 1000), sum = new Map(); for (const id of ids()) for (const s of live[id] ?? []) { const t = Math.floor(s.t / 1000); if (t > now - 60) sum.set(t, (sum.get(t) ?? 0) + s[key]); } return Array.from({ length: 60 }, (_, i) => sum.get(now - 60 + i) ?? 0); };
  let stats = dayStats([]);
  const tiles = {
    now: tile(T("Скорость сейчас"), () => ({ kind: "line", values: totals("rx"), color: ink.hues[0] })),
    day: tile(T("Трафик за сутки"), () => ({ kind: "bars", values: stats.hours, color: ink.hues[0] })),
    link: tile(T("Надёжность за сутки"), () => ({ kind: "bars", values: stats.link.map((l) => (l[0] + l[1] ? 1 : 0)), color: (i) => (stats.link[i][1] ? (stats.link[i][0] > stats.link[i][1] ? ink.warn : ink.bad) : ink.good) })),
    ping: tile(T("Задержка"), () => { const id = ids().find((x) => connected(x) && recent(x).length); return { kind: "line", values: id ? recent(id).slice(-60) : [null, null], color: id ? color(id) : ink.dim }; }),
  };
  const share = (days, leg) => {
    const parts = () => ids().map((id) => ({ id, name: title(id), color: color(id), value: Object.entries(history[id]?.hours ?? {}).filter(([k]) => +k > Date.now() / 3600000 - days * 24).reduce((a, [, v]) => a + v[0] + v[1], 0) }));
    return { leg, parts, c: chart((g, w, h, m) => ring(g, w, h, m, { parts: parts(), caption: days === 1 ? T("за сутки") : T("за 30 дней"), empty: T(NO_TRAFFIC) }), T("Доли трафика по сетям")) };
  };
  const day = share(1, legend()), month = share(30, legend());
  const days = chart((g, w, h, m) => bars(g, w, h, m, { items: dayItems(ids()), color: ink.text, empty: T(NO_TRAFFIC) }), T("Трафик по дням"));
  const hours = chart((g, w, h, m) => bars(g, w, h, m, { items: hourItems(ids()), color: ink.text, empty: T(NO_TRAFFIC) }), T("Трафик по часам"));
  const map = chart((g, w, h, m) => heat(g, w, h, m, { ...week(ids()), color: ink.hues[0], empty: T(NO_TRAFFIC) }), T("Активность по часам"));
  const plain = (name, hint, extra, cls, ...body) => el("section", { class: `card plain ${cls}` }, el("header", {}, el("div", {}, el("h3", { textContent: name }), el("p", { textContent: hint })), extra), ...body);
  const strips = el("div"), events = el("ul", { class: "events" });
  let stripFor = "", stripCanvases = [], rowsFor = "", rows = [];

  const panels = board({
    hero: el("section", { class: "card hero" }, el("div", { class: "say" }, h1, sub, routes), globe),
    tiles: el("div", { class: "tiles" }, ...Object.values(tiles).map((t) => t.root)),
    speed: plain(T("Скорость"), T("Получение вверх, отправка вниз"), el("div", { class: "pair" }, gauge, spans), "", speed, speedLegend),
    latency: plain(T("Задержка сетей"), T("Сейчас и разброс за 5 минут"), null, "", latency),
    share: flip({ title: T("Куда уходит трафик"), hint: T("Доли сетей за сутки"), body: day.c, legend: day.leg }, { title: T("Трафик за месяц"), hint: T("Доли сетей за 30 дней"), body: month.c, legend: month.leg }),
    days: flip({ title: T("Трафик по дням"), hint: T("По сетям"), body: days }, { title: T("Трафик по часам"), hint: T("Последние сутки"), body: hours }),
    heat: plain(T("Активность по часам"), T("Неделя, ярче значит больше трафика"), null, "", map),
    stability: el("section", { class: "card wide" }, el("header", {}, el("h3", { textContent: T("Стабильность за сутки") }), stabilityKey()), strips),
    events: el("section", { class: "card wide" }, el("header", {}, el("h3", { textContent: T("События") })), events),
  });
  $("#page").replaceChildren(notes, ...panels.nodes);
  panels.sync();

  return {
    draw() {
      const on = profiles.filter((p) => connected(p.id));
      h1.textContent = on.length ? plural(on.length, "ready") : T("Нет активных сетей");
      sub.textContent = on.length ? T("Адреса из этих диапазонов открываются через свой VPN, остальное идёт напрямую.") : T("Включите одно или несколько подключений слева. Они будут работать одновременно.");
      if (on.some((p) => session(p.id).full_tunnel)) sub.textContent = T("Обычный интернет сейчас тоже идёт через VPN.");
      const busy = ids().filter(active), recents = busy.length ? [] : ids().filter((id) => history[id]?.events.length).sort((a, b) => history[b].events.at(-1).t - history[a].events.at(-1).t).slice(0, 3);
      const key = JSON.stringify([profiles.map((p) => p.shortcuts), busy, recents.map((id) => [id, history[id].events.at(-1).t])]);
      if (rowsFor !== key) {
        rowsFor = key;
        rows = [...busy.map(netRow), ...recents.map(recentRow)];
        routes.className = `routes${busy.length > 2 ? " many" : ""}`;
        routes.replaceChildren(...rows.map((r) => r.root));
      }
      for (const r of rows) r.draw();
      globe.set(profiles.filter((p) => p.country).map((p) => ({ hue: hue(p.id), cc: p.country, on: connected(p.id) })), home);
      notes.replaceChildren(...conflicts.map((c) => el("div", { class: "notice" }, el("p", {
        textContent: c.net === "0.0.0.0/0"
          ? T("«{0}» и «{1}» оба забирают весь интернет. Включите у одного из них «Только сети VPN».", title(c.a), title(c.b))
          : T("«{0}» и «{1}» ведут в одну сеть {2}. Трафик пойдёт только через одно из них.", title(c.a), title(c.b), c.net),
      }))));
      speedLegend.replaceChildren(...seen().map(rateItem));
      stats = dayStats(ids());
      const sum = (key) => ids().reduce((a, id) => a + last(id, key), 0), lat = latencies().sort((a, b) => a.now - b.now), change = stats.before ? Math.round((stats.today / stats.before - 1) * 100) : null;
      tiles.now.set(`↓ ${rate(sum("rx"))}`, `↑ ${rate(sum("tx"))}`);
      tiles.day.set(bytes(stats.today), change == null ? T("Сравнение появится завтра") : T("{0}% к прошлым суткам", `${change > 0 ? "+" : ""}${change}`));
      tiles.link.set(stats.up + stats.down ? `${num(stats.down ? Math.min(99.9, (stats.up / (stats.up + stats.down)) * 100) : 100)}%` : "–", stats.drops || stats.down ? `${plural(stats.drops, "drops")}, ${span(stats.down * 1000)} ${T("без связи")}` : T(stats.up ? "Без обрывов" : "Подключений не было"));
      tiles.ping.set(lat.length ? `${Math.round(lat[0].now)} ${units.ms}` : "–", lat.length ? (lat.length > 1 ? T("Быстрее всех {0}", lat[0].name) : lat[0].name) : T(ids().some(connected) ? "Измеряю" : "Нет подключений"));
      for (const s of [day, month]) s.leg.replaceChildren(...s.parts().filter((p) => p.value).map((p) => legendItem(hue(p.id), p.name, bytes(p.value))));
      const list = used();
      if (stripFor !== list.join()) {
        stripFor = list.join();
        stripCanvases = [];
        strips.replaceChildren(...(list.length ? list.map((id) => {
          const c = chart((g, w, h, m) => dayStrip(g, w, h, m, history[id]?.slots), T("Стабильность {0}", title(id))), pct = el("span", { class: "num" });
          stripCanvases.push([id, c, pct]);
          return el("div", { class: "strip" }, el("b", { textContent: title(id) }), c, pct);
        }) : [el("p", { class: "dim", textContent: T("Здесь будет видно, когда и насколько пропадала связь.") })]));
      }
      for (const [id, c, pct] of stripCanvases) { pct.textContent = availability(id) ?? T("нет данных"); c.paint(); }
      events.replaceChildren(...eventList(ids(), 8));
      for (const c of [speed, latency, day.c, month.c, days, hours, map]) c.paint();
    },
    sync: panels.sync,
    frame: (now) => globe.paint(now),
  };
}

const stabilityKey = () => {
  const k = (v, text) => { const i = legendItem(null, text); $(".key", i).style.background = `var(--${v})`; return i; };
  const l = legend();
  l.style.margin = 0;
  l.append(k("good", T("На связи")), k("warn", T("Был обрыв")), k("bad", T("Долго без связи")), k("empty", T("Отключено")));
  return l;
};
function netChips(s) {
  return el("div", { class: "nets" }, ...(s.full_tunnel ? [T("весь интернет"), ...s.nets] : s.nets).map((n) => el("span", { class: "net", textContent: n })));
}

function profilePage(p) {
  const id = p.id, [name, sub] = split(p), root = $("#page");
  const main = el("button"), state = el("p", { class: "state" }), nets = el("div"), twin = el("div", { class: "notice" }, el("p"));
  const facts = Object.fromEntries(["IP в сети", "Задержка", "Получено", "Отправлено", "Режим", "DNS"].map((k) => [k, el("dd", { class: "num" })]));
  const factBox = el("dl", { class: "facts" }, ...Object.entries(facts).map(([k, dd]) => el("div", {}, el("dt", { textContent: T(k) }), dd)));
  main.onclick = () => toggle(id);

  const dots = chart((g, w, h) => {
    const s = session(id), ph = phase(id), step = Math.max(0, STEPS.indexOf(s?.step)) + 1;
    if (ph === "connected") dotRing(g, w, h, { color: color(id), progress: 1, big: uptime(Date.now() - s.since), small: T("на связи") });
    else if (ph === "reconnecting") dotRing(g, w, h, { color: ink.warn, progress: 0, busy: true, big: uptime(Date.now() - s.down_since), small: T("без связи") });
    else if (ph === "connecting") dotRing(g, w, h, { color: color(id), progress: step / 8, busy: true, big: s.prompt ? "?" : `${step}/7`, small: s.prompt ? T("нужен пароль") : T("этап") });
    else dotRing(g, w, h, { color: ink.bad, progress: 0, big: ph === "failed" ? "!" : "–", small: ph === "failed" ? T("ошибка") : T("отключено") });
  }, T("Состояние подключения"));

  const traffic = chart((g, w, h, m) => lines(g, w, h, m, {
    series: [{ name: T("Отправка"), color: ink.dim, points: points(id, (s) => s.tx) }, { name: T("Получение"), color: color(id), points: points(id, (s) => s.rx) }],
    from: Date.now() - WINDOW, to: Date.now(), fmt: rate, niceMax: niceBytes, floor: 2048, fill: true, empty: T("Скорость появится после подключения"),
  }), T("Скорость")), trafficLegend = legend();
  const days = chart((g, w, h, m) => bars(g, w, h, m, { items: dayItems([id]), color: color(id), empty: T(NO_TRAFFIC) }), T("Трафик по дням"));
  const pings = () => (live[id] ?? []).filter((s) => s.t > Date.now() - WINDOW && s.up);
  const latency = chart((g, w, h, m) => lines(g, w, h, m, {
    series: [{ name: T("Задержка"), color: color(id), points: points(id, (s) => s.ping) }],
    from: Date.now() - WINDOW, to: Date.now(), fmt: (v) => `${num(v, v < 10 ? 1 : 0)} ${units.ms}`, niceMax: nice, floor: 10, fill: true,
    empty: !connected(id) ? T("Задержка появится после подключения") : session(id).ping_via === "" && Date.now() - session(id).since > 25000 ? T("Сервер и узлы рядом с ним не отвечают на пинг") : T("Измеряю"),
  }), T("Задержка"));
  const numbers = el("table"), grid = chart((g, w, h, m) => dayGrid(g, w, h, m, history[id]?.slots), T("Стабильность за сутки")), events = el("ul", { class: "events" });
  const latencyFace = { title: T("Задержка"), body: latency }, gridFace = { title: T("Стабильность"), body: grid, hint: T("Сутки, точка это 10 минут") };

  const option = (key, text, hint) => {
    const box = el("input", { type: "checkbox", className: "switch", checked: p.options[key] });
    box.onchange = () => {
      const options = { ...p.options, [key]: box.checked };
      call("set_options", { id, options }).then(() => {
        p.options = options;
        if (key === "split" && active(id)) toasts.add({ kind: "good", hue: hue(id), title: name, text: T("Настройка заработает после переподключения") });
      }, () => (box.checked = p.options[key]));
    };
    return el("label", {}, el("span", {}, text, el("small", { textContent: hint })), box);
  };
  const line = (text, hint, button, run) => {
    const b = el("button", { textContent: button });
    b.onclick = () => run().then(reload).catch(quiet);
    return el("div", {}, el("span", {}, text, hint ? el("small", { textContent: hint }) : null), b);
  };
  const log = el("pre"), details = el("details", {}, el("summary", { textContent: T("Журнал") }), log);
  const drawLog = async () => {
    if (!details.open) return;
    const text = (await invoke("get_log", { id })).join("\n") || T("Пока пусто");
    if (log.textContent === text) return;
    const stick = log.scrollTop + log.clientHeight >= log.scrollHeight - 20;
    log.textContent = text;
    if (stick) log.scrollTop = log.scrollHeight;
  };
  details.ontoggle = drawLog;

  root.replaceChildren(twin,
    el("section", { class: "card top", hue: hue(id) }, dots, el("div", {}, el("h1", { textContent: name }), state, factBox, nets), main),
    el("div", { class: "cards" },
      flip({ title: T("Скорость"), hint: T("За 5 минут"), body: traffic, legend: trafficLegend }, { title: T("Трафик по дням"), hint: T("Две недели"), body: days }),
      flip(latencyFace, { title: T("Задержка в цифрах"), hint: T("За 5 минут"), body: el("div", {}, numbers) }),
      flip(gridFace, { title: T("Обрывы и события"), hint: T("Последние 50"), body: events }, "wide1")),
    linkGroup(id),
    el("section", { class: "card wide opts" },
      option("split", T("Только сети VPN"), T("Обычный интернет не пойдёт через этот VPN, даже если сервер попросит")),
      option("autoconnect", T("Подключать при запуске"), T("Сразу после открытия MultiVPN")),
      p.saved_password ? line(T("Пароль сохранён в Windows"), null, T("Забыть"), () => call("forget_password", { id })) : null,
      line(T("Удалить профиль"), removeHint(p), T("Удалить"), () => removeProfile(p))),
    el("section", { class: "card wide" }, details));

  return {
    details,
    draw() {
      const s = session(id), on = connected(id);
      main.textContent = !active(id) ? T("Подключить") : on ? T("Отключить") : phase(id) === "reconnecting" ? T("Остановить") : T("Отменить");
      main.disabled = phase(id) === "disconnecting";
      main.className = active(id) ? "" : "primary";
      state.textContent = story(id);
      state.classList.toggle("bad", phase(id) === "failed" || (on && !!s.error));
      state.classList.toggle("dim", !state.classList.contains("bad"));
      factBox.hidden = !on;
      nets.replaceChildren();
      if (on) {
        facts["IP в сети"].textContent = s.ip || T("нет");
        facts["Задержка"].textContent = s.ping == null ? T("нет данных") : `${Math.round(s.ping)} ${units.ms}`;
        facts["Получено"].textContent = bytes(s.rx);
        facts["Отправлено"].textContent = bytes(s.tx);
        facts["Режим"].textContent = T(s.fast ? "Быстрый" : "Обычный");
        facts["DNS"].textContent = s.dns.join(", ");
        facts["DNS"].parentElement.hidden = !s.dns.length;
        const chips = netChips(s);
        chips.style.marginTop = "16px";
        nets.append(chips);
      }
      const same = p.identity && !active(id) && profiles.find((x) => x.id !== id && x.identity === p.identity && active(x.id));
      twin.hidden = !same;
      if (same) $("p", twin).textContent = T("У этого профиля тот же сертификат, что у «{0}». Сервер может разорвать первое подключение.", title(same.id));
      trafficLegend.replaceChildren(legendItem(hue(id), T("Получение"), rate(last(id, "rx"))), legendItem(null, T("Отправка"), rate(last(id, "tx"))));
      latencyFace.sub.textContent = on ? T(PING_TEXT[s.ping_via] ?? "") : T("За 5 минут");
      const got = pings(), ok = got.map((x) => x.ping).filter((v) => v != null).sort((a, b) => a - b), ms = (v) => (ok.length ? `${num(v)} ${units.ms}` : T("нет данных"));
      const jitter = ok.length ? ok[Math.floor(ok.length * 0.95)] - ok[0] : 0, avg = ok.reduce((a, b) => a + b, 0) / (ok.length || 1);
      const lost = got.filter((x) => x.lost).length;
      numbers.replaceChildren(...[[T("Средняя"), ms(avg)], [T("Лучшая"), ms(ok[0] ?? 0)], [T("Худшая"), ms(ok.at(-1) ?? 0)], [T("Разброс"), ms(jitter)], [T("Без ответа"), ok.length ? `${Math.round((lost / (lost + ok.length)) * 100)}%` : T("нет данных")]]
        .map((r) => el("tr", {}, ...r.map((t) => el("td", { class: "num", textContent: t })))));
      const pct = availability(id);
      gridFace.sub.textContent = pct ? T("На связи {0} времени", pct) : gridFace.hint;
      events.replaceChildren(...eventList([id], 50));
      for (const c of [dots, traffic, days, latency, grid]) c.paint();
      drawLog();
    },
    frame() { if (active(id) && !connected(id)) dots.paint(); },
  };
}

/* ---------- Настройки программы ---------- */

// found: null не проверяли, false новее нет, иначе {version, notes}
const update = { found: JSON.parse(sessionStorage.update ?? "null"), busy: "", percent: null };
function offer(found) { update.found = found ?? false; sessionStorage.update = JSON.stringify(update.found); page?.sync?.(); }

function savePrefs(change) {
  prefs = { ...prefs, ...change };
  const { lang, autostart, version, ...rest } = prefs;
  call("set_prefs", { prefs: rest }).catch(quiet);
  page?.sync?.();
}

function settingsPage() {
  const syncs = [];
  const save = savePrefs;
  const sync = () => syncs.forEach((f) => f());
  const row = (text, hint, control, shown) => {
    const small = hint ? el("small", { textContent: hint }) : null;
    const e = el(control.type === "checkbox" ? "label" : "div", {}, el("span", {}, text, small), control);
    if (shown) syncs.push(() => (e.hidden = !shown()));
    return e;
  };
  const flag = (key, set = (v) => save({ [key]: v })) => {
    const box = el("input", { type: "checkbox", className: "switch" });
    box.onchange = () => set(box.checked);
    syncs.push(() => (box.checked = prefs[key]));
    return box;
  };
  const choice = (key, items) => {
    const box = el("div", { class: "seg", role: "radiogroup" }, ...items.map(([value, text]) => {
      const b = el("button", { textContent: text, role: "radio" });
      b.onclick = () => save({ [key]: value });
      syncs.push(() => (b.ariaChecked = String(prefs[key] === value)));
      return b;
    }));
    return box;
  };
  const button = (text, run) => { const b = el("button", { textContent: text }); b.onclick = () => run(b); return b; };
  const group = (name, ...rows) => el("section", { class: "card wide opts" }, el("h3", { textContent: name }), ...rows);

  const pin = button(T("Закрепить"), async () => {
    const done = await call("pin_taskbar").catch(() => false);
    if (done) await pinned(); else toasts.add({ kind: "good", hue: 0, title: T("Значок на панели задач"), text: T("Щёлкните правой кнопкой по значку MultiVPN на панели задач и выберите «Закрепить на панели задач».") });
  });
  const pinned = async () => { if (await invoke("is_pinned")) { pin.textContent = T("Закреплён"); pin.disabled = true; } };
  pinned();

  const state = el("small"), go = button("", async () => {
    if (update.busy) return;
    const install = !!update.found;
    update.busy = install ? "install" : "check"; update.percent = null; sync();
    try { if (install) await call("install_update"); else offer(await call("check_update")); } catch { /* показано уведомлением */ }
    update.busy = ""; sync();
  });
  syncs.push(() => {
    const f = update.found;
    state.textContent = update.busy === "check" ? T("Проверяю")
      : update.busy === "install" ? (update.percent == null ? T("Скачиваю") : T("Скачиваю, {0}%", update.percent))
      : f ? `${T("Доступна версия {0}", f.version)}. ${T("Подключения прервутся на время установки и вернутся сами")}` : f === false ? T("Установлена последняя версия") : "";
    go.textContent = T(f ? "Установить" : "Проверить"); go.disabled = !!update.busy; go.className = f ? "primary" : "";
  });

  const hiddenGroup = group(T("Удалённые профили"));
  invoke("hidden_profiles").then((list) => {
    hiddenGroup.hidden = !list.length;
    hiddenGroup.append(...list.map((p) => row(split(p)[0], `${T(SOURCES[p.source])}, ${p.remotes[0]}`, button(T("Вернуть"), async (b) => {
      await call("restore_profile", { id: p.id }).catch(quiet);
      b.parentElement.remove();
      hiddenGroup.hidden = !hiddenGroup.querySelector("button");
      await reload();
    }))));
  });
  hiddenGroup.hidden = true;

  $("#page").replaceChildren(el("h1", { class: "head", textContent: T("Настройки") }),
    group(T("Основные"),
      row(T("Язык"), null, choice("language", [["system", T("Как в системе")], ["uk", T("Українська")], ["ru", T("Русский")], ["en", "English"]])),
      row(T("Тема"), null, choice("theme", [["system", T("Как в системе")], ["dark", T("Тёмная")], ["light", T("Светлая")]]))),
    panelGroup(syncs),
    group(T("Запуск"),
      row(T("Запускать вместе с Windows"), T("MultiVPN откроется после входа в систему"), flag("autostart", async (on) => {
        await call("set_autostart", { on }).catch(quiet);
        prefs.autostart = (await invoke("get_prefs")).autostart; sync();
      })),
      row(T("Запускаться свёрнутым"), T("При автозапуске останется только значок возле часов"), flag("start_hidden"), () => prefs.autostart),
      row(T("Закрывать в трей"), T("Крестик прячет окно, выход через значок возле часов. С включёнными туннелями или виджетами так происходит всегда."), flag("close_to_tray")),
      row(T("Значок на панели задач"), T("Точка на значке показывает состояние: зелёная на связи, жёлтая восстанавливается"), pin)),
    group(T("Подключение"),
      row(T("Проверка скорости"), T("Измерит линию и подскажет, что замедляет VPN"), button(T("Открыть"), () => select("check"))),
      row(T("Быстрый режим"), T("Шифрует драйвер OpenVPN в ядре Windows. Работает со второго подключения, если сервер подходит. Изменение действует при следующем подключении"), flag("fast"))),
    group(T("Виджеты"),
      row(T("Виджет на панели задач"), T("Скорость и состояние сетей. Щелчок открывает список подключений"), flag("taskbar_widget")),
      row(T("Место на панели задач"), null, choice("taskbar_side", [["left", T("Слева")], ["right", T("У часов")]]), () => prefs.taskbar_widget),
      row(T("Виджет на рабочем столе"), T("Список сетей с выключателями и график. Перетаскивается за заголовок"), flag("desktop_widget")),
      row(T("Поверх всех окон"), T("Иначе виджет лежит под окнами, на обоях"), flag("desktop_on_top"), () => prefs.desktop_widget)),
    ruleGroup(), keyGroup(), moveGroup(),
    hiddenGroup,
    group(T("Обновления"),
      row(T("Обновлять автоматически"), T("Проверка каждые 6 часов. Установка сама пройдёт, когда окно спрятано и нет подключений"), flag("auto_update")),
      el("div", {}, el("span", {}, T("Версия {0}", prefs.version), state), go)),
    group(T("О программе"),
      row(T("Исходный код"), "github.com/EvhenKorolov/multivpn", button(T("Открыть"), () => invoke("open_link", { what: "github" }))),
      row(T("Папка с данными"), T("Настройки, история и журналы"), button(T("Открыть"), () => invoke("open_link", { what: "data" })))));
  sync();
  return { draw() {}, frame() {}, sync };
}

/* ---------- Добавление и удаление профилей ---------- */

const removeHint = (p) => T(p.own ? "Файл профиля и сохранённый пароль удалятся безвозвратно"
  : p.source === "imported" ? "Профиль исчезнет из MultiVPN, сам файл останется на диске"
  : "Профиль исчезнет из MultiVPN, в OpenVPN он останется. Вернуть можно в настройках");

function removeProfile(p) {
  const box = $("#remove");
  $("h2", box).textContent = T("Удалить «{0}»?", title(p.id));
  $("p", box).textContent = `${removeHint(p)}. ${T("Подключение будет закрыто, история очистится.")}`;
  box.returnValue = "";
  box.showModal();
  return new Promise((done, stop) => {
    box.onclose = () => (box.returnValue === "yes" ? call("remove_profile", { id: p.id }).then(done, stop) : stop());
  });
}

const adding = $("#add"), addForm = $("form", adding);
function openAdd(tab) {
  addForm.reset();
  addTab(tab);
  adding.showModal();
}
function addTab(tab) {
  adding.dataset.tab = tab;
  $(".wrong", adding).hidden = true;
  for (const b of adding.querySelectorAll(".seg button")) b.ariaChecked = String(b.dataset.tab === tab);
  for (const e of adding.querySelectorAll("[data-for]")) e.hidden = !e.dataset.for.split(" ").includes(tab);
}
for (const b of adding.querySelectorAll(".seg button")) b.onclick = () => addTab(b.dataset.tab);
$("#add-cancel").onclick = () => adding.close();
// Ключи не должны оставаться в полях закрытого окна.
adding.onclose = () => addForm.reset();
addForm.onsubmit = async (e) => {
  e.preventDefault();
  const f = addForm.elements, tab = adding.dataset.tab, name = f.title.value;
  try {
    if (tab === "file") { await invoke("import_profiles"); adding.close(); await reload(); return; }
    const id = tab === "text" ? await invoke("add_text", { name, text: f.text.value }) : await invoke("add_manual", { name, form: {
      server: f.server.value, port: Math.min(65535, Math.max(0, Math.trunc(+f.port.value) || 0)), tcp: f.proto.value === "tcp", login: f.login.checked,
      ca: f.ca.value, cert: f.cert.value, key: f.key.value, tls_kind: f.tls_kind.value, tls: f.tls.value,
    } });
    adding.close();
    await reload();
    select(id);
  } catch (error) {
    $(".wrong", adding).textContent = core(String(error));
    $(".wrong", adding).hidden = false;
  }
};

/* ---------- Запрос пароля ---------- */

const ask = $("#ask"), form = $("form", ask);
let asking = null; // какой запрос сейчас на экране

function drawPrompt() {
  const s = [...sessions.values()].find((x) => x.prompt);
  const key = s ? `${s.id}\n${JSON.stringify(s.prompt)}` : null;
  if (key === (asking?.key ?? null)) return;
  if (!s) { asking = null; ask.close(); return; }
  // Не подменяем окно, пока человек вводит пароль для другого подключения.
  if (asking && session(asking.id)?.prompt && asking.id !== s.id) return;
  const p = s.prompt, isKey = p.kind === "Private Key";
  asking = { key, id: s.id };
  form.reset();
  $("h2", ask).textContent = isKey ? T("Пароль закрытого ключа") : T("Вход");
  $(".sub", ask).textContent = profile(s.id)?.name ?? s.id;
  $(".wrong", ask).hidden = !p.failed;
  $(".wrong", ask).textContent = isKey ? T("Пароль ключа не подошёл. Попробуйте ещё раз.") : T("Сервер не принял логин или пароль. Попробуйте ещё раз.");
  $(".user", ask).hidden = !p.needs_username;
  form.username.value = p.username;
  $(".pass", ask).textContent = isKey ? T("Пароль ключа") : T("Пароль");
  $(".code", ask).hidden = p.challenge == null;
  $(".code span", ask).textContent = p.challenge ?? "";
  form.response.type = p.echo ? "text" : "password";
  if (!ask.open) ask.showModal();
  (p.needs_username && !p.username ? form.username : form.password).focus();
}
form.onsubmit = (e) => {
  e.preventDefault();
  call("submit", { id: asking.id, username: form.username.value, password: form.password.value, response: form.response.value, save: form.save.checked }).catch(quiet);
  form.reset();
};
const cancel = () => asking && call("disconnect", { id: asking.id }).catch(quiet);
$("#cancel").onclick = cancel;
ask.oncancel = (e) => { e.preventDefault(); cancel(); };

/* ---------- Обновление ---------- */

function build() { page = selected === "settings" ? settingsPage() : selected === "news" ? newsPage() : selected === "check" ? checkPage() : selected ? profilePage(profile(selected)) : overview(); }
function draw() { drawNav(); page?.draw(); drawPrompt(); }
function select(id) { selected = id; rail(); sessionStorage.page = id ?? ""; $("#tip").hidden = true; build(); draw(); $("main").scrollTop = 0; }

let pending = false, again = false;
async function refresh() {
  if (pending) { again = true; return; }
  pending = true;
  try {
    const snap = await invoke("snapshot");
    sessions = new Map(snap.sessions.map((s) => [s.id, s]));
    conflicts = snap.conflicts;
    draw();
  } finally {
    pending = false;
    if (again) { again = false; refresh(); }
  }
}

let signature = "";
async function reload() {
  profiles = await call("list_profiles");
  const next = JSON.stringify(profiles);
  if (next === signature) return;
  signature = next;
  if (selected && !["settings", "news", "check"].includes(selected) && !profile(selected)) selected = null;
  const open = page?.details?.open;
  buildNav();
  build();
  if (open && page.details) page.details.open = true;
  draw();
}

async function loadHistory() { history = await invoke("history"); }
async function checkEngine() {
  const error = await invoke("engine_error");
  $("#engine").hidden = !error;
  $("#engine p").textContent = core(error) ?? "";
}

// Спрятанное в трей окно не рисуем: замеры копит ядро, при показе всё догонится.
let visible = true;
listen("visible", ({ payload }) => { visible = payload; if (visible) refresh(); });
listen("changed", () => { if (visible) refresh(); });
listen("vpn-event", async ({ payload: [id, e] }) => {
  const text = { up: T("Подключено"), drop: T("{0}. Восстанавливаю", core(e.text)), restored: T("Связь восстановлена за {0}", span(e.gap)) }[e.kind] ?? core(e.text);
  toasts.add({ kind: e.kind === "up" || e.kind === "restored" ? "good" : "bad", hue: hue(id), title: title(id), text, action: () => select(id) });
  await loadHistory();
  // После подключения мог сохраниться пароль и стать известен адрес сервера.
  await reload();
  draw();
});

$("#import").onclick = () => openAdd("file");
$("#prefs").onclick = () => select("settings");
$("#off").onclick = () => call("disconnect_all").catch(quiet);
$("#download").onclick = () => invoke("open_link", { what: "openvpn" });
$("#recheck").onclick = checkEngine;
$("#min").onclick = () => win.minimize();
$("#max").onclick = () => win.toggleMaximize();
$("#close").onclick = () => win.close();
window.addEventListener("focus", () => { reload().catch(quiet); checkEngine(); });
window.addEventListener("resize", () => page?.draw());
matchMedia("(prefers-color-scheme: light)").addEventListener("change", () => { readInk(); draw(); });

let ticks = 0;
setInterval(async () => {
  if (document.hidden || !visible) return;
  await pullLive();
  if (ticks++ % 10 === 0) await loadHistory();
  page?.draw();
}, 1000);
let lastFrame = 0;
requestAnimationFrame(function loop(now) {
  requestAnimationFrame(loop);
  if (document.hidden || !visible || now - lastFrame < 32) return;
  lastFrame = now;
  page?.frame(now);
});

window.onprefs = () => page?.sync?.();
listen("open-profile", ({ payload }) => select(payload));
listen("update", ({ payload }) => {
  offer(payload);
  toasts.add({ kind: "good", hue: 0, title: T("Доступна версия {0}", payload.version), text: T("Нажмите, чтобы открыть настройки"), action: () => select("settings") });
});
listen("update-progress", ({ payload }) => { update.percent = payload; page?.sync?.(); });

(async () => {
  await loadPrefs();
  readInk();
  checkEngine();
  home = await invoke("home_country");
  await Promise.all([loadHistory(), pullLive()]);
  await reload();
  await refresh();
})();
