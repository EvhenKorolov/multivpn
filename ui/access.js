"use strict";
// Быстрый доступ, правила по сети, горячие клавиши и перенос настроек.

/** Значок и пример адреса. */
const KINDS = {
  rdp: ['<rect x="2" y="3" width="12" height="8" rx="1.5"/><path d="M6 14h4"/>', "192.168.1.10"],
  web: ['<circle cx="8" cy="8" r="6"/><path d="M2 8h12M8 2c3.500 4 3.500 8 0 12M8 2c-3.500 4-3.500 8 0 12"/>', "https://wiki.local"],
  folder: ['<path d="M2 12.500v-9h4l1.500 2H14v7z"/>', "\\\\server\\share"],
  ssh: ['<path d="M3 4l4 4-4 4M8.500 12H13"/>', "user@192.168.1.10"],
};
const kindIcon = (kind) => { const s = el("span", { class: "kind" }); s.innerHTML = `<svg viewBox="0 0 16 16">${KINDS[kind][0]}</svg>`; return s; };

/* ---------- Быстрый доступ ---------- */

const reach = {}; // id -> {t, busy, list}
/** Отвечают ли серверы сети: спрашиваем раз в 15 секунд, пока на них смотрят. */
function reachable(id) {
  const r = (reach[id] ??= { t: 0, busy: false, list: null });
  if (!connected(id)) { r.list = null; r.t = 0; return null; }
  if (!r.busy && Date.now() - r.t > 15000 && profile(id)?.shortcuts.length) {
    r.busy = true;
    invoke("probe", { id }).then((list) => (r.list = list), quiet).finally(() => { r.busy = false; r.t = Date.now(); page?.draw(); });
  }
  return r.list;
}

const opening = new Set();
/** Подключает сеть, если нужно, дожидается сервера и открывает ярлык. */
async function openShortcut(id, index) {
  const key = `${id}\n${index}`, wait = (ms) => new Promise((r) => setTimeout(r, ms));
  if (opening.has(key)) return;
  opening.add(key); page?.draw();
  try {
    if (!connected(id)) {
      if (!active(id)) await invoke("connect", { id });
      // Состояние приходит с задержкой, поэтому сдаёмся, только если сеть уже начинала подключаться или прошло 5 секунд.
      // Пока ждём ввода пароля, время не ограничиваем: окно запроса можно закрыть.
      for (let started = false, n = 0; !connected(id); ) {
        started ||= active(id) && phase(id) !== "disconnecting";
        if (started ? !active(id) || phase(id) === "disconnecting" : n > 10) return;
        if (!session(id)?.prompt && n++ > 120) return;
        await wait(500);
      }
    }
    for (let i = 0; i < 4 && !(await invoke("probe", { id }))[index]; i++) await wait(700);
    await invoke("open_shortcut", { id, index });
  } catch (e) { fail(e); } finally { opening.delete(key); page?.draw(); }
}

/** Кнопки ярлыков одной сети. */
function linkBar(id, { add = true } = {}) {
  const list = profile(id)?.shortcuts ?? [], root = el("div", { class: "links" });
  const buttons = list.map((s, i) => {
    const b = el("button", { class: "link" }, kindIcon(s.kind), el("span", { textContent: s.name }), el("i"));
    b.onclick = (e) => { e.stopPropagation(); openShortcut(id, i); };
    return b;
  });
  root.append(...buttons);
  if (add) {
    const b = el("button", { class: "link more", textContent: list.length ? "+" : T("+ Быстрый доступ"), title: T("Добавить сервер, сайт или папку") });
    b.onclick = (e) => { e.stopPropagation(); addLink(id); };
    root.append(b);
  }
  return { root, draw() {
    const known = reachable(id);
    buttons.forEach((b, i) => {
      const state = opening.has(`${id}\n${i}`) ? "busy" : known ? (known[i] ? "on" : "bad") : "";
      b.dataset.state = state;
      b.title = `${list[i].target}\n${T({ busy: "Открываю", on: "Отвечает", bad: "Не отвечает", "": connected(id) ? "Проверяю" : "Подключит сеть и откроет" }[state])}`;
    });
  } };
}

