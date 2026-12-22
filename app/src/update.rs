// Aktualizacje w oknie natywnym (useAppUpdate, UpdateRow): sprawdzenie wydań przy starcie, co 6 h i na żądanie.
// shortcut: bez instalacji na miejscu (minisign, NSIS, AppImage), dojdzie z pakowaniem okna natywnego w etapie 6
use crate::toast::Tone;
use crate::ui::SetRow;
use std::cell::{Cell, RefCell};
use std::time::Duration;
use zenith_player_lib::release_check::{self, Release};
use zenith_player_lib::{self as zp, prefs};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const SHOWN: &str = "zenith_update_shown";
const CHANGELOG: &str = "https://github.com/tonieninja/zenith-player/blob/main/CHANGELOG.md";
// aplikacja potrafi wisieć w zasobniku tygodniami, więc samo sprawdzenie przy starcie by nie wystarczyło
const EVERY: Duration = Duration::from_secs(6 * 3600);

thread_local! {
    static STATUS: RefCell<Option<Result<Release, ()>>> = const { RefCell::new(None) };
    static BUSY: Cell<bool> = const { Cell::new(false) };
    static TIMER: RefCell<Option<slint::Timer>> = const { RefCell::new(None) };
}

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

pub fn boot() {
    if cfg!(debug_assertions) || prefs::value("zenith_auto_update_check").as_deref() == Some("0") {
        return;
    }
    slint::Timer::single_shot(Duration::from_secs(4), || run(true));
    let t = slint::Timer::default();
    t.start(slint::TimerMode::Repeated, EVERY, || run(true));
    TIMER.with(|s| *s.borrow_mut() = Some(t));
}

/// Wynik sprawdzenia dotyczył poprzedniego kanału, więc po przełączeniu wersji próbnych znika.
pub fn channel_changed() {
    STATUS.with(|s| *s.borrow_mut() = None);
}

fn run(auto: bool) {
    if BUSY.replace(true) {
        return;
    }
    crate::settings::refresh();
    let beta = prefs::value("zenith_beta_updates").as_deref() == Some("1");
    zp::rt::spawn(async move {
        let got = release_check::check(VERSION, beta).await;
        let _ = slint::invoke_from_event_loop(move || {
            BUSY.set(false);
            match got {
                Ok(rel) => {
                    tell(auto, &rel);
                    STATUS.with(|s| *s.borrow_mut() = Some(Ok(rel)));
                }
                Err(e) => {
                    zp::diag::warn(format!("[native] update check: {e}"));
                    if !auto {
                        STATUS.with(|s| *s.borrow_mut() = Some(Err(())));
                        crate::toast::push(&tr("updateCheckFailed"), Tone::Error);
                    }
                }
            }
            crate::settings::refresh();
        });
    });
}

fn open(url: &str) {
    if let Err(e) = open::that_detached(url) {
        zp::diag::warn(format!("[native] release page: {e}"));
    }
}

fn tell(auto: bool, rel: &Release) {
    match rel {
        // okno z nowościami raz na wersję, kolejne sprawdzenia przypominają już tylko dymkiem
        Release::Newer { tag, url, .. } if auto && prefs::value(SHOWN).as_deref() == Some(tag) => {
            let url = url.clone();
            crate::toast::push_action(
                &tr("updateAvailableTag").replace("{tag}", tag),
                Tone::Success,
                20_000,
                &tr("openRelease"),
                move |_| open(&url),
            );
        }
        Release::Newer { tag, url, notes } => {
            let url = url.clone();
            let ask = crate::library::Ask {
                title: tr("updateDialogTitle").replace("{tag}", tag),
                notes: notes.clone(),
                cancel: tr("updateLater"),
                other: tr("updateChangelog"),
                ok: tr("updateDownload"),
                ..Default::default()
            };
            let shown = crate::library::ask_free(ask, move |_, which| match which {
                1 => open(&url),
                2 => open(CHANGELOG),
                _ => {}
            });
            // zajęte innym oknem dialogowym: zapyta następne sprawdzenie
            if shown {
                prefs::put(SHOWN, tag);
            }
        }
        _ if auto => {}
        Release::Ahead(tag) => crate::toast::push(
            &tr("updateAhead")
                .replace("{current}", VERSION)
                .replace("{tag}", tag),
            Tone::Info,
        ),
        Release::Current(_) => crate::toast::push(&tr("upToDate"), Tone::Success),
        Release::Missing => crate::toast::push(&tr("updateNotPublished"), Tone::Info),
    }
}

/// UpdateRow: wersja i wynik ostatniego sprawdzenia; nowsza wersja dostaje przycisk strony pobierania.
pub fn fill(r: &mut SetRow) {
    let status = STATUS.with(|s| s.borrow().clone());
    let text = match &status {
        Some(Ok(Release::Newer { tag, .. })) => tr("updateAvailableTag").replace("{tag}", tag),
        Some(Ok(Release::Ahead(tag))) => tr("updateAhead")
            .replace("{current}", VERSION)
            .replace("{tag}", tag),
        Some(Ok(Release::Current(tag))) => format!("{} ({tag})", tr("upToDate")),
        Some(Ok(Release::Missing)) => tr("updateNotPublished"),
        Some(Err(())) => tr("updateCheckFailed"),
        None => String::new(),
    };
    let version = format!("{} {VERSION}", tr("appVersion"));
    r.kind = 3;
    r.desc = if text.is_empty() {
        version
    } else {
        format!("{version} · {text}")
    }
    .into();
    let busy = BUSY.get();
    r.button = tr(if busy { "checkingUpdates" } else { "checkUpdatesShort" }).into();
    r.disabled = busy;
    if let Some(Ok(Release::Newer { .. })) = status {
        r.button_2 = tr("openRelease").into();
    }
}

pub fn press(id: &str, which: i32) -> bool {
    if id != "updates" {
        return false;
    }
    let newer = STATUS.with(|s| match s.borrow().as_ref() {
        Some(Ok(Release::Newer { url, .. })) => Some(url.clone()),
        _ => None,
    });
    match newer {
        Some(url) if which == 2 => open(&url),
        _ => run(false),
    }
    true
}

/// Link „Strona pobierania”: konkretne nowsze wydanie, jeśli je znaleziono.
pub fn release_url() -> String {
    STATUS.with(|s| match s.borrow().as_ref() {
        Some(Ok(Release::Newer { url, .. })) => url.clone(),
        _ => release_check::RELEASES.to_string(),
    })
}
