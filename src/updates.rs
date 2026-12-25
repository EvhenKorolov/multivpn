//! Обновление с GitHub. Плагин проверяет подпись установщика ключом из tauri.conf.json.
use crate::App;
use multivpn_core::session::Phase;
use serde::Serialize;
use std::time::{Duration, Instant};
use tauri::{async_runtime::block_on, AppHandle, Emitter, Manager as _};
use tauri_plugin_updater::{Update, UpdaterExt};

const CHECK_EVERY: Duration = Duration::from_secs(6 * 3600);

#[derive(Clone, Serialize)]
pub struct Found {
    version: String,
    notes: String,
}

async fn find(app: &AppHandle) -> Result<Option<Update>, String> {
    let fail = |e: tauri_plugin_updater::Error| format!("Не удалось проверить обновления: {e}");
    app.updater().map_err(fail)?.check().await.map_err(fail)
}

#[tauri::command]
pub async fn check_update(app: AppHandle) -> Result<Option<Found>, String> {
    Ok(find(&app).await?.map(|u| Found { version: u.version, notes: u.body.unwrap_or_default() }))
}

#[tauri::command]
pub async fn install_update(app: AppHandle) -> Result<(), String> {
    let Some(update) = find(&app).await? else { return Ok(()) };
    let mut got = 0u64;
    let progress = app.clone();
    // Сначала скачиваем и проверяем подпись, и только потом трогаем подключения.
    let installer = update
        .download(
            move |chunk, total| {
                got += chunk as u64;
                let _ = progress.emit("update-progress", total.map(|t| got * 100 / t.max(1)));
            },
            || {},
        )
        .await
        .map_err(|e| format!("Не удалось скачать обновление: {e}"))?;

    let state = app.state::<App>();
    let live: Vec<String> = state
        .manager
        .snapshot()
        .sessions
        .into_iter()
        .filter(|s| matches!(s.phase, Phase::Connected | Phase::Connecting | Phase::Reconnecting))
        .map(|s| s.id)
        .collect();
    {
        let mut s = state.settings();
        s.resume = live;
        s.reopen = app.get_webview_window("main").is_some_and(|w| w.is_visible().unwrap_or(false));
        s.save().map_err(|e| format!("Не удалось сохранить настройки: {e}"))?;
    }
    state.manager.disconnect_all();
    let t = Instant::now();
    while state.manager.any_active() && t.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(50));
    }
    let _ = state.manager.save_history();
    // При успехе программа здесь завершается, установщик запустит новую версию.
    let result = update.install(installer).map_err(|e| format!("Не удалось установить обновление: {e}"));
    state.resume();
    result
}

/// Проверяет обновления в фоне. Ставит само, только если это никому не помешает.
pub fn run(app: AppHandle) {
    let mut checked: Option<Instant> = None;
    let mut found: Option<Found> = None;
    std::thread::sleep(Duration::from_secs(15));
    loop {
        let state = app.state::<App>();
        if state.settings().prefs.auto_update {
            if checked.is_none_or(|t| t.elapsed() > CHECK_EVERY) {
                // Нет сети: попробуем в следующий раз, пользователя не беспокоим.
                if let Ok(result) = block_on(check_update(app.clone())) {
                    checked = Some(Instant::now());
                    if let Some(f) = &result {
                        let _ = app.emit("update", f);
                    }
                    found = result;
                }
            }
            let hidden = app.get_webview_window("main").is_some_and(|w| !w.is_visible().unwrap_or(true));
            if found.is_some()
                && hidden
                && !state.manager.any_active()
                && block_on(install_update(app.clone())).is_err()
            {
                found = None;
            }
        }
        std::thread::sleep(Duration::from_secs(120));
    }
}
