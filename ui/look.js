"use strict";
// Стекло: панели просвечивают на размытые обои рабочего стола. Тему (тёмная, светлая) выбирает сама программа.
const lightTheme = matchMedia("(prefers-color-scheme: light)");
let paperAt = 0;
function dress() {
  document.documentElement.toggleAttribute("data-glass", !!prefs.glass);
  if (prefs.glass) paper();
  readInk();
  invoke("frame", { glass: !!prefs.glass, dark: !lightTheme.matches }).catch(quiet);
}
/** Обои меняются редко: проверяем, когда окно снова на виду, но не чаще раза в 10 секунд. */
async function paper() {
  if (paperAt && Date.now() - paperAt < 10000) return;
  paperAt = Date.now();
  const url = await invoke("wallpaper").catch(() => null), style = document.documentElement.style;
  if (url) style.setProperty("--paper", `url(${url})`); else style.removeProperty("--paper");
}
window.addEventListener("focus", () => { if (prefs.glass) paper(); });
lightTheme.addEventListener("change", () => { dress(); draw(); });
