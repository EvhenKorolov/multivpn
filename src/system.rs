//! Связь с Windows: автозапуск, язык, геометрия панели задач, порядок окон.
// HWND это номер окна, а не адрес в нашей памяти: Windows сама проверяет его.
#![allow(clippy::not_unsafe_ptr_arg_deref)]
use std::{io, ptr};
use windows::Win32::{
    System::{Com::*, Variant::VARIANT},
    UI::Accessibility::*,
};
use windows_sys::Win32::{
    Foundation::{HWND, RECT},
    Globalization::GetUserDefaultUILanguage,
    Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTOPRIMARY},
    UI::{Shell::SetCurrentProcessExplicitAppUserModelID, WindowsAndMessaging::*},
};
use winreg::{enums::*, RegKey};

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// Здесь Windows запоминает, что автозапуск выключили в диспетчере задач.
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const NAME: &str = "MultiVPN";
/// С этим аргументом программу запускает Windows при входе.
pub const AUTOSTART_ARG: &str = "--autostart";

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

pub fn autostart() -> bool {
    let user = RegKey::predef(HKEY_CURRENT_USER);
    let registered = user.open_subkey(RUN).and_then(|k| k.get_value::<String, _>(NAME)).is_ok();
    let blocked = user
        .open_subkey(APPROVED)
        .and_then(|k| k.get_raw_value(NAME))
        .is_ok_and(|v| v.bytes.first().is_some_and(|b| b & 1 == 1));
    registered && !blocked
}

pub fn set_autostart(on: bool) -> io::Result<()> {
    let user = RegKey::predef(HKEY_CURRENT_USER);
    let (run, _) = user.create_subkey(RUN)?;
    if !on {
        return match run.delete_value(NAME) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    run.set_value(NAME, &format!("\"{}\" {AUTOSTART_ARG}", std::env::current_exe()?.display()))?;
    if let Ok(k) = user.open_subkey_with_flags(APPROVED, KEY_SET_VALUE) {
        let _ = k.delete_value(NAME);
    }
    Ok(())
}

/// Одинаковый идентификатор у окна и ярлыка: тогда закреплённый значок не раздваивается.
pub fn set_app_id(id: &str) {
    unsafe { SetCurrentProcessExplicitAppUserModelID(wide(id).as_ptr()) };
}

/// Закреплён ли наш значок: Windows держит ярлыки закреплённых программ в этой папке.
pub fn is_pinned() -> bool {
    let Some(dir) = std::env::var_os("APPDATA") else { return false };
    let dir = std::path::Path::new(&dir).join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar");
    std::fs::read_dir(dir).is_ok_and(|d| d.flatten().any(|f| f.file_name().to_string_lossy().starts_with(NAME)))
}

/// Язык интерфейса: выбранный или системный.
pub fn language(pref: &str) -> &'static str {
    match pref {
        "ru" => "ru",
        "uk" => "uk",
        "en" => "en",
        _ => match unsafe { GetUserDefaultUILanguage() } & 0x3ff {
            0x19 => "ru",
            0x22 => "uk",
            _ => "en",
        },
    }
}

/// Светлая ли панель задач. Это отдельная от приложений настройка.
pub fn taskbar_light() -> bool {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize")
        .and_then(|k| k.get_value::<u32, _>("SystemUsesLightTheme"))
        .is_ok_and(|v| v == 1)
}

pub struct Taskbar {
    pub hwnd: HWND,
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    /// Левый край области с часами.
    pub tray: i32,
}

fn rect(hwnd: HWND) -> Option<RECT> {
    let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    (unsafe { GetWindowRect(hwnd, &mut r) } != 0).then_some(r)
}

fn monitor(hwnd: HWND) -> Option<RECT> {
    let mut m: MONITORINFO = unsafe { std::mem::zeroed() };
    m.cbSize = size_of::<MONITORINFO>() as u32;
    let ok = unsafe { GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTOPRIMARY), &mut m) };
    (ok != 0).then_some(m.rcMonitor)
}

