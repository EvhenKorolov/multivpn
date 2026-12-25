//! Поиск профилей OpenVPN Connect и OpenVPN Community, разбор файлов .ovpn.
use crate::net::{parse_route, Net};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{hash_map::DefaultHasher, BTreeSet, HashSet},
    fs,
    hash::{Hash, Hasher},
    io::Write,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Connect,
    Community,
    Imported,
}

#[derive(Clone, Debug, Serialize)]
pub struct Profile {
    /// Путь к файлу: уникален и не меняется между запусками.
    pub id: String,
    pub name: String,
    pub source: Source,
    pub remotes: Vec<String>,
    pub needs_login: bool,
    pub username: String,
    /// Отпечаток клиентского сертификата. Одинаковый у двух профилей означает,
    /// что сервер может считать их одним клиентом.
    pub identity: Option<String>,
    #[serde(skip)]
    pub path: PathBuf,
    #[serde(skip)]
    pub routes: Vec<Net>,
    #[serde(skip)]
    pub full_tunnel: bool,
    #[serde(skip)]
    pub compat: Vec<String>,
}

#[derive(Default, Debug)]
struct Parsed {
    remotes: Vec<String>,
    needs_login: bool,
    identity: Option<String>,
    routes: Vec<Net>,
    full_tunnel: bool,
    cipher: Option<String>,
    data_ciphers: bool,
}

fn parse(text: &str) -> Parsed {
    let mut p = Parsed::default();
    let mut block: Option<String> = None;
    let mut cert = String::new();
    for line in text.trim_start_matches('\u{feff}').lines().map(str::trim) {
        if let Some(name) = &block {
            if line.strip_prefix("</").and_then(|s| s.strip_suffix('>')) == Some(name) {
                block = None;
            } else if name == "cert" {
                cert.push_str(line);
                cert.push('\n');
            }
            continue;
        }
        if line.is_empty() || line.starts_with(['#', ';']) {
            continue;
        }
        if let Some(tag) = line.strip_prefix('<').and_then(|s| s.strip_suffix('>')) {
            // <connection> содержит обычные директивы, остальные блоки это данные.
            if tag != "connection" && !tag.starts_with('/') {
                p.needs_login |= tag == "auth-user-pass";
                block = Some(tag.to_string());
            }
            continue;
        }
        let w: Vec<&str> = line.split_whitespace().take_while(|w| !w.starts_with(['#', ';'])).collect();
        match w.as_slice() {
            ["remote", host] => p.remotes.push(host.to_string()),
            ["remote", host, port, ..] => p.remotes.push(format!("{host}:{port}")),
            ["auth-user-pass", ..] => p.needs_login = true,
            ["route", args @ ..] => {
                if let Some(n) = parse_route(args).filter(|n| !p.routes.contains(n)) {
                    p.routes.push(n);
                }
            }
            ["redirect-gateway", ..] => p.full_tunnel = true,
            ["cipher", c] => p.cipher = Some(c.to_uppercase()),
            ["data-ciphers" | "ncp-ciphers", ..] => p.data_ciphers = true,
            _ => {}
        }
    }
    let pem: String = cert
        .split("-----BEGIN CERTIFICATE-----")
        .nth(1)
        .and_then(|s| s.split("-----END").next())
        .unwrap_or("")
        .split_whitespace()
        .collect();
    if !pem.is_empty() {
        let mut h = DefaultHasher::new();
        pem.hash(&mut h);
        p.identity = Some(format!("{:016x}", h.finish()));
    }
    p
}

/// OpenVPN 2.6+ игнорирует `cipher` при согласовании и не предлагает серверу CBC.
/// Старые серверы после этого молча обрывают рукопожатие, поэтому добавляем шифр
/// из профиля в список. OpenVPN Connect предлагает его сам.
fn compat_args(p: &Parsed) -> Vec<String> {
    const MODERN: [&str; 3] = ["AES-256-GCM", "AES-128-GCM", "CHACHA20-POLY1305"];
    match &p.cipher {
        Some(c)
            if !p.data_ciphers
                && !MODERN.contains(&c.as_str())
                && c != "NONE"
                && c.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '-') =>
        {
            vec![
                "--data-ciphers".into(),
                format!("{}:{c}", MODERN.join(":")),
                "--data-ciphers-fallback".into(),
                c.clone(),
            ]
        }
        _ => vec![],
    }
}

