//! Глобальные горячие клавиши: переключают сеть или показывают окно, даже когда программа спрятана.
use crate::{show, App};
use multivpn_core::{session::Phase, settings::SHOW_WINDOW};
use std::collections::BTreeMap;
use tauri::{plugin::TauriPlugin, AppHandle, Manager as _, State, Wry};
use tauri_plugin_global_shortcut::{Builder, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};

pub fn plugin() -> TauriPlugin<Wry> {
    Builder::new()
        .with_handler(|app, pressed, event| {
            if event.state != ShortcutState::Pressed {
                return;
            }
            let (app, pressed) = (app.clone(), *pressed);
            std::thread::spawn(move || run(&app, pressed));
        })
        .build()
}

fn run(app: &AppHandle, pressed: Shortcut) {
    let state = app.state::<App>();
    let keys = state.settings().hotkeys.clone();
    let Some((id, _)) = keys.into_iter().find(|(_, k)| k.parse::<Shortcut>().is_ok_and(|k| k == pressed)) else {
        return;
    };
    if id == SHOW_WINDOW {
        return show(app);
    }
    let on = state.manager.snapshot().sessions.iter().any(|s| s.id == id && !matches!(s.phase, Phase::Idle | Phase::Failed));
    if on {
        state.manager.disconnect(&id);
    } else if let Some(p) = state.profiles().into_iter().find(|p| p.id == id) {
        state.connect(p);
    }
}

/// Регистрирует все клавиши заново. Занятые другими программами пропускает.
pub fn apply(app: &AppHandle) {
    let _ = app.global_shortcut().unregister_all();
    let keys = app.state::<App>().settings().hotkeys.clone();
    for k in keys.values().filter_map(|k| k.parse::<Shortcut>().ok()) {
        let _ = app.global_shortcut().register(k);
    }
}

#[tauri::command]
pub fn hotkeys(app: State<App>) -> BTreeMap<String, String> {
    app.settings().hotkeys.clone()
}

#[tauri::command(async)]
pub fn set_hotkey(handle: AppHandle, app: State<App>, id: String, keys: Option<String>) -> Result<(), String> {
    if let Some(k) = &keys {
        let new: Shortcut = k.parse().map_err(|_| "Такое сочетание не подходит")?;
        // Без Ctrl, Alt или Win клавиша перестала бы печатать во всех программах.
        if !new.mods.intersects(Modifiers::CONTROL | Modifiers::ALT | Modifiers::SUPER) {
            return Err("Добавьте к клавише Ctrl, Alt или Win".into());
        }
        let used = app.settings().hotkeys.iter().any(|(i, k)| *i != id && k.parse::<Shortcut>().is_ok_and(|k| k == new));
        if used {
            return Err("Это сочетание уже назначено".into());
        }
        let keys = handle.global_shortcut();
        if !keys.is_registered(new) {
            keys.register(new).map_err(|_| "Это сочетание занято другой программой")?;
        }
    }
    {
        let mut s = app.settings();
        match keys {
            Some(k) => s.hotkeys.insert(id, k),
            None => s.hotkeys.remove(&id),
        };
        s.save().map_err(|e| format!("Не удалось сохранить настройки: {e}"))?;
    }
    apply(&handle);
    Ok(())
}