/// Горизонтальная видимая панель задач. None, если она спрятана или стоит сбоку.
pub fn taskbar() -> Option<Taskbar> {
    unsafe {
        let hwnd = FindWindowW(wide("Shell_TrayWnd").as_ptr(), ptr::null());
        let r = rect(hwnd)?;
        let m = monitor(hwnd)?;
        let seen = r.bottom.min(m.bottom) - r.top.max(m.top);
        if r.right - r.left < r.bottom - r.top || seen < (r.bottom - r.top) / 2 {
            return None;
        }
        let tray = FindWindowExW(hwnd, ptr::null_mut(), wide("TrayNotifyWnd").as_ptr(), ptr::null());
        let tray = rect(tray).map_or(r.right, |t| t.left);
        Some(Taskbar { hwnd, left: r.left, top: r.top, right: r.right, bottom: r.bottom, tray })
    }
}

/// Узнаёт через UI Automation, какие места на панели задач заняты кнопками.
pub struct Buttons {
    automation: IUIAutomation,
    condition: IUIAutomationCondition,
}

impl Buttons {
    /// Вызывать в том же потоке, где потом нужен `taken`.
    pub fn new() -> windows::core::Result<Buttons> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let automation: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
            let condition = automation
                .CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(UIA_ButtonControlTypeId.0))?;
            Ok(Buttons { automation, condition })
        }
    }

    /// Занятые отрезки по горизонтали, физические пиксели.
    pub fn taken(&self, bar: &Taskbar) -> windows::core::Result<Vec<(i32, i32)>> {
        unsafe {
            let root = self.automation.ElementFromHandle(windows::Win32::Foundation::HWND(bar.hwnd))?;
            let found = root.FindAll(TreeScope_Descendants, &self.condition)?;
            let rects = (0..found.Length()?).filter_map(|i| found.GetElement(i).ok()?.CurrentBoundingRectangle().ok());
            Ok(rects.filter(|r| r.right > r.left && r.bottom > bar.top).map(|r| (r.left, r.right)).collect())
        }
    }
}

/// Где на отрезке from..to помещается виджет, не задевая занятого. Из нескольких мест берёт крайнее с нужной стороны.
pub fn free_spot(from: i32, to: i32, taken: &[(i32, i32)], width: i32, gap: i32, left_side: bool) -> Option<i32> {
    let mut taken: Vec<_> = taken.iter().copied().filter(|t| t.1 > from && t.0 < to).chain([(to, to)]).collect();
    taken.sort_unstable();
    let (mut at, mut spots) = (from, Vec::new());
    for (l, r) in taken {
        if l - at >= width + 2 * gap {
            spots.push((at + gap, l - gap - width));
        }
        at = at.max(r);
    }
    if left_side {
        spots.first().map(|s| s.0)
    } else {
        spots.last().map(|s| s.1)
    }
}

/// Держит виджет на месте. Программы открываются и закрываются, просветы меняются,
/// поэтому переезжаем, только если место заняли или лучшее держится несколько проверок подряд.
#[derive(Default)]
pub struct Docker {
    /// Вид виджета (0 самый широкий) и его левый край.
    pub at: Option<(usize, i32)>,
    better: u32,
}

impl Docker {
    const PATIENCE: u32 = 4;

