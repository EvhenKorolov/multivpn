#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod i18n;
mod updates;
mod widgets;

use multivpn_core::{
    geo,
    profiles::{self, Profile, Source},
    secrets, service,
    session::{Hooks, Manager, Phase, Snapshot},
    settings::{data_dir, own_profiles_dir, Prefs, ProfileOptions, Settings},
    stats::{History, Sample},
    system,
};
use serde::Serialize;
use std::{
    collections::BTreeMap,
    sync::{Mutex, MutexGuard},
    time::{Duration, Instant},
};
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager as _, State, WindowEvent,
};

struct App {
    manager: Manager,
    settings: Mutex<Settings>,
}

impl App {
    fn settings(&self) -> MutexGuard<'_, Settings> {
        self.settings.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn profiles(&self) -> Vec<Profile> {
        let hidden = self.settings().hidden.clone();
        self.all_profiles().into_iter().filter(|p| !hidden.contains(&p.id)).collect()
    }

    /// Вместе с удалёнными из списка.
    fn all_profiles(&self) -> Vec<Profile> {
        let imported = self.settings().imported.clone();
        profiles::discover(&imported)
    }

    fn connect(&self, profile: Profile) {
        let (split, fast) = {
            let s = self.settings();
            (s.profiles.get(&profile.id).is_some_and(|o| o.split), s.prefs.fast)
        };
        self.manager.connect(profile, split, fast);
    }

    /// Возвращает подключения, которые были до обновления программы.
    fn resume(&self) {
        let ids = std::mem::take(&mut self.settings().resume);
        if ids.is_empty() {
            return;
        }
        let _ = self.settings().save();
        self.profiles().into_iter().filter(|p| ids.contains(&p.id)).for_each(|p| self.connect(p));
    }

    fn texts(&self) -> i18n::Texts {
        i18n::texts(system::language(&self.settings().prefs.language))
    }
}

#[derive(Serialize)]
struct ProfileItem {
    #[serde(flatten)]
    profile: Profile,
    options: ProfileOptions,
    /// Файл создан в самой программе и удалится вместе с профилем.
    own: bool,
    saved_password: bool,
    /// Последний известный адрес сервера и его страна.
    server_ip: Option<String>,
    country: Option<String>,
}

#[tauri::command]
fn list_profiles(app: State<App>) -> Vec<ProfileItem> {
    let list = app.profiles();
    let settings = app.settings();
    list.into_iter()
        .map(|profile| {
            let literal = || profile.remotes[0].split(':').next().filter(|h| h.parse::<std::net::Ipv4Addr>().is_ok());
            let server_ip = app.manager.server_ip(&profile.id).or_else(|| literal().map(String::from));
            ProfileItem {
                country: server_ip.as_deref().and_then(|ip| ip.parse().ok()).and_then(geo::country),
                server_ip,
                own: profile.path.parent() == Some(&own_profiles_dir()),
                options: settings.profiles.get(&profile.id).cloned().unwrap_or_default(),
                saved_password: secrets::exists(&profile.id),
                profile,
            }
        })
        .collect()
}

#[tauri::command]
fn home_country() -> Option<String> {
    geo::home()
}

#[tauri::command]
fn history(app: State<App>) -> BTreeMap<String, History> {
    app.manager.history()
}

#[tauri::command]
fn live(app: State<App>, since: u64) -> BTreeMap<String, Vec<Sample>> {
    app.manager.live(since)
}

#[tauri::command]
fn engine_error() -> Option<String> {
    service::check().err()
}

#[tauri::command]
fn snapshot(app: State<App>) -> Snapshot {
    app.manager.snapshot()
}

#[tauri::command]
fn connect(app: State<App>, id: String) -> Result<(), String> {
    let profile = app.profiles().into_iter().find(|p| p.id == id).ok_or("Файл профиля больше не существует")?;
    app.connect(profile);
    Ok(())
}

#[tauri::command]
fn disconnect(app: State<App>, id: String) {
    app.manager.disconnect(&id);
}

#[tauri::command]
fn disconnect_all(app: State<App>) {
    app.manager.disconnect_all();
}

#[tauri::command]
fn submit(
    app: State<App>,
    id: String,
    username: String,
    password: String,
    response: String,
    save: bool,
) -> Result<(), String> {
    app.manager.submit(&id, &username, &password, &response, save)
}

