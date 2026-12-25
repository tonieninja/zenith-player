use std::future::Future;
use std::sync::atomic::{AtomicU64, AtomicU8, Ordering};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::now_secs;

/// Wybór użytkownika; Auto zależy od tego, czy sieć jest taryfowa i czy łącze nadąża.
#[derive(Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum Choice {
    #[default]
    Auto,
    Low,
    Normal,
    High,
}

/// Low to ok. 50 kb/s, Normal ok. 130 kb/s, High też 256 kb/s z konta Premium.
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
// 0: system nie powiedział, 1: nie, 2: tak
static METERED: AtomicU8 = AtomicU8::new(0);
static ASKED_AT: AtomicU64 = AtomicU64::new(0);
const ASK_EVERY: u64 = 20;
static SLOW_UNTIL: AtomicU64 = AtomicU64::new(0);
// o ile stopni zeszło Auto: 1 bez plików bezstratnych z internetu, 2 zwykła jakość, 3 najmniejsza
static SLOW_STEP: AtomicU8 = AtomicU8::new(0);
const SLOW_FOR: u64 = 10 * 60;

tokio::task_local! {
    static FORCED: Tier;
}

fn pick(p: Prefs, metered: bool, slow: u8) -> Tier {
    match if metered { p.metered } else { p.stream } {
        Choice::Low => Tier::Low,
        Choice::Normal => Tier::Normal,
        Choice::High => Tier::High,
        Choice::Auto if slow >= 3 => Tier::Low,
        Choice::Auto if metered || slow == 2 => Tier::Normal,
        Choice::Auto => Tier::High,
    }
}

fn prefs() -> Prefs {
    *PREFS.lock().unwrap_or_else(|e| e.into_inner())
}

fn is_metered() -> bool {
    METERED.load(Ordering::Relaxed) == 2
}

fn slow_step() -> u8 {
    match now_secs() < SLOW_UNTIL.load(Ordering::Relaxed) {
        true => SLOW_STEP.load(Ordering::Relaxed),
        false => 0,
    }
}

/// Jakość następnego adresu: do grania albo ta, którą narzuca pobieranie.
pub fn tier() -> Tier {
    FORCED
        .try_with(|t| *t)
        .unwrap_or_else(|_| pick(prefs(), is_metered(), slow_step()))
}

/// Czy wolno pobierać na zapas: nie w sieci taryfowej ani przy oszczędzaniu danych.
pub async fn may_guess() -> bool {
    // przy starcie programu nikt jeszcze nie zapytał systemu o rodzaj sieci
    let metered = crate::rt::spawn_blocking(read_metered).await;
    metered.ok().flatten() != Some(true) && tier() != Tier::Low
}

/// Czy łącze udźwignie plik bezstratny z internetu, ok. 1 Mb/s.
pub fn lossless_fits() -> bool {
    tier() == Tier::High && slow_step() == 0
}

