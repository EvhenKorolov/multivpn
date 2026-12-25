//! История для графиков: живые замеры в памяти, трафик и стабильность на диске.
use crate::settings::data_dir;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, VecDeque},
    fs, io,
    path::PathBuf,
};

const LIVE_SECS: usize = 900;
const HOURS_KEPT: u64 = 24 * 31;
const SLOTS_KEPT: u64 = 6 * 24 * 2;
const EVENTS_KEPT: usize = 100;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Event {
    /// Время, мс.
    pub t: u64,
    /// up, drop, restored, fail
    pub kind: String,
    pub text: String,
    /// Сколько длился обрыв, мс.
    #[serde(default)]
    pub gap: u64,
}

#[derive(Clone, Serialize)]
pub struct Sample {
    pub t: u64,
    pub rx: u64,
    pub tx: u64,
    pub ping: Option<f32>,
    pub lost: bool,
    pub up: bool,
}

#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct History {
    /// Номер часа от 1970 года -> [получено, отправлено].
    pub hours: BTreeMap<u64, [u64; 2]>,
    /// Номер десятиминутки -> [секунд на связи, секунд обрыва].
    pub slots: BTreeMap<u64, [u32; 2]>,
    pub events: VecDeque<Event>,
    pub server: String,
    /// Шифр, о котором договорились с сервером в прошлый раз.
    pub cipher: String,
    #[serde(skip)]
    pub live: VecDeque<Sample>,
    #[serde(skip)]
    last: (u64, u64),
}

#[derive(Default)]
pub struct Stats {
    profiles: BTreeMap<String, History>,
    dirty: bool,
}

fn file() -> PathBuf {
    data_dir().join("history.json")
}

impl Stats {
    pub fn load() -> Stats {
        let profiles = fs::read(file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Stats { profiles, dirty: false }
    }

    pub fn save(&mut self) -> io::Result<()> {
        if !std::mem::take(&mut self.dirty) {
            return Ok(());
        }
        fs::create_dir_all(data_dir())?;
        let tmp = file().with_extension("json.tmp");
        fs::write(&tmp, serde_json::to_vec(&self.profiles)?)?;
        fs::rename(tmp, file())
    }

    fn entry(&mut self, id: &str) -> &mut History {
        self.dirty = true;
        self.profiles.entry(id.to_string()).or_default()
    }

    /// Раз в секунду для каждого активного туннеля. rx и tx это счётчики openvpn.
    pub fn sample(&mut self, id: &str, now_ms: u64, up: bool, rx: u64, tx: u64, ping: (Option<f32>, bool)) {
        let h = self.entry(id);
        let secs = now_ms / 1000;
        // После перезапуска процесса счётчики начинаются с нуля.
        let delta = |now: u64, was: u64| if now >= was { now - was } else { now };
        let (drx, dtx) = (delta(rx, h.last.0), delta(tx, h.last.1));
        h.last = (rx, tx);
        if drx + dtx > 0 {
            let hour = h.hours.entry(secs / 3600).or_default();
            hour[0] += drx;
            hour[1] += dtx;
        }
        h.slots.entry(secs / 600).or_default()[!up as usize] += 1;
        while h.hours.first_key_value().is_some_and(|(k, _)| k + HOURS_KEPT < secs / 3600) {
            h.hours.pop_first();
        }
        while h.slots.first_key_value().is_some_and(|(k, _)| k + SLOTS_KEPT < secs / 600) {
            h.slots.pop_first();
        }
        if h.live.len() == LIVE_SECS {
            h.live.pop_front();
        }
        h.live.push_back(Sample { t: now_ms, rx: drx, tx: dtx, ping: ping.0, lost: ping.1, up });
    }

    /// Новое подключение: счётчики openvpn снова с нуля.
    pub fn reset_counters(&mut self, id: &str) {
        self.entry(id).last = (0, 0);
    }

    pub fn event(&mut self, id: &str, event: Event) {
        let events = &mut self.entry(id).events;
        if events.len() == EVENTS_KEPT {
            events.pop_front();
        }
        events.push_back(event);
    }

    pub fn set_server(&mut self, id: &str, ip: &str) {
        self.entry(id).server = ip.to_string();
    }

    pub fn set_cipher(&mut self, id: &str, cipher: &str) {
        let h = self.entry(id);
        if h.cipher != cipher {
            h.cipher = cipher.to_string();
            self.dirty = true;
        }
    }

    /// Драйвер OpenVPN умеет только шифры AES-GCM.
    pub fn offloadable(&self, id: &str) -> bool {
        self.profiles.get(id).is_some_and(|h| h.cipher.starts_with("AES-") && h.cipher.ends_with("-GCM"))
    }

    pub fn server(&self, id: &str) -> Option<&str> {
        self.profiles.get(id).map(|h| h.server.as_str()).filter(|s| !s.is_empty())
    }

    pub fn all(&self) -> BTreeMap<String, History> {
        self.profiles.clone()
    }

    pub fn live(&self, since: u64) -> BTreeMap<String, Vec<Sample>> {
        self.profiles
            .iter()
            .map(|(id, h)| (id.clone(), h.live.iter().filter(|s| s.t > since).cloned().collect()))
            .collect()
    }

    pub fn forget(&mut self, id: &str) {
        self.dirty |= self.profiles.remove(id).is_some();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_traffic_and_uptime() {
        let mut s = Stats::default();
        let t = 1_800_000_000_000;
        s.sample("a", t, true, 100, 10, (Some(5.0), false));
        s.sample("a", t + 1000, true, 150, 10, (None, false));
        s.sample("a", t + 2000, false, 150, 10, (None, false));
        s.sample("a", t + 3000, true, 30, 5, (None, false)); // процесс перезапустился
        let h = &s.all()["a"];
        assert_eq!(h.hours.values().next(), Some(&[180, 15]));
        assert_eq!(h.slots.values().next(), Some(&[3, 1]));
        assert_eq!(h.live.len(), 4);
        // Старое удаляется.
        s.sample("a", t + 40 * 24 * 3600 * 1000, true, 30, 5, (None, false));
        assert_eq!(s.all()["a"].slots.len(), 1);
        assert!(s.all()["a"].hours.is_empty());
    }
}