fn load_file(path: &Path, source: Source, name: Option<String>, username: String) -> Option<Profile> {
    let text = String::from_utf8_lossy(&fs::read(path).ok()?).into_owned();
    let parsed = parse(&text);
    if parsed.remotes.is_empty() {
        return None;
    }
    let compat = compat_args(&parsed);
    let stem = || path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    Some(Profile {
        id: path.to_string_lossy().into_owned(),
        name: name.filter(|n| !n.trim().is_empty()).unwrap_or_else(stem),
        source,
        remotes: parsed.remotes,
        needs_login: parsed.needs_login,
        username,
        identity: parsed.identity,
        path: path.to_path_buf(),
        routes: parsed.routes,
        full_tunnel: parsed.full_tunnel,
        compat,
    })
}

fn ovpn_files(dir: &Path, depth: u32, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    let mut paths: Vec<_> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();
    for p in paths {
        if p.is_dir() {
            if depth > 0 {
                ovpn_files(&p, depth - 1, out);
            }
        } else if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("ovpn")) {
            out.push(p);
        }
    }
}

/// Имена профилей Connect лежат в config.json: это JSON со строками, внутри которых снова JSON.
fn connect_meta(dir: &Path) -> Value {
    let nested = |v: &Value| v.as_str().and_then(|s| serde_json::from_str::<Value>(s).ok());
    fs::read_to_string(dir.join("config.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| nested(&v["persist:root"]))
        .and_then(|v| nested(&v["status"]))
        .map(|v| v["profiles"].clone())
        .unwrap_or(Value::Null)
}

fn connect_profiles(dir: &Path) -> Vec<Profile> {
    let meta = connect_meta(dir);
    let mut files = vec![];
    ovpn_files(&dir.join("profiles"), 0, &mut files);
    files
        .iter()
        .filter_map(|path| {
            let m = &meta[path.file_stem()?.to_string_lossy().as_ref()];
            let name = m["profileDisplayName"].as_str().map(String::from);
            load_file(path, Source::Connect, name, m["username"].as_str().unwrap_or("").into())
        })
        .collect()
}

fn community_dirs() -> Vec<PathBuf> {
    use winreg::{enums::*, RegKey};
    let reg = |root, key: &str| {
        RegKey::predef(root).open_subkey(key).and_then(|k| k.get_value::<String, _>("config_dir")).ok()
    };
    let mut dirs = vec![];
    if let Some(home) = std::env::var_os("USERPROFILE") {
        dirs.push(PathBuf::from(home).join("OpenVPN").join("config"));
    }
    dirs.extend(reg(HKEY_CURRENT_USER, "SOFTWARE\\OpenVPN-GUI").map(PathBuf::from));
    dirs.extend(reg(HKEY_LOCAL_MACHINE, "SOFTWARE\\OpenVPN").map(PathBuf::from));
    dirs
}

/// Один и тот же профиль часто импортирован и в Connect, и в Community. Повторы между
/// источниками прячем, а внутри одного источника показываем всё, как в самом клиенте.
fn merge(groups: Vec<Vec<Profile>>) -> Vec<Profile> {
    let key = |p: &Profile| (p.identity.clone(), p.remotes.iter().cloned().collect::<BTreeSet<_>>());
    let mut seen = HashSet::new();
    let mut out = vec![];
    for group in groups {
        let fresh: Vec<_> = group.into_iter().filter(|p| !seen.contains(&key(p))).collect();
        seen.extend(fresh.iter().map(key));
        out.extend(fresh);
    }
    out
}

pub fn discover(imported: &[PathBuf]) -> Vec<Profile> {
    let connect = std::env::var_os("APPDATA")
        .map(|d| connect_profiles(&PathBuf::from(d).join("OpenVPN Connect")))
        .unwrap_or_default();
    let mut files = vec![];
    for dir in community_dirs() {
        ovpn_files(&dir, 3, &mut files);
    }
    let mut unique = HashSet::new();
    files.retain(|f| unique.insert(f.to_string_lossy().to_lowercase()));
    let load = |files: &[PathBuf], source| -> Vec<Profile> {
        files.iter().filter_map(|f| load_file(f, source, None, String::new())).collect()
    };
    // Добавленные вручную не прячем: пользователь выбрал их сам.
    let mut all = merge(vec![connect, load(&files, Source::Community)]);
    let known: HashSet<String> = all.iter().map(|p| p.id.to_lowercase()).collect();
    all.extend(load(imported, Source::Imported).into_iter().filter(|p| !known.contains(&p.id.to_lowercase())));
    all
}

/// Поля формы «Вручную».
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Manual {
    pub server: String,
    pub port: u16,
    pub tcp: bool,
    pub login: bool,
    pub ca: String,
    pub cert: String,
    pub key: String,
    /// tls-crypt, tls-crypt-v2 или tls-auth
    pub tls_kind: String,
    pub tls: String,
}

/// Собирает текст профиля. Поля не должны уметь добавлять в него свои директивы.
pub fn compose(m: &Manual) -> Result<String, String> {
    let server = m.server.trim();
    if server.is_empty() || !server.chars().all(|c| c.is_alphanumeric() || ".-:".contains(c)) {
        return Err("Укажите адрес сервера без пробелов и порта".into());
    }
    if m.port == 0 {
        return Err("Порт должен быть от 1 до 65535".into());
    }
    let mut out = format!(
        "client\ndev tun\nproto {}\nremote {server} {}\nnobind\npersist-key\npersist-tun\nremote-cert-tls server\n",
        if m.tcp { "tcp" } else { "udp" },
        m.port
    );
    if m.login {
        out.push_str("auth-user-pass\n");
    }
    let mut block = |tag: &str, text: &str| -> Result<(), String> {
        let text = text.trim();
        if text.is_empty() {
            return Ok(());
        }
        if !text.contains("-----BEGIN ") || !text.contains("-----END ") || text.contains("</") {
            return Err("Сертификаты и ключи вставляйте целиком, со строками BEGIN и END".into());
        }
        out.push_str(&format!("<{tag}>\n{text}\n</{tag}>\n"));
        Ok(())
    };
    if m.ca.trim().is_empty() {
        return Err("Нужен сертификат CA: по нему проверяется сервер".into());
    }
    if m.cert.trim().is_empty() != m.key.trim().is_empty() {
        return Err("Сертификат клиента и его ключ нужны вместе".into());
    }
    if m.cert.trim().is_empty() && !m.login {
        return Err("Включите вход по логину или добавьте сертификат клиента с ключом".into());
    }
    block("ca", &m.ca)?;
    block("cert", &m.cert)?;
    block("key", &m.key)?;
    let kind = match m.tls_kind.as_str() {
        "tls-auth" => "tls-auth",
        "tls-crypt-v2" => "tls-crypt-v2",
        _ => "tls-crypt",
    };
    block(kind, &m.tls)?;
    if kind == "tls-auth" && !m.tls.trim().is_empty() {
        out.push_str("key-direction 1\n");
    }
    Ok(out)
}

/// Название, которое годится для имени файла.
pub fn clean_name(name: &str) -> String {
    let safe = name.trim().chars().map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { '_' } else { c });
    safe.take(80).collect::<String>().trim_matches([' ', '.']).to_string()
}

/// Сохраняет профиль, созданный в программе, и возвращает путь к нему.
pub fn create(dir: &Path, name: &str, text: &str) -> Result<PathBuf, String> {
    if parse(text).remotes.is_empty() {
        return Err(NO_REMOTE.into());
    }
    let clean = clean_name(name);
    if clean.is_empty() {
        return Err("Введите название профиля".into());
    }
    let fail = |e: std::io::Error| format!("Не удалось сохранить профиль: {e}");
    fs::create_dir_all(dir).map_err(fail)?;
    let mut path = dir.join(format!("{clean}.ovpn"));
    for n in 2.. {
        // create_new не даёт затереть другой профиль с тем же названием.
        match fs::File::options().write(true).create_new(true).open(&path) {
            Ok(mut f) => {
                f.write_all(text.as_bytes()).map_err(fail)?;
                return Ok(path);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && n < 100 => {
                path = dir.join(format!("{clean} ({n}).ovpn"));
            }
            Err(e) => return Err(fail(e)),
        }
    }
    unreachable!()
}

const NO_REMOTE: &str = "В файле нет адреса сервера (строки remote). Это не клиентский профиль OpenVPN.";

/// Проверка файла перед импортом.
pub fn validate(path: &Path) -> Result<(), String> {
    load_file(path, Source::Imported, None, String::new()).map(|_| ()).ok_or_else(|| NO_REMOTE.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "client\r\nproto tcp\nremote a.example 1194\nremote b.example 1194 # backup\ncipher AES-256-CBC\nauth-user-pass\nroute 192.168.77.0 255.255.255.0\nroute 192.168.77.0 255.255.255.0\n<ca>\nremote fake 1\n</ca>\n<cert>\nCertificate: text\n-----BEGIN CERTIFICATE-----\nAAAA\nBBBB\n-----END CERTIFICATE-----\n</cert>\n";

    #[test]
    fn parses_profile() {
        let p = parse(SAMPLE);
        assert_eq!(p.remotes, ["a.example:1194", "b.example:1194"]);
        assert!(p.needs_login && !p.full_tunnel);
        assert_eq!(p.routes.len(), 1);
        assert_eq!(
            p.identity,
            parse("<cert>\n-----BEGIN CERTIFICATE-----\nAAAABBBB\n-----END CERTIFICATE-----\n</cert>").identity
        );
    }

    #[test]
    fn composes_manual_profile() {
        let pem = "-----BEGIN X-----\nAA\n-----END X-----";
        let good = || Manual {
            server: "vpn.example".into(),
            port: 1194,
            login: true,
            ca: pem.into(),
            tls_kind: "tls-auth".into(),
            tls: pem.into(),
            ..Default::default()
        };
        let text = compose(&good()).unwrap();
        let p = parse(&text);
        assert_eq!(p.remotes, ["vpn.example:1194"]);
        assert!(p.needs_login && text.contains("key-direction 1") && text.contains("proto udp"));
        for bad in [
            Manual { server: "a\nup evil".into(), ..good() },
            Manual { port: 0, ..good() },
            Manual { ca: String::new(), ..good() },
            Manual { ca: format!("{pem}\n</ca>\nup evil"), ..good() },
            Manual { cert: pem.into(), ..good() },
            Manual { login: false, ..good() },
        ] {
            assert!(compose(&bad).is_err());
        }
    }

    #[test]
    fn creates_without_overwriting() {
        let dir = std::env::temp_dir().join(format!("multivpn-test-{}", std::process::id()));
        let a = create(&dir, " ../Офис: 1 ", "remote a 1").unwrap();
        let b = create(&dir, " ../Офис: 1 ", "remote b 1").unwrap();
        assert!(a != b && a.parent() == Some(&dir) && b.parent() == Some(&dir));
        assert!(fs::read_to_string(&a).unwrap().contains("remote a"));
        assert!(create(&dir, "x", "client").is_err() && create(&dir, " . ", "remote a 1").is_err());
        fs::remove_file(a).unwrap();
        fs::remove_file(b).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn connection_blocks() {
        let p = parse(
            "<connection>\nremote x 1\n</connection>\n<connection>\nremote y 2 udp\n</connection>\nauth-user-pass",
        );
        assert_eq!(p.remotes, ["x:1", "y:2"]);
        assert!(p.needs_login);
    }

    #[test]
    fn legacy_cipher_is_offered() {
        assert_eq!(compat_args(&parse(SAMPLE))[3], "AES-256-CBC");
        assert!(compat_args(&parse("cipher AES-256-GCM")).is_empty());
        assert!(compat_args(&parse("cipher AES-256-CBC\ndata-ciphers AES-256-CBC")).is_empty());
    }

    #[test]
    fn merges_only_across_sources() {
        let p = |id: &str, source| {
            let parsed = parse(SAMPLE);
            Profile {
                id: id.into(),
                name: id.into(),
                source,
                remotes: parsed.remotes,
                needs_login: true,
                username: String::new(),
                identity: parsed.identity,
                path: id.into(),
                routes: vec![],
                full_tunnel: false,
                compat: vec![],
            }
        };
        let out = merge(vec![vec![p("1", Source::Connect), p("2", Source::Connect)], vec![p("3", Source::Community)]]);
        assert_eq!(out.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), ["1", "2"]);
    }
}
