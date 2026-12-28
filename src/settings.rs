//! Настройки приложения. Паролей здесь нет, они лежат в диспетчере учётных данных Windows.
use crate::shortcuts::Shortcut;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, io, path::PathBuf};

#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ProfileOptions {
    /// Не пускать весь интернет через этот VPN, даже если сервер просит.
    pub split: bool,
    /// Подключать при запуске приложения.
    pub autoconnect: bool,
}

/// Настройки программы с одноимённой страницы.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    /// system, ru, uk, en
    pub language: String,
    /// system, dark, light
    pub theme: String,
    /// Полупрозрачные панели поверх размытых обоев.
    pub glass: bool,
    /// При автозапуске не показывать окно.
    pub start_hidden: bool,
    /// Крестик всегда прячет окно в трей.
    pub close_to_tray: bool,
    pub auto_update: bool,
    /// Шифрование в драйвере Windows (DCO), если сервер подходит.
    pub fast: bool,
    pub desktop_widget: bool,
    pub desktop_on_top: bool,
    pub taskbar_widget: bool,
    /// right (у часов) или left
    pub taskbar_side: String,
    /// Панели главного экрана по порядку. Пусто: как задумано.
    pub panels: Vec<Panel>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Panel {
    pub id: String,
    #[serde(default)]
    pub collapsed: bool,
    #[serde(default)]
    pub hidden: bool,
}

impl Default for Prefs {
    fn default() -> Prefs {
        Prefs {
            language: "system".into(),
            theme: "system".into(),
            glass: false,
            start_hidden: true,
            close_to_tray: false,
            auto_update: true,
            fast: true,
            desktop_widget: false,
            desktop_on_top: false,
            taskbar_widget: false,
            taskbar_side: "right".into(),
            panels: vec![],
        }
    }
}

/// Вместо id профиля в `hotkeys`: показать окно программы.
pub const SHOW_WINDOW: &str = "window";

#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub prefs: Prefs,
    /// Где стоит виджет рабочего стола, физические пиксели.
    pub desktop_pos: Option<(i32, i32)>,
    /// Что подключить после обновления программы.
    pub resume: Vec<String>,
    /// После обновления показать окно, даже если программа стартует свёрнутой.
    pub reopen: bool,
    pub profiles: BTreeMap<String, ProfileOptions>,
    /// Файлы .ovpn, добавленные вручную. Храним путь, чтобы не копировать ключи.
    pub imported: Vec<PathBuf>,
    /// Удалённые из программы профили OpenVPN Connect и Community. Их файлы не наши, поэтому только прячем.
    pub hidden: Vec<String>,
    /// Быстрый доступ: id профиля -> ярлыки.
    pub shortcuts: BTreeMap<String, Vec<Shortcut>>,
    /// id профиля или SHOW_WINDOW -> сочетание вида Ctrl+Alt+Digit1.
    pub hotkeys: BTreeMap<String, String>,
    /// Название обычной сети -> id профиля -> подключать (true) или отключать.
    pub rules: BTreeMap<String, BTreeMap<String, bool>>,
}

/// `MULTIVPN_DATA` переопределяет папку данных.
pub fn data_dir() -> PathBuf {
    std::env::var_os("MULTIVPN_DATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("MultiVPN"))
}

/// Здесь лежат профили, созданные в самой программе.
pub fn own_profiles_dir() -> PathBuf {
    data_dir().join("profiles")
}

impl Settings {
    pub fn load() -> Settings {
        let path = data_dir().join("settings.json");
        let Ok(text) = fs::read_to_string(&path) else { return Settings::default() };
        serde_json::from_str(&text).unwrap_or_else(|_| {
            // Не затираем повреждённый файл молча.
            let _ = fs::rename(&path, path.with_extension("broken.json"));
            Settings::default()
        })
    }

    pub fn save(&self) -> io::Result<()> {
        let dir = data_dir();
        fs::create_dir_all(&dir)?;
        let tmp = dir.join("settings.json.tmp");
        fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        fs::rename(tmp, dir.join("settings.json"))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn changelog_has_this_version() {
        let first = include_str!("../ui/changelog.js").split("version: \"").nth(1).unwrap_or("");
        assert!(first.starts_with(concat!(env!("CARGO_PKG_VERSION"), "\"")), "добавьте запись в ui/changelog.js");
    }
}
