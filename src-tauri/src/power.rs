// Uśpienie w trakcie grania to decyzja użytkownika (klapa, menu), więc po wybudzeniu muzyka nie może ruszyć sama
use std::sync::OnceLock;
use tauri::{AppHandle, Emitter};

static APP: OnceLock<AppHandle> = OnceLock::new();

pub fn init(app: &AppHandle) {
    if APP.set(app.clone()).is_ok() {
        imp::watch();
    }
}

// silnik natywny pauzuje tu, bez czekania na okno, które może spać albo nie istnieć; WebView pauzuje okno
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
fn suspend() {
    crate::native_audio::headless::pause_local();
    if let Some(app) = APP.get() {
        let _ = app.emit("zenith-suspend", ());
    }
}

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;
    use windows_sys::Win32::System::Power::{
        PowerRegisterSuspendResumeNotification, DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{DEVICE_NOTIFY_CALLBACK, PBT_APMSUSPEND};

    unsafe extern "system" fn on_power(_: *const c_void, kind: u32, _: *const c_void) -> u32 {
        if kind == PBT_APMSUSPEND {
            // panika przez granicę FFI zamknęłaby aplikację
            let _ = std::panic::catch_unwind(super::suspend);
        }
        0
    }

    pub fn watch() {
        // system czyta parametry przez cały czas rejestracji, więc żyją do końca procesu
        let params = Box::leak(Box::new(DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS {
            Callback: Some(on_power),
            Context: std::ptr::null_mut(),
        }));
        let mut handle = std::ptr::null_mut();
        let params: *mut DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS = params;
        let err = unsafe {
            PowerRegisterSuspendResumeNotification(
                DEVICE_NOTIFY_CALLBACK,
                params.cast(),
                &mut handle,
            )
        };
        if err != 0 {
            crate::diag::warn(format!("[zenith] sleep events unavailable: {err}"));
        }
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use zbus::blocking::{Connection, Proxy};
    use zbus::zvariant::OwnedFd;

    fn run() -> zbus::Result<()> {
        let conn = Connection::system()?;
        let login = Proxy::new(
            &conn,
            "org.freedesktop.login1",
            "/org/freedesktop/login1",
            "org.freedesktop.login1.Manager",
        )?;
        // blokada „delay” wstrzymuje sen o kilka sekund, aż pauza dojdzie do silnika; logind zdejmuje ją z deskryptorem
        let delay = || {
            login
                .call::<_, _, OwnedFd>(
                    "Inhibit",
                    &("sleep", "Zenith", "Pausing music before sleep", "delay"),
                )
                .ok()
        };
        let mut held = delay();
        for msg in login.receive_signal("PrepareForSleep")? {
            if msg.body().deserialize::<bool>()? {
                super::suspend();
                drop(held.take());
            } else if held.is_none() {
                held = delay();
            }
        }
        Ok(())
    }

    pub fn watch() {
        let _ = std::thread::Builder::new()
            .name("zenith-power".into())
            .spawn(|| {
                if let Err(e) = run() {
                    crate::diag::warn(format!("[zenith] sleep events unavailable: {e}"));
                }
            });
    }
}

// shortcut: macOS nie dostaje powiadomień o uśpieniu (IORegisterForSystemPower), dopisać przy testach na Macu
#[cfg(not(any(windows, target_os = "linux")))]
mod imp {
    pub fn watch() {}
}
