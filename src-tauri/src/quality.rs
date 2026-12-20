use std::future::Future;
use std::sync::atomic::{AtomicU64, AtomicU8, Ordering};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::now_secs;

#[derive(Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum Choice {
    #[default]
    Auto,
    Low,
    Normal,
    High,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tier {
    Low,
    Normal,
    High,
}

#[derive(Deserialize, Clone, Copy, Default)]
pub struct Prefs {
    stream: Choice,
    metered: Choice,
    file: Choice,
}

static PREFS: Mutex<Prefs> = Mutex::new(Prefs {
    stream: Choice::Auto,
    metered: Choice::Auto,
    file: Choice::Auto,
});
static METERED: AtomicU8 = AtomicU8::new(0);
static ASKED_AT: AtomicU64 = AtomicU64::new(0);
const ASK_EVERY: u64 = 20;
static SLOW_UNTIL: AtomicU64 = AtomicU64::new(0);
const SLOW_FOR: u64 = 10 * 60;

tokio::task_local! {
    static FORCED: Tier;
}

fn pick(p: Prefs, metered: bool, slow: bool) -> Tier {
    match if metered { p.metered } else { p.stream } {
        Choice::Low => Tier::Low,
        Choice::Normal => Tier::Normal,
        Choice::High => Tier::High,
        Choice::Auto if slow => Tier::Low,
        Choice::Auto if metered => Tier::Normal,
        Choice::Auto => Tier::High,
    }
}

fn prefs() -> Prefs {
    *PREFS.lock().unwrap_or_else(|e| e.into_inner())
}

fn is_metered() -> bool {
    METERED.load(Ordering::Relaxed) == 2
}

pub fn tier() -> Tier {
    FORCED.try_with(|t| *t).unwrap_or_else(|_| {
        let slow = now_secs() < SLOW_UNTIL.load(Ordering::Relaxed);
        pick(prefs(), is_metered(), slow)
    })
}

pub fn file_tier() -> Tier {
    let file = prefs().file;
    pick(
        Prefs {
            stream: file,
            ..Prefs::default()
        },
        false,
        false,
    )
}

pub async fn with_tier<F: Future>(t: Tier, f: F) -> F::Output {
    FORCED.scope(t, f).await
}

pub fn max_video_height() -> u32 {
    match tier() {
        Tier::Low => 360,
        Tier::Normal => 720,
        Tier::High => 1440,
    }
}

pub fn note_stall() {
    if tier() != Tier::Low {
        crate::diag::log("[Zenith] slow network, smaller streams for 10 min".to_string());
    }
    SLOW_UNTIL.store(now_secs() + SLOW_FOR, Ordering::Relaxed);
}

pub fn refresh_metered() {
    let now = now_secs();
    if now.saturating_sub(ASKED_AT.swap(now, Ordering::Relaxed)) < ASK_EVERY {
        return;
    }
    crate::rt::spawn_blocking(read_metered);
}

fn read_metered() -> Option<bool> {
    let got = ask_system();
    METERED.store(got.map_or(0, |m| 1 + u8::from(m)), Ordering::Relaxed);
    got
}

#[cfg(windows)]
fn ask_system() -> Option<bool> {
    use windows::Networking::Connectivity::{NetworkCostType, NetworkInformation};
    let cost = NetworkInformation::GetInternetConnectionProfile()
        .and_then(|p| p.GetConnectionCost())
        .ok()?;
    let kind = cost.NetworkCostType().ok()?;
    Some(
        matches!(kind, NetworkCostType::Fixed | NetworkCostType::Variable)
            || cost.Roaming().unwrap_or(false),
    )
}

#[cfg(target_os = "linux")]
fn ask_system() -> Option<bool> {
    use zbus::blocking::{Connection, Proxy};
    let manager = || -> zbus::Result<u32> {
        let name = "org.freedesktop.NetworkManager";
        Proxy::new(
            &Connection::system()?,
            name,
            "/org/freedesktop/NetworkManager",
            name,
        )?
        .get_property("Metered")
    };
    let portal = || -> zbus::Result<bool> {
        Proxy::new(
            &Connection::session()?,
            "org.freedesktop.portal.Desktop",
            "/org/freedesktop/portal/desktop",
            "org.freedesktop.portal.NetworkMonitor",
        )?
        .call("GetMetered", &())
    };
    match manager() {
        Ok(m) if m > 0 => Some(matches!(m, 1 | 3)),
        _ => portal().ok(),
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
fn ask_system() -> Option<bool> {
    None
}

pub fn restore() {
    let read = |key: &str| match crate::prefs::value(key).as_deref() {
        Some("low") => Choice::Low,
        Some("normal") => Choice::Normal,
        Some("high") => Choice::High,
        _ => Choice::Auto,
    };
    *PREFS.lock().unwrap_or_else(|e| e.into_inner()) = Prefs {
        stream: read("zenith_quality"),
        metered: read("zenith_quality_metered"),
        file: read("zenith_quality_file"),
    };
}

#[tauri::command]
pub fn quality_set(prefs: Prefs) {
    *PREFS.lock().unwrap_or_else(|e| e.into_inner()) = prefs;
    refresh_metered();
}

#[tauri::command(async)]
pub fn network_metered() -> Option<bool> {
    read_metered()
}

#[cfg(test)]
mod tests {
    use super::{pick, with_tier, Choice, Prefs, Tier};

    #[test]
    fn auto_saves_data_only_on_a_metered_or_a_slow_network() {
        let auto = Prefs::default();
        assert_eq!(pick(auto, false, false), Tier::High);
        assert_eq!(pick(auto, true, false), Tier::Normal);
        assert_eq!(pick(auto, false, true), Tier::Low);
        assert_eq!(pick(auto, true, true), Tier::Low);
        let own = Prefs {
            stream: Choice::High,
            metered: Choice::Low,
            file: Choice::Normal,
        };
        assert_eq!(pick(own, false, true), Tier::High, "własny wybór wygrywa");
        assert_eq!(pick(own, true, false), Tier::Low);
    }

    #[tokio::test]
    async fn a_download_has_its_own_quality() {
        assert_eq!(super::tier(), Tier::High);
        with_tier(Tier::Low, async {
            assert_eq!(super::tier(), Tier::Low);
            assert_eq!(super::max_video_height(), 360);
        })
        .await;
        assert_eq!(super::tier(), Tier::High);
    }
}
