// Uśpienie w trakcie grania to decyzja użytkownika (klapa, menu), więc po wybudzeniu muzyka nie może ruszyć sama

static STARTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn init() {
    if !STARTED.swap(true, std::sync::atomic::Ordering::SeqCst) {
        imp::watch();
    }
}

// silnik pauzuje tu, bez czekania na okno, które może nie istnieć
fn suspend() {
    crate::native_audio::headless::pause_local();
    // utwór, który czeka na sieć, ruszyłby zaraz po wybudzeniu
    crate::native_audio::headless::manual();
    crate::host::emit("zenith-suspend", ());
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
        // SAFETY: params to wycieknięty Box, więc żyje do końca procesu, a handle to zwykłe miejsce na wynik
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

#[cfg(target_os = "macos")]
mod imp {
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicU32, Ordering};

    const CAN_SLEEP: u32 = 0xe000_0270;
    const WILL_SLEEP: u32 = 0xe000_0280;

    type Callback = extern "C" fn(*mut c_void, u32, u32, *mut c_void);

    #[link(name = "IOKit", kind = "framework")]
    extern "C" {
        fn IORegisterForSystemPower(
            context: *mut c_void,
            port: *mut *mut c_void,
            callback: Callback,
            notifier: *mut u32,
        ) -> u32;
        fn IONotificationPortGetRunLoopSource(port: *mut c_void) -> *mut c_void;
        fn IOAllowPowerChange(root: u32, notification: isize) -> i32;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        static kCFRunLoopDefaultMode: *const c_void;
        fn CFRunLoopGetCurrent() -> *mut c_void;
        fn CFRunLoopAddSource(run_loop: *mut c_void, source: *mut c_void, mode: *const c_void);
        fn CFRunLoopRun();
    }

    static ROOT: AtomicU32 = AtomicU32::new(0);

    extern "C" fn on_power(_: *mut c_void, _: u32, kind: u32, notification: *mut c_void) {
        if kind != CAN_SLEEP && kind != WILL_SLEEP {
            return;
        }
        if kind == WILL_SLEEP {
            // panika przez granicę FFI zamknęłaby aplikację
            let _ = std::panic::catch_unwind(super::suspend);
        }
        // bez odpowiedzi system czeka z uśpieniem 30 s
        // SAFETY: ROOT jest zapisany przed CFRunLoopRun, a notification pochodzi z tego wywołania zwrotnego
        unsafe { IOAllowPowerChange(ROOT.load(Ordering::SeqCst), notification as isize) };
    }

    pub fn watch() {
        let _ = std::thread::Builder::new()
            .name("zenith-power".into())
            // SAFETY: port i notifier przyjmą wynik, a źródło trafia do pętli tego wątku tylko po udanej rejestracji
            .spawn(|| unsafe {
                let (mut port, mut notifier) = (std::ptr::null_mut(), 0);
                let root = IORegisterForSystemPower(
                    std::ptr::null_mut(),
                    &mut port,
                    on_power,
                    &mut notifier,
                );
                if root == 0 {
                    crate::diag::warn("[zenith] sleep events unavailable".into());
                    return;
                }
                ROOT.store(root, Ordering::SeqCst);
                let source = IONotificationPortGetRunLoopSource(port);
                CFRunLoopAddSource(CFRunLoopGetCurrent(), source, kCFRunLoopDefaultMode);
                CFRunLoopRun();
            });
    }
}
