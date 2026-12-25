"use strict";
// Панели главного экрана: порядок, сворачивание и скрытие. Выбор хранится в настройках программы.

/** Название и ширина. Глобус не отдельная панель, а часть верхней, его можно только убрать. */
const PANELS = {
  hero: ["Доступные сети", "full"], globe: ["Глобус", ""], tiles: ["Показатели", "full"], speed: ["Скорость", "large"], latency: ["Задержка сетей", ""],
  share: ["Куда уходит трафик", ""], days: ["Трафик по дням", ""], heat: ["Активность по часам", ""], stability: ["Стабильность за сутки", "full"], events: ["События", "full"],
};

/** Сохранённый порядок. Панели, которых в нём нет (появились в новой версии), идут в конец. */
function panelList() {
  const known = (prefs.panels ?? []).filter((p) => PANELS[p.id]), ids = known.map((p) => p.id);
  return [...known, ...Object.keys(PANELS).filter((id) => !ids.includes(id)).map((id) => ({ id, collapsed: false, hidden: false }))];
}
const setPanel = (id, change) => savePrefs({ panels: panelList().map((p) => (p.id === id ? { ...p, ...change } : p)) });

let arranging = false;
function arrange(on) {
  arranging = on;
  if (on && selected !== null) select(null); else page?.sync?.();
  if (on) $("main").scrollTop = 0;
}

const ICONS = { grip: '<path d="M6 4v0M10 4v0M6 8v0M10 8v0M6 12v0M10 12v0"/>', before: '<path d="M8 13V3M4 7l4-4 4 4"/>', after: '<path d="M8 3v10M4 9l4 4 4-4"/>', fold: '<path d="M4 6l4 4 4-4"/>', hide: '<path d="M4 4l8 8M12 4l-8 8"/>' };
const icon16 = (name) => { const s = el("span", { class: `i16 ${name}` }); s.innerHTML = `<svg viewBox="0 0 16 16">${ICONS[name]}</svg>`; return s; };
const iconButton = (icon, text, run) => {
  const b = el("button", { class: "turn", title: text, ariaLabel: text }, icon16(icon));
  b.onclick = (e) => { e.stopPropagation(); run(b); };
  return b;
};

