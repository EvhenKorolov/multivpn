//! К каким обычным сетям (Wi-Fi, кабель) подключён компьютер. Наши туннели сюда не входят.
use serde::Serialize;
use std::{net::IpAddr, ptr};
use windows::Win32::{
    Networking::NetworkListManager::{
        INetworkListManager, NetworkListManager, NLM_CONNECTIVITY_IPV4_INTERNET, NLM_CONNECTIVITY_IPV6_INTERNET,
    },
    System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED},
};
use windows_sys::Win32::{
    NetworkManagement::{IpHelper::*, Ndis::IfOperStatusUp, WiFi::*},
    Networking::WinSock::{AF_INET, SOCKADDR_IN},
};

pub struct Adapter {
    /// `{GUID}` заглавными буквами.
    pub guid: String,
    pub description: String,
    pub up: bool,
    kind: u32,
    /// Скорость связи с роутером, бит/с.
    speed: u64,
    addresses: Vec<IpAddr>,
}

impl Adapter {
    /// Кабель, Wi-Fi или мобильная связь, а не адаптер VPN.
    fn physical(&self) -> bool {
        let d = self.description.to_lowercase();
        matches!(self.kind, 6 | 71 | 243 | 244)
            && !["tap-", "openvpn", "wintun", "wireguard", "tailscale", "vpn"].iter().any(|x| d.contains(x))
    }
}

pub fn adapters() -> Vec<Adapter> {
    let mut size = 32 * 1024u32;
    for _ in 0..3 {
        let mut buf = vec![0u64; size as usize / 8 + 1];
        let first = buf.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
        let flags = GAA_FLAG_INCLUDE_ALL_INTERFACES;
        match unsafe { GetAdaptersAddresses(AF_INET as u32, flags, ptr::null(), first, &mut size) } {
            0 => {
                let (mut at, mut out) = (first.cast_const(), vec![]);
                while let Some(a) = unsafe { at.as_ref() } {
                    out.push(Adapter {
                        guid: unsafe { std::ffi::CStr::from_ptr(a.AdapterName.cast()) }.to_string_lossy().to_uppercase(),
                        description: unsafe { windows::core::PCWSTR(a.Description).to_string() }.unwrap_or_default(),
                        up: a.OperStatus == IfOperStatusUp,
                        kind: a.IfType,
                        speed: a.TransmitLinkSpeed,
                        addresses: unsafe { addresses(a) },
                    });
                    at = a.Next;
                }
                return out;
            }
            111 => {} // ERROR_BUFFER_OVERFLOW: size уже исправлен
            _ => break,
        }
    }
    vec![]
}

unsafe fn addresses(a: &IP_ADAPTER_ADDRESSES_LH) -> Vec<IpAddr> {
    let (mut at, mut out) = (a.FirstUnicastAddress.cast_const(), vec![]);
    while let Some(u) = at.as_ref() {
        let s = u.Address.lpSockaddr;
        if !s.is_null() && (*s).sa_family == AF_INET {
            let raw = (*s.cast::<SOCKADDR_IN>()).sin_addr.S_un.S_addr;
            out.push(IpAddr::from(raw.to_ne_bytes()));
        }
        at = u.Next;
    }
    out
}

/// Чем компьютер подключён к роутеру.
#[derive(Serialize)]
pub struct Link {
    pub wifi: bool,
    /// Мбит/с.
    pub speed: f64,
    /// Wi-Fi в диапазоне 2,4 ГГц.
    pub slow_band: bool,
}

/// Связь адаптера, у которого этот адрес. None для VPN и неизвестных адаптеров.
pub fn link(address: IpAddr) -> Option<Link> {
    let a = adapters().into_iter().find(|a| a.physical() && a.addresses.contains(&address))?;
    let (wifi, speed) = (a.kind == 71, a.speed as f64 / 1e6);
    Some(Link { wifi, speed, slow_band: wifi && wifi_channel().is_some_and(|c| slow_band(c, speed)) })
}

/// Номера каналов 1–14 есть и в 6 ГГц, но там связь заметно быстрее.
fn slow_band(channel: u32, speed: f64) -> bool {
    (1..=14).contains(&channel) && speed < 600.0
}

/// None, если Wi-Fi выключен или Windows не разрешила узнать канал.
fn wifi_channel() -> Option<u32> {
    unsafe {
        let (mut version, mut handle) = (0, ptr::null_mut());
        if WlanOpenHandle(2, ptr::null(), &mut version, &mut handle) != 0 {
            return None;
        }
        let mut channel = None;
        let mut list = ptr::null_mut();
        if WlanEnumInterfaces(handle, ptr::null(), &mut list) == 0 {
            let all = std::slice::from_raw_parts((*list).InterfaceInfo.as_ptr(), (*list).dwNumberOfItems as usize);
            if let Some(i) = all.iter().find(|i| i.isState == wlan_interface_state_connected) {
                let (mut size, mut data) = (0, ptr::null_mut());
                let op = wlan_intf_opcode_channel_number;
                if WlanQueryInterface(handle, &i.InterfaceGuid, op, ptr::null(), &mut size, &mut data, ptr::null_mut()) == 0 {
                    if size >= 4 {
                        channel = Some(data.cast::<u32>().read_unaligned());
                    }
                    WlanFreeMemory(data);
                }
            }
            WlanFreeMemory(list.cast());
        }
        WlanCloseHandle(handle, ptr::null());
        channel
    }
}

/// Названия сетей с интернетом, как их показывает Windows. Для Wi-Fi это обычно имя точки доступа.
/// Вызывать не из потока интерфейса.
pub fn current() -> Vec<String> {
    let real: Vec<String> = adapters().into_iter().filter(|a| a.up && a.physical()).map(|a| a.guid).collect();
    let read = || -> windows::core::Result<Vec<String>> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let manager: INetworkListManager = CoCreateInstance(&NetworkListManager, None, CLSCTX_ALL)?;
            let list = manager.GetNetworkConnections()?;
            let mut names = vec![];
            loop {
                let (mut next, mut got) = ([None], 0);
                if list.Next(&mut next, Some(&mut got)).is_err() || got == 0 {
                    break;
                }
                let Some(c) = next[0].take() else { break };
                let internet = NLM_CONNECTIVITY_IPV4_INTERNET.0 | NLM_CONNECTIVITY_IPV6_INTERNET.0;
                let guid = format!("{{{:?}}}", c.GetAdapterId()?).to_uppercase();
                if c.GetConnectivity()?.0 & internet != 0 && real.contains(&guid) {
                    let name = c.GetNetwork()?.GetName()?.to_string();
                    if !names.contains(&name) {
                        names.push(name);
                    }
                }
            }
            Ok(names)
        }
    };
    read().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_bands_apart() {
        assert!(slow_band(11, 144.0) && slow_band(1, 286.0));
        assert!(!slow_band(36, 144.0) && !slow_band(5, 2400.0) && !slow_band(0, 100.0));
    }

    #[test]
    fn unknown_address_has_no_link() {
        assert!(link("203.0.113.1".parse().unwrap()).is_none());
    }
}
