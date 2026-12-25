//! Окна вне главного: виджет рабочего стола, виджет на панели задач и список сетей над ним.
//!
//! Всё делает один фоновый поток: сверяет окна с настройками, двигает их и следит за порядком.
//! Окна нельзя создавать из синхронных команд, WebView2 при этом зависает.
use crate::{show, App};
use multivpn_core::{
    session::Phase,
    system::{self, Docker, Foreground, Layer, Taskbar},
};
use std::{
    sync::Mutex,
    time::{Duration, Instant},
};
use tauri::{
    image::Image, AppHandle, Emitter, LogicalSize, Manager as _, PhysicalPosition, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder,
};

pub const DESKTOP: &str = "desktop";
pub const TASKBAR: &str = "taskbar";
pub const FLYOUT: &str = "flyout";
const TICK: Duration = Duration::from_millis(250);

#[derive(Default)]
pub struct Widgets {
    /// Ширина каждого вида виджета на панели задач, от полного к самому узкому.
    widths: Mutex<Vec<f64>>,
    flyout: Mutex<Flyout>,
}

#[derive(Default)]
struct Flyout {
    open: bool,
    closed: Option<Instant>,
}

fn hwnd(w: &WebviewWindow) -> Option<windows_sys::Win32::Foundation::HWND> {
    w.hwnd().ok().map(|h| h.0 as _)
}

fn create(app: &AppHandle, label: &str) -> Option<WebviewWindow> {
    let b = WebviewWindowBuilder::new(app, label, WebviewUrl::App("widget.html".into()))
        .title("MultiVPN")
        .decorations(false)
        .resizable(false)
        .skip_taskbar(true)
        .visible(false)
        .inner_size(320.0, 200.0);
    match label {
        TASKBAR => b.transparent(true).shadow(false).focusable(false).focused(false).always_on_top(true),
        FLYOUT => b.shadow(true).always_on_top(true),
        _ => b.shadow(true).focusable(false).focused(false),
    }
    .build()
    .ok()
}

pub fn run(app: AppHandle) {
    let mut layer = None;
    let mut badge = None;
    let mut prompted = false;
    let buttons = system::Buttons::new().ok();
    let mut docker = Docker::default();
    let mut docked_for = (Vec::new(), String::new());
    let mut saved = app.state::<App>().settings().desktop_pos;
    for n in 0u32.. {
        std::thread::sleep(TICK);
        let state = app.state::<App>();
        let prefs = state.settings().prefs.clone();
        let bar = system::taskbar();
        let front = system::foreground(bar.as_ref());

        match (app.get_webview_window(DESKTOP), prefs.desktop_widget) {
            (Some(w), true) => {
                let want = match (prefs.desktop_on_top, front) {
                    (true, Foreground::Fullscreen) => Layer::Bottom,
                    (true, _) => Layer::Top,
                    // «Показать рабочий стол» поднимает обои над окнами, поэтому поднимаемся вместе с ними.
                    (false, Foreground::Desktop) => Layer::Top,
                    (false, _) => Layer::Bottom,
                };
                if layer != Some(want) {
                    if let Some(h) = hwnd(&w) {
                        system::set_layer(h, want);
                        layer = Some(want);
                    }
                }
            }
            (Some(w), false) => {
                let _ = w.destroy();
            }
            (None, true) => {
                layer = None;
                if let Some(w) = create(&app, DESKTOP) {
                    let _ = w.set_position(desktop_position(&app, &w));
                }
            }
            (None, false) => {}
        }

        match (app.get_webview_window(TASKBAR), prefs.taskbar_widget) {
            (Some(w), true) => {
                let bar = bar.filter(|_| front != Foreground::Fullscreen);
                // Обход кнопок занимает десятки миллисекунд, поэтому не на каждом шаге.
                if n % 6 == 0 {
                    let widths = app.state::<Widgets>().widths.lock().unwrap().clone();
                    let key = (widths, prefs.taskbar_side.clone());
                    if docked_for != key {
                        docker = Docker::default();
                        docked_for = key;
                    }
                    // Пустой список значит, что панель задач перезапускается: кнопка «Пуск» есть всегда.
                    let taken = bar.as_ref().and_then(|b| buttons.as_ref()?.taken(b).ok()).filter(|t| !t.is_empty());
                    if let (Some(bar), Some(taken)) = (&bar, taken) {
                        let k = w.scale_factor().unwrap_or(1.0);
                        let widths: Vec<_> = docked_for.0.iter().map(|w| (w * k).ceil() as i32).collect();
                        let left = prefs.taskbar_side == "left";
                        docker.update(bar.left, bar.tray, &taken, &widths, (6.0 * k) as i32, left);
                    }
                    if let Some((level, _)) = docker.at {
                        let _ = w.emit_to(TASKBAR, "level", level);
                    }
                }
                dock(&w, bar.as_ref(), docker.at, &docked_for.0);
            }
            (Some(w), false) => {
                let _ = w.destroy();
                if let Some(f) = app.get_webview_window(FLYOUT) {
                    let _ = f.destroy();
                }
            }
            (None, true) => {
                create(&app, TASKBAR);
            }
            (None, false) => {}
        }

        if n % 20 == 0 {
            let s = state.settings();
            if s.desktop_pos != saved {
                saved = s.desktop_pos;
                let _ = s.save();
            }
        }
        if n % 4 == 0 {
            let sessions = state.manager.snapshot().sessions;
            // Пароль спрашивает только главное окно, поэтому показываем его.
            let prompt = sessions.iter().any(|s| s.prompt.is_some());
            if prompt && !prompted {
                show(&app);
            }
            prompted = prompt;
            let up = sessions.iter().any(|s| s.phase == Phase::Connected);
            let down = sessions.iter().any(|s| s.phase == Phase::Reconnecting);
            let color = if down { Some([210, 142, 5]) } else { up.then_some([10, 172, 35]) };
            if badge != Some(color) {
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.set_overlay_icon(color.map(dot));
                    badge = Some(color);
                }
            }
        }
    }
}