/** Собирает панели из готовых блоков { id: элемент }. */
function board(nodes) {
  const root = el("div", { class: "panels" }), tools = el("section", { class: "card arrange" }), none = el("p", { class: "dim none" });
  const panels = {};
  let moving = false;
  const state = (id) => panelList().find((p) => p.id === id);
  const fold = (id) => { setPanel(id, { collapsed: !state(id).collapsed }); };
  const saveOrder = () => {
    const list = panelList(), order = [...root.children].map((e) => e.dataset.id);
    const sorted = order.map((id) => list.find((p) => p.id === id));
    savePrefs({ panels: [...sorted, ...list.filter((p) => !order.includes(p.id))] });
  };
  /** Меняет местами с соседней видимой панелью. */
  const shift = (id, step, button) => {
    const seen = [...root.children].filter((e) => !e.hidden), to = seen[seen.indexOf(panels[id].root) + step];
    if (!to) return;
    to[step < 0 ? "before" : "after"](panels[id].root);
    saveOrder();
    button.focus();
    panels[id].root.scrollIntoView({ block: "nearest" });
  };

  for (const [id, node] of Object.entries(nodes)) {
    const name = T(PANELS[id][0]);
    const own = el("span", { class: "acts" },
      iconButton("before", T("Поставить раньше"), (b) => shift(id, -1, b)), iconButton("after", T("Поставить позже"), (b) => shift(id, 1, b)));
    const hide = iconButton("hide", T("Скрыть"), () => setPanel(id, { hidden: true })), turn = iconButton("fold", "", () => fold(id));
    const bar = el("header", { class: "pbar" }, icon16("grip"), el("b", { textContent: name }), own, turn, hide);
    bar.onclick = () => { if (!arranging) fold(id); };
    bar.onpointerdown = (e) => { if (arranging && e.button === 0 && !e.target.closest("button")) drag(id, e); };
    // Стрелка у заголовка сворачивает панель без режима настройки.
    const head = node.querySelector(":scope > header h3, .front h3");
    if (head) head.append(iconButton("fold", T("Свернуть"), () => fold(id)));
    panels[id] = { root: el("div", { class: `panel ${PANELS[id][1]}` }, bar, node), node, bar, turn, own, hide };
    panels[id].root.dataset.id = id;
  }

  function drag(id, start) {
    const me = panels[id].root, main = $("main");
    let last = null, y = start.clientY, x = start.clientX, timer;
    start.preventDefault();
    moving = true;
    me.classList.add("moving");
    const step = () => {
      const over = document.elementFromPoint(x, y)?.closest(".panel");
      if (!over || over === me) { last = null; return; }
      // Пока курсор не ушёл с этой панели, второй раз не меняем: иначе они бы мигали.
      if (over === last) return;
      last = over;
      over[me.compareDocumentPosition(over) & Node.DOCUMENT_POSITION_FOLLOWING ? "after" : "before"](me);
      page?.draw();
    };
    const move = (e) => { x = e.clientX; y = e.clientY; step(); };
    const end = () => {
      removeEventListener("pointermove", move); removeEventListener("pointerup", end); removeEventListener("pointercancel", end); removeEventListener("blur", end);
      clearInterval(timer);
      me.classList.remove("moving");
      moving = false;
      saveOrder();
    };
    addEventListener("pointermove", move); addEventListener("pointerup", end); addEventListener("pointercancel", end); addEventListener("blur", end);
    timer = setInterval(() => {
      const box = main.getBoundingClientRect(), by = y < box.top + 50 ? -14 : y > box.bottom - 50 ? 14 : 0;
      if (by) { main.scrollTop += by; step(); }
    }, 16);
  }

  function sync() {
    if (moving) return;
    const list = panelList(), shown = list.filter((p) => panels[p.id]);
    root.classList.toggle("editing", arranging);
    shown.forEach((p, i) => {
      const { root: e, node, bar, turn, own, hide } = panels[p.id], text = T(p.collapsed ? "Развернуть" : "Свернуть");
      if (root.children[i] !== e) root.insertBefore(e, root.children[i] ?? null);
      e.hidden = p.hidden;
      e.classList.toggle("folded", p.collapsed);
      node.hidden = p.collapsed;
      bar.hidden = !arranging && !p.collapsed;
      own.hidden = hide.hidden = !arranging;
      turn.title = turn.ariaLabel = text;
    });
    nodes.hero.classList.toggle("flat", list.find((p) => p.id === "globe").hidden);
    none.hidden = arranging || shown.some((p) => !p.hidden);
    none.textContent = T("Все панели скрыты. Верните их кнопкой «Настроить панели» вверху.");
    tools.hidden = !arranging;
    $("#arrange").ariaPressed = String(arranging);
    if (arranging) {
      const reset = el("button", { class: "quiet", textContent: T("Вернуть как было") }), done = el("button", { class: "primary", textContent: T("Готово") });
      reset.onclick = () => savePrefs({ panels: [] });
      done.onclick = () => arrange(false);
      tools.replaceChildren(el("p", {}, T("Перетащите панель за заголовок или двигайте стрелками")),
        el("div", { class: "chips" }, ...list.filter((p) => p.hidden).map((p) => {
          const b = el("button", { class: "link", textContent: `+ ${T(PANELS[p.id][0])}`, title: T("Показать") });
          b.onclick = () => setPanel(p.id, { hidden: false });
          return b;
        })), el("span", { class: "pair" }, reset, done));
    }
    page?.draw();
  }
  return { nodes: [tools, none, root], sync };
}
addEventListener("keydown", (e) => { if (e.key === "Escape" && arranging && !$("dialog[open]")) arrange(false); });
$("#arrange").onclick = () => arrange(!arranging);

/** Раздел настроек: что показывать на главном экране. */
function panelGroup(syncs) {
  const picks = el("div", { class: "picks" }, ...panelList().map(({ id }) => {
    const box = el("input", { type: "checkbox", className: "switch" });
    box.onchange = () => setPanel(id, { hidden: !box.checked });
    syncs.push(() => (box.checked = !panelList().find((p) => p.id === id).hidden));
    return el("label", {}, el("span", { textContent: T(PANELS[id][0]) }), box);
  }));
  const go = el("button", { textContent: T("Настроить") }), reset = el("button", { class: "quiet", textContent: T("Вернуть как было") });
  go.onclick = () => arrange(true);
  reset.onclick = () => savePrefs({ panels: [] });
  return el("section", { class: "card wide opts" }, el("h3", { textContent: T("Главный экран") }), picks,
    el("div", {}, el("span", {}, T("Порядок панелей"), el("small", { textContent: T("Перестановка и сворачивание прямо на главном экране") })), el("span", { class: "pair" }, reset, go)));
}

/* ---------- Боковая панель в узком окне ---------- */

// В узком окне остаются иконки, а полная панель открывается поверх страницы.
const narrow = matchMedia("(max-width: 760px)");
function rail(open = false) {
  document.body.classList.toggle("rail", narrow.matches ? !open : !!localStorage.rail);
  document.body.classList.toggle("over", narrow.matches && open);
}
$("#fold").onclick = () => {
  if (narrow.matches) return rail(document.body.classList.contains("rail"));
  localStorage.rail = localStorage.rail ? "" : 1;
  rail();
};
narrow.addEventListener("change", () => rail());
addEventListener("pointerdown", (e) => { if (document.body.classList.contains("over") && !e.target.closest("#side")) rail(); });
rail();
