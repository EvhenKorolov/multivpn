//! Живой ли туннель: пинг внутрь сети, проверка пути до сервера и решение о перезапуске.
use std::{
    net::{IpAddr, Ipv4Addr, UdpSocket},
    ptr,
    time::{Duration, Instant},
};
use windows_sys::Win32::NetworkManagement::IpHelper::{
    IcmpCloseHandle, IcmpCreateFile, IcmpSendEcho2Ex, ICMP_ECHO_REPLY, IP_OPTION_INFORMATION,
};

/// С какого адреса компьютера пойдут пакеты к серверу. None означает, что сети нет.
/// connect() у UDP только выбирает маршрут и ничего не отправляет.
pub fn path_to(target: IpAddr) -> Option<IpAddr> {
    let s = UdpSocket::bind(if target.is_ipv4() { "0.0.0.0:0" } else { "[::]:0" }).ok()?;
    s.connect((target, 9)).ok()?;
    s.local_addr().ok().map(|a| a.ip()).filter(|ip| !ip.is_unspecified())
}

const TTL_EXPIRED: u32 = 11013;

/// Время ответа в миллисекундах. `source` выбирает туннель, если сети пересекаются.
/// С `ttl` отвечает не сама цель, а узел на этом расстоянии по пути к ней.
pub fn ping(source: Ipv4Addr, target: Ipv4Addr, ttl: Option<u8>, timeout: Duration) -> Option<f32> {
    let raw = |ip: Ipv4Addr| u32::from_ne_bytes(ip.octets());
    let data = [0u8; 32];
    let mut reply = [0u64; 32];
    let options = IP_OPTION_INFORMATION {
        Ttl: ttl.unwrap_or(128),
        Tos: 0,
        Flags: 0,
        OptionsSize: 0,
        OptionsData: ptr::null_mut(),
    };
    unsafe {
        let icmp = IcmpCreateFile();
        let started = Instant::now();
        let n = IcmpSendEcho2Ex(
            icmp,
            ptr::null_mut(),
            None,
            ptr::null(),
            raw(source),
            raw(target),
            data.as_ptr().cast(),
            data.len() as u16,
            &options,
            reply.as_mut_ptr().cast(),
            size_of_val(&reply) as u32,
            timeout.as_millis() as u32,
        );
        let ms = started.elapsed().as_secs_f32() * 1000.0;
        IcmpCloseHandle(icmp);
        let status = (*reply.as_ptr().cast::<ICMP_ECHO_REPLY>()).Status;
        (n > 0 && (status == 0 || (ttl.is_some() && status == TTL_EXPIRED))).then_some(ms)
    }
}

/// Самый дальний отвечающий узел на пути к серверу, который сам на пинг не отвечает.
pub fn nearest_hop(source: Ipv4Addr, target: Ipv4Addr) -> Option<u8> {
    let probes: Vec<_> = (1..=24u8)
        .map(|ttl| std::thread::spawn(move || ping(source, target, Some(ttl), Duration::from_millis(900)).map(|_| ttl)))
        .collect();
    probes.into_iter().filter_map(|p| p.join().ok().flatten()).max()
}

/// Откуда берём задержку. Начинаем со шлюза внутри туннеля, дальше отступаем.
#[derive(Clone, Copy, PartialEq)]
pub enum Via {
    Gateway,
    Server,
    Hop(u8),
    Nothing,
}

impl Via {
    pub fn name(self) -> &'static str {
        match self {
            Via::Gateway => "gateway",
            Via::Server => "server",
            Via::Hop(_) => "near",
            Via::Nothing => "",
        }
    }
}

pub struct Probe {
    pub now: Instant,
    pub path: Option<IpAddr>,
    pub rx: u64,
    /// Ответил ли шлюз внутри туннеля. None, если его не спрашивали.
    pub gateway: Option<bool>,
    /// Интервал keepalive сервера, секунд.
    pub keepalive: Option<u64>,
}

/// Следит за подключённым туннелем. Сам OpenVPN замечает обрыв через минуту, мы быстрее.
#[derive(Default)]
pub struct Watch {
    last: Option<Instant>,
    path: Option<IpAddr>,
    no_path: u32,
    answered: u32,
    misses: u32,
    rx: Option<(u64, Instant)>,
}