#[tauri::command]
fn forget_password(id: String) {
    secrets::forget(&id);
}

#[tauri::command]
fn get_log(app: State<App>, id: String) -> Vec<String> {
    app.manager.log(&id)
}

#[tauri::command]
fn set_options(app: State<App>, id: String, options: ProfileOptions) -> Result<(), String> {
    let mut s = app.settings();
    s.profiles.insert(id, options);
    s.save().map_err(|e| format!("Не удалось сохранить настройки: {e}"))
}

// async: диалог ждёт пользователя и не должен занимать главный поток.
#[tauri::command(async)]
fn import_profiles(app: State<App>) -> Result<(), String> {
    let Some(files) = rfd::FileDialog::new().add_filter(app.texts().profile_files, &["ovpn", "conf"]).pick_files()
    else {
        return Ok(());
    };
    for f in &files {
        profiles::validate(f).map_err(|e| format!("{}: {e}", f.display()))?;
    }
    let mut s = app.settings();
    for f in files {
        s.hidden.retain(|id| *id != f.to_string_lossy());
        if !s.imported.contains(&f) {
            s.imported.push(f);
        }
    }
    s.save().map_err(|e| format!("Не удалось сохранить настройки: {e}"))
}

fn add_own(app: &App, name: &str, text: &str) -> Result<String, String> {
    let path = profiles::create(&own_profiles_dir(), name, text)?;
    let id = path.to_string_lossy().into_owned();
    let mut s = app.settings();
    s.imported.push(path);
    s.save().map_err(|e| format!("Не удалось сохранить настройки: {e}"))?;
    Ok(id)
}

#[tauri::command]
fn add_text(app: State<App>, name: String, text: String) -> Result<String, String> {
    add_own(&app, &name, &text)
}

#[tauri::command]
fn add_manual(app: State<App>, name: String, form: profiles::Manual) -> Result<String, String> {
    add_own(&app, &name, &profiles::compose(&form)?)
}

/// Убирает профиль из программы. С диска удаляется только файл, который программа создала сама.
#[tauri::command]
fn remove_profile(app: State<App>, id: String) -> Result<(), String> {
    let profile = app.profiles().into_iter().find(|p| p.id == id).ok_or("Файл профиля больше не существует")?;
    app.manager.disconnect(&id);
    if profile.path.parent() == Some(&own_profiles_dir()) {
        std::fs::remove_file(&profile.path).map_err(|e| format!("Не удалось удалить файл профиля: {e}"))?;
    }
    secrets::forget(&id);
    app.manager.forget_history(&id);
    let mut s = app.settings();
    s.imported.retain(|p| p.to_string_lossy() != id);
    s.profiles.remove(&id);
    if profile.source != Source::Imported {
        s.hidden.push(id);
    }
    s.save().map_err(|e| format!("Не удалось сохранить настройки: {e}"))
}

#[tauri::command]
fn hidden_profiles(app: State<App>) -> Vec<Profile> {
    let hidden = app.settings().hidden.clone();
    app.all_profiles().into_iter().filter(|p| hidden.contains(&p.id)).collect()
}

#[tauri::command]
fn restore_profile(app: State<App>, id: String) -> Result<(), String> {
    let mut s = app.settings();
    s.hidden.retain(|h| *h != id);
    s.save().map_err(|e| format!("Не удалось сохранить настройки: {e}"))
}

fn open_external(target: &str) {
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
    let target: Vec<u16> = target.encode_utf16().chain([0]).collect();
    let null = std::ptr::null;
    unsafe { ShellExecuteW(std::ptr::null_mut(), null(), target.as_ptr(), null(), null(), SW_SHOWNORMAL) };
}

/// Открывает одну из заранее известных ссылок, а не любую присланную страницей.
#[tauri::command]
fn open_link(what: &str) {
    match what {
        "openvpn" => open_external("https://openvpn.net/community-downloads/"),
        "github" => open_external(env!("CARGO_PKG_REPOSITORY")),
        "data" => open_external(&data_dir().to_string_lossy()),
        _ => {}
    }
}

#[derive(Serialize)]
struct PrefsView {
    #[serde(flatten)]
    prefs: Prefs,
    /// Язык после учёта «как в системе».
    lang: &'static str,
    autostart: bool,
    version: &'static str,
}

