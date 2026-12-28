"use strict";
// Что изменилось в каждом выпуске, новые сверху. Перед выпуском добавить запись: за этим следит тест в settings.rs.
const CHANGELOG = [
  { version: "0.6.1", date: "2026-12-28", ru: [
    "Исправлено: кнопки «Сохранить в файл» и «Восстановить из файла» и добавление профилей файлом могли не открывать окно выбора файла.",
    "Окно выбора файла всегда появляется поверх MultiVPN.",
  ], uk: [
    "Виправлено: кнопки «Зберегти у файл» і «Відновити з файлу» та додавання профілів файлом могли не відкривати вікно вибору файлу.",
    "Вікно вибору файлу завжди з'являється поверх MultiVPN.",
  ], en: [
    "Fixed: Save to file, Restore from file and adding profiles from files could fail to open the file window.",
    "The file window always appears on top of MultiVPN.",
  ] },
  { version: "0.6.0", date: "2026-12-28", ru: [
    "Новые настройки: разделы слева, поиск по всем настройкам, тема выбирается по картинке.",
    "Стекло: полупрозрачные панели поверх размытых обоев. Включается в настройках, раздел «Вид», и работает со светлой и тёмной темой.",
    "Списки, поля и полосы прокрутки выглядят одинаково во всём окне.",
  ], uk: [
    "Нові налаштування: розділи ліворуч, пошук за всіма налаштуваннями, тема обирається за картинкою.",
    "Скло: напівпрозорі панелі поверх розмитих шпалер. Вмикається в налаштуваннях, розділ «Вигляд», і працює зі світлою та темною темою.",
    "Списки, поля та смуги прокручування виглядають однаково в усьому вікні.",
  ], en: [
    "New Settings: sections on the left, search across all settings, themes picked by preview.",
    "Glass: translucent panels over your blurred wallpaper. Turn it on in Settings, Appearance. Works with the light and dark themes.",
    "Lists, fields and scrollbars look the same throughout the window.",
  ] },
  { version: "0.5.2", date: "2026-12-25", ru: [
    "Быстрый режим теперь включается и для профилей со старым шифром, если сервер поддерживает AES-GCM.",
    "Если быстрый режим выключен в настройках, шифрование в драйвере больше не используется.",
    "Предупреждение о пересечении сетей учитывает все маршруты, даже если сервер прислал длинный список.",
  ], uk: [
    "Швидкий режим тепер вмикається й для профілів зі старим шифром, якщо сервер підтримує AES-GCM.",
    "Якщо швидкий режим вимкнено в налаштуваннях, шифрування в драйвері більше не використовується.",
    "Попередження про перетин мереж враховує всі маршрути, навіть якщо сервер надіслав довгий список.",
  ], en: [
    "Fast mode now also turns on for profiles with an old cipher if the server supports AES-GCM.",
    "With fast mode off in Settings, encryption in the driver is no longer used.",
    "The overlapping networks warning covers all routes, even when the server sends a long list.",
  ] },
  { version: "0.5.1", date: "2026-12-25", ru: [
    "Если через сеть ничего не передаётся, вместо служебных байтов написано «простаивает».",
  ], uk: [
    "Якщо через мережу нічого не передається, замість службових байтів написано «простоює».",
  ], en: [
    "A network with nothing going through it now says “idle” instead of showing service bytes.",
  ] },
  { version: "0.5.0", date: "2026-12-25", ru: [
    "Проверка скорости: измеряет вашу линию и подсказывает, что замедляет VPN. Открывается с панели «Скорость» и из настроек.",
  ], uk: [
    "Перевірка швидкості: вимірює вашу лінію й підказує, що сповільнює VPN. Відкривається з панелі «Швидкість» і з налаштувань.",
  ], en: [
    "Speed check: measures your line and points out what slows the VPN down. Open it from the Speed panel or Settings.",
  ] },
  { version: "0.4.0", date: "2026-12-25", ru: [
    "Главный экран подстраивается под маленькое окно, а боковая панель открывается поверх страницы.",
    "Панели главного экрана можно менять местами, сворачивать и скрывать. Что показывать, выбирается и в настройках.",
    "Строки сетей стали компактнее, цифры и графики стоят в общих столбцах.",
    "Раздел «Что нового» с историей выпусков.",
  ], uk: [
    "Головний екран підлаштовується під маленьке вікно, а бічна панель відкривається поверх сторінки.",
    "Панелі головного екрана можна міняти місцями, згортати й приховувати. Що показувати, вибирається й у налаштуваннях.",
    "Рядки мереж стали компактнішими, цифри й графіки стоять у спільних стовпцях.",
    "Розділ «Що нового» з історією випусків.",
  ], en: [
    "The main screen adapts to a small window, and the sidebar opens over the page.",
    "Main screen panels can be moved, collapsed and hidden. What to show can also be chosen in Settings.",
    "Network rows are more compact, with numbers and charts in shared columns.",
    "A “What's new” section with the release history.",
  ] },
  { version: "0.3.0", date: "2026-12-25", ru: [
    "Быстрый доступ: ярлыки к удалённым рабочим столам, сайтам, папкам и SSH. Щелчок подключает сеть и открывает нужное.",
    "Правила по сети: подключать или отключать VPN при входе в указанную сеть Wi‑Fi или кабельную.",
    "Горячие клавиши для каждой сети.",
    "Настройки можно сохранить в файл и восстановить на другом компьютере. Паролей в файле нет.",
    "На главном экране видны скорость, задержка, время на связи и адреса каждой сети.",
  ], uk: [
    "Швидкий доступ: ярлики до віддалених робочих столів, сайтів, папок і SSH. Клацання під'єднує мережу й відкриває потрібне.",
    "Правила за мережею: підключати або відключати VPN під час входу до вказаної мережі Wi‑Fi чи кабельної.",
    "Гарячі клавіші для кожної мережі.",
    "Налаштування можна зберегти у файл і відновити на іншому комп'ютері. Паролів у файлі немає.",
    "На головному екрані видно швидкість, затримку, час на зв'язку й адреси кожної мережі.",
  ], en: [
    "Quick access: shortcuts to remote desktops, sites, folders and SSH. A click connects the network and opens the item.",
    "Network rules: connect or disconnect a VPN when the computer joins a given Wi‑Fi or wired network.",
    "Hotkeys for every network.",
    "Settings can be saved to a file and restored on another computer. The file has no passwords.",
    "The main screen shows speed, latency, uptime and addresses of every network.",
  ] },
  { version: "0.2.1", date: "2026-12-25", ru: [
    "Быстрый режим: подключение за 1–2 секунды, если сервер подходит.",
    "Виджет на панели задач больше не прыгает, а сжимается, когда места мало.",
    "Размеры на главном экране не меняются вместе со скоростью.",
  ], uk: [
    "Швидкий режим: під'єднання за 1–2 секунди, якщо сервер підходить.",
    "Віджет на панелі завдань більше не стрибає, а стискається, коли місця мало.",
    "Розміри на головному екрані не змінюються разом зі швидкістю.",
  ], en: [
    "Fast mode: connects in 1–2 seconds when the server supports it.",
    "The taskbar widget no longer jumps. It shrinks when space is tight.",
    "The main screen layout no longer shifts as the speed changes.",
  ] },
  { version: "0.2.0", date: "2026-12-25", ru: [
    "Первый открытый выпуск: несколько туннелей OpenVPN одновременно и автоматическое восстановление связи.",
    "Профили можно добавить из файла, текстом или вручную и удалить.",
    "Живые графики, виджеты для панели задач и рабочего стола.",
    "Украинский, русский и английский языки, автоматические обновления.",
  ], uk: [
    "Перший відкритий випуск: кілька тунелів OpenVPN одночасно й автоматичне відновлення зв'язку.",
    "Профілі можна додати з файлу, текстом або вручну й видалити.",
    "Живі графіки, віджети для панелі завдань і робочого стола.",
    "Українська, російська та англійська мови, автоматичні оновлення.",
  ], en: [
    "First public release: several OpenVPN tunnels at once with automatic reconnection.",
    "Profiles can be added from a file, as text or by hand, and removed.",
    "Live charts, taskbar and desktop widgets.",
    "Ukrainian, Russian and English, automatic updates.",
  ] },
];

function newsPage() {
  localStorage.news = prefs.version;
  const all = el("button", { textContent: T("Выпуски на GitHub") });
  all.onclick = () => invoke("open_link", { what: "releases" });
  $("#page").replaceChildren(el("header", { class: "newshead" }, el("h1", { textContent: T("Что нового") }), all),
    ...CHANGELOG.map((r) => el("section", { class: "card wide news" },
      el("header", {}, el("h2", { textContent: r.version }), r.version === prefs.version ? el("span", { class: "tag", textContent: T("Установлена у вас") }) : null,
        el("time", { textContent: new Date(`${r.date}T12:00`).toLocaleDateString(LANG, { day: "numeric", month: "long", year: "numeric" }) })),
      el("ul", {}, ...r[LANG].map((textContent) => el("li", { textContent }))))));
  return { draw() {}, frame() {} };
}
$("#news").onclick = () => select("news");
