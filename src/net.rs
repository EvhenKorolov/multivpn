//! Разбор маршрутов, которые присылает сервер, и поиск пересечений между сетями.
use std::net::Ipv4Addr;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Net {
    addr: u32,
    prefix: u8,
}

impl std::fmt::Display for Net {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}/{}", Ipv4Addr::from(self.addr), self.prefix)
    }
}

impl Net {
    pub const DEFAULT: Net = Net { addr: 0, prefix: 0 };

    pub fn new(ip: Ipv4Addr, prefix: u8) -> Net {
        let mask = u32::MAX.checked_shl(32 - prefix as u32).unwrap_or(0);
        Net { addr: u32::from(ip) & mask, prefix }
    }

    pub fn from_mask(ip: &str, mask: &str) -> Option<Net> {
        let mask = u32::from(mask.parse::<Ipv4Addr>().ok()?);
        let prefix = mask.leading_ones();
        if prefix + mask.trailing_zeros() < 32 {
            return None;
        }
        Some(Net::new(ip.parse().ok()?, prefix as u8))
    }

    /// Мешают ли сети друг другу. Маршрут по умолчанию конфликтует только с таким же:
    /// в остальных случаях Windows выберет более точный маршрут, и это ожидаемо.
    pub fn conflicts(&self, other: &Net) -> bool {
        if (self.prefix == 0) != (other.prefix == 0) {
            return false;
        }
        let p = self.prefix.min(other.prefix);
        Net::new(self.addr.into(), p) == Net::new(other.addr.into(), p)
    }
}

/// Аргументы директивы `route` (без самого слова route).
pub fn parse_route(args: &[&str]) -> Option<Net> {
    if args.get(2) == Some(&"net_gateway") {
        return None; // исключение: этот адрес идёт мимо VPN
    }
    let mask = match args.get(1) {
        None | Some(&"default") => "255.255.255.255",
        Some(m) => m,
    };
    Net::from_mask(args.first()?, mask)
}

#[derive(Clone, Default, Debug, PartialEq)]
pub struct Pushed {
    pub nets: Vec<Net>,
    pub dns: Vec<String>,
    pub full_tunnel: bool,
    /// Адрес сервера внутри туннеля.
    pub gateway: Option<Ipv4Addr>,
    /// Раз в столько секунд сервер подаёт признаки жизни (директива keepalive).
    pub keepalive: Option<u64>,
    /// Это не конец ответа: сервер пришлёт продолжение отдельным сообщением.
    more: bool,
}

/// Разбирает строку журнала `PUSH: Received control message: 'PUSH_REPLY,...'`.
/// Длинный ответ приходит частями, `earlier` это уже разобранное из прошлой строки.
pub fn parse_push(line: &str, earlier: &Pushed) -> Option<Pushed> {
    let body = &line[line.find("PUSH_REPLY")?..];
    let body = body.trim_end().trim_end_matches('\'');
    let mut out = if earlier.more { earlier.clone() } else { Pushed::default() };
    out.more = false;
    for opt in body.split(',').skip(1) {
        let w: Vec<&str> = opt.split_whitespace().collect();
        match w.as_slice() {
            ["route", args @ ..] => out.nets.extend(parse_route(args)),
            ["ping", secs] => out.keepalive = secs.parse().ok().filter(|&s| s > 0),
            ["route-gateway", ip] => out.gateway = ip.parse().ok(),
            ["ifconfig", ip, mask] => out.nets.extend(
                Net::from_mask(ip, mask)
                    // topology net30/p2p: второй аргумент это адрес другой стороны, а не маска
                    .or_else(|| {
                        let peer = mask.parse().ok()?;
                        out.gateway.get_or_insert(peer);
                        Some(Net::new(peer, 32))
                    }),
            ),
            ["push-continuation", "2"] => out.more = true,
            ["redirect-gateway", ..] => out.full_tunnel = true,
            ["dhcp-option", "DNS", ip] => out.dns.push(ip.to_string()),
            ["dns", "server", _, "address", ips @ ..] => out.dns.extend(ips.iter().map(|s| s.to_string())),
            _ => {}
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(s: &str) -> Net {
        let (ip, p) = s.split_once('/').unwrap();
        Net::new(ip.parse().unwrap(), p.parse().unwrap())
    }

    #[test]
    fn push_reply() {
        let p = parse_push("PUSH: Received control message: 'PUSH_REPLY,route 10.50.0.0 255.255.255.0,route-gateway 10.20.30.1,topology subnet,dhcp-option DNS 10.50.0.5,ifconfig 10.20.30.77 255.255.255.0,ping 10,ping-restart 60,peer-id 57,cipher AES-256-GCM'", &Pushed::default()).unwrap();
        assert_eq!(p.nets, [n("10.50.0.0/24"), n("10.20.30.0/24")]);
        assert_eq!(p.dns, ["10.50.0.5"]);
        assert!(!p.full_tunnel);
        assert_eq!(p.gateway, "10.20.30.1".parse().ok());
        assert_eq!(p.keepalive, Some(10));
    }

    #[test]
    fn push_full_tunnel_and_net30() {
        let p = parse_push("'PUSH_REPLY,redirect-gateway def1,route 10.8.0.1,ifconfig 10.8.0.6 10.8.0.5'", &Pushed::default()).unwrap();
        assert!(p.full_tunnel);
        assert_eq!(p.gateway, "10.8.0.5".parse().ok());
        assert_eq!(p.nets, [n("10.8.0.1/32"), n("10.8.0.5/32")]);
        assert_eq!(parse_push("Initialization Sequence Completed", &Pushed::default()), None);
    }

    #[test]
    fn push_in_parts() {
        let a = parse_push("'PUSH_REPLY,route-gateway 10.8.0.1,route 10.1.0.0 255.255.0.0,push-continuation 2'", &Pushed::default()).unwrap();
        let b = parse_push("'PUSH_REPLY,route 10.2.0.0 255.255.0.0,ping 10,push-continuation 1'", &a).unwrap();
        assert_eq!(b.nets, [n("10.1.0.0/16"), n("10.2.0.0/16")]);
        assert_eq!((b.gateway, b.keepalive), ("10.8.0.1".parse().ok(), Some(10)));
        // Ответ закончен, следующий начинается заново.
        assert_eq!(parse_push("'PUSH_REPLY,route 10.3.0.0 255.255.0.0'", &b).unwrap().nets, [n("10.3.0.0/16")]);
    }

    #[test]
    fn route_exceptions() {
        assert_eq!(parse_route(&["1.2.3.4", "255.255.255.255", "net_gateway"]), None);
        assert_eq!(parse_route(&["example.com"]), None);
        assert_eq!(Net::from_mask("10.0.0.0", "255.0.255.0"), None);
        assert_eq!(Net::from_mask("0.0.0.0", "0.0.0.0"), Some(Net::DEFAULT));
    }

    #[test]
    fn conflicts() {
        assert!(n("10.0.0.0/8").conflicts(&n("10.50.0.0/24")));
        assert!(!n("192.168.77.0/24").conflicts(&n("10.50.0.0/24")));
        assert!(!Net::DEFAULT.conflicts(&n("10.50.0.0/24")));
        assert!(Net::DEFAULT.conflicts(&Net::DEFAULT));
    }
}
