//! Запуск openvpn.exe через OpenVPN Interactive Service.
//!
//! Служба работает от SYSTEM и сама создаёт адаптеры и маршруты, поэтому ни приложению,
//! ни openvpn.exe не нужны права администратора. Так же устроен официальный OpenVPN GUI.
use std::{
    fs::{File, OpenOptions},
    io::{Read, Write},
    net::SocketAddr,
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    path::Path,
    ptr,
    time::Duration,
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE, WAIT_TIMEOUT},
    NetworkManagement::IpHelper::*,
    Networking::WinSock::AF_INET,
    System::{Pipes::SetNamedPipeHandleState, Pipes::PIPE_READMODE_MESSAGE, Threading::*},
};

const PIPE: &str = r"\\.\pipe\openvpn\service";
const ERROR_PIPE_BUSY: i32 = 231;
const SECURITY_IMPERSONATION: u32 = 0x20000;
// Чтение + запись данных и атрибутов. GENERIC_WRITE включал бы право создавать
// экземпляры канала, а его служба обычным пользователям не даёт.
const PIPE_ACCESS: u32 = 0x0012_0089 | 0x0002 | 0x0100;

pub struct Process {
    pub pid: u32,
    handle: HANDLE,
    _pipe: File,
}

unsafe impl Send for Process {}

impl Process {
    pub fn running(&self) -> bool {
        !self.handle.is_null() && unsafe { WaitForSingleObject(self.handle, 0) } == WAIT_TIMEOUT
    }
    pub fn kill(&self) {
        unsafe { TerminateProcess(self.handle, 1) };
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe { CloseHandle(self.handle) };
        }
    }
}

/// Установлен ли OpenVPN Community и запущена ли его служба.
pub fn check() -> Result<(), String> {
    use winreg::{enums::*, RegKey};
    RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey("SOFTWARE\\OpenVPN")
        .map_err(|_| "Не найден OpenVPN Community. Он нужен для одновременных подключений: OpenVPN Connect умеет держать только одно.".to_string())?;
    let pipes = std::fs::read_dir(r"\\.\pipe\").map_err(|e| e.to_string())?;
    if pipes.flatten().any(|p| p.file_name().to_string_lossy().eq_ignore_ascii_case("openvpn\\service")) {
        Ok(())
    } else {
        Err("Служба OpenVPN Interactive Service не запущена. Запустите её в «Службах» Windows.".into())
    }
}

pub fn launch(dir: &Path, options: &str) -> Result<Process, String> {
    let mut pipe = open_pipe()?;
    let mode = PIPE_READMODE_MESSAGE;
    unsafe { SetNamedPipeHandleState(pipe.as_raw_handle() as HANDLE, &mode, ptr::null(), ptr::null()) };

    // Формат запроса: рабочая папка, аргументы, stdin. UTF-16, каждая часть с нулём в конце.
    let request: Vec<u8> =
        format!("{}\0{}\0\0", dir.display(), options).encode_utf16().flat_map(u16::to_le_bytes).collect();
    pipe.write_all(&request).map_err(|e| format!("Служба OpenVPN не приняла запрос: {e}"))?;

    let mut buf = [0u8; 4096];
    let n = pipe.read(&mut buf).map_err(|e| format!("Служба OpenVPN не ответила: {e}"))?;
    let units: Vec<u16> = buf[..n].as_chunks().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
    let pid = parse_reply(&String::from_utf16_lossy(&units))?;
    let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_TERMINATE, 0, pid) };
    Ok(Process { pid, handle, _pipe: pipe })
}

fn open_pipe() -> Result<File, String> {
    for _ in 0..20 {
        match OpenOptions::new().access_mode(PIPE_ACCESS).security_qos_flags(SECURITY_IMPERSONATION).open(PIPE) {
            Ok(f) => return Ok(f),
            Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY) => std::thread::sleep(Duration::from_millis(100)),
            Err(e) => return Err(check().err().unwrap_or(format!("Нет связи со службой OpenVPN: {e}"))),
        }
    }
    Err("Служба OpenVPN занята, попробуйте ещё раз".into())
}

/// Ответ службы: `0xКОД\n0xPID\nтекст` либо `0xКОД\nфункция\nописание`.
fn parse_reply(text: &str) -> Result<u32, String> {
    let text = text.trim_end_matches('\0');
    let mut lines = text.lines();
    let hex = |s: Option<&str>| s.and_then(|s| u32::from_str_radix(s.trim().trim_start_matches("0x"), 16).ok());
    match hex(lines.next()) {
        Some(0) => hex(lines.next()).ok_or_else(|| "Непонятный ответ службы OpenVPN".into()),
        _ => Err(format!("Служба OpenVPN отказала: {}", text.lines().skip(1).collect::<Vec<_>>().join(" "))),
    }
}

/// Сколько адаптеров драйвера OpenVPN сейчас свободно: один адаптер держит один туннель.
pub fn free_offload_adapters() -> usize {
    use windows_sys::Win32::NetworkManagement::Ndis::IfOperStatusUp;
    let mut size = 32 * 1024u32;
    for _ in 0..3 {
        let mut buf = vec![0u64; size as usize / 8 + 1];
        let first = buf.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
        match unsafe { GetAdaptersAddresses(AF_INET as u32, GAA_FLAG_INCLUDE_ALL_INTERFACES, ptr::null(), first, &mut size) } {
            0 => {
                let (mut at, mut free) = (first.cast_const(), 0);
                while let Some(a) = unsafe { at.as_ref() } {
                    let mut n = 0;
                    while unsafe { *a.Description.add(n) } != 0 {
                        n += 1;
                    }
                    let name = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(a.Description, n) });
                    free += (name.starts_with("OpenVPN Data Channel Offload") && a.OperStatus != IfOperStatusUp) as usize;
                    at = a.Next;
                }
                return free;
            }
            111 => {} // ERROR_BUFFER_OVERFLOW: size уже исправлен
            _ => break,
        }
    }
    0
}

/// PID процесса на другом конце локального соединения. Нужен, чтобы отдавать пароли
/// именно запущенному нами openvpn.exe, а не любой программе, успевшей подключиться к порту.
pub fn peer_pid(peer: SocketAddr, our_port: u16) -> Option<u32> {
    let mut size = 0u32;
    let query = |buf: *mut std::ffi::c_void, size: &mut u32| unsafe {
        GetExtendedTcpTable(buf, size, 0, AF_INET as u32, TCP_TABLE_OWNER_PID_ALL, 0)
    };
    query(ptr::null_mut(), &mut size);
    size += 4096;
    let mut buf = vec![0u32; size as usize / 4 + 1];
    if query(buf.as_mut_ptr().cast(), &mut size) != 0 {
        return None;
    }
    let port = |p: u32| u16::from_be(p as u16);
    // Таблица: число строк, затем строки по шесть u32
    // (state, local addr, local port, remote addr, remote port, pid).
    buf[1..]
        .as_chunks::<6>()
        .0
        .iter()
        .take(buf[0] as usize)
        .find(|r| port(r[2]) == peer.port() && port(r[4]) == our_port)
        .map(|r| r[5])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replies() {
        assert_eq!(parse_reply("0x00000000\n0x00001a2b\nProcess ID\0"), Ok(0x1a2b));
        let err = parse_reply("0x20000000\nValidateOptions\nnot allowed").unwrap_err();
        assert!(err.contains("not allowed"));
        assert!(parse_reply("").is_err());
    }

    #[test]
    fn finds_peer_process() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let _c = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        let (_s, peer) = l.accept().unwrap();
        assert_eq!(peer_pid(peer, port), Some(std::process::id()));
    }
}
