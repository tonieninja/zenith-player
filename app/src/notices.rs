//! Zdarzenia silnika, które widać poza listami: nieudany utwór, stan bazy, linki zenith://, premiery i tytuł okna.
use crate::toast::{self, Tone};
use crate::ui::{AppWindow, Nav};
use serde_json::Value;
use slint::ComponentHandle;
use zenith_player_lib::{self as zp, innertube, native_audio::headless, DbHealth};

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

/// streamStuckMessage: powód i to, czy warto podsunąć logowanie.
fn reason(kind: &str, signed_in: bool) -> (&'static str, bool) {
    match (kind, signed_in) {
        ("network", _) => ("streamBlockedNetwork", false),
        ("component", _) => ("streamBlockedComponent", false),
        ("gone", _) => ("streamGone", false),
        ("region", _) => ("streamRegion", false),
        ("restricted", _) => ("streamRestricted", false),
        ("ratelimit", _) => ("streamRateLimited", false),
        ("bot", true) => ("streamBlockedBotSignedIn", false),
        ("bot", false) => ("streamBlockedBot", true),
        ("age", true) => ("streamAgeRestrictedSignedIn", false),
        ("age", false) => ("streamAgeRestricted", true),
        (_, true) => ("streamUnavailableStuckSignedIn", false),
        (_, false) => ("streamUnavailableStuck", true),
    }
}

/// Utwór nie zagrał; gdy silnik poszedł dalej, a powód nie jest pewny, wystarczy krótkie „pomijam”.
pub fn stream_failed(w: &AppWindow, p: &Value) {
    let kind = p["kind"].as_str().unwrap_or("");
    let sure = matches!(kind, "age" | "gone" | "region" | "restricted" | "ratelimit");
    if !sure && p["stuck"] != true {
        return toast::push(&tr("streamUnavailable"), Tone::Error);
    }
    let (key, ask) = reason(kind, w.global::<Nav>().get_authed());
    if ask {
        let sign_in = |_: &AppWindow| crate::account::open(false);
        toast::push_action(&tr(key), Tone::Error, 6000, &tr("signIn"), sign_in);
    } else {
        toast::push(&tr(key), Tone::Error);
    }
}

/// useDbHealth: uszkodzona albo zablokowana baza wyłącza historię i bibliotekę, więc okno mówi o tym od razu.
pub fn database(health: Option<DbHealth>) {
    match health {
        Some(DbHealth::Restored) => toast::push_for(&tr("dbRestored"), Tone::Info, 12_000),
        Some(DbHealth::Fresh) => toast::push_for(&tr("dbFresh"), Tone::Error, 15_000),
        Some(DbHealth::Unavailable) => {
            toast::push_action(&tr("dbUnavailable"), Tone::Error, 20_000, &tr("retry"), |_| {
                zp::rt::spawn_blocking(|| {
                    let now = zp::db_retry();
                    let _ = slint::invoke_from_event_loop(move || match now {
                        None => toast::push(&tr("dbBack"), Tone::Success),
                        bad => database(bad),
                    });
                });
            })
        }
        None => {}
    }
}

/// Link zenith:// może otworzyć dowolna strona, więc nie przerywa tego, co gra: utwór czeka jako następny.
pub fn link(id: &str) {
    if !crate::settings::plugin_on("zenith-links") {
        return;
    }
    let id = id.to_string();
    zp::rt::spawn(async move {
        let list = innertube::radio_native(id.clone(), true, None).await;
        let list: Vec<Value> = list.ok().and_then(|v| v.as_array().cloned()).unwrap_or_default();
        let _ = slint::invoke_from_event_loop(move || {
            let Some(seed) = list.iter().find(|t| t["id"] == id.as_str()).or(list.first()).cloned() else {
                return toast::push(&tr("linkFailed"), Tone::Error);
            };
            if headless::shown_snapshot().paused {
                return crate::play::tracks(&seed, &list, None);
            }
            headless::insert_track(&seed, true);
            let text = tr("ctxQueuedNext").replace("{title}", seed["title"].as_str().unwrap_or(""));
            toast::push_action(&text, Tone::Info, 3200, &tr("play"), move |_| {
                crate::play::tracks(&seed, &list, None)
            });
        });
    });
}

/// Adresy zenith:// w systemie: zapis przy włączeniu wtyczki, sprzątanie przy wyłączeniu.
pub fn register_links() {
    let on = crate::settings::plugin_on("zenith-links");
    zp::rt::spawn_blocking(move || {
        if let Err(e) = zp::deeplink_register(on) {
            zp::diag::warn(format!("[native] zenith:// links: {e}"));
        }
    });
}

/// Klik w powiadomienie: jedna premiera otwiera swój album, kilka stronę nowości.
pub fn release(w: &AppWindow, id: &str) {
    let all = if id.is_empty() { Vec::new() } else { innertube::releases::releases_list().unwrap_or_default() };
    match all.iter().find(|r| r["id"] == id) {
        Some(one) => crate::play::item(one, &all, "", false),
        None => w.global::<Nav>().invoke_go("new-releases".into()),
    }
}

/// Wtyczka „window-title”: „wykonawca - tytuł | Zenith”.
pub fn title(track: &Value) -> String {
    let (artist, title) = (track["artist"].as_str().unwrap_or(""), track["title"].as_str().unwrap_or(""));
    match (artist, title) {
        _ if !crate::settings::plugin_on("window-title") => "Zenith".into(),
        (_, "") => "Zenith".into(),
        ("", t) => format!("{t} | Zenith"),
        (a, t) => format!("{a} - {t} | Zenith"),
    }
}

/// auto-pause-blur: przejście do innego programu pauzuje; mini i nakładka to dalej Zenith.
pub fn focus_lost() {
    if !crate::settings::plugin_on("auto-pause-blur") {
        return;
    }
    // nowe okno dostaje fokus dopiero po tym, jak stare go straci
    slint::Timer::single_shot(std::time::Duration::from_millis(100), || {
        if !ours_in_front() {
            headless::pause_local();
        }
    });
}

#[cfg(windows)]
fn ours_in_front() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    let mut pid = 0;
    // SAFETY: pusty uchwyt daje 0, a pid żyje przez całe wywołanie
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid)) };
    pid == std::process::id()
}

// shortcut: poza Windowsem mini i nakładka liczą się jak inny program; poprawić, gdy ktoś to zgłosi
#[cfg(not(windows))]
fn ours_in_front() -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signing_in_is_offered_only_where_it_can_help() {
        for kind in ["network", "component", "gone", "region", "restricted", "ratelimit"] {
            assert!(!reason(kind, false).1, "{kind}");
        }
        for kind in ["bot", "age", "", "other"] {
            assert!(reason(kind, false).1 && !reason(kind, true).1, "{kind}");
            assert_ne!(reason(kind, false).0, reason(kind, true).0);
        }
    }

    #[test]
    fn every_reason_has_a_text() {
        for kind in ["network", "component", "gone", "region", "restricted", "ratelimit", "bot", "age", ""] {
            for signed in [true, false] {
                let key = reason(kind, signed).0;
                assert_ne!(tr(key), key);
            }
        }
    }
}
