//! Быстрый доступ: серверы, сайты и папки внутри сети. Проверка адреса, доступности и открытие.
use serde::{Deserialize, Serialize};
use std::{
    net::{TcpStream, ToSocketAddrs},
    os::windows::process::CommandExt,
    path::PathBuf,
    process::Command,
    time::Duration,
};
use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};

const CREATE_NEW_CONSOLE: u32 = 0x10;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// Удалённый рабочий стол.
    Rdp,
    Web,
    Folder,
    Ssh,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Shortcut {
    pub name: String,
    pub kind: Kind,
    pub target: String,
}

const BAD_HOST: &str = "Проверьте адрес: нужно имя сервера или IP, без пробелов";

fn host_ok(h: &str) -> bool {
    h.starts_with(|c: char| c.is_alphanumeric()) && h.chars().all(|c| c.is_alphanumeric() || ".-_".contains(c))
}

/// Делит `сервер[:порт]`.
fn host_port(s: &str, default: u16) -> Result<(&str, u16), String> {
    let (host, port) = match s.rsplit_once(':') {
        Some((h, p)) => (h, p.parse().ok().filter(|p| *p > 0).ok_or("Порт должен быть от 1 до 65535")?),
        None => (s, default),
    };
    if host_ok(host) { Ok((host, port)) } else { Err(BAD_HOST.into()) }
}

/// Открывает адрес программой, назначенной в Windows.
pub fn shell_open(target: &str) {
    let target: Vec<u16> = target.encode_utf16().chain([0]).collect();
    let null = std::ptr::null;
    unsafe { ShellExecuteW(std::ptr::null_mut(), null(), target.as_ptr(), null(), null(), SW_SHOWNORMAL) };
}

fn system32(file: &str) -> PathBuf {
    PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into())).join("System32").join(file)
}

impl Shortcut {
    /// Приводит введённое к одному виду и отсекает всё, что не похоже на адрес.
    pub fn checked(&self) -> Result<Shortcut, String> {
        let mut target = self.target.trim().to_string();
        if target.is_empty() || target.len() > 1000 || target.chars().any(|c| c.is_control() || "\"<>|*^`".contains(c)) {
            return Err("Введите адрес".into());
        }
        match self.kind {
            Kind::Web if !target.contains("://") => target.insert_str(0, "http://"),
            Kind::Folder => {
                target = format!(r"\\{}", target.replace('/', r"\").trim_matches('\\'));
            }
            _ => {}
        }
        let mut s = Shortcut { name: self.name.trim().chars().filter(|c| !c.is_control()).take(60).collect(), target, ..*self };
        let (host, _) = s.endpoint()?;
        if s.name.is_empty() {
            s.name = host;
        }
        Ok(s)
    }

    /// Куда стучаться, чтобы узнать, отвечает ли сервер.
    pub fn endpoint(&self) -> Result<(String, u16), String> {
        let t = self.target.as_str();
        let (host, port) = match self.kind {
            Kind::Rdp => host_port(t, 3389)?,
            Kind::Ssh => {
                let (user, rest) = t.split_once('@').unwrap_or(("x", t));
                if !host_ok(user) {
                    return Err("Проверьте имя пользователя".into());
                }
                host_port(rest, 22)?
            }
            Kind::Folder => {
                let host = t.strip_prefix(r"\\").and_then(|t| t.split('\\').next()).unwrap_or("");
                if t.contains('?') || t.contains(':') || !host_ok(host) {
                    return Err(BAD_HOST.into());
                }
                (host, 445)
            }
            Kind::Web => {
                let (rest, port) = match (t.strip_prefix("http://"), t.strip_prefix("https://")) {
                    (Some(r), _) => (r, 80),
                    (_, Some(r)) => (r, 443),
                    _ => return Err("Адрес сайта должен начинаться с http:// или https://".into()),
                };
                if t.contains(char::is_whitespace) {
                    return Err(BAD_HOST.into());
                }
                host_port(rest.split(['/', '?', '#']).next().unwrap_or(""), port)?
            }
        };
        Ok((host.to_string(), port))
    }

    pub fn answers(&self) -> bool {
        let Ok(at) = self.endpoint() else { return false };
        at.to_socket_addrs()
            .is_ok_and(|list| list.take(2).any(|a| TcpStream::connect_timeout(&a, Duration::from_millis(1500)).is_ok()))
    }

    pub fn open(&self) -> Result<(), String> {
        let (host, port) = self.endpoint()?;
        let fail = |e: std::io::Error| format!("Не удалось открыть: {e}");
        match self.kind {
            Kind::Web => shell_open(&self.target),
            // Косая черта в конце: открыть как папку, даже если это имя программы.
            Kind::Folder => shell_open(&format!(r"{}\", self.target)),
            Kind::Rdp => {
                Command::new(system32("mstsc.exe")).arg(format!("/v:{host}:{port}")).spawn().map_err(fail)?;
            }
            Kind::Ssh => {
                let user = self.target.split_once('@').map(|(u, _)| format!("{u}@")).unwrap_or_default();
                Command::new(system32(r"OpenSSH\ssh.exe"))
                    .args(["-p", &port.to_string(), &format!("{user}{host}")])
                    .creation_flags(CREATE_NEW_CONSOLE)
                    .spawn()
                    .map_err(fail)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(kind: Kind, target: &str) -> Result<(String, (String, u16)), String> {
        let s = Shortcut { name: String::new(), kind, target: target.into() }.checked()?;
        let at = s.endpoint()?;
        Ok((s.target, at))
    }

    #[test]
    fn normalizes_targets() {
        let at = |h: &str, p| (h.to_string(), p);
        assert_eq!(check(Kind::Rdp, " srv-1 ").unwrap(), ("srv-1".into(), at("srv-1", 3389)));
        assert_eq!(check(Kind::Rdp, "10.0.0.5:3390").unwrap().1, at("10.0.0.5", 3390));
        assert_eq!(check(Kind::Web, "wiki.local/x?a=1").unwrap(), ("http://wiki.local/x?a=1".into(), at("wiki.local", 80)));
        assert_eq!(check(Kind::Web, "https://a.local:8443").unwrap().1, at("a.local", 8443));
        assert_eq!(check(Kind::Folder, "//nas/общая папка/").unwrap(), (r"\\nas\общая папка".into(), at("nas", 445)));
        assert_eq!(check(Kind::Ssh, "root@10.0.0.1").unwrap().1, at("10.0.0.1", 22));
    }

    #[test]
    fn refuses_tricks() {
        for (kind, t) in [
            (Kind::Rdp, "srv /admin"),
            (Kind::Rdp, "-x"),
            (Kind::Rdp, "srv:0"),
            (Kind::Web, "file:///c:/windows/notepad.exe"),
            (Kind::Web, "javascript://x"),
            (Kind::Web, ""),
            (Kind::Folder, r"\\?\c:\windows"),
            (Kind::Folder, r"\\.\pipe"),
            (Kind::Folder, r"c:\windows"),
            (Kind::Ssh, "-oProxyCommand=calc@host"),
            (Kind::Ssh, "root@-host"),
        ] {
            assert!(check(kind, t).is_err(), "{t}");
        }
    }
}
