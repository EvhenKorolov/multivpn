//! К каким обычным сетям (Wi-Fi, кабель) подключён компьютер. Наши туннели сюда не входят.
use std::ptr;
use windows::Win32::{
    Networking::NetworkListManager::{
        INetworkListManager, NetworkListManager, NLM_CONNECTIVITY_IPV4_INTERNET, NLM_CONNECTIVITY_IPV6_INTERNET,
    },
    System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED},
};
use windows_sys::Win32::{
    NetworkManagement::{IpHelper::*, Ndis::IfOperStatusUp},
    Networking::WinSock::AF_INET,
};

pub struct Adapter {
    /// `{GUID}` заглавными буквами.
    pub guid: String,
    pub description: String,
    pub up: bool,
    kind: u32,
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
