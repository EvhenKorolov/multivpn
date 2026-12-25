"use strict";
// Уведомления складываются стопкой, под курсором раскрываются в список, смахиваются в сторону.

const toasts = (() => {
  const root = $("#toasts"), H = 68, GAP = 8, LIFE = 9000;
  let items = [], open = false;

  function layout() {
    items.forEach((t, i) => {
      const depth = items.length - 1 - i; // 0 это самое новое, оно снизу и спереди
      t.style.zIndex = i;
      t.style.transform = open ? `translateY(${-depth * (H + GAP)}px)` : `translateY(${-Math.min(depth, 3) * 11}px) scale(${1 - Math.min(depth, 3) * 0.05})`;
      t.style.opacity = open || depth < 3 ? 1 : 0;
    });
    root.classList.toggle("open", open && items.length > 0);
    root.style.setProperty("--full", `${items.length * (H + GAP) + 20}px`);
  }

  function remove(t, dx = 0) {
    if (!items.includes(t)) return;
    items = items.filter((x) => x !== t);
    t.style.transform += ` translateX(${dx || 60}px)`;
    t.style.opacity = 0;
    setTimeout(() => t.remove(), 300);
    if (!items.length) open = false;
    layout();
  }

  /** kind: good | bad. hue не задан у общих ошибок. */
  function add({ kind = "bad", hue, title, text, action }) {
    const close = el("button", { class: "quiet", textContent: "✕", ariaLabel: T("Убрать уведомление") });
    const t = el("div", { class: "toast", ...(hue == null ? {} : { hue }) },
      el("div", { class: `mark ${kind}`, textContent: kind === "good" ? "✓" : "!" }),
      el("div", {}, title ? el("b", { textContent: title }) : null, el("span", { class: "sub", textContent: text })), close);
    close.onclick = (e) => { e.stopPropagation(); remove(t); };
    let start = null, moved = 0;
    t.onpointerdown = (e) => { if (e.target !== close) { start = e.clientX; moved = 0; t.setPointerCapture(e.pointerId); t.classList.add("drag"); } };
    t.onpointermove = (e) => { if (start != null) { moved = e.clientX - start; t.style.translate = `${moved}px`; t.style.opacity = 1 - Math.min(0.8, Math.abs(moved) / 250); } };
    t.onpointerup = t.onpointercancel = () => {
      if (start == null) return;
      start = null; t.classList.remove("drag");
      if (Math.abs(moved) > 90) return remove(t, Math.sign(moved) * 300);
      t.style.translate = ""; layout();
      if (Math.abs(moved) < 4) { action?.(); remove(t); }
    };
    t.style.transform = "translateY(90px)"; t.style.opacity = 0;
    root.append(t);
    items.push(t);
    if (items.length > 6) remove(items[0]);
    t.offsetWidth; // фиксируем начальное положение, чтобы сработал переход
    layout();
    let left = LIFE;
    const timer = setInterval(() => { if (!open && !document.hidden && (left -= 500) <= 0) { clearInterval(timer); remove(t); } }, 500);
  }

  root.onpointerenter = () => { open = true; layout(); };
  root.onpointerleave = () => { open = false; layout(); };
  return { add };
})();
