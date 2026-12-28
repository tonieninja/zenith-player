//! Zdarzenia silnika, które widać poza listami: nieudany utwór, stan bazy, linki zenith://, premiery i tytuł okna.
use crate::toast::{self, Tone};
use crate::ui::{AppWindow, Nav};
use serde_json::Value;
use slint::ComponentHandle;
use zenith_player_lib::{self as zp, innertube, native_audio::headless, DbHealth};

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

/// Powód i to, czy warto podsunąć logowanie.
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
    if kind == "nomatch" {
        let title = headless::with_queue(|q, _| q.iter().find(|t| t["id"] == p["id"]).map(|t| t["title"].clone()));
        let title = title.and_then(|t| t.as_str().map(String::from)).unwrap_or_default();
        return toast::push(&crate::spotify::not_found(&[title]), Tone::Error);
    }
    if kind == "notsaved" {
        let off = |_: &AppWindow| crate::topbar::only_saved(false);
        return toast::push_action(&tr("dlOnlySkip"), Tone::Info, 6000, &tr("dlOnlyOff"), off);
    }
    let sure = matches!(kind, "age" | "gone" | "region" | "restricted" | "ratelimit");
    if !sure && p["stuck"] != true {
        return toast::push(&tr("streamUnavailable"), Tone::Error);
    }
    let (key, ask) = match (kind, p["id"].as_str().unwrap_or("")) {
        // litera na końcu id: plik z dysku albo własny serwer, więc YouTube nie ma tu nic do rzeczy
        ("gone", id) if id.ends_with('L') => ("streamFileGone", false),
        ("gone", id) if id.ends_with(['S', 'R']) => ("streamUnavailable", false),
        _ => reason(kind, w.global::<Nav>().get_authed()),
    };
    let sign_in = |_: &AppWindow| crate::account::open(false);
    if let Some(wait) = p["wait"].as_u64() {
        let line = move |left: u64| {
            let time = crate::trackmenu::clock(left as f64);
            format!("{} {}", tr(key), tr("streamRetryIn").replace("{time}", &time))
        };
        let action = ask.then(|| (tr("signIn"), std::rc::Rc::new(sign_in) as _));
        let next = move || headless::retry_left().map(|left| line(left.as_secs()));
        toast::live(&line(wait), Tone::Error, action, next);
    } else if ask {
        toast::push_action(&tr(key), Tone::Error, 6000, &tr("signIn"), sign_in);
    } else {
        toast::push(&tr(key), Tone::Error);
    }
}

/// Po odmowie strony i wyszukiwarka stoją, a dymek odlicza, kiedy znów odpowiedzą.
pub fn youtube_paused() {
    // zatrzymany utwór ma już własne odliczanie
    if headless::retry_left().is_some() {
        return;
    }
    let line = || {
        let time = crate::trackmenu::clock(zp::pace::left()?.as_secs_f64());
        Some(tr("errRateLimited").replace("{time}", &time))
    };
    if let Some(text) = line() {
        toast::live(&text, Tone::Error, None, line);
    }
}

/// Pierwszy start po 4.x: co się zmieniło i pytanie o raporty; bez odpowiedzi nic nie wychodzi i pytanie wróci.
pub fn after_upgrade() {
    if !zp::from4::asks_about_reports() {
        return;
    }
    let ask = crate::library::Ask {
        title: tr("upgradeTitle"),
        text: [Some("upgradeDesc"), zp::from4::secrets_left_behind().then_some("upgradeRetype"), Some("crashReportsDesc")]
            .into_iter()
            .flatten()
            .map(tr)
            .collect::<Vec<_>>()
            .join("\n\n"),
        ok: tr("crashReports"),
        cancel: tr("upgradeNo"),
        ..Default::default()
    };
    crate::library::ask_free(ask, |_, which| {
        zp::prefs::put("zenith_crash_reports", if which == 1 { "1" } else { "0" });
        crate::settings::refresh();
    });
}

