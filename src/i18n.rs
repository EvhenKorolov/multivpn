//! Переводы для трея и системных диалогов. Остальное переводит страница (ui/i18n.js).

pub struct Texts {
    pub open: &'static str,
    pub off: &'static str,
    pub quit: &'static str,
    pub idle: &'static str,
    pub up: &'static str,
    pub down: &'static str,
    pub profile_files: &'static str,
}

pub fn texts(lang: &str) -> Texts {
    match lang {
        "ru" => Texts {
            open: "Открыть MultiVPN",
            off: "Отключить все",
            quit: "Выход",
            idle: "нет подключений",
            up: "подключено",
            down: "восстанавливается",
            profile_files: "Профиль OpenVPN",
        },
        "uk" => Texts {
            open: "Відкрити MultiVPN",
            off: "Від'єднати всі",
            quit: "Вихід",
            idle: "немає підключень",
            up: "підключено",
            down: "відновлюється",
            profile_files: "Профіль OpenVPN",
        },
        _ => Texts {
            open: "Open MultiVPN",
            off: "Disconnect all",
            quit: "Quit",
            idle: "no connections",
            up: "connected",
            down: "reconnecting",
            profile_files: "OpenVPN profile",
        },
    }
}
