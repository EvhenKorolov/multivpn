//! Страна по IPv4 из встроенной базы. Адреса VPN-серверов никуда не отправляются.
use std::net::Ipv4Addr;
use windows_sys::Win32::Globalization::GetUserDefaultGeoName;

/// Записи по 6 байт: начало диапазона (u32 LE) и код страны. Собирает tools/build-geo.mjs.
static DB: &[u8] = include_bytes!("../assets/ipv4-country.bin");

pub fn country(ip: Ipv4Addr) -> Option<String> {
    let (recs, ip) = (DB.as_chunks::<6>().0, u32::from(ip));
    let after = recs.partition_point(|r| u32::from_le_bytes([r[0], r[1], r[2], r[3]]) <= ip);
    let r = recs.get(after.checked_sub(1)?)?;
    (r[4] != b'-').then(|| String::from_utf8_lossy(&r[4..6]).into_owned())
}

/// Страна из региональных настроек Windows.
pub fn home() -> Option<String> {
    let mut buf = [0u16; 16];
    let n = unsafe { GetUserDefaultGeoName(buf.as_mut_ptr(), buf.len() as i32) };
    let name = String::from_utf16_lossy(&buf[..(n.max(1) - 1) as usize]);
    (name.len() == 2).then_some(name)
}

#[cfg(test)]
mod tests {
    #[test]
    fn lookup() {
        assert_eq!(super::country("8.8.8.8".parse().unwrap()).as_deref(), Some("US"));
        assert_eq!(super::country("10.0.0.1".parse().unwrap()), None);
        assert_eq!(super::country("0.0.0.0".parse().unwrap()), None);
    }
}