const linkBox = $("#link"), linkForm = $("form", linkBox);
let linkFor = null;
function linkKind() { linkForm.elements.target.placeholder = KINDS[linkForm.elements.kind.value][1]; }
function addLink(id) {
  linkFor = id;
  linkForm.reset(); linkKind();
  $(".wrong", linkBox).hidden = true;
  $(".sub", linkBox).textContent = T("Откроется через «{0}»", title(id));
  linkBox.showModal();
  linkForm.elements.target.focus();
}
linkForm.elements.kind.onchange = linkKind;
$("#link-cancel").onclick = () => linkBox.close();
async function saveLinks(id, list) { await invoke("save_shortcuts", { id, list }); delete reach[id]; await reload(); build(); draw(); }
linkForm.onsubmit = async (e) => {
  e.preventDefault();
  const f = linkForm.elements;
  try {
    await saveLinks(linkFor, [...profile(linkFor).shortcuts, { name: f.name.value, kind: f.kind.value, target: f.target.value }]);
    linkBox.close();
  } catch (error) { $(".wrong", linkBox).textContent = core(String(error)); $(".wrong", linkBox).hidden = false; }
};

/** Список ярлыков на странице сети. */
function linkGroup(id) {
  const list = profile(id).shortcuts, plus = el("button", { textContent: T("Добавить") });
  plus.onclick = () => addLink(id);
  return el("section", { class: "card wide opts" },
    el("div", {}, el("span", {}, T("Быстрый доступ"), el("small", { textContent: T("Серверы, сайты и папки этой сети. Щелчок подключит её и откроет нужное") })), plus),
    ...list.map((s, i) => {
      const open = el("button", { textContent: T("Открыть") }), del = el("button", { class: "quiet", textContent: T("Удалить") });
      open.onclick = () => openShortcut(id, i);
      del.onclick = () => saveLinks(id, list.filter((_, n) => n !== i)).catch(fail);
      return el("div", {}, el("span", { class: "named" }, kindIcon(s.kind), el("span", {}, s.name, el("small", { textContent: s.target }))), el("span", { class: "pair" }, del, open));
    }));
}

/* ---------- Правила по сети ---------- */

function ruleGroup() {
  const root = el("section", { class: "card wide opts" });
  async function show() {
    const { rules, now } = await invoke("rules");
    const names = [...new Set([...now, ...Object.keys(rules)])];
    root.replaceChildren(el("h3", { textContent: T("Правила по сети") }),
      el("p", { class: "dim", textContent: T(names.length ? "Срабатывают, когда компьютер подключается к этой сети Wi‑Fi или кабелем, и при запуске программы. Потом всё можно переключить вручную." : "Подключитесь к Wi‑Fi или кабелем, и здесь появится эта сеть.") }),
      ...names.map((net) => {
        const rule = rules[net] ?? {};
        const forget = rules[net] && !now.includes(net) ? el("button", { class: "quiet", textContent: T("Удалить") }) : null;
        if (forget) forget.onclick = () => call("set_rule", { network: net, rule: {} }).then(show, quiet);
        return el("div", { class: "rule" }, el("header", {}, el("b", { textContent: net }), now.includes(net) ? el("small", { textContent: T("вы сейчас здесь") }) : null, forget),
          ...profiles.map((p) => {
            const seg = el("div", { class: "seg", role: "radiogroup", ariaLabel: title(p.id) }, ...[[undefined, "Не менять"], [true, "Подключать"], [false, "Отключать"]].map(([v, text]) => {
              const b = el("button", { textContent: T(text), role: "radio", ariaChecked: String(rule[p.id] === v) });
              b.onclick = () => {
                const next = { ...rule };
                if (v === undefined) delete next[p.id]; else next[p.id] = v;
                call("set_rule", { network: net, rule: next }).then(show, quiet);
              };
              return b;
            }));
            return el("div", { class: "line", hue: hue(p.id) }, el("i", { class: "key" }), el("span", { textContent: title(p.id) }), seg);
          }));
      }));
  }
  show().catch(fail);
  return root;
}

