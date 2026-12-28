"use strict";
// Страница настроек: слева разделы, справа выбранный. Поиск показывает подходящее из всех разделов сразу.

const PART_ICONS = {
  main: "M4 7h9M19 7h1M4 17h1M11 17h9M13 7a3 3 0 1 0 6 0 3 3 0 0 0-6 0M5 17a3 3 0 1 0 6 0 3 3 0 0 0-6 0", look: "M12 4a8 8 0 1 0 0 16zM12 4a8 8 0 0 1 0 16",
  wid: "M4 5h16v14H4zM13 5v14M13 11h7", keys: "M3 7h18v10H3zM7 11h.01M11 11h.01M15 11h.01M8 14h8", conn: "M13 3L5 13h6l-1 8 8-10h-6z",
  rules: "M4 9.500a12 12 0 0 1 16 0M7 13a7.500 7.500 0 0 1 10 0M10 16.500a3.200 3.200 0 0 1 4 0M12 19.500h.01", gone: "M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13", move: "M12 4v11M8 11l4 4 4-4M5 19h14", about: "M12 3.500a8.500 8.500 0 1 0 0 17 8.500 8.500 0 0 0 0-17M12 11v5M12 8h.01",
};
const setup = { at: "main", query: "" };
function openSettings(part) { setup.at = part; setup.query = ""; select("settings"); }

/** Все слова запроса встречаются в тексте. */
const fits = (query, text) => query.toLowerCase().split(/\s+/).every((w) => text.toLowerCase().includes(w));

const optBox = (...rows) => el("div", { class: "box" }, ...rows);
/** Строка настройки. Щелчок по строке с выключателем переключает его. */
function opt(name, hint, ...controls) {
  const one = controls.length === 1 && controls[0].type === "checkbox";
  return el(one ? "label" : "div", { class: "opt" }, el("span", {}, el("b", { textContent: name }), hint ? el("small", { textContent: hint }) : null), ...controls);
}