impl Watch {
    /// Причина перезапустить туннель, если она есть.
    pub fn check(&mut self, p: &Probe) -> Option<&'static str> {
        let slept = self.last.is_some_and(|t| p.now - t > Duration::from_secs(20));
        self.last = Some(p.now);
        if slept {
            return Some("Компьютер проснулся");
        }
        let Some(path) = p.path else {
            self.no_path += 1;
            return (self.no_path >= 2).then_some("Пропал интернет");
        };
        self.no_path = 0;
        if self.path.replace(path).is_some_and(|old| old != path) {
            return Some("Сменилась сеть");
        }
        match p.gateway {
            Some(true) => {
                self.answered += 1;
                self.misses = 0;
            }
            Some(false) => self.misses += 1,
            None => {}
        }
        if self.rx.is_none_or(|(rx, _)| rx != p.rx) {
            self.rx = Some((p.rx, p.now));
        }
        let quiet = self.rx.map_or(0, |(_, t)| (p.now - t).as_secs());
        // Пропущены два keepalive подряд. OpenVPN сам ждал бы в несколько раз дольше.
        let no_keepalive = p.keepalive.is_some_and(|k| quiet > 2 * k + 3);
        // Шлюз раньше отвечал на пинг, а теперь нет ни ответов, ни трафика.
        let no_gateway = self.answered >= 3 && self.misses >= 4 && quiet >= 12;
        (no_keepalive || no_gateway).then_some("Туннель перестал отвечать")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(w: &mut Watch, start: Instant, steps: &[(u64, Option<&str>, u64, bool)]) -> Vec<Option<&'static str>> {
        steps
            .iter()
            .map(|&(at, path, rx, pong)| {
                w.check(&Probe {
                    now: start + Duration::from_secs(at),
                    path: path.map(|p| p.parse().unwrap()),
                    rx,
                    gateway: Some(pong),
                    keepalive: None,
                })
            })
            .collect()
    }
    const A: Option<&str> = Some("192.168.1.2");

    #[test]
    fn network_loss_and_change() {
        let t = Instant::now();
        assert_eq!(
            run(&mut Watch::default(), t, &[(0, A, 1, true), (2, None, 1, false), (4, None, 1, false)]),
            [None, None, Some("Пропал интернет")]
        );
        assert_eq!(
            run(&mut Watch::default(), t, &[(0, A, 1, true), (2, Some("10.1.1.5"), 1, true)])[1],
            Some("Сменилась сеть")
        );
        assert_eq!(
            run(&mut Watch::default(), t, &[(0, A, 1, true), (300, A, 1, true)])[1],
            Some("Компьютер проснулся")
        );
    }

    #[test]
    fn dead_tunnel() {
        let t = Instant::now();
        let mut steps = vec![(0, A, 1, true), (2, A, 2, true), (4, A, 3, true)];
        steps.extend((3..12).map(|i| (i * 2, A, 3, false)));
        assert_eq!(run(&mut Watch::default(), t, &steps).last(), Some(&Some("Туннель перестал отвечать")));
        // Keepalive раз в 10 секунд пропал: перезапуск после 23 секунд тишины.
        let mut w = Watch::default();
        let mut at = |s: u64, rx| {
            w.check(&Probe {
                now: t + Duration::from_secs(s),
                path: A.unwrap().parse().ok(),
                rx,
                gateway: None,
                keepalive: Some(10),
            })
        };
        assert_eq!([at(0, 1), at(10, 2), at(22, 2), at(33, 2)], [None; 4]);
        assert_eq!(at(34, 2), Some("Туннель перестал отвечать"));
        // Сервер никогда не отвечал на пинг: это не повод рвать соединение.
        let quiet: Vec<_> = (0..30).map(|i| (i * 2, A, 5, false)).collect();
        assert!(run(&mut Watch::default(), t, &quiet).iter().all(Option::is_none));
        // Пинг пропал, но данные идут.
        let busy: Vec<_> = (0..30).map(|i| (i * 2, A, i, i < 5)).collect();
        assert!(run(&mut Watch::default(), t, &busy).iter().all(Option::is_none));
    }

    #[test]
    fn pings_loopback() {
        assert!(ping(Ipv4Addr::LOCALHOST, Ipv4Addr::LOCALHOST, None, Duration::from_secs(1)).is_some());
    }
}