#[tauri::command]
fn get_prefs(app: State<App>) -> PrefsView {
    let prefs = app.settings().prefs.clone();
    let lang = system::language(&prefs.language);
    PrefsView { prefs, lang, autostart: system::autostart(), version: env!("CARGO_PKG_VERSION") }
}

#[tauri::command(async)]
fn set_prefs(handle: AppHandle, app: State<App>, prefs: Prefs) -> Result<(), String> {
    {
        let mut s = app.settings();
        s.prefs = prefs;
        s.save().map_err(|e| format!("Не удалось сохранить настройки: {e}"))?;
    }
    apply_prefs(&handle);
    let _ = handle.emit("prefs", ());
    Ok(())
}

fn apply_prefs(app: &AppHandle) {
    let theme = match app.state::<App>().settings().prefs.theme.as_str() {
        "dark" => Some(tauri::Theme::Dark),
        "light" => Some(tauri::Theme::Light),
        _ => None,
    };
    app.set_theme(theme);
    if let (Some(tray), Ok(menu)) = (app.tray_by_id("main"), tray_menu(app)) {
        let _ = tray.set_menu(Some(menu));
    }
    update_tray(app);
}

#[tauri::command]
fn set_autostart(on: bool) -> Result<(), String> {
    system::set_autostart(on).map_err(|e| format!("Не удалось изменить автозапуск: {e}"))
}

#[tauri::command]
fn taskbar_light() -> bool {
    system::taskbar_light()
}

#[tauri::command]
fn is_pinned() -> bool {
    system::is_pinned()
}

/// Просит Windows закрепить значок. Она может не разрешить это обычным программам,
/// тогда false, и страница объясняет, как закрепить вручную.
#[tauri::command(async)]
fn pin_taskbar(handle: AppHandle) -> bool {
    use windows::UI::Shell::TaskbarManager;
    let (tx, rx) = std::sync::mpsc::channel();
    // Запрос принимается только из потока интерфейса, а ждать ответа в нём нельзя.
    let asked = handle.run_on_main_thread(move || {
        let request = TaskbarManager::GetDefault().and_then(|t| {
            if !t.IsPinningAllowed()? {
                return Err(windows::core::Error::empty());
            }
            t.RequestPinCurrentAppAsync()
        });
        let _ = tx.send(request);
    });
    asked.is_ok() && matches!(rx.recv(), Ok(Ok(op)) if op.join().unwrap_or(false))
}

/// Показать главное окно, при желании сразу на странице профиля.
#[tauri::command(async)]
fn open_main(handle: AppHandle, id: Option<String>) {
    widgets::close_flyout(&handle);
    show(&handle);
    if let Some(id) = id {
        let _ = handle.emit("open-profile", id);
    }
}

fn tray_menu(app: &AppHandle) -> tauri::Result<Menu<tauri::Wry>> {
    let t = app.state::<App>().texts();
    let open = MenuItem::with_id(app, "open", t.open, true, None::<&str>)?;
    let off = MenuItem::with_id(app, "off", t.off, true, None::<&str>)?;
    let exit = MenuItem::with_id(app, "quit", t.quit, true, None::<&str>)?;
    Menu::with_items(app, &[&open, &off, &exit])
}

fn show(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
        let _ = app.emit("visible", true);
    }
}

fn update_tray(app: &AppHandle) {
    let sessions = app.state::<App>().manager.snapshot().sessions;
    let count = |p: Phase| sessions.iter().filter(|s| s.phase == p).count();
    let t = app.state::<App>().texts();
    let text = match (count(Phase::Connected), count(Phase::Reconnecting)) {
        (0, 0) => format!("MultiVPN: {}", t.idle),
        (up, 0) => format!("MultiVPN: {} {up}", t.up),
        (up, down) => format!("MultiVPN: {} {up}, {} {down}", t.up, t.down),
    };
    if let Some(tray) = app.tray_by_id("main") {
        let _ = tray.set_tooltip(Some(text));
    }
}

/// Закрывает туннели и выходит. Если openvpn замешкается, он завершится сам,
/// когда пропадёт management-соединение.
fn quit(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        let state = app.state::<App>();
        state.manager.disconnect_all();
        let t = Instant::now();
        while state.manager.any_active() && t.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = state.manager.save_history();
        let _ = state.settings().save();
        app.exit(0);
    });
}

