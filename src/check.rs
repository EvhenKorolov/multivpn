//! Проверка скорости: замер линии через speed.cloudflare.com. Запускается только по кнопке.
use crate::App;
use multivpn_core::{health, network};
use reqwest::blocking::{Body, Client};
use serde::Serialize;
use std::{
    io::{self, Read},
    net::{SocketAddr, TcpStream, ToSocketAddrs},
    sync::{
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager as _};

const HOST: &str = "speed.cloudflare.com";
const WINDOW: Duration = Duration::from_secs(6);
/// Разгон TCP в расчёт не берём.
const WARMUP: Duration = Duration::from_millis(1500);
const DOWN_LIMIT: u64 = 200_000_000;
const UP_LIMIT: u64 = 100_000_000;

#[derive(Serialize)]
pub struct Line {
    /// Мбит/с.
    down: f64,
    up: f64,
    /// Задержка в покое и под нагрузкой, мс.
    idle: Option<f64>,
    loaded: Option<f64>,
    link: Option<network::Link>,
    /// id сети, если интернет сейчас идёт через VPN.
    through: Option<String>,
}

#[derive(Clone, Serialize)]
struct Progress {
    stage: &'static str,
    value: f64,
}

static BUSY: AtomicBool = AtomicBool::new(false);

#[tauri::command(async)]
pub fn check_line(app: AppHandle) -> Result<Line, String> {
    if BUSY.swap(true, Relaxed) {
        return Err("Проверка уже идёт".into());
    }
    // Свой поток: блокирующий HTTP-клиент нельзя создавать внутри среды tokio.
    let done = thread::spawn(move || run(&app)).join();
    BUSY.store(false, Relaxed);
    done.unwrap_or_else(|_| Err("Не удалось измерить скорость".into()))
}

fn run(app: &AppHandle) -> Result<Line, String> {
    let offline = "Нет связи с сервером замера speed.cloudflare.com";
    #[allow(deprecated)]
    // Обновления ставят того же поставщика шифрования, повторная установка безвредна.
    let _ = rustls::crypto::ring::default_provider().install_default();
    let tell = |stage, value| drop(app.emit("line", Progress { stage, value }));
    tell("ping", 0.0);
    let at = (HOST, 443).to_socket_addrs().ok().and_then(|mut l| l.next()).ok_or(offline)?;
    let from = health::path_to(at.ip());
    let through = from.map(|ip| ip.to_string()).and_then(|ip| {
        app.state::<App>().manager.snapshot().sessions.into_iter().find(|s| s.ip == ip).map(|s| s.id)
    });
    let mut idle: Vec<f64> = (0..8).filter_map(|_| reach(at)).collect();
    if idle.is_empty() {
        return Err(offline.into());
    }
    let mut loaded = vec![];
    let down = flow(4, at, &mut loaded, &|v| tell("down", v), &download);
    let up = flow(3, at, &mut loaded, &|v| tell("up", v), &upload);
    if down == 0.0 && up == 0.0 {
        return Err(offline.into());
    }
    Ok(Line { down, up, idle: median(&mut idle), loaded: median(&mut loaded), link: from.and_then(network::link), through })
}

/// Время установки соединения, это один обмен с сервером.
fn reach(at: SocketAddr) -> Option<f64> {
    let start = Instant::now();
    TcpStream::connect_timeout(&at, Duration::from_millis(1500)).ok()?;
    Some(start.elapsed().as_secs_f64() * 1000.0)
}

fn median(v: &mut [f64]) -> Option<f64> {
    v.sort_by(f64::total_cmp);
    v.get(v.len() / 2).copied()
}

/// Скорость по отметкам (секунды, байты): без разгона, если замер был достаточно долгим.
fn speed(marks: &[(f64, u64)]) -> f64 {
    let Some(&(end, total)) = marks.last() else { return 0.0 };
    let warm = WARMUP.as_secs_f64();
    let &(from, skipped) = marks.iter().find(|m| m.0 >= warm && end - m.0 >= 1.0).unwrap_or(&(0.0, 0));
    if end <= from { 0.0 } else { (total - skipped) as f64 * 8.0 / 1e6 / (end - from) }
}

type Work = dyn Fn(&Client, &Arc<AtomicU64>, Instant) -> Option<()> + Sync;

/// Нагружает линию в несколько потоков и заодно меряет, как при этом растёт задержка.
fn flow(threads: usize, at: SocketAddr, loaded: &mut Vec<f64>, tell: &dyn Fn(f64), work: &Work) -> f64 {
    let (bytes, left) = (Arc::new(AtomicU64::new(0)), AtomicUsize::new(threads));
    let (start, mut marks) = (Instant::now(), vec![]);
    let end = start + WINDOW;
    thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                let client = Client::builder()
                    .user_agent(concat!("MultiVPN/", env!("CARGO_PKG_VERSION")))
                    .connect_timeout(Duration::from_secs(4))
                    .timeout(WINDOW + Duration::from_secs(2))
                    .build();
                if let Ok(c) = client {
                    while Instant::now() < end && work(&c, &bytes, end).is_some() {}
                }
                left.fetch_sub(1, Relaxed);
            });
        }
        let probe = s.spawn(|| {
            let mut out = vec![];
            thread::sleep(WARMUP);
            while Instant::now() < end && left.load(Relaxed) > 0 {
                out.extend(reach(at));
                thread::sleep(Duration::from_millis(250));
            }
            out
        });
        while Instant::now() < end && left.load(Relaxed) > 0 {
            thread::sleep(Duration::from_millis(250));
            marks.push((start.elapsed().as_secs_f64(), bytes.load(Relaxed)));
            // На экране скорость за последнюю секунду.
            let (now, before) = (marks[marks.len() - 1], marks[marks.len().saturating_sub(5)]);
            if now.0 > before.0 {
                tell((now.1 - before.1) as f64 * 8.0 / 1e6 / (now.0 - before.0));
            }
        }
        loaded.extend(probe.join().unwrap_or_default());
    });
    speed(&marks)
}