function settingsPage() {
  const syncs = [];
  const only = (row, shown) => { row.shown = shown; return row; };
  const flag = (key, set = (v) => savePrefs({ [key]: v })) => {
    const input = el("input", { type: "checkbox", className: "switch" });
    input.onchange = () => set(input.checked);
    syncs.push(() => (input.checked = prefs[key]));
    return input;
  };
  const radios = (cls, key, label, items, inner = (text) => text) => el("div", { class: cls, role: "radiogroup", ariaLabel: label }, ...items.map(([value, text]) => {
    const b = el("button", { role: "radio" }, ...[inner(text, value)].flat());
    b.onclick = () => savePrefs({ [key]: value });
    syncs.push(() => (b.ariaChecked = String(prefs[key] === value)));
    return b;
  }));
  const button = (text, run) => { const b = el("button", { textContent: text }); b.onclick = () => run(b); return b; };

  const pin = button(T("Закрепить"), async () => {
    const done = await call("pin_taskbar").catch(() => false);
    if (done) await pinned(); else toasts.add({ kind: "good", hue: 0, title: T("Значок на панели задач"), text: T("Щёлкните правой кнопкой по значку MultiVPN на панели задач и выберите «Закрепить на панели задач».") });
  });
  const pinned = async () => { if (await invoke("is_pinned")) { pin.textContent = T("Закреплён"); pin.disabled = true; } };
  pinned();

  const go = button("", async () => {
    if (update.busy) return;
    const install = !!update.found;
    update.busy = install ? "install" : "check"; update.percent = null; sync();
    try { if (install) await call("install_update"); else offer(await call("check_update")); } catch { /* показано уведомлением */ }
    update.busy = ""; sync();
  });
  const version = opt(T("Версия {0}", prefs.version), " ", go);
  syncs.push(() => {
    const f = update.found, state = $("small", version);
    state.textContent = update.busy === "check" ? T("Проверяю")
      : update.busy === "install" ? (update.percent == null ? T("Скачиваю") : T("Скачиваю, {0}%", update.percent))
      : f ? `${T("Доступна версия {0}", f.version)}. ${T("Подключения прервутся на время установки и вернутся сами")}` : f === false ? T("Установлена последняя версия") : "";
    state.hidden = !state.textContent;
    go.textContent = T(f ? "Установить" : "Проверить"); go.disabled = !!update.busy; go.className = f ? "primary" : "";
  });

  const gone = optBox();
  invoke("hidden_profiles").then((list) => {
    gone.append(...list.map((p) => opt(split(p)[0], `${T(SOURCES[p.source])}, ${p.remotes[0]}`, button(T("Вернуть"), async (b) => {
      await call("restore_profile", { id: p.id }).catch(quiet);
      b.closest(".opt").remove();
      sync();
      await reload();
    }))));
    sync();
  }).catch(fail);

  const themes = el("div", { class: "opt wide" }, el("b", { textContent: T("Тема") }),
    radios("themes", "theme", T("Тема"), [["system", T("Как в системе")], ["light", T("Светлая")], ["dark", T("Тёмная")]], (text, value) => [el("i", { class: `mini ${value}` }), text]));

  const parts = [
    { id: "main", name: T("Общие"), lead: T("Язык, запуск и трей."), body: [
      optBox(opt(T("Язык"), null, radios("seg", "language", T("Язык"), [["system", T("Как в системе")], ["uk", T("Українська")], ["ru", T("Русский")], ["en", "English"]]))),
      optBox(
        opt(T("Запускать вместе с Windows"), T("MultiVPN откроется после входа в систему"), flag("autostart", async (on) => {
          await call("set_autostart", { on }).catch(quiet);
          prefs.autostart = (await invoke("get_prefs")).autostart; sync();
        })),
        only(opt(T("Запускаться свёрнутым"), T("При автозапуске останется только значок возле часов"), flag("start_hidden")), () => prefs.autostart),
        opt(T("Закрывать в трей"), T("Крестик прячет окно, выход через значок возле часов. С включёнными туннелями или виджетами так происходит всегда."), flag("close_to_tray")),
        opt(T("Значок на панели задач"), T("Точка на значке показывает состояние: зелёная на связи, жёлтая восстанавливается"), pin))] },
    { id: "look", name: T("Вид"), lead: T("Тема и панели главного экрана."), body: [
      optBox(themes, opt(T("Стекло"), T("Полупрозрачные панели поверх размытых обоев рабочего стола. Подходит к любой теме"), flag("glass"))),
      panelGroup(syncs)] },
    { id: "wid", name: T("Виджеты"), lead: T("Скорость и состояние сетей, когда окно закрыто."), body: [
      optBox(
        opt(T("Виджет на панели задач"), T("Скорость и состояние сетей. Щелчок открывает список подключений"), flag("taskbar_widget")),
        only(opt(T("Место на панели задач"), null, radios("seg", "taskbar_side", T("Место на панели задач"), [["left", T("Слева")], ["right", T("У часов")]])), () => prefs.taskbar_widget)),
      optBox(
        opt(T("Виджет на рабочем столе"), T("Список сетей с выключателями и график. Перетаскивается за заголовок"), flag("desktop_widget")),
        only(opt(T("Поверх всех окон"), T("Иначе виджет лежит под окнами, на обоях"), flag("desktop_on_top")), () => prefs.desktop_widget))] },
    { id: "keys", name: T("Горячие клавиши"), lead: T("Работают в любой программе, даже когда MultiVPN спрятан. Повторное нажатие отключает сеть."), body: [keyGroup()] },
    { cap: T("Сети") },
    { id: "conn", name: T("Подключение"), lead: T("Скорость и шифрование."), body: [optBox(
      opt(T("Быстрый режим"), T("Шифрует драйвер OpenVPN в ядре Windows. Работает со второго подключения, если сервер подходит. Изменение действует при следующем подключении"), flag("fast")),
      opt(T("Проверка скорости"), T("Измерит линию и подскажет, что замедляет VPN"), button(T("Открыть"), () => select("check"))))] },
    { id: "rules", name: T("Правила по сети"), lead: T("Срабатывают, когда компьютер подключается к этой сети Wi‑Fi или кабелем, и при запуске программы. Потом всё можно переключить вручную."), body: [ruleGroup()] },
    { id: "gone", name: T("Удалённые профили"), lead: T("Скрыты только в MultiVPN, в OpenVPN они остались."), body: [gone], shown: () => !!gone.firstChild },
    { cap: T("Данные") },
    { id: "move", name: T("Перенос настроек"), lead: T("Всё в одном файле, чтобы продолжить на другом компьютере."), body: [moveGroup()] },
    { id: "about", name: T("О программе"), lead: T("Версия, обновления и исходный код."), state: () => (update.found ? T("Доступна версия {0}", update.found.version) : ""), body: [
      optBox(version, opt(T("Обновлять автоматически"), T("Проверка каждые 6 часов. Установка сама пройдёт, когда окно спрятано и нет подключений"), flag("auto_update"))),
      optBox(
        opt(T("Исходный код"), "github.com/EvhenKorolov/multivpn", button(T("Открыть"), () => invoke("open_link", { what: "github" }))),
        opt(T("Папка с данными"), T("Настройки, история и журналы"), button(T("Открыть"), () => invoke("open_link", { what: "data" }))))] },
  ];

  const find = el("input", { class: "find", type: "search", placeholder: T("Найти настройку"), ariaLabel: T("Найти настройку"), spellcheck: false, value: setup.query });
  const search = (text) => { setup.query = find.value = text; sift(); $("main").scrollTop = 0; };
  find.oninput = () => search(find.value);
  find.onkeydown = (e) => { if (e.key === "Escape" && find.value) { e.stopPropagation(); search(""); } };
  for (const p of parts) {
    if (p.cap) { p.button = el("div", { class: "cap", textContent: p.cap }); continue; }
    const icon = el("span", { class: "pic" });
    icon.innerHTML = `<svg viewBox="0 0 24 24"><path d="${PART_ICONS[p.id]}"/></svg>`;
    p.node = el("section", {}, el("h2", { textContent: p.name }), ...p.body);
    p.button = el("button", {}, icon, el("span", {}, p.name, el("small")));
    p.button.onclick = () => { setup.at = p.id; search(""); };
  }
  const head = el("div", { class: "headline" }, el("h2"), el("p", { class: "dim" })), pane = el("div", { class: "pane" });

  /** Показывает выбранный раздел, а при поиске всё подходящее из всех разделов. */
  function sift() {
    const query = setup.query.trim(), all = parts.filter((p) => p.id), at = all.find((p) => p.id === setup.at && (!p.shown || p.shown())) ?? all[0], list = [];
    for (const p of all) {
      const there = !p.shown || p.shown(), whole = !query || fits(query, p.name);
      let any = whole;
      for (const e of p.node.querySelectorAll(".opt")) {
        const hit = (!e.shown || e.shown()) && (whole || fits(query, e.textContent));
        e.hidden = !hit; any ||= hit;
      }
      for (const e of p.node.querySelectorAll(".box")) e.hidden = [...e.querySelectorAll(".opt")].every((r) => r.hidden);
      p.button.hidden = !there;
      p.button.ariaCurrent = String(!query && p === at);
      $("small", p.button).textContent = p.state?.() ?? "";
      if (there && (query ? any : p === at)) list.push(p.node);
    }
    $("h2", head).textContent = query ? T("Результаты поиска") : at.name;
    $("p", head).textContent = !query ? at.lead : T(list.length ? "Подходящее из всех разделов." : "Ничего не нашлось.");
    pane.classList.toggle("solo", !query);
    // Лишняя перестановка сбила бы фокус с выключателя, который только что нажали.
    if (list.length !== pane.children.length || list.some((e, i) => e !== pane.children[i])) pane.replaceChildren(...list);
  }
  const sync = () => { syncs.forEach((f) => f()); sift(); };

  const nav = el("nav", { ariaLabel: T("Разделы настроек") }, find, ...parts.map((p) => p.button));
  $("#page").replaceChildren(el("div", { class: "setup" }, el("h1", { textContent: T("Настройки") }), head, nav, pane));
  sync();
  return { draw() {}, frame() {}, sync };
}
