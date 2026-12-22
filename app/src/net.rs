// navigator.onLine okna natywnego: Windows sam mówi o zmianie sieci, więc nic nie pyta w kółko.
use std::sync::atomic::{AtomicBool, Ordering};

static OFFLINE: AtomicBool = AtomicBool::new(false);

pub fn offline() -> bool {
    OFFLINE.load(Ordering::Relaxed)
}

#[cfg_attr(not(windows), allow(dead_code))]
fn set(off: bool) {
    if OFFLINE.swap(off, Ordering::Relaxed) != off {
        let _ = slint::invoke_from_event_loop(move || {
            crate::topbar::refresh();
            if !off {
                crate::account::online();
                crate::home::online();
            }
        });
    }
}

// shortcut: Linux i macOS zawsze jako „online”; netlink i NWPathMonitor, gdy będzie na czym je sprawdzić
pub fn watch() {
    #[cfg(windows)]
    os::watch();
}

#[cfg(windows)]
mod os {
    use std::ffi::c_void;
    use windows::core::{s, w};
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

    // NL_NETWORK_CONNECTIVITY_HINT
    #[repr(C)]
    struct Hint {
        level: i32,
        cost: i32,
        flags: [u8; 3],
    }
    // NetworkConnectivityLevelHintNone
    const NONE: i32 = 1;

    type Notify = unsafe extern "system" fn(
        extern "system" fn(*const c_void, Hint),
        *const c_void,
        u8,
        *mut *mut c_void,
    ) -> u32;

    extern "system" fn changed(_: *const c_void, hint: Hint) {
        super::set(hint.level == NONE);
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
                zenith_player_lib::diag::warn(format!("[native] network watch: {code}"));
            }
        }
    }
}
