"use strict";
// Общее для главного окна и виджетов: состояние подключений и подписи к нему.
const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const win = window.__TAURI__.window.getCurrentWindow();

let profiles = [], sessions = new Map(), prefs = {};
const live = {}; // id -> [{t, rx, tx, ping, up}]
let liveSince = 0;

const STEPS = ["RESOLVE", "TCP_CONNECT", "WAIT", "AUTH", "GET_CONFIG", "ASSIGN_IP", "ADD_ROUTES"];
const STEP_TEXT = {
  RESOLVE: "Ищу сервер", TCP_CONNECT: "Соединяюсь", WAIT: "Жду ответа сервера", AUTH: "Проверяю доступ",
  GET_CONFIG: "Получаю настройки", ASSIGN_IP: "Настраиваю адаптер", ADD_ROUTES: "Добавляю маршруты",
};
const SOURCES = { connect: "OpenVPN Connect", community: "OpenVPN Community", imported: "Добавлен вручную" };
const PING_TEXT = { gateway: "до шлюза внутри сети", server: "до VPN-сервера", near: "до ближайшего к серверу узла" };

const profile = (id) => profiles.find((p) => p.id === id);
const session = (id) => sessions.get(id);
const phase = (id) => session(id)?.phase ?? "idle";
const active = (id) => !["idle", "failed"].includes(phase(id));
const connected = (id) => phase(id) === "connected";
const hue = (id) => Math.max(0, profiles.findIndex((p) => p.id === id)) % 6;
const color = (id) => ink.hues[hue(id)];

// Connect называет профили «сервер [имя]»: показываем имя крупно, сервер мелко.
function split(p) {
  const m = p.name.match(/^(.*\S)\s*\[(.+)\]$/);
  return m ? [m[2], m[1]] : [p.name, p.remotes[0]];
}
function title(id) {
  const p = profile(id);
  if (!p) return id;
  const [name, sub] = split(p);
  return profiles.some((x) => x.id !== id && split(x)[0] === name) ? `${name} · ${sub}` : name;
}

function uptime(ms) {
  const s = Math.max(0, Math.floor(ms / 1000)), two = (n) => String(n).padStart(2, "0"), h = Math.floor(s / 3600);
  return h >= 24 ? `${Math.floor(h / 24)} ${units.day} ${h % 24} ${units.hour}` : `${h ? `${h}:` : ""}${h ? two(Math.floor(s / 60) % 60) : Math.floor(s / 60)}:${two(s % 60)}`;
}

function status(id) {
  const s = session(id);
  if (s?.prompt) return T("Нужен пароль");
  switch (phase(id)) {
    case "connected": return s.ping != null ? T("На связи, {0} мс", Math.round(s.ping)) : T("На связи");
    case "connecting": return s.offline ? T("Нет интернета") : T(STEP_TEXT[s.step] ?? "Подключаюсь");
    case "reconnecting": return s.offline ? T("Жду интернет") : T("Восстанавливаю");
    case "disconnecting": return T("Отключаюсь");
    case "failed": return T("Не удалось");
    default: return null;
  }
}
function initials(name) {
  const w = name.split(/[^\p{L}\p{N}]+/u).filter(Boolean), last = w.at(-1) ?? "?";
  const digit = last.match(/\d+$/)?.[0].slice(-1);
  return w.length > 1 ? (w[0][0] + last[0] + (digit ?? "")).toUpperCase() : last.slice(0, 2).toUpperCase();
}
const statusClass = (id) => (connected(id) ? "on" : phase(id) === "failed" ? "bad" : active(id) ? "busy" : "");
async function pullLive() {
  const fresh = await invoke("live", { since: liveSince });
  for (const [id, list] of Object.entries(fresh)) {
    if (!list.length) continue;
    live[id] = [...(live[id] ?? []), ...list].slice(-900);
    liveSince = Math.max(liveSince, list.at(-1).t);
  }
}


/** Настройки и язык. Смена языка перезагружает страницу, чтобы перевести всё разом. */
async function loadPrefs() {
  prefs = await invoke("get_prefs");
  localize(prefs.lang);
}
listen("prefs", async () => {
  const next = await invoke("get_prefs");
  if (next.lang !== LANG) return location.reload();
  prefs = next;
  window.onprefs?.();
});