    pub fn update(&mut self, from: i32, to: i32, taken: &[(i32, i32)], widths: &[i32], gap: i32, left: bool) {
        let best =
            widths.iter().enumerate().find_map(|(n, &w)| free_spot(from, to, taken, w, gap, left).map(|x| (n, x)));
        let holds = self.at.is_some_and(|(n, x)| {
            let end = x + widths.get(n).copied().unwrap_or(i32::MAX / 2);
            x >= from && end <= to && taken.iter().all(|t| t.1 <= x || t.0 >= end)
        });
        let same = matches!((self.at, best), (Some(a), Some(b)) if a.0 == b.0 && (a.1 - b.1).abs() <= 4 * gap);
        self.better = if holds && !same { self.better + 1 } else { 0 };
        if !holds || self.better >= Self::PATIENCE {
            if !(holds && best.is_none()) {
                self.at = best;
            }
            self.better = 0;
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Foreground {
    Desktop,
    /// Полноэкранная программа на мониторе с панелью задач.
    Fullscreen,
    Other,
}

pub fn foreground(bar: Option<&Taskbar>) -> Foreground {
    unsafe {
        let hwnd = GetForegroundWindow();
        let mut buf = [0u16; 64];
        let n = GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32).max(0) as usize;
        if matches!(String::from_utf16_lossy(&buf[..n]).as_str(), "Progman" | "WorkerW") {
            return Foreground::Desktop;
        }
        let same = |a: RECT, b: RECT| (a.left, a.top, a.right, a.bottom) == (b.left, b.top, b.right, b.bottom);
        match (rect(hwnd), bar.and_then(|b| monitor(b.hwnd))) {
            (Some(w), Some(m)) if same(w, m) => Foreground::Fullscreen,
            _ => Foreground::Other,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Layer {
    Top,
    Bottom,
}

const KEEP: u32 = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;

pub fn set_layer(hwnd: HWND, layer: Layer) {
    unsafe {
        match layer {
            Layer::Top => SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, KEEP),
            Layer::Bottom => {
                SetWindowPos(hwnd, HWND_NOTOPMOST, 0, 0, 0, 0, KEEP);
                SetWindowPos(hwnd, HWND_BOTTOM, 0, 0, 0, 0, KEEP)
            }
        };
    }
}

/// Лежит ли окно над другим.
pub fn is_above(hwnd: HWND, other: HWND) -> bool {
    let mut h = unsafe { GetWindow(other, GW_HWNDPREV) };
    while !h.is_null() {
        if h == hwnd {
            return true;
        }
        h = unsafe { GetWindow(h, GW_HWNDPREV) };
    }
    false
}

pub fn place(hwnd: HWND, x: i32, y: i32, w: i32, h: i32) {
    let now = rect(hwnd);
    if now.is_none_or(|r| (r.left, r.top, r.right - r.left, r.bottom - r.top) != (x, y, w, h)) {
        unsafe { SetWindowPos(hwnd, HWND_TOPMOST, x, y, w, h, SWP_NOACTIVATE) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widget_shrinks_and_stays() {
        let (wide, tight) = ([(6, 158), (387, 1360)], [(6, 158), (343, 1404)]);
        let widths = [200, 130, 40];
        let mut d = Docker::default();
        let mut step = |taken: &[(i32, i32)]| {
            d.update(0, 1418, taken, &widths, 6, true);
            d.at
        };
        assert_eq!(step(&wide), Some((0, 164)));
        // Открыли программы: сжимаемся сразу, а не выпрыгиваем над панелью.
        assert_eq!(step(&tight), Some((1, 164)));
        // Просвет мелькнул: остаёмся как есть.
        assert_eq!(step(&wide), Some((1, 164)));
        assert_eq!(step(&tight), Some((1, 164)));
        // Просвет держится: расширяемся один раз.
        for _ in 0..3 {
            assert_eq!(step(&wide), Some((1, 164)));
        }
        assert_eq!(step(&wide), Some((0, 164)));
        assert_eq!(step(&[(0, 1418)]), None);
    }

    #[test]
    fn widget_avoids_buttons() {
        let icons = [(431, 1360), (6, 158)];
        assert_eq!(free_spot(0, 1418, &icons, 192, 6, false), Some(233));
        assert_eq!(free_spot(0, 1418, &icons, 192, 6, true), Some(164));
        // Мало значков: у часов тоже есть место.
        assert_eq!(free_spot(0, 1418, &[(431, 900)], 192, 6, false), Some(1220));
        assert_eq!(free_spot(0, 1418, &[(100, 1300)], 192, 6, false), None);
    }

    #[test]
    fn languages() {
        assert_eq!(language("uk"), "uk");
        assert!(["ru", "uk", "en"].contains(&language("system")));
    }
}