/// uszkodzona albo zablokowana baza wyłącza historię i bibliotekę, więc okno mówi o tym od razu.
pub fn database(health: Option<DbHealth>) {
    match health {
        Some(DbHealth::Restored) => toast::push_for(&tr("dbRestored"), Tone::Info, 12_000),
        Some(DbHealth::Fresh) => toast::push_for(&tr("dbFresh"), Tone::Error, 15_000),
        Some(DbHealth::NotSaved) => toast::push_for(&tr("dbNotSaved"), Tone::Error, 20_000),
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
            zp::diag::warn(format!("[app] zenith:// links: {e}"));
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

/// Wtyczka „window-title”: „wykonawca - tytuł | Zenith” albo wzór z ustawień.
pub fn title(track: &Value) -> String {
    let (artist, title) = (track["artist"].as_str().unwrap_or(""), track["title"].as_str().unwrap_or(""));
    match (artist, title) {
        _ if !crate::settings::plugin_on("window-title") => "Zenith".into(),
        (_, "") => "Zenith".into(),
        _ if !crate::plugin_opts::pick("window-title:pattern").is_empty() => {
            filled(&crate::plugin_opts::pick("window-title:pattern"), track)
        }
        ("", t) => format!("{t} | Zenith"),
        (a, t) => format!("{a} - {t} | Zenith"),
    }
}

/// Wzór tytułu z danymi utworu; tytuł z nawiasami klamrowymi w nazwie nie może się podstawić drugi raz.
fn filled(pattern: &str, track: &Value) -> String {
    let mut out = String::new();
    let mut rest = pattern;
    while let Some((before, after)) = rest.split_once('{') {
        out.push_str(before);
        let known = after.split_once('}').filter(|(k, _)| matches!(*k, "title" | "artist" | "album"));
        rest = match known {
            Some((k, tail)) => {
                out.push_str(track[k].as_str().unwrap_or(""));
                tail
            }
            None => {
                out.push('{');
                after
            }
        };
    }
    out + rest
}

thread_local! {
    static AWAY: slint::Timer = slint::Timer::default();
    // utwór zatrzymany przez wyjście z okna; tylko jego wolno samemu wznowić
    static PAUSED: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// auto-pause-blur: przejście do innego programu pauzuje; mini i nakładka to dalej Zenith.
pub fn focus_lost() {
    if !crate::settings::plugin_on("auto-pause-blur") {
        return;
    }
    // nowe okno dostaje fokus dopiero po tym, jak stare go straci
    let wait = 100 + crate::plugin_opts::level("auto-pause-blur:wait") as u64 * 1000;
    AWAY.with(|t| {
        t.start(slint::TimerMode::SingleShot, std::time::Duration::from_millis(wait), || {
            let now = zp::native_audio::zaudio_snapshot();
            if !ours_in_front() && !crate::account::signing() && !now.paused {
                PAUSED.set(crate::plugin_opts::is_on("auto-pause-blur:resume").then_some(now.src));
                headless::pause_local();
            }
        })
    });
}

pub fn focus_back() {
    AWAY.with(slint::Timer::stop);
    let now = zp::native_audio::zaudio_snapshot();
    if PAUSED.take().is_some_and(|src| src == now.src && now.paused) {
        crate::player::on_action("toggle-play");
    }
}

#[cfg(windows)]
fn ours_in_front() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    let mut pid = 0;
    // SAFETY: pusty uchwyt daje 0, a pid żyje przez całe wywołanie
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid)) };
    pid == std::process::id()
}

#[cfg(not(windows))]
fn ours_in_front() -> bool {
    crate::mini::focused() || crate::overlay::focused()
}

/// Winit wie tylko o własnych oknach, więc pytanie idzie do każdego z osobna.
#[cfg(not(windows))]
pub fn has_focus(w: &slint::Window) -> bool {
    use i_slint_backend_winit::WinitWindowAccessor;
    w.with_winit_window(|ww| ww.has_focus()).unwrap_or(false)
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