fn main() {
    let context = tauri::generate_context!();
    system::set_app_id(&context.config().identifier);
    tauri::Builder::default()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_single_instance::init(|app, _, _| show(app)))
        .setup(|app| {
            let _ = std::fs::create_dir_all(data_dir());
            let (changed, event) = (app.handle().clone(), app.handle().clone());
            let manager = Manager::new(Hooks {
                changed: Box::new(move || {
                    let _ = changed.emit("changed", ());
                }),
                event: Box::new(move |id, e| {
                    let _ = event.emit("vpn-event", (id, e));
                    // Ядро вызывает нас под своей блокировкой, поэтому трей обновляем отдельно.
                    let app = event.clone();
                    std::thread::spawn(move || update_tray(&app));
                }),
            });
            app.manage(App { manager, settings: Mutex::new(Settings::load()) });

            TrayIconBuilder::with_id("main")
                .icon(app.default_window_icon().expect("иконка встроена").clone())
                .tooltip("MultiVPN")
                .menu(&tray_menu(app.handle())?)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, e| match e.id.as_ref() {
                    "open" => show(app),
                    "off" => app.state::<App>().manager.disconnect_all(),
                    _ => quit(app),
                })
                .on_tray_icon_event(|tray, e| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left, button_state: MouseButtonState::Up, ..
                    } = e
                    {
                        show(tray.app_handle());
                    }
                })
                .build(app)?;

            let state = app.state::<App>();
            let auto: Vec<Profile> = state
                .profiles()
                .into_iter()
                .filter(|p| state.settings().profiles.get(&p.id).is_some_and(|o| o.autoconnect))
                .collect();
            auto.into_iter().for_each(|p| state.connect(p));
            state.resume();

            app.manage(widgets::Widgets::default());
            apply_prefs(app.handle());
            let quiet = std::env::args().any(|a| a == system::AUTOSTART_ARG) && state.settings().prefs.start_hidden;
            let reopen = std::mem::take(&mut state.settings().reopen);
            if reopen {
                let _ = state.settings().save();
            }
            if !quiet || reopen {
                show(app.handle());
            }
            let (a, b) = (app.handle().clone(), app.handle().clone());
            std::thread::spawn(move || widgets::run(a));
            std::thread::spawn(move || updates::run(b));
            Ok(())
        })
        .on_window_event(|window, event| match (window.label(), event) {
            ("main", WindowEvent::CloseRequested { api, .. }) => {
                api.prevent_close();
                let state = window.state::<App>();
                let prefs = state.settings().prefs.clone();
                // Туннели и виджеты живут вместе с программой, поэтому с ними окно только прячется.
                let stay = prefs.close_to_tray || prefs.desktop_widget || prefs.taskbar_widget;
                if stay || state.manager.any_active() {
                    let _ = window.hide();
                    let _ = window.emit("visible", false);
                } else {
                    quit(window.app_handle());
                }
            }
            // Пока окно создаётся, оно тоже теряет фокус, это не в счёт.
            (widgets::FLYOUT, WindowEvent::Focused(false)) if window.is_visible().unwrap_or(false) => {
                widgets::close_flyout(window.app_handle())
            }
            (widgets::DESKTOP, WindowEvent::Moved(p)) if window.is_visible().unwrap_or(false) => {
                window.state::<App>().settings().desktop_pos = Some((p.x, p.y));
            }
            _ => {}
        })
        .invoke_handler(tauri::generate_handler![
            list_profiles,
            engine_error,
            snapshot,
            connect,
            disconnect,
            disconnect_all,
            submit,
            forget_password,
            get_log,
            set_options,
            import_profiles,
            remove_profile,
            hidden_profiles,
            restore_profile,
            add_text,
            add_manual,
            open_link,
            get_prefs,
            set_prefs,
            set_autostart,
            taskbar_light,
            open_main,
            is_pinned,
            pin_taskbar,
            widgets::fit,
            widgets::levels,
            widgets::toggle_flyout,
            updates::check_update,
            updates::install_update,
            home_country,
            history,
            live
        ])
        .run(context)
        .expect("не удалось запустить MultiVPN");
}
