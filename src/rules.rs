//! Правила по сети: дома подключать одно, в офисе отключать другое.
use crate::App;
use multivpn_core::network;
use serde::Serialize;
use std::{collections::BTreeMap, time::Duration};
use tauri::{AppHandle, Emitter, Manager as _, State};

type Rules = BTreeMap<String, BTreeMap<String, bool>>;

#[derive(Serialize)]
pub struct View {
    rules: Rules,
    /// Сети, к которым компьютер подключён сейчас.
    now: Vec<String>,
}

#[derive(Clone, Serialize)]
struct Fired {
    network: String,
    on: Vec<String>,
    off: Vec<String>,
}

/// Следит за сменой сети. `seen`: сети, для которых правила уже учтены.
pub fn run(app: AppHandle, mut seen: Vec<String>) {
    loop {
        std::thread::sleep(Duration::from_secs(3));
        let now = network::current();
        // Пока связи нет, помним прежнюю сеть: её краткий обрыв не должен отменять ручной выбор.
        if now.is_empty() || now == seen {
            continue;
        }
        let fresh: Vec<_> = now.iter().filter(|n| !seen.contains(n)).cloned().collect();
        seen = now;
        fresh.into_iter().for_each(|n| fire(&app, n));
    }
}

fn fire(app: &AppHandle, network: String) {
    let state = app.state::<App>();
    let Some(rule) = state.settings().rules.get(&network).cloned() else { return };
    let active = state.manager.active();
    let mut fired = Fired { network, on: vec![], off: vec![] };
    for p in state.profiles() {
        match (rule.get(&p.id), active.contains(&p.id)) {
            (Some(true), false) => {
                fired.on.push(p.id.clone());
                state.connect(p);
            }
            (Some(false), true) => {
                state.manager.disconnect(&p.id);
                fired.off.push(p.id);
            }
            _ => {}
        }
    }
    if !fired.on.is_empty() || !fired.off.is_empty() {
        let _ = app.emit("rule", fired);
    }
}

#[tauri::command(async)]
pub fn rules(app: State<App>) -> View {
    let rules = app.settings().rules.clone();
    View { rules, now: network::current() }
}

/// Пустое правило удаляется.
#[tauri::command]
pub fn set_rule(app: State<App>, network: String, rule: BTreeMap<String, bool>) -> Result<(), String> {
    let mut s = app.settings();
    if rule.is_empty() {
        s.rules.remove(&network);
    } else {
        s.rules.insert(network, rule);
    }
    s.save().map_err(|e| format!("Не удалось сохранить настройки: {e}"))
}