/// Pobrany plik zostaje na lata, więc Auto bierze najlepszą jakość także na wolnym łączu.
pub fn file_tier() -> Tier {
    let file = prefs().file;
    pick(
        Prefs {
            stream: file,
            ..Prefs::default()
        },
        false,
        0,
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

/// Muzyka stanęła, bo dane nie nadążyły: na jakiś czas Auto schodzi o stopień niżej.
pub fn note_stall(src: &str) {
    let next = lower(
        slow_step(),
        src.contains("/server/"),
        crate::stream::plays_premium(),
    );
    crate::diag::log(format!(
        "[Zenith] slow network, step {next} down for 10 min"
    ));
    SLOW_STEP.store(next, Ordering::Relaxed);
    SLOW_UNTIL.store(now_secs() + SLOW_FOR, Ordering::Relaxed);
}

/// Bez Premium wysoka i zwykła to ten sam plik, więc stopień 2 nic by nie odciążył.
fn lower(now: u8, server: bool, premium: bool) -> u8 {
    match (server, premium) {
        (true, _) => now.max(1),
        (false, true) if now < 2 => 2,
        _ => 3,
    }
}

/// Odpytanie systemu idzie w tle, żeby pierwszy dźwięk na nie nie czekał.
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
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
    // SAFETY: CoUninitialize domyka udane CoInitializeEx, gdy obiekt z read_cost jest już zwolniony
    let cost = unsafe {
        let com = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
        let cost = read_cost();
        if com {
            CoUninitialize();
        }
        cost
    };
    metered_cost(cost.ok()?)
}

// to samo, co NetworkInformation z WinRT, ale bez trzech bibliotek, które ono zostawia w pamięci
#[cfg(windows)]
fn read_cost() -> windows_core::Result<u32> {
    use windows::Win32::Networking::NetworkListManager::{INetworkCostManager, NetworkListManager};
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
    let mut cost = 0;
    // SAFETY: COM włączony przez wołającego; pusty adres pyta o całe łącze, a cost żyje przez wywołanie
    unsafe {
        let m: INetworkCostManager = CoCreateInstance(&NetworkListManager, None, CLSCTX_ALL)?;
        m.GetCost(&mut cost, std::ptr::null())?;
    }
    Ok(cost)
}

#[cfg(windows)]
fn metered_cost(cost: u32) -> Option<bool> {
    use windows::Win32::Networking::NetworkListManager as nlm;
    let paid = nlm::NLM_CONNECTION_COST_FIXED.0
        | nlm::NLM_CONNECTION_COST_VARIABLE.0
        | nlm::NLM_CONNECTION_COST_ROAMING.0;
    (cost != 0).then_some(cost & paid as u32 != 0)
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
    // Flatpak nie dosięga NetworkManagera, ale portal odpowiada na to samo pytanie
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
        // 1 i 3: tak oraz „raczej tak” (telefon jako modem)
        Ok(m) if m > 0 => Some(matches!(m, 1 | 3)),
        _ => portal().ok(),
    }
}

// macOS zdradza to tylko przez Network.framework; dopisać, gdy ktoś poprosi o osobną jakość na Macu
#[cfg(not(any(windows, target_os = "linux")))]
fn ask_system() -> Option<bool> {
    None
}

/// Wybór jakości z bazy.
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

/// `null`, gdy system nie umie powiedzieć, czy sieć jest taryfowa.
pub fn network_metered() -> Option<bool> {
    read_metered()
}

#[cfg(test)]
mod tests {
    use super::{lower, pick, with_tier, Choice, Prefs, Tier};

    #[cfg(windows)]
    #[test]
    fn network_cost_flags_tell_a_metered_network() {
        assert_eq!(super::metered_cost(0), None);
        assert_eq!(super::metered_cost(1), Some(false));
        // limit blisko (0x80000) nie zmienia rodzaju sieci, a roaming (0x40000) kosztuje zawsze
        assert_eq!(super::metered_cost(1 | 0x80000), Some(false));
        assert_eq!(super::metered_cost(1 | 0x40000), Some(true));
        assert_eq!(super::metered_cost(4), Some(true));
    }

    #[test]
    fn auto_saves_data_only_on_a_metered_or_a_slow_network() {
        let auto = Prefs::default();
        assert_eq!(pick(auto, false, 0), Tier::High);
        assert_eq!(pick(auto, false, 1), Tier::High);
        assert_eq!(pick(auto, false, 2), Tier::Normal);
        assert_eq!(pick(auto, true, 0), Tier::Normal);
        assert_eq!(pick(auto, false, 3), Tier::Low);
        assert_eq!(pick(auto, true, 3), Tier::Low);
        let own = Prefs {
            stream: Choice::High,
            metered: Choice::Low,
            file: Choice::Normal,
        };
        assert_eq!(pick(own, false, 3), Tier::High, "własny wybór wygrywa");
        assert_eq!(pick(own, true, 0), Tier::Low);
    }

    #[test]
    fn a_slow_network_takes_quality_down_one_step_at_a_time() {
        let steps = |premium| {
            let first = lower(0, true, premium);
            let second = lower(first, false, premium);
            [first, second, lower(second, false, premium)]
        };
        assert_eq!(steps(true), [1, 2, 3]);
        assert_eq!(steps(false), [1, 3, 3]);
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