/// None: больше качать не нужно, лимит исчерпан или сервер отказал.
fn download(c: &Client, bytes: &Arc<AtomicU64>, end: Instant) -> Option<()> {
    if bytes.load(Relaxed) >= DOWN_LIMIT {
        return None;
    }
    let mut r = c.get(format!("https://{HOST}/__down?bytes=25000000")).send().ok()?.error_for_status().ok()?;
    let mut buf = vec![0u8; 64 * 1024];
    while Instant::now() < end && bytes.load(Relaxed) < DOWN_LIMIT {
        match r.read(&mut buf).ok()? {
            0 => break,
            n => bytes.fetch_add(n as u64, Relaxed),
        };
    }
    Some(())
}

/// Нули для отправки. Считает прочитанное: излишек в буферах Windows набирается за время разгона.
struct Zeros {
    bytes: Arc<AtomicU64>,
    end: Instant,
}

impl Read for Zeros {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if Instant::now() >= self.end || self.bytes.load(Relaxed) >= UP_LIMIT {
            return Ok(0);
        }
        buf.fill(0);
        self.bytes.fetch_add(buf.len() as u64, Relaxed);
        Ok(buf.len())
    }
}

fn upload(c: &Client, bytes: &Arc<AtomicU64>, end: Instant) -> Option<()> {
    let body = Body::new(Zeros { bytes: bytes.clone(), end });
    c.post(format!("https://{HOST}/__up")).body(body).send().ok()?.error_for_status().ok()?;
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speed_skips_warmup() {
        // 1,5 с разгона почти без данных, потом ровно 10 Мбит/с.
        let marks: Vec<_> = (1..=24).map(|i| (i as f64 / 4.0, if i <= 6 { 0 } else { (i - 6) * 312_500 })).collect();
        assert!((speed(&marks) - 10.0).abs() < 0.01);
        assert_eq!(speed(&[]), 0.0);
        // Лимит трафика кончился за секунду: считаем по всему замеру.
        assert!((speed(&[(0.5, 50_000_000), (1.0, 125_000_000)]) - 1000.0).abs() < 0.01);
    }

    #[test]
    fn middle_value() {
        assert_eq!(median(&mut [30.0, 10.0, 20.0]), Some(20.0));
        assert_eq!(median(&mut []), None);
    }
}
