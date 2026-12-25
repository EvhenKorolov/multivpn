//! Проверка ядра без интерфейса.
//!   cargo run --example connect                      список профилей
//!   cargo run --example connect -- 20 имя1 имя2      подключить оба на 20 секунд
//! Вместо имени можно указать путь к файлу .ovpn.
use multivpn_core::{
    profiles, service,
    session::{Hooks, Manager},
};
use std::{
    path::PathBuf,
    thread::sleep,
    time::{Duration, Instant},
};

fn main() {
    println!("OpenVPN: {:?}", service::check());
    let mut args = std::env::args().skip(1);
    let secs = args.next().and_then(|s| s.parse::<u64>().ok());
    let names: Vec<String> = args.collect();
    let files: Vec<PathBuf> = names.iter().map(PathBuf::from).filter(|p| p.is_file()).collect();
    let list = profiles::discover(&files);
    let Some(secs) = secs else {
        for p in &list {
            println!("{:?}  {}  {:?}  логин: {}  cert: {:?}", p.source, p.name, p.remotes, p.needs_login, p.identity);
        }
        return;
    };
    let t = Instant::now();
    let manager = Manager::new(Hooks {
        changed: Box::new(|| {}),
        event: Box::new(move |_, e| {
            println!("{:5.1}с  ** {}: {} (обрыв {} мс)", t.elapsed().as_secs_f32(), e.kind, e.text, e.gap)
        }),
    });
    for p in list.into_iter().filter(|p| names.contains(&p.name) || names.contains(&p.id)) {
        manager.connect(p, false, true);
    }
    let mut last = String::new();
    while t.elapsed() < Duration::from_secs(secs) {
        sleep(Duration::from_millis(500));
        for v in manager.snapshot().sessions {
            let line = format!(
                "{:?} {} ip={} ping={} попытка={} offline={} err={:?} via={}",
                v.phase,
                v.step,
                v.ip,
                v.ping.is_some(),
                v.attempt,
                v.offline,
                v.error,
                v.ping_via
            );
            if line != last {
                println!("{:5.1}с  {line} {:?}", t.elapsed().as_secs_f32(), v.ping);
                last = line;
            }
        }
    }
    manager.disconnect_all();
    while manager.any_active() {
        sleep(Duration::from_millis(100));
    }
    for v in manager.snapshot().sessions {
        println!("итог: {:?} {:?}", v.phase, v.error);
    }
}