listen("rule", ({ payload: { network, on, off } }) => {
  const part = (text, ids) => (ids.length ? T(text, ids.map(title).join(", ")) : null);
  toasts.add({ kind: "good", hue: 0, title: T("Сеть «{0}»", network), text: [part("подключаю {0}", on), part("отключаю {0}", off)].filter(Boolean).join("; ") });
});

/* ---------- Горячие клавиши ---------- */

const KEY_NAMES = { Super: "Win", ArrowUp: "↑", ArrowDown: "↓", ArrowLeft: "←", ArrowRight: "→" };
const keyText = (k) => k.split("+").map((x) => KEY_NAMES[x] ?? x.replace(/^(Key|Digit)(?=.$)/, "")).join(" + ");

function keyGroup() {
  const root = el("section", { class: "card wide opts" });
  async function show() {
    const keys = await invoke("hotkeys");
    const row = (id, name) => {
      const set = el("button", { textContent: keys[id] ? keyText(keys[id]) : T("Назначить") });
      const clear = keys[id] ? el("button", { class: "quiet", textContent: T("Убрать") }) : null;
      const send = (value) => call("set_hotkey", { id, keys: value }).then(show, show);
      if (clear) clear.onclick = () => send(null);
      set.onclick = () => { set.textContent = T("Нажмите сочетание"); set.classList.add("wait"); };
      set.onblur = () => { if (set.classList.contains("wait")) show(); };
      set.onkeydown = (e) => {
        if (!set.classList.contains("wait")) return;
        e.preventDefault(); e.stopPropagation();
        if (e.key === "Escape") return set.blur();
        if (/^(Control|Alt|Shift|Meta|OS)/.test(e.code) || !e.code) return;
        set.classList.remove("wait");
        send([e.ctrlKey && "Ctrl", e.altKey && "Alt", e.shiftKey && "Shift", e.metaKey && "Super", e.code].filter(Boolean).join("+"));
      };
      return el("div", {}, el("span", { textContent: name }), el("span", { class: "pair" }, clear, set));
    };
    root.replaceChildren(el("h3", { textContent: T("Горячие клавиши") }),
      el("p", { class: "dim", textContent: T("Работают в любой программе, даже когда MultiVPN спрятан. Повторное нажатие отключает сеть.") }),
      row("window", T("Показать MultiVPN")), ...profiles.map((p) => row(p.id, title(p.id))));
  }
  show().catch(fail);
  return root;
}

/* ---------- Перенос ---------- */

function moveGroup() {
  const keys = el("input", { type: "checkbox", className: "switch" });
  const note = el("small", { class: "warn", textContent: T("В файле будут закрытые ключи. Передавайте его только себе и удалите после переноса."), hidden: true });
  keys.onchange = () => (note.hidden = !keys.checked);
  const out = el("button", { textContent: T("Сохранить в файл") }), back = el("button", { textContent: T("Восстановить из файла") });
  const good = (head, text) => toasts.add({ kind: "good", hue: 0, title: head, text });
  out.onclick = async () => {
    const r = await call("export_settings", { withProfiles: keys.checked }).catch(quiet);
    if (!r) return;
    good(T("Настройки сохранены"), r.path);
    if (r.skipped.length) toasts.add({ title: T("Не все профили попали в файл"), text: r.skipped.join("; ") });
  };
  back.onclick = async () => {
    const r = await call("import_settings").catch(quiet);
    if (!r) return;
    await reload(); build(); draw();
    good(T("Настройки восстановлены"), T("Профилей найдено: {0}, добавлено: {1}", r.matched, r.added));
    if (r.missing.length) toasts.add({ title: T("Этих профилей здесь нет"), text: r.missing.join(", ") });
  };
  return el("section", { class: "card wide opts" }, el("h3", { textContent: T("Перенос на другой компьютер") }),
    el("label", {}, el("span", {}, T("Вместе с профилями"), el("small", { textContent: T("Иначе в файле только настройки, ярлыки, правила и клавиши. Паролей в нём нет в любом случае") }), note), keys),
    el("div", {}, el("span", { textContent: T("Файл настроек") }), el("span", { class: "pair" }, back, out)));
}
