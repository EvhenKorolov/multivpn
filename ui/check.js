"use strict";
// Проверка скорости: замер линии и подсказки, что замедляет VPN.
const check = { stage: "", samples: { down: [], up: [] }, result: null, at: 0, pings: {} };
const mbit = (v) => T("{0} Мбит/с", num(v, v < 10 ? 1 : 0));

/** Подсказки по замеру и состоянию сетей: [важность, заголовок, пояснение]. */
function advice(r) {
  const out = [], add = (level, head, text) => out.push({ level, head, text }), best = Math.max(r.down, r.up);
  const on = profiles.filter((p) => connected(p.id)).map((p) => session(p.id)), names = (list) => list.map((s) => title(s.id)).join(", ");
  if (r.through) add("info", T("Замер прошёл через VPN «{0}»", title(r.through)), T("Весь интернет сейчас идёт через эту сеть. Чтобы узнать скорость самой линии, отключите её и повторите."));
  if (r.link?.slow_band) add("warn", T("Wi‑Fi работает на 2,4 ГГц"), T("Связь с роутером {0}, на деле доступна примерно половина. Перейдите на 5 ГГц, если роутер это умеет, или подключите кабель.", mbit(r.link.speed)));
  else if (r.link?.wifi && best > r.link.speed * 0.4) add("warn", T("Скорость упирается в Wi‑Fi"), T("Связь с роутером {0}. Подойдите ближе к роутеру или подключите кабель.", mbit(r.link.speed)));
  else if (r.link && !r.link.wifi && best > r.link.speed * 0.85) add("warn", T("Скорость упирается в кабель"), T("Адаптер и роутер договорились на {0}. Проверьте кабель и порт роутера.", mbit(r.link.speed)));
  if (r.idle != null && r.loaded > r.idle + 60) add("warn", T("Под нагрузкой растёт задержка"), T("С {0} до {1} мс. Во время больших загрузок удалённый рабочий стол и звонки будут подтормаживать. Помогает настройка QoS или SQM в роутере.", Math.round(r.idle), Math.round(r.loaded)));
  const tcp = on.filter((s) => s.tcp), old = on.filter((s) => s.cipher && !/GCM|POLY1305/.test(s.cipher)), slow = on.filter((s) => check.pings[s.id] > 120);
  if (tcp.length) add("info", T("Работает через TCP: {0}", names(tcp)), T("При потере пакетов такое подключение тормозит сильнее. UDP обычно быстрее, но его должен включить администратор сервера."));
  if (old.length) add("info", T("Старый шифр: {0}", names(old)), T("Быстрый режим с ним не работает. На сервере нужно разрешить AES‑256‑GCM."));
  if (!prefs.fast && on.some((s) => /^AES-.*GCM$/.test(s.cipher))) add("info", T("Быстрый режим выключен"), T("Его можно включить в настройках, серверы подключённых сетей подходят."));
  if (slow.length) add("info", T("Далёкий сервер: {0}", names(slow)), T("Большая задержка снижает скорость одной загрузки. Если у провайдера VPN есть сервер ближе, выберите его."));
  if (!on.length) add("info", T("Сети не подключены"), T("Подключите нужные сети и повторите, чтобы увидеть подсказки по ним."));
  if (!out.length) add("good", T("Явных помех нет"), T("Скорость VPN теперь зависит от сервера и загрузки самой сети."));
  return { list: out, server: tcp.length || old.length };
}

async function runCheck() {
  if (check.stage) return;
  Object.assign(check, { stage: "ping", samples: { down: [], up: [] }, result: null });
  // Во время замера линия занята, поэтому задержку до серверов запоминаем заранее.
  check.pings = Object.fromEntries([...sessions.values()].map((s) => [s.id, s.ping]));
  page?.draw();
  try { check.result = await call("check_line"); check.at = Date.now(); } catch { /* показано уведомлением */ }
  check.stage = "";
  page?.draw();
}
listen("line", ({ payload: { stage, value } }) => {
  if (!check.stage) return;
  check.stage = stage;
  check.samples[stage]?.push(value);
  if (selected === "check") page.draw();
});

