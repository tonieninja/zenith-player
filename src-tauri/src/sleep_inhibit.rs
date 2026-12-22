// Windows i macOS same wstrzymują uśpienie przy grającym strumieniu audio; Linux tego nie robi,
// więc otwarte wyjście trzyma blokadę przez portal, a bez portalu przez logind.
use std::sync::atomic::{AtomicBool, Ordering};

static HELD: AtomicBool = AtomicBool::new(false);
static SCREEN: AtomicBool = AtomicBool::new(false);

fn changed(flag: &AtomicBool, on: bool) -> bool {
    flag.swap(on, Ordering::SeqCst) != on
}

/// Wołane z pętli wyjścia przy każdym obrocie; do systemu idzie tylko zmiana stanu.
pub fn hold(on: bool) {
    if changed(&HELD, on) {
        imp::send(false, on);
    }
}

/// Ekran nie gaśnie; na Windows robi to okno, bo tam blokada należy do wątku, który ją założył.
pub fn hold_screen(on: bool) {
    if changed(&SCREEN, on) {
        imp::send(true, on);
    }
}

/// Odtwarzanie przez WebView, gdy natywny silnik nie wystartował i jego pętla nie istnieje.
#[tauri::command]
pub fn sleep_inhibit_web(on: bool) {
    hold(on);
}

#[cfg(windows)]
mod imp {
    pub fn send(_screen: bool, _on: bool) {}
}

#[cfg(target_os = "macos")]
mod imp {
    use std::process::{Child, Command};
    use std::sync::Mutex;

    static AWAKE: Mutex<Option<Child>> = Mutex::new(None);

    pub fn send(screen: bool, on: bool) {
        if !screen {
            return;
        }
        let mut held = AWAKE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(mut child) = held.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        if on {
            // -w: blokada znika razem z aplikacją, nawet gdy ta się wysypie
            let pid = std::process::id().to_string();
            *held = Command::new("/usr/bin/caffeinate")
                .args(["-d", "-w", &pid])
                .spawn()
                .ok();
        }
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use std::collections::HashMap;
    use std::sync::mpsc::{channel, Sender};
    use std::sync::{Mutex, OnceLock};
    use zbus::blocking::Connection;
    use zbus::zvariant::{OwnedFd, OwnedObjectPath, Value};

    const PORTAL: &str = "org.freedesktop.portal.Desktop";
    // flaga 4 to tylko uśpienie: ekran może gasnąć i blokować się jak zwykle; 8 trzyma też ekran
    const INHIBIT: [u32; 2] = [4, 4 | 8];

    enum Held {
        // portal zdejmuje blokadę, gdy zamknie się połączenie, więc trzymamy je razem z uchwytem
        Portal(Connection, OwnedObjectPath),
        // logind zdejmuje blokadę przy zamknięciu deskryptora
        Logind(#[allow(dead_code)] OwnedFd),
    }

    fn portal(screen: bool) -> zbus::Result<Held> {
        let conn = Connection::session()?;
        let mut opts: HashMap<&str, Value> = HashMap::new();
        opts.insert("reason", Value::from("Playing music"));
        let reply = conn.call_method(
            Some(PORTAL),
            "/org/freedesktop/portal/desktop",
            Some("org.freedesktop.portal.Inhibit"),
            "Inhibit",
            &("", INHIBIT[screen as usize], opts),
        )?;
        let handle: OwnedObjectPath = reply.body().deserialize()?;
        Ok(Held::Portal(conn, handle))
    }

    fn logind() -> zbus::Result<Held> {
        let conn = Connection::system()?;
        let reply = conn.call_method(
            Some("org.freedesktop.login1"),
            "/org/freedesktop/login1",
            Some("org.freedesktop.login1.Manager"),
            "Inhibit",
            &("idle", "Zenith", "Playing music", "block"),
        )?;
        let fd: OwnedFd = reply.body().deserialize()?;
        Ok(Held::Logind(fd))
    }

    fn release(held: Held) {
        if let Held::Portal(conn, handle) = held {
            let _ = conn.call_method(
                Some(PORTAL),
                handle.as_str(),
                Some("org.freedesktop.portal.Request"),
                "Close",
                &(),
            );
        }
    }

    // D-Bus potrafi czekać do 25 s, więc wywołania idą z osobnego wątku, a nie z pętli audio
    pub fn send(screen: bool, on: bool) {
        static TX: OnceLock<Mutex<Sender<(bool, bool)>>> = OnceLock::new();
        let tx = TX.get_or_init(|| {
            let (tx, rx) = channel::<(bool, bool)>();
            let _ = std::thread::Builder::new()
                .name("zenith-inhibit".into())
                .spawn(move || {
                    let mut both: [Option<Held>; 2] = [None, None];
                    for (screen, on) in rx {
                        let held = &mut both[screen as usize];
                        if on && held.is_none() {
                            *held = portal(screen)
                                .or_else(|_| logind())
                                .map_err(|e| {
                                    crate::diag::warn(format!("[zenith] sleep inhibit: {e}"))
                                })
                                .ok();
                        } else if !on {
                            if let Some(h) = held.take() {
                                release(h);
                            }
                        }
                    }
                });
            Mutex::new(tx)
        });
        if let Ok(tx) = tx.lock() {
            let _ = tx.send((screen, on));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_change_reaches_the_system() {
        let flag = AtomicBool::new(false);
        assert!(!changed(&flag, false));
        assert!(changed(&flag, true));
        assert!(!changed(&flag, true));
        assert!(changed(&flag, false));
    }
}
