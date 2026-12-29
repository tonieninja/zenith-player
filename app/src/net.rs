// Stan sieci: Windows sam mówi o zmianie, więc nic nie pyta w kółko.
use std::sync::atomic::{AtomicBool, Ordering};

static OFFLINE: AtomicBool = AtomicBool::new(false);

/// Brak sieci albo włączone „Tylko pobrane”: samo pobieranie i odznaka zachowują się wtedy tak samo.
pub fn offline() -> bool {
    OFFLINE.load(Ordering::Relaxed) || zenith_player_lib::only_saved()
}

fn set(off: bool) {
    if OFFLINE.swap(off, Ordering::Relaxed) != off {
        let _ = slint::invoke_from_event_loop(move || {
            crate::topbar::refresh();
            if !off {
                crate::account::online();
                crate::home::online();
                crate::covers::online();
            }
        });
    }
}

pub fn watch() {
    #[cfg(windows)]
    os::watch();
    // Linux i macOS: jądro samo mówi, czy jest droga w świat, więc nie trzeba osobnego kodu na każdy system
    #[cfg(not(windows))]
    std::thread::spawn(|| loop {
        let off = !has_route();
        set(off);
        // powrót sieci ma być widać od razu; jej brak i tak pierwsze zgłasza pobieranie
        std::thread::sleep(std::time::Duration::from_secs(if off { 5 } else { 30 }));
    });
}

/// `connect` na gnieździe UDP tylko szuka trasy i niczego nie wysyła; adresy to DNS Google.
#[cfg(not(windows))]
fn has_route() -> bool {
    use std::net::{Ipv4Addr, Ipv6Addr, UdpSocket};
    let v4 = || UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?.connect((Ipv4Addr::new(8, 8, 8, 8), 53));
    let v6 = || UdpSocket::bind((Ipv6Addr::UNSPECIFIED, 0))?.connect(("2001:4860:4860::8888", 53));
    v4().is_ok() || v6().is_ok()
}

#[cfg(windows)]
mod os {
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicBool, AtomicI32, Ordering::SeqCst};
    use windows::core::{s, w};
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

    // NL_NETWORK_CONNECTIVITY_HINT
    #[repr(C)]
    struct Hint {
        level: i32,
        cost: i32,
        flags: [u8; 3],
    }
    // NetworkConnectivityLevelHint: brak sieci, sama sieć lokalna, strona logowania hotelu
    const NONE: i32 = 1;
    const LOCAL: i32 = 2;
    const PORTAL: i32 = 4;

    static LEVEL: AtomicI32 = AtomicI32::new(0);
    static ASKING: AtomicBool = AtomicBool::new(false);

    type Notify = unsafe extern "system" fn(
        extern "system" fn(*const c_void, Hint),
        *const c_void,
        u8,
        *mut *mut c_void,
    ) -> u32;

    extern "system" fn changed(_: *const c_void, hint: Hint) {
        LEVEL.store(hint.level, SeqCst);
        if !matches!(hint.level, LOCAL | PORTAL) {
            super::set(hint.level == NONE);
        } else if !ASKING.swap(true, SeqCst) {
            std::thread::spawn(ask);
        }
    }

    // filtr DNS w domu wygląda dla Windowsa jak router bez internetu, więc rozstrzyga odpowiedź YouTube
    fn off(level: i32, reaches: impl FnOnce() -> bool) -> bool {
        match level {
            LOCAL | PORTAL => !reaches(),
            _ => level == NONE,
        }
    }

    fn ask() {
        loop {
            let level = LEVEL.load(SeqCst);
            let off = off(level, zenith_player_lib::native_audio::youtube_reachable);
            if LEVEL.load(SeqCst) != level {
                continue;
            }
            super::set(off);
            if !off || level == NONE {
                break;
            }
            std::thread::sleep(std::time::Duration::from_secs(15));
        }
        ASKING.store(false, SeqCst);
    }

    pub fn watch() {
        // SAFETY: typ odpowiada netioapi.h, a wywołanie zwrotne i uchwyt żyją do końca procesu
        unsafe {
            // funkcja jest od Windows 10 2004, więc import wprost nie pozwoliłby starszym uruchomić programu
            let Some(f) = LoadLibraryW(w!("iphlpapi.dll")).ok().and_then(|lib| {
                GetProcAddress(lib, s!("NotifyNetworkConnectivityHintChange"))
            }) else {
                return;
            };
            let notify = std::mem::transmute::<unsafe extern "system" fn() -> isize, Notify>(f);
            let mut handle = std::ptr::null_mut();
            let code = notify(changed, std::ptr::null(), 1, &mut handle);
            if code != 0 {
                zenith_player_lib::diag::warn(format!("[app] network watch: {code}"));
            }
        }
    }

    #[test]
    fn a_router_without_internet_counts_as_offline_and_a_dns_filter_does_not() {
        assert!(off(NONE, || unreachable!()));
        assert!(off(LOCAL, || false) && off(PORTAL, || false));
        assert!(!off(LOCAL, || true));
        assert!(!off(3, || unreachable!()));
    }
}