function checkPage() {
  const go = el("button", { class: "primary" }), state = el("p", { class: "dim" }), hints = el("section", { class: "card wide opts" }), nets = el("section", { class: "card wide opts" });
  go.onclick = runCheck;
  const line = (key, hue) => () => ({ kind: "line", values: check.samples[key].length > 1 ? check.samples[key] : [null, null], color: ink.hues[hue] });
  const none = () => ({ kind: "line", values: [null, null], color: ink.dim });
  const tiles = { down: tile(T("Загрузка"), line("down", 0)), up: tile(T("Отправка"), line("up", 1)), idle: tile(T("Задержка"), none), loaded: tile(T("Задержка под нагрузкой"), none) };
  $("#page").replaceChildren(
    el("section", { class: "card checkhead" }, el("div", {}, el("h1", { textContent: T("Проверка скорости") }), state), go),
    el("div", { class: "tiles gap" }, ...Object.values(tiles).map((t) => t.root)), hints, nets);
  let shown = "";
  return {
    frame() {},
    draw() {
      const { stage, samples, result: r } = check, now = (key) => samples[key].at(-1);
      go.disabled = !!stage;
      go.textContent = stage ? T("Измеряю") : T(r ? "Повторить" : "Начать");
      state.textContent = stage ? T({ ping: "Проверяю задержку", down: "Измеряю загрузку", up: "Измеряю отправку" }[stage])
        : r ? T("Измерено в {0}", clock(r && check.at)) : T("Измерит вашу линию за 15 секунд через сервер Cloudflare. Потратит до 300 МБ трафика.");
      for (const key of ["down", "up"]) { const v = r ? r[key] : now(key); tiles[key].set(v == null ? "–" : mbit(v), v == null ? "" : T(r ? "Скорость вашей линии" : "Измеряю")); }
      const ms = (v) => (v == null ? "–" : `${Math.round(v)} ${units.ms}`);
      tiles.idle.set(ms(r?.idle), r ? T("Линия свободна") : ""); tiles.loaded.set(ms(r?.loaded), r ? T("Линия занята") : "");
      hints.hidden = !r;
      const found = r && advice(r), key = JSON.stringify(found);
      if (r && shown !== key) {
        shown = key;
        const copy = el("button", { textContent: T("Скопировать текст") });
        copy.onclick = async () => {
          try { await navigator.clipboard.writeText(T("Добавьте, пожалуйста, на сервер OpenVPN вход по UDP (proto udp), а TCP оставьте запасным. И разрешите AES-256-GCM: data-ciphers AES-256-GCM:AES-256-CBC. Старые клиенты продолжат работать.")); copy.textContent = T("Скопировано"); } catch (e) { fail(e); }
        };
        hints.replaceChildren(el("h3", { textContent: T("Что замедляет VPN") }),
          ...found.list.map((h) => el("div", { class: "hint" }, el("span", { class: `mark ${h.level}`, textContent: { warn: "!", info: "i", good: "✓" }[h.level] }), el("span", {}, h.head, el("small", { textContent: h.text })))),
          ...(found.server ? [el("div", {}, el("span", {}, T("Просьба администратору"), el("small", { textContent: T("Готовый текст про UDP и новый шифр") })), copy)] : []));
      }
      const on = profiles.filter((p) => connected(p.id));
      nets.hidden = !on.length;
      nets.replaceChildren(el("h3", { textContent: T("Подключённые сети") }), ...on.map(({ id }) => {
        const s = session(id), peak = Math.max(0, ...(live[id] ?? []).flatMap((x) => [x.rx, x.tx]));
        return el("div", { hue: hue(id) }, el("span", {}, el("i", { class: "key" }), title(id), el("small", { textContent: [s.tcp ? "TCP" : "UDP", s.cipher, T(s.fast ? "Быстрый режим" : "Обычный режим")].filter(Boolean).join(", ") })),
          el("span", { class: "peak num" }, mbit(peak * 8 / 1e6), el("small", { textContent: T("максимум за последнее время") })));
      }));
    },
  };
}