/// Цветная точка на значке в панели задач.
fn dot([r, g, b]: [u8; 3]) -> Image<'static> {
    const N: i32 = 32;
    let mut px = Vec::with_capacity((N * N * 4) as usize);
    for i in 0..N * N {
        let (x, y) = ((i % N) as f32 - 15.5, (i / N) as f32 - 15.5);
        let cover = (14.5 - x.hypot(y)).clamp(0.0, 1.0);
        px.extend([r, g, b, (cover * 255.0) as u8]);
    }
    Image::new_owned(px, N as u32, N as u32)
}

fn desktop_position(app: &AppHandle, w: &WebviewWindow) -> PhysicalPosition<i32> {
    let monitors = app.available_monitors().unwrap_or_default();
    let visible = |&(x, y): &(i32, i32)| {
        monitors.iter().any(|m| {
            let (p, s) = (m.position(), m.size());
            x >= p.x - 200 && x < p.x + s.width as i32 - 40 && y >= p.y && y < p.y + s.height as i32 - 40
        })
    };
    // Монитор с виджетом могли отключить, тогда возвращаемся в правый верхний угол основного.
    if let Some((x, y)) = app.state::<App>().settings().desktop_pos.filter(visible) {
        return PhysicalPosition::new(x, y);
    }
    let Some(m) = app.primary_monitor().ok().flatten() else { return PhysicalPosition::new(40, 40) };
    let k = w.scale_factor().unwrap_or(1.0);
    PhysicalPosition::new(
        m.position().x + m.size().width as i32 - (344.0 * k) as i32,
        m.position().y + (24.0 * k) as i32,
    )
}

fn dock(w: &WebviewWindow, bar: Option<&Taskbar>, at: Option<(usize, i32)>, widths: &[f64]) {
    let place = at.and_then(|(level, x)| Some((x, *widths.get(level)?)));
    // Нет места даже для точек: прячемся, а не закрываем значки или окна.
    let (Some(bar), Some(h), Some((x, width))) = (bar, hwnd(w), place) else {
        let _ = w.hide();
        return;
    };
    let width = (width * w.scale_factor().unwrap_or(1.0)).ceil() as i32;
    system::place(h, x, bar.top, width, bar.bottom - bar.top);
    if !w.is_visible().unwrap_or(false) {
        let _ = w.show();
    }
    // Нажатие на панель задач поднимает её над нами.
    if !system::is_above(h, bar.hwnd) {
        system::set_layer(h, Layer::Top);
    }
}

#[tauri::command(async)]
pub fn levels(app: AppHandle, widths: Vec<f64>) {
    *app.state::<Widgets>().widths.lock().unwrap() = widths;
}

/// Страница виджета сообщает, сколько места ей нужно.
#[tauri::command(async)]
pub fn fit(app: AppHandle, window: WebviewWindow, width: f64, height: f64) {
    match window.label() {
        DESKTOP => {
            let _ = window.set_size(LogicalSize::new(width, height));
            let _ = window.show();
        }
        FLYOUT => {
            let _ = window.set_size(LogicalSize::new(width, height));
            place_flyout(&app, &window, width, height);
        }
        _ => {}
    }
}

fn place_flyout(app: &AppHandle, w: &WebviewWindow, width: f64, height: f64) {
    if !app.state::<Widgets>().flyout.lock().unwrap().open {
        return;
    }
    let (Some(bar), Some(anchor)) = (system::taskbar(), app.get_webview_window(TASKBAR)) else { return };
    let k = w.scale_factor().unwrap_or(1.0);
    let (width, height, gap) = ((width * k) as i32, (height * k) as i32, (10.0 * k) as i32);
    let (at, size) = (anchor.outer_position().unwrap_or_default(), anchor.outer_size().unwrap_or_default());
    let x = (at.x + size.width as i32 / 2 - width / 2).clamp(bar.left + gap, bar.right - width - gap);
    let _ = w.set_position(PhysicalPosition::new(x, bar.top - height - gap));
    if !w.is_visible().unwrap_or(false) {
        let _ = w.show();
        let _ = w.set_focus();
    }
}

#[tauri::command(async)]
pub fn toggle_flyout(app: AppHandle) {
    {
        let widgets = app.state::<Widgets>();
        let mut f = widgets.flyout.lock().unwrap();
        // Это же нажатие только что закрыло список, забрав у него фокус.
        if f.open || f.closed.is_some_and(|t| t.elapsed() < Duration::from_millis(350)) {
            return;
        }
        f.open = true;
    }
    match app.get_webview_window(FLYOUT) {
        Some(w) => {
            let k = w.scale_factor().unwrap_or(1.0);
            let s = w.inner_size().unwrap_or_default().to_logical::<f64>(k);
            place_flyout(&app, &w, s.width, s.height);
        }
        // Страница загрузится, вызовет fit, и окно покажется.
        None => {
            create(&app, FLYOUT);
        }
    }
}

/// Список сетей потерял фокус или больше не нужен.
pub fn close_flyout(app: &AppHandle) {
    {
        let widgets = app.state::<Widgets>();
        let mut f = widgets.flyout.lock().unwrap();
        f.open = false;
        f.closed = Some(Instant::now());
    }
    if let Some(w) = app.get_webview_window(FLYOUT) {
        let _ = w.hide();
    }
}
