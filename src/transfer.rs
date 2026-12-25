//! Перенос настроек на другой компьютер. Пароли в файл не попадают никогда,
//! сами профили с ключами попадают, только если их попросили.
use crate::{settings::*, shortcuts::Shortcut};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, path::Path};

const FORMAT: &str = "multivpn-settings";

#[derive(Serialize, Deserialize)]
pub struct Bundle {
    pub format: String,
    pub version: u32,
    #[serde(default)]
    pub prefs: Prefs,
    #[serde(default)]
    pub show_hotkey: Option<String>,
    #[serde(default)]
    pub profiles: Vec<Item>,
    /// Сеть -> номер профиля в `profiles` -> подключать или отключать.
    #[serde(default)]
    pub rules: BTreeMap<String, BTreeMap<usize, bool>>,
}

#[derive(Serialize, Deserialize)]
pub struct Item {
    pub name: String,
    #[serde(default)]
    pub options: ProfileOptions,
    #[serde(default)]
    pub shortcuts: Vec<Shortcut>,
    #[serde(default)]
    pub hotkey: Option<String>,
    /// Содержимое .ovpn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

/// `list`: id, название и текст профиля.
pub fn export(s: &Settings, list: Vec<(String, String, Option<String>)>) -> Bundle {
    let rules = s
        .rules
        .iter()
        .map(|(net, r)| {
            let by_number = list.iter().enumerate().filter_map(|(n, p)| Some((n, *r.get(&p.0)?))).collect();
            (net.clone(), by_number)
        })
        .collect();
    let profiles = list
        .into_iter()
        .map(|(id, name, text)| Item {
            name,
            options: s.profiles.get(&id).cloned().unwrap_or_default(),
            shortcuts: s.shortcuts.get(&id).cloned().unwrap_or_default(),
            hotkey: s.hotkeys.get(&id).cloned(),
            text,
        })
        .collect();
    let show_hotkey = s.hotkeys.get(SHOW_WINDOW).cloned();
    Bundle { format: FORMAT.into(), version: 1, prefs: s.prefs.clone(), show_hotkey, profiles, rules }
}

pub fn parse(text: &str) -> Result<Bundle, String> {
    match serde_json::from_str::<Bundle>(text.trim_start_matches('\u{feff}')) {
        Ok(b) if b.format == FORMAT && b.version == 1 => Ok(b),
        Ok(b) if b.format == FORMAT => Err("Файл создан более новой версией MultiVPN. Обновите программу.".into()),
        _ => Err("Это не файл настроек MultiVPN".into()),
    }
}

/// Записывает настройки. `ids`: какой профиль здесь соответствует каждому из файла.
pub fn apply(s: &mut Settings, b: Bundle, ids: &[Option<String>]) {
    s.prefs = b.prefs;
    if let Some(k) = b.show_hotkey {
        s.hotkeys.insert(SHOW_WINDOW.into(), k);
    }
    for (net, r) in b.rules {
        let rule = s.rules.entry(net).or_default();
        rule.extend(r.into_iter().filter_map(|(n, on)| Some((ids.get(n)?.clone()?, on))));
    }
    s.rules.retain(|_, r| !r.is_empty());
    for (item, id) in b.profiles.into_iter().zip(ids) {
        let Some(id) = id else { continue };
        s.hidden.retain(|h| h != id);
        s.profiles.insert(id.clone(), item.options);
        let links: Vec<_> = item.shortcuts.iter().filter_map(|l| l.checked().ok()).collect();
        if !links.is_empty() {
            s.shortcuts.insert(id.clone(), links);
        }
        if let Some(k) = item.hotkey {
            s.hotkeys.insert(id.clone(), k);
        }
    }
}

/// Профиль одним файлом: сертификаты и ключи из соседних файлов встраиваются, пароль убирается.
pub fn portable(path: &Path) -> Result<String, String> {
    let text = String::from_utf8_lossy(&fs::read(path).map_err(|e| e.to_string())?).into_owned();
    let dir = path.parent().unwrap_or(path);
    let mut out = String::new();
    let mut block: Option<String> = None;
    for line in text.trim_start_matches('\u{feff}').lines() {
        let t = line.trim();
        if let Some(name) = &block {
            let secret = name == "auth-user-pass";
            if t == format!("</{name}>") {
                block = None;
            }
            if !secret {
                out.push_str(line);
                out.push('\n');
            }
            continue;
        }
        if let Some(tag) = t.strip_prefix('<').and_then(|s| s.strip_suffix('>')) {
            if tag != "connection" && !tag.starts_with('/') {
                block = Some(tag.to_string());
                if tag == "auth-user-pass" {
                    out.push_str("auth-user-pass\n");
                    continue;
                }
            }
        }
        let (word, rest) = t.split_once(char::is_whitespace).unwrap_or((t, ""));
        let rest = rest.trim();
        match word {
            "auth-user-pass" => out.push_str("auth-user-pass\n"),
            // Файл с паролем ключа.
            "askpass" => {}
            "config" => return Err("профиль ссылается на другой файл".into()),
            "pkcs12" => return Err("ключ в формате PKCS12 не переносится".into()),
            "ca" | "cert" | "key" | "tls-auth" | "tls-crypt" | "tls-crypt-v2" | "crl-verify" if !rest.is_empty() && rest != "[inline]" => {
                let (file, tail) = match rest.strip_prefix('"').and_then(|r| r.split_once('"')) {
                    Some((f, tail)) => (f, tail.trim()),
                    None => rest.split_once(char::is_whitespace).map_or((rest, ""), |(f, t)| (f, t.trim())),
                };
                let body = fs::read_to_string(dir.join(file.replace("\\\\", "\\"))).map_err(|e| format!("{file}: {e}"))?;
                out.push_str(&format!("<{word}>\n{}\n</{word}>\n", body.trim()));
                if word == "tls-auth" && matches!(tail, "0" | "1") {
                    out.push_str(&format!("key-direction {tail}\n"));
                }
            }
            _ => {
                out.push_str(line);
                out.push('\n');
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shortcuts::Kind;

    #[test]
    fn no_passwords_leave() {
        let dir = std::env::temp_dir().join(format!("multivpn-move-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("my ca.crt"), "CADATA").unwrap();
        let p = dir.join("a.ovpn");
        fs::write(&p, "client\nremote a 1\nauth-user-pass login.txt\naskpass k.txt\nca \"my ca.crt\"\n<auth-user-pass>\nbob\nqwerty\n</auth-user-pass>\n<key>\nKEYDATA\n</key>\n").unwrap();
        let t = portable(&p).unwrap();
        fs::remove_dir_all(&dir).unwrap();
        assert!(t.contains("<ca>\nCADATA\n</ca>") && t.contains("KEYDATA") && t.contains("remote a 1"));
        assert!(!t.contains("qwerty") && !t.contains("bob") && !t.contains("login.txt") && !t.contains("askpass"));
    }

    #[test]
    fn moves_between_computers() {
        let mut a = Settings::default();
        let link = Shortcut { name: "Сервер".into(), kind: Kind::Rdp, target: "srv".into() };
        a.shortcuts.insert("c:\\1".into(), vec![link.clone()]);
        a.hotkeys.insert("c:\\1".into(), "Ctrl+Alt+Digit1".into());
        a.rules.insert("Дом".into(), [("c:\\1".to_string(), true), ("c:\\2".to_string(), false)].into());
        a.prefs.theme = "dark".into();
        let list = vec![("c:\\1".into(), "Один".into(), None), ("c:\\2".into(), "Два".into(), None)];
        let text = serde_json::to_string(&export(&a, list)).unwrap();
        assert!(!text.contains("c:"));

        let mut b = Settings::default();
        // Второго профиля на новом компьютере нет.
        apply(&mut b, parse(&text).unwrap(), &[Some("d:\\x".into()), None]);
        assert_eq!(b.shortcuts["d:\\x"], [link]);
        assert_eq!(b.hotkeys["d:\\x"], "Ctrl+Alt+Digit1");
        assert_eq!(b.rules["Дом"], [("d:\\x".to_string(), true)].into());
        assert_eq!(b.prefs.theme, "dark");
        assert!(parse("{}").is_err() && parse(&text.replace("\"version\":1", "\"version\":2")).is_err());
    }
}
