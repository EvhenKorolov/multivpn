//! Одно подключение = один процесс openvpn.exe + поток, который говорит с ним
//! через management interface. Менеджер держит сколько угодно таких сессий.
use crate::{
    health::{nearest_hop, path_to, ping, Probe, Via, Watch},
    net::{parse_push, Net, Pushed},
    profiles::Profile,
    secrets, service,
    settings::data_dir,
    stats::{Event, History, Sample, Stats},
};
use serde::Serialize;
use std::{
    collections::{BTreeMap, HashMap, HashSet, VecDeque},
    fs,
    io::{BufRead, BufReader, ErrorKind, Write},
    net::{IpAddr, Ipv4Addr, TcpListener, TcpStream},
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, MutexGuard,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const LOG_LINES: usize = 2000;
const STOP_TIMEOUT: Duration = Duration::from_secs(8);
/// Столько openvpn может молчать при поднятом туннеле (счётчики приходят раз в секунду).
const SILENCE_READS: u32 = 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    Connecting,
    Connected,
    Reconnecting,
    Disconnecting,
    Failed,
    Idle,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Prompt {
    /// `Auth` или `Private Key`, как называет их сам OpenVPN.
    pub kind: String,
    pub needs_username: bool,
    pub username: String,
    pub challenge: Option<String>,
    pub echo: bool,
    pub failed: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct View {
    pub id: String,
    pub phase: Phase,
    /// Этап подключения в терминах OpenVPN: RESOLVE, AUTH, GET_CONFIG...
    pub step: String,
    pub ip: String,
    pub server: String,
    pub since: Option<u64>,
    pub rx: u64,
    pub tx: u64,
    pub nets: Vec<String>,
    pub dns: Vec<String>,
    pub full_tunnel: bool,
    pub error: Option<String>,
    pub prompt: Option<Prompt>,
    /// Почему туннель сейчас перезапускается.
    pub reason: Option<String>,
    pub down_since: Option<u64>,
    pub attempt: u32,
    /// Когда будет следующая попытка, мс.
    pub retry_at: Option<u64>,
    /// Нет сети вообще: дело не в сервере.
    pub offline: bool,
    pub ping: Option<f32>,
    /// Раньше отвечали, а сейчас нет: потерянный пакет.
    pub ping_lost: bool,
    /// До чего измерена задержка: gateway, server, near или пусто.
    pub ping_via: &'static str,
    /// Шифрует драйвер в ядре Windows, а не процесс openvpn.
    pub fast: bool,
    /// Шифр данных, как его назвал OpenVPN.
    pub cipher: String,
    pub tcp: bool,
}

#[derive(Serialize)]
pub struct Conflict {
    pub a: String,
    pub b: String,
    pub net: String,
}

#[derive(Serialize)]
pub struct Snapshot {
    pub sessions: Vec<View>,
    pub conflicts: Vec<Conflict>,
}

struct Inner {
    view: View,
    nets: Vec<Net>,
    /// Последний ответ сервера с настройками, возможно ещё не весь.
    push: Pushed,
    log: VecDeque<String>,
    writer: Option<TcpStream>,
    /// Команды, ждущие отправки: openvpn путает их, если прислать пачкой.
    queue: VecDeque<String>,
    /// Команда, на которую ещё нет ответа.
    awaiting: Option<String>,
    stop: Option<Instant>,
    /// Введённые в этой сессии данные, чтобы не спрашивать при переподключении.
    creds: HashMap<String, (String, String)>,
    save: HashSet<String>,
    rejected: HashSet<String>,
    gateway: Option<Ipv4Addr>,
    keepalive: Option<u64>,
    /// Был ли туннель хоть раз поднят. Если да, держим его до явного отключения.
    established: bool,
    /// Поднимался ли туннель в текущем процессе openvpn.
    came_up: bool,
    /// Попытка идёт через драйвер.
    offload: bool,
    claim: Option<Claim>,
    /// Через драйвер не вышло, в этой сессии больше не пробуем.
    offload_failed: bool,
    /// Причина перезапуска, который начали мы сами.
    restart: Option<&'static str>,
}

/// Туннели, которые уже запущены через драйвер, но адаптер ещё не заняли.
static CLAIMED: Mutex<usize> = Mutex::new(0);

/// Бронь адаптера драйвера: без неё одновременные подключения рассчитывали бы на один и тот же.
struct Claim;

impl Claim {
    fn take() -> Option<Claim> {
        let mut claimed = lock(&CLAIMED);
        (service::free_offload_adapters() > *claimed).then(|| {
            *claimed += 1;
            Claim
        })
    }
}

impl Drop for Claim {
    fn drop(&mut self) {
        *lock(&CLAIMED) -= 1;
    }
}

/// Где шифровать данные.
#[derive(Clone, Copy)]
enum Crypto {
    /// В драйвере (DCO): в прошлый раз сервер согласился на AES-GCM.
    Driver,
    /// В процессе openvpn: быстрый режим выключен или через драйвер не вышло.
    Process,
    /// Решает сам openvpn.
    Auto,
}

impl Crypto {
    fn args(self, compat: &[String]) -> String {
        let compat = || compat.iter().map(|a| format!(" {a}")).collect::<String>();
        match self {
            // Любой старый шифр в этих списках запрещает openvpn работать через драйвер,
            // а серверу, умеющему договариваться, он не нужен. Поэтому не добавляем его сами,
            // но список data-ciphers из профиля не трогаем: это выбор администратора.
            Crypto::Driver => " --data-ciphers-fallback AES-256-GCM".into(),
            Crypto::Process => compat() + " --disable-dco",
            Crypto::Auto => compat(),
        }
    }
}

struct Session {
    profile: Profile,
    split: bool,
    fast: bool,
    inner: Mutex<Inner>,
    hooks: Arc<Hooks>,
    stats: Arc<Mutex<Stats>>,
    finished: AtomicBool,
}

/// Как ядро сообщает интерфейсу о переменах.
pub struct Hooks {
    pub changed: Box<dyn Fn() + Send + Sync>,
    pub event: Box<dyn Fn(&str, &Event) + Send + Sync>,
}

type Sessions = Arc<Mutex<HashMap<String, Arc<Session>>>>;

pub struct Manager {
    sessions: Sessions,
    stats: Arc<Mutex<Stats>>,
    hooks: Arc<Hooks>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Manager {
    pub fn new(hooks: Hooks) -> Manager {
        let sessions = Sessions::default();
        let stats = Arc::new(Mutex::new(Stats::load()));
        let (s, st) = (sessions.clone(), stats.clone());
        std::thread::spawn(move || sample_forever(&s, &st));
        Manager { sessions, stats, hooks: Arc::new(hooks) }
    }

    pub fn history(&self) -> BTreeMap<String, History> {
        lock(&self.stats).all()
    }

    /// Живые замеры новее указанного времени.
    pub fn live(&self, since: u64) -> BTreeMap<String, Vec<Sample>> {
        lock(&self.stats).live(since)
    }

    pub fn server_ip(&self, id: &str) -> Option<String> {
        lock(&self.stats).server(id).map(String::from)
    }

    pub fn forget_history(&self, id: &str) {
        lock(&self.stats).forget(id);
    }

    pub fn save_history(&self) -> std::io::Result<()> {
        lock(&self.stats).save()
    }

    pub fn connect(&self, profile: Profile, split: bool, fast: bool) {
        let mut sessions = lock(&self.sessions);
        if sessions.get(&profile.id).is_some_and(|s| s.active()) {
            return;
        }
        let session = Arc::new(Session {
            split,
            fast,
            inner: Mutex::new(Inner {
                view: View {
                    id: profile.id.clone(),
                    phase: Phase::Connecting,
                    step: String::new(),
                    ip: String::new(),
                    server: String::new(),
                    since: None,
                    rx: 0,
                    tx: 0,
                    nets: vec![],
                    dns: vec![],
                    full_tunnel: false,
                    error: None,
                    prompt: None,
                    reason: None,
                    down_since: None,
                    attempt: 0,
                    retry_at: None,
                    offline: false,
                    ping: None,
                    ping_lost: false,
                    ping_via: "",
                    fast: false,
                    cipher: String::new(),
                    tcp: false,
                },
                nets: vec![],
                push: Pushed::default(),
                log: VecDeque::new(),
                writer: None,
                queue: VecDeque::new(),
                awaiting: None,
                stop: None,
                creds: HashMap::new(),
                save: HashSet::new(),
                rejected: HashSet::new(),
                gateway: None,
                keepalive: None,
                established: false,
                came_up: false,
                offload: false,
                claim: None,
                offload_failed: false,
                restart: None,
            }),
            hooks: self.hooks.clone(),
            stats: self.stats.clone(),
            finished: AtomicBool::new(false),
            profile,
        });
        sessions.insert(session.profile.id.clone(), session.clone());
        drop(sessions);
        lock(&self.stats).reset_counters(&session.profile.id);
        let monitored = session.clone();
        std::thread::spawn(move || monitored.monitor());
        std::thread::spawn(move || session.run());
        (self.hooks.changed)();
    }

    pub fn disconnect(&self, id: &str) {
        let session = lock(&self.sessions).get(id).cloned();
        if let Some(s) = session {
            s.request_stop();
        }
    }

    pub fn disconnect_all(&self) {
        let all: Vec<_> = lock(&self.sessions).values().cloned().collect();
        all.iter().for_each(|s| s.request_stop());
    }

    pub fn active(&self) -> HashSet<String> {
        lock(&self.sessions).iter().filter(|(_, s)| s.active()).map(|(id, _)| id.clone()).collect()
    }

    pub fn any_active(&self) -> bool {
        lock(&self.sessions).values().any(|s| s.active())
    }

    /// Ответ пользователя на запрос пароля.
    pub fn submit(&self, id: &str, user: &str, password: &str, response: &str, save: bool) -> Result<(), String> {
        let session = lock(&self.sessions).get(id).cloned().ok_or("Подключение уже закрыто")?;
        session.submit(user, password, response, save);
        Ok(())
    }

    pub fn log(&self, id: &str) -> Vec<String> {
        let session = lock(&self.sessions).get(id).cloned();
        session.map(|s| lock(&s.inner).log.iter().cloned().collect()).unwrap_or_default()
    }

    pub fn snapshot(&self) -> Snapshot {
        let all: Vec<_> = lock(&self.sessions).values().cloned().collect();
        let mut sessions = vec![];
        let mut routed: Vec<(String, Vec<Net>)> = vec![];
        for s in all {
            let i = lock(&s.inner);
            sessions.push(i.view.clone());
            if i.view.phase == Phase::Connected {
                let mut nets = i.nets.clone();
                if i.view.full_tunnel {
                    nets.push(Net::DEFAULT);
                }
                routed.push((i.view.id.clone(), nets));
            }
        }
        sessions.sort_by(|a, b| a.id.cmp(&b.id));
        routed.sort_by(|a, b| a.0.cmp(&b.0));
        let mut conflicts = vec![];
        for (n, (a, a_nets)) in routed.iter().enumerate() {
            for (b, b_nets) in &routed[n + 1..] {
                if let Some(net) = a_nets.iter().find(|x| b_nets.iter().any(|y| x.conflicts(y))) {
                    conflicts.push(Conflict { a: a.clone(), b: b.clone(), net: net.to_string() });
                }
            }
        }
        Snapshot { sessions, conflicts }
    }
}

fn quote(s: &str) -> String {
    // Переводы строк вырезаем: иначе они стали бы отдельной командой openvpn.
    let s: String = s.chars().filter(|c| !matches!(c, '\r' | '\n' | '\0')).collect();
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

fn base64(data: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            out.push(if i <= c.len() { A[(n >> (18 - 6 * i)) as usize & 63] as char } else { '=' });
        }
    }
    out
}

/// Разбирает `Need 'Auth' username/password SC:1,Введите код`.
fn parse_need(s: &str) -> Option<Prompt> {
    let (kind, rest) = s.strip_prefix("Need '")?.split_once('\'')?;
    let (mut challenge, mut echo) = (None, false);
    if let Some((flags, text)) = rest.split_once("SC:").and_then(|(_, sc)| sc.split_once(',')) {
        challenge = Some(text.to_string());
        echo = flags.parse::<u32>().unwrap_or(0) & 1 == 1;
    }
    Some(Prompt {
        kind: kind.into(),
        needs_username: rest.contains("username"),
        username: String::new(),
        challenge,
        echo,
        failed: false,
    })
}

/// Понятное объяснение для типичных ошибок из журнала.
fn explain(line: &str) -> Option<&'static str> {
    [
        ("AUTH_FAILED", "Сервер отклонил логин или пароль"),
        (
            "TLS key negotiation failed",
            "Сервер не завершил TLS-рукопожатие за 60 секунд. Проверьте логин и пароль, а также доступность сервера",
        ),
        ("certificate verify failed", "Сертификат сервера не прошёл проверку"),
        ("Cannot load private key", "Не удалось открыть закрытый ключ: неверный пароль ключа"),
        ("RESOLVE: Cannot resolve", "Не удаётся найти адрес сервера. Проверьте интернет и DNS"),
        ("TCP: connect to", "Сервер не отвечает"),
        ("adapters on this system are currently in use", "Нет свободного сетевого адаптера OpenVPN"),
        ("Options error", "Ошибка в файле профиля, подробности в журнале"),
    ]
    .iter()
    .find(|(needle, _)| line.contains(needle))
    .map(|(_, text)| *text)
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64
}

impl Session {
    fn active(&self) -> bool {
        !matches!(lock(&self.inner).view.phase, Phase::Idle | Phase::Failed)
    }

    fn request_stop(&self) {
        let mut i = lock(&self.inner);
        if i.stop.is_some() || matches!(i.view.phase, Phase::Idle | Phase::Failed) {
            return;
        }
        i.stop = Some(Instant::now());
        i.view.phase = Phase::Disconnecting;
        i.view.prompt = None;
        i.queue.clear();
        send(&mut i, "signal SIGTERM");
        drop(i);
        (self.hooks.changed)();
    }

    fn submit(&self, user: &str, password: &str, response: &str, save: bool) {
        let mut i = lock(&self.inner);
        let Some(p) = i.view.prompt.take() else { return };
        i.rejected.remove(&p.kind);
        if save {
            i.save.insert(p.kind.clone());
        } else {
            i.save.remove(&p.kind);
        }
        i.creds.insert(p.kind.clone(), (user.into(), password.into()));
        answer(&mut i, &p, user, password, response);
        drop(i);
        (self.hooks.changed)();
    }

    /// Держит туннель до явного отключения: если openvpn завершился, запускает его снова.
    fn run(&self) {
        loop {
            let result = self.drive();
            let mut i = lock(&self.inner);
            i.writer = None;
            i.queue.clear();
            i.awaiting = None;
            i.restart = None;
            i.claim = None;
            i.view.prompt = None;
            if i.offload && !i.came_up && i.stop.is_none() {
                i.offload_failed = true;
                if !i.established {
                    i.view.error = None;
                    i.view.step.clear();
                    continue;
                }
            }
            if i.stop.is_some() || !i.established {
                if let Err(e) = result {
                    i.view.error.get_or_insert(e);
                }
                break;
            }
            let why = match result {
                Err(e) => e,
                Ok(()) => i.view.error.clone().unwrap_or_else(|| "OpenVPN завершился".into()),
            };
            self.went_down(&mut i, why);
            let delay = Duration::from_secs(1 << i.view.attempt.clamp(1, 5)).min(Duration::from_secs(30));
            i.view.step.clear();
            i.view.attempt += 1;
            i.view.retry_at = Some(now_ms() + delay.as_millis() as u64);
            drop(i);
            (self.hooks.changed)();
            let t = Instant::now();
            while t.elapsed() < delay && lock(&self.inner).stop.is_none() {
                std::thread::sleep(Duration::from_millis(100));
            }
            let mut i = lock(&self.inner);
            i.view.retry_at = None;
            i.view.error = None;
            if i.stop.is_some() {
                break;
            }
            lock(&self.stats).reset_counters(&self.profile.id);
        }
        self.finish();
    }

    fn finish(&self) {
        self.finished.store(true, Ordering::Relaxed);
        let mut i = lock(&self.inner);
        i.creds.clear();
        clear_network(&mut i);
        let stopped = i.stop.is_some();
        let v = &mut i.view;
        v.reason = None;
        v.down_since = None;
        v.offline = false;
        let mut failure = None;
        if stopped {
            v.phase = Phase::Idle;
            v.error = None;
        } else {
            v.phase = Phase::Failed;
            failure = Some(v.error.get_or_insert("OpenVPN неожиданно завершился".into()).clone());
        }
        drop(i);
        if let Some(text) = failure {
            self.event("fail", text, 0);
        }
        (self.hooks.changed)();
    }

    fn event(&self, kind: &str, text: String, gap: u64) {
        let e = Event { t: now_ms(), kind: kind.into(), text, gap };
        lock(&self.stats).event(&self.profile.id, e.clone());
        (self.hooks.event)(&self.profile.id, &e);
    }

    /// Туннель упал. Сообщаем один раз за обрыв, а не на каждую попытку.
    fn went_down(&self, i: &mut Inner, why: String) {
        clear_network(i);
        i.view.phase = Phase::Reconnecting;
        if i.view.down_since.is_none() {
            i.view.down_since = Some(now_ms());
            i.view.reason = Some(why.clone());
            self.event("drop", why, 0);
        }
    }

    /// Раз в две секунды проверяет, жив ли туннель, и перезапускает его, не дожидаясь openvpn.
    fn monitor(&self) {
        const EVERY: Duration = Duration::from_secs(2);
        let mut watch = Watch::default();
        let (mut via, mut misses) = (Via::Gateway, 0);
        while !self.finished.load(Ordering::Relaxed) {
            let started = Instant::now();
            let (connected, server, ip, gateway, keepalive, rx) = {
                let i = lock(&self.inner);
                let v = &i.view;
                (
                    v.phase == Phase::Connected,
                    v.server.parse::<IpAddr>().ok(),
                    v.ip.parse::<Ipv4Addr>().ok(),
                    i.gateway,
                    i.keepalive,
                    v.rx,
                )
            };
            let path = path_to(server.unwrap_or(IpAddr::V4(Ipv4Addr::new(1, 1, 1, 1))));
            let mut pong = None;
            let asked = via;
            if connected {
                let outside = match (path, server) {
                    (Some(IpAddr::V4(own)), Some(IpAddr::V4(server))) => Some((own, server)),
                    _ => None,
                };
                let (route, ttl) = match via {
                    Via::Gateway => (ip.zip(gateway), None),
                    Via::Server => (outside, None),
                    Via::Hop(ttl) => (outside, Some(ttl)),
                    Via::Nothing => (None, None),
                };
                pong = route.and_then(|(from, to)| ping(from, to, ttl, Duration::from_millis(1500)));
                misses = if pong.is_some() {
                    u32::MAX
                } else if misses == u32::MAX {
                    misses
                } else {
                    misses + 1
                };
                // Отсюда ни разу не ответили: пробуем следующий способ. MAX значит, что ответ уже был.
                if misses == 3 {
                    misses = 0;
                    via = match via {
                        Via::Gateway => Via::Server,
                        Via::Server => {
                            outside.and_then(|(from, to)| nearest_hop(from, to)).map_or(Via::Nothing, Via::Hop)
                        }
                        _ => Via::Nothing,
                    };
                }
            }
            let mut i = lock(&self.inner);
            let offline = path.is_none();
            let mut changed = i.view.offline != offline;
            i.view.offline = offline;
            if connected && i.view.phase == Phase::Connected {
                i.view.ping = pong;
                i.view.ping_lost = pong.is_none() && misses == u32::MAX;
                i.view.ping_via = asked.name();
                let gateway = (asked == Via::Gateway).then_some(pong.is_some());
                if let Some(why) = watch.check(&Probe { now: Instant::now(), path, rx, gateway, keepalive }) {
                    watch = Watch::default();
                    if i.restart.is_none() {
                        i.restart = Some(why);
                        send(&mut i, "signal SIGUSR1");
                    }
                }
                changed = true;
            } else {
                watch = Watch::default();
                // Найденный способ помним и после обрыва, чтобы не искать его заново.
                if misses != u32::MAX {
                    (via, misses) = (Via::Gateway, 0);
                }
            }
            drop(i);
            if changed {
                (self.hooks.changed)();
            }
            while started.elapsed() < EVERY && !self.finished.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    }

    fn log_path(&self) -> PathBuf {
        let name: String = self.profile.name.chars().map(|c| if c.is_alphanumeric() { c } else { '_' }).collect();
        let stem = self.profile.path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        data_dir().join("logs").join(format!("{name}-{stem}.log"))
    }

    fn options(&self, port: u16, log: &str, crypto: Crypto) -> String {
        // Наши параметры идут после --config, чтобы перекрывать одноимённые из профиля.
        // --management-client: openvpn сам подключается к нам и завершается, если мы пропали,
        // поэтому после аварийного закрытия приложения туннели не остаются висеть.
        let mut o = format!(
            "--log \"{log}\" --config \"{}\" --verb 3 --auth-retry interact \
             --management 127.0.0.1 {port} --management-client --management-hold --management-query-passwords \
             --resolv-retry infinite --connect-retry 2 10",
            self.profile.path.display()
        );
        o.push_str(&crypto.args(&self.profile.compat));
        if self.split {
            o.push_str(" --pull-filter ignore \"redirect-gateway\" --pull-filter ignore \"block-outside-dns\"");
        }
        o
    }

    fn drive(&self) -> Result<(), String> {
        let log = self.log_path();
        fs::create_dir_all(log.parent().unwrap()).map_err(|e| format!("Не удалось создать папку журналов: {e}"))?;
        let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        listener.set_nonblocking(true).map_err(|e| e.to_string())?;

        let dir = self.profile.path.parent().unwrap_or(&self.profile.path);
        let crypto = {
            let known = self.fast && lock(&self.stats).offloadable(&self.profile.id);
            let mut i = lock(&self.inner);
            i.came_up = false;
            i.push = Pushed::default();
            i.view.fast = false;
            i.claim = if known && !i.offload_failed { Claim::take() } else { None };
            i.offload = i.claim.is_some();
            if i.offload {
                Crypto::Driver
            } else if !self.fast || i.offload_failed {
                Crypto::Process
            } else {
                Crypto::Auto
            }
        };
        let process = service::launch(dir, &self.options(port, &log.to_string_lossy(), crypto))?;

        let started = Instant::now();
        let stream = loop {
            match listener.accept() {
                Ok((s, peer)) if service::peer_pid(peer, port) == Some(process.pid) => break s,
                Ok(_) => {} // чужой процесс: закрываем и ждём дальше
                Err(_) if !process.running() => {
                    let text = fs::read(&log).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
                    for line in text.lines() {
                        self.push_log(line.to_string());
                    }
                    let last = text.lines().rev().find(|l| l.contains("rror")).unwrap_or("").to_string();
                    return Err(if last.is_empty() { "OpenVPN не запустился".into() } else { last });
                }
                Err(_) if started.elapsed() > Duration::from_secs(20) => {
                    process.kill();
                    return Err("OpenVPN не вышел на связь за 20 секунд".into());
                }
                Err(_) => std::thread::sleep(Duration::from_millis(50)),
            }
        };
        drop(listener);
        stream.set_nonblocking(false).map_err(|e| e.to_string())?;
        stream.set_read_timeout(Some(Duration::from_millis(500))).map_err(|e| e.to_string())?;
        {
            let mut i = lock(&self.inner);
            i.writer = Some(stream.try_clone().map_err(|e| e.to_string())?);
            flush(&mut i); // отмену могли нажать ещё до появления соединения
        }

        let mut reader = BufReader::new(stream);
        let mut buf = Vec::new();
        let mut quiet = 0;
        loop {
            // При таймауте уже прочитанная часть строки остаётся в buf.
            match reader.read_until(b'\n', &mut buf) {
                Ok(0) => break,
                Ok(_) => {
                    quiet = 0;
                    let line = String::from_utf8_lossy(&buf).trim_end().to_string();
                    buf.clear();
                    if self.handle(&line) {
                        (self.hooks.changed)();
                    }
                }
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                    // Убитый процесс не всегда закрывает соединение, поэтому смотрим и на него самого.
                    if !process.running() {
                        break;
                    }
                    quiet += 1;
                    let (stop, up) = {
                        let i = lock(&self.inner);
                        (i.stop, i.view.phase == Phase::Connected)
                    };
                    if up && quiet > SILENCE_READS {
                        process.kill();
                        lock(&self.inner).view.error = Some("OpenVPN завис".into());
                        break;
                    }
                    if stop.is_some_and(|t| t.elapsed() > STOP_TIMEOUT) {
                        process.kill();
                        break;
                    }
                }
                Err(_) => break,
            }
        }
        // Ждём выхода процесса, чтобы повторное подключение не застало адаптер занятым.
        let t = Instant::now();
        while process.running() {
            if t.elapsed() > STOP_TIMEOUT {
                process.kill();
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        Ok(())
    }

    fn push_log(&self, line: String) {
        let log = &mut lock(&self.inner).log;
        if log.len() == LOG_LINES {
            log.pop_front();
        }
        log.push_back(line);
    }

    /// Обрабатывает строку от openvpn. Возвращает true, если интерфейсу есть что обновить.
    fn handle(&self, line: &str) -> bool {
        let Some((tag, body)) = line.strip_prefix('>').and_then(|l| l.split_once(':')) else {
            if line == "END" || line.starts_with("SUCCESS:") || line.starts_with("ERROR:") {
                let mut i = lock(&self.inner);
                // После `log on all` сначала приходит SUCCESS, затем история, затем END.
                let more = i.awaiting.as_deref() == Some("log on all") && line.starts_with("SUCCESS:");
                if !more {
                    i.awaiting = None;
                    flush(&mut i);
                }
                return false;
            }
            // Ответ на `log on all`: накопленные строки в виде `время,флаги,текст`.
            let mut f = line.splitn(3, ',');
            if let (Some(t), Some(_), Some(text)) = (f.next(), f.next(), f.next()) {
                if t.parse::<u64>().is_ok() {
                    return self.on_log(text);
                }
            }
            return false;
        };
        match tag {
            "HOLD" => {
                let mut i = lock(&self.inner);
                for cmd in ["state on", "log on all", "bytecount 1", "hold off", "hold release"] {
                    send(&mut i, cmd);
                }
                false
            }
            "LOG" => self.on_log(body.splitn(3, ',').nth(2).unwrap_or("")),
            "STATE" => {
                self.on_state(body);
                true
            }
            "BYTECOUNT" => {
                let mut n = body.split(',').filter_map(|s| s.parse().ok());
                let mut i = lock(&self.inner);
                i.view.rx = n.next().unwrap_or(0);
                i.view.tx = n.next().unwrap_or(0);
                true
            }
            "PASSWORD" => {
                self.on_password(body);
                true
            }
            "FATAL" => {
                let mut i = lock(&self.inner);
                i.view.error = Some(explain(body).unwrap_or(body).to_string());
                true
            }
            _ => false,
        }
    }

    fn on_log(&self, text: &str) -> bool {
        self.push_log(text.to_string());
        if let Some(cipher) = text.strip_prefix("Data Channel: cipher '").and_then(|t| t.split('\'').next()) {
            lock(&self.stats).set_cipher(&self.profile.id, cipher);
            lock(&self.inner).view.cipher = cipher.to_string();
        }
        let mut i = lock(&self.inner);
        if text.contains(" link remote:") {
            i.view.tcp = text.starts_with("TCP");
        }
        if text.starts_with("ovpn-dco device") {
            i.view.fast = true;
            return true;
        }
        if let Some(push) = parse_push(text, &i.push) {
            let config = self.profile.routes.iter().copied();
            i.nets.clear();
            for n in config.chain(push.nets.iter().copied()) {
                if !i.nets.contains(&n) {
                    i.nets.push(n);
                }
            }
            i.view.nets = i.nets.iter().map(|n| n.to_string()).collect();
            i.gateway = push.gateway;
            i.keepalive = push.keepalive;
            i.view.dns = push.dns.clone();
            i.view.full_tunnel = self.profile.full_tunnel || (push.full_tunnel && !self.split);
            i.push = push;
            return true;
        }
        if i.view.phase != Phase::Connected {
            if let Some(e) = explain(text) {
                i.view.error = Some(e.into());
                return true;
            }
        }
        false
    }

    fn on_state(&self, body: &str) {
        let f: Vec<&str> = body.split(',').collect();
        let at = |n: usize| f.get(n).copied().unwrap_or("").to_string();
        let mut i = lock(&self.inner);
        i.view.step = at(1);
        if i.stop.is_some() {
            return;
        }
        match i.view.step.as_str() {
            "CONNECTED" => {
                i.established = true;
                i.came_up = true;
                i.claim = None;
                i.restart = None;
                let v = &mut i.view;
                v.phase = Phase::Connected;
                v.ip = at(3);
                v.server = at(4);
                v.since = Some(now_ms());
                v.attempt = 0;
                v.reason = None;
                v.error = (at(2) != "SUCCESS")
                    .then(|| "Туннель поднят, но часть маршрутов не добавилась. Подробности в журнале".into());
                let gap = v.down_since.take().map(|t| now_ms().saturating_sub(t));
                for kind in std::mem::take(&mut i.save) {
                    if let Some((user, password)) = i.creds.get(&kind) {
                        if let Err(e) = secrets::save(&self.profile.id, &kind, user, password) {
                            i.view.error = Some(format!("Не удалось сохранить пароль: {e}"));
                        }
                    }
                }
                drop(i);
                lock(&self.stats).set_server(&self.profile.id, &at(4));
                match gap {
                    Some(gap) => self.event("restored", "Связь восстановлена".into(), gap),
                    None => self.event("up", "Подключено".into(), 0),
                }
            }
            "RECONNECTING" => {
                let why = i.restart.take().unwrap_or_else(|| reconnect_reason(&at(2)));
                i.view.attempt += 1;
                if i.established {
                    self.went_down(&mut i, why.into());
                } else {
                    // Ещё ни разу не подключились: это не обрыв, а просто следующая попытка.
                    clear_network(&mut i);
                }
            }
            _ => {}
        }
    }

    fn on_password(&self, body: &str) {
        let mut i = lock(&self.inner);
        if let Some(rest) = body.strip_prefix("Verification Failed: '") {
            let kind = rest.split('\'').next().unwrap_or("").to_string();
            i.creds.remove(&kind);
            i.save.remove(&kind);
            i.rejected.insert(kind);
            return;
        }
        let Some(mut p) = parse_need(body) else { return };
        if i.stop.is_some() {
            return;
        }
        p.failed = i.rejected.contains(&p.kind);
        let saved = secrets::load(&self.profile.id, &p.kind);
        let known = i.creds.get(&p.kind).cloned().or_else(|| saved.clone());
        match known {
            // Одноразовый код нельзя взять из сохранённых данных.
            Some((user, password)) if !p.failed && p.challenge.is_none() => {
                i.creds.insert(p.kind.clone(), (user.clone(), password.clone()));
                answer(&mut i, &p, &user, &password, "");
            }
            _ => {
                p.username = saved.map(|s| s.0).filter(|u| !u.is_empty()).unwrap_or(self.profile.username.clone());
                i.view.prompt = Some(p);
            }
        }
    }
}

fn clear_network(i: &mut Inner) {
    i.nets.clear();
    // Недополученный ответ сервера не должен смешаться со следующим.
    i.push = Pushed::default();
    i.gateway = None;
    i.keepalive = None;
    let v = &mut i.view;
    v.since = None;
    v.ping = None;
    v.ping_lost = false;
    v.ping_via = "";
    v.ip.clear();
    v.nets.clear();
    v.dns.clear();
    v.full_tunnel = false;
}

fn reconnect_reason(code: &str) -> &'static str {
    match code {
        "ping-restart" => "Сервер перестал отвечать",
        "connection-reset" => "Соединение разорвано",
        "tls-error" => "Сбой защищённого соединения",
        "server-pushed-connection-reset" => "Сервер попросил переподключиться",
        c if c.contains("auth") => "Сервер отклонил вход",
        _ => "Связь прервалась",
    }
}

/// Раз в секунду записывает замеры всех туннелей, раз в минуту сохраняет историю.
fn sample_forever(sessions: &Sessions, stats: &Mutex<Stats>) {
    for n in 1u64.. {
        std::thread::sleep(Duration::from_secs(1));
        let all: Vec<_> = lock(sessions).values().cloned().collect();
        for s in all {
            let v = lock(&s.inner).view.clone();
            if matches!(v.phase, Phase::Connected | Phase::Reconnecting) {
                lock(stats).sample(&v.id, now_ms(), v.phase == Phase::Connected, v.rx, v.tx, (v.ping, v.ping_lost));
            }
        }
        if n.is_multiple_of(60) {
            // Не вышло сохранить сейчас, попробуем через минуту.
            let _ = lock(stats).save();
        }
    }
}

fn send(i: &mut Inner, cmd: &str) {
    i.queue.push_back(cmd.to_string());
    flush(i);
}

fn flush(i: &mut Inner) {
    if i.awaiting.is_some() {
        return;
    }
    let Some(w) = &mut i.writer else { return };
    if let Some(cmd) = i.queue.pop_front() {
        // Если соединение уже закрыто, это заметит читающий поток.
        let _ = w.write_all(format!("{cmd}\n").as_bytes());
        i.awaiting = Some(cmd);
    }
}

fn answer(i: &mut Inner, p: &Prompt, user: &str, password: &str, response: &str) {
    let kind = quote(&p.kind);
    if p.needs_username {
        send(i, &format!("username {kind} {}", quote(user)));
    }
    let password = match p.challenge {
        Some(_) => format!("SCRV1:{}:{}", base64(password.as_bytes()), base64(response.as_bytes())),
        None => password.to_string(),
    };
    send(i, &format!("password {kind} {}", quote(&password)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoting_blocks_command_injection() {
        assert_eq!(quote("a\\b\"c\nsignal SIGTERM"), "\"a\\\\b\\\"csignal SIGTERM\"");
    }

    #[test]
    fn old_cipher_does_not_block_driver() {
        let compat = ["--data-ciphers".to_string(), "AES-256-GCM:AES-256-CBC".into()];
        assert_eq!(Crypto::Driver.args(&compat), " --data-ciphers-fallback AES-256-GCM");
        assert_eq!(Crypto::Auto.args(&compat), " --data-ciphers AES-256-GCM:AES-256-CBC");
        assert!(Crypto::Process.args(&compat).ends_with("CBC --disable-dco"));
    }

    #[test]
    fn base64_vectors() {
        for (i, o) in [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foob", "Zm9vYg==")] {
            assert_eq!(base64(i.as_bytes()), o);
        }
    }

    #[test]
    fn password_prompts() {
        let p = parse_need("Need 'Auth' username/password").unwrap();
        assert!(p.needs_username && p.challenge.is_none());
        let p = parse_need("Need 'Private Key' password").unwrap();
        assert!(!p.needs_username && p.kind == "Private Key");
        let p = parse_need("Need 'Auth' username/password SC:1,Код, из SMS").unwrap();
        assert_eq!(p.challenge.as_deref(), Some("Код, из SMS"));
        assert!(p.echo);
    }
}
