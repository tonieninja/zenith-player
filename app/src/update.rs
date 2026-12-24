// Aktualizacje: sprawdzenie przy starcie, co 6 h i na żądanie, pobranie i instalacja.
use crate::toast::{self, Tone};
use crate::ui::SetRow;
use std::cell::{Cell, RefCell};
use std::time::Duration;
use zenith_player_lib::release_check::{self, Release};
use zenith_player_lib::updater::{self, Package};
use zenith_player_lib::{self as zp, prefs};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const SHOWN: &str = "zenith_update_shown";
const LATEST: &str = "https://github.com/tonieninja/zenith-player/releases/latest";
const CHANGELOG: &str = "https://github.com/tonieninja/zenith-player/blob/main/CHANGELOG.md";
// aplikacja potrafi wisieć w zasobniku tygodniami, więc samo sprawdzenie przy starcie by nie wystarczyło
const EVERY: Duration = Duration::from_secs(6 * 3600);

/// Co można zrobić z nowszą wersją: włączyć pobraną, pobrać i zainstalować albo tylko otworzyć jej stronę.
#[derive(Clone, Debug, PartialEq)]
enum Way {
    Restart,
    Install(Package),
    Page,
}

thread_local! {
    static STATUS: RefCell<Option<Result<(Release, Way), ()>>> = const { RefCell::new(None) };
    static BUSY: Cell<bool> = const { Cell::new(false) };
    // procent pobierania; None, gdy nic się nie pobiera
    static LOADING: Cell<Option<u8>> = const { Cell::new(None) };
    static TIMER: RefCell<Option<slint::Timer>> = const { RefCell::new(None) };
}

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

fn beta() -> bool {
    prefs::value("zenith_beta_updates").as_deref() == Some("1")
}

pub fn boot() {
    zp::rt::spawn_blocking(|| {
        if updater::clean_up(VERSION) {
            let _ = slint::invoke_from_event_loop(|| failed(LATEST.into()));
        }
    });
    if cfg!(debug_assertions) || prefs::value("zenith_auto_update_check").as_deref() == Some("0") {
        return;
    }
    slint::Timer::single_shot(Duration::from_secs(4), || run(true));
    let t = slint::Timer::default();
    t.start(slint::TimerMode::Repeated, EVERY, || run(true));
    TIMER.with(|s| *s.borrow_mut() = Some(t));
}

/// Po zmianie kanału albo wyłączeniu instalacji: paczka pobrana po cichu weszłaby sama przy zamknięciu.
pub fn choice_changed() {
    updater::forget();
    STATUS.with(|s| *s.borrow_mut() = None);
}

/// None: świeże wydanie czeka dobę na ewentualne wycofanie, więc samo sprawdzenie w tle o nim milczy.
async fn look(auto: bool) -> Result<Option<(Release, Way)>, String> {
    let rel = release_check::check(VERSION, beta()).await?;
    if !matches!(rel, Release::Newer { .. }) || !updater::can_install() {
        return Ok(Some((rel, Way::Page)));
    }
    let Some(p) = updater::find(VERSION, beta()).await.unwrap_or_else(|e| {
        zp::diag::warn(format!("[app] update feed: {e}"));
        None
    }) else {
        return Ok(Some((rel, Way::Page)));
    };
    if auto && p.held() {
        return Ok(None);
    }
    let staged = || updater::waiting().as_deref() == Some(p.version.as_str());
    let quiet = prefs::value("zenith_auto_update_install").as_deref() != Some("0");
    // sieć z limitem: paczka 30 MB poczeka na zwykłą albo na kliknięcie
    let free = || async { zp::rt::spawn_blocking(zp::network_metered).await.ok().flatten() != Some(true) };
    if auto && quiet && updater::can_install_quietly() && !staged() && free().await {
        if let Err(e) = updater::prepare(&p, |_| ()).await {
            zp::diag::warn(format!("[app] update download: {e}"));
        }
    }
    let way = if staged() { Way::Restart } else { Way::Install(p) };
    Ok(Some((rel, way)))
}

fn run(auto: bool) {
    if LOADING.get().is_some() || BUSY.replace(true) {
        return;
    }
    crate::settings::refresh();
    zp::rt::spawn(async move {
        let got = look(auto).await;
        let _ = slint::invoke_from_event_loop(move || {
            BUSY.set(false);
            match got {
                Ok(Some((rel, way))) => {
                    STATUS.with(|s| *s.borrow_mut() = Some(Ok((rel.clone(), way.clone()))));
                    tell(auto, &rel, way);
                }
                Ok(None) => {}
                Err(e) => {
                    zp::diag::warn(format!("[app] update check: {e}"));
                    if !auto {
                        STATUS.with(|s| *s.borrow_mut() = Some(Err(())));
                        toast::push(&tr("updateCheckFailed"), Tone::Error);
                    }
                }
            }
            crate::settings::refresh();
        });
    });
}

fn open(url: &str) {
    if let Err(e) = open::that_detached(url) {
        zp::diag::warn(format!("[app] release page: {e}"));
    }
}

/// Nowa wersja rusza sama, gdy ta się zamknie i podmieni pliki.
fn restart() {
    updater::relaunch();
    crate::shell::quit();
}

fn take(way: &Way, url: &str) {
    match way {
        Way::Restart => restart(),
        Way::Install(p) => install(p.clone(), url.to_string()),
        Way::Page => open(url),
    }
}

fn install(p: Package, url: String) {
    if LOADING.get().is_some() {
        return;
    }
    LOADING.set(Some(0));
    crate::settings::refresh();
    toast::push(&tr("updateDownloading"), Tone::Info);
    zp::rt::spawn(async move {
        let got = updater::prepare(&p, |pct| {
            let _ = slint::invoke_from_event_loop(move || {
                LOADING.set(Some(pct));
                crate::settings::refresh();
            });
        });
        let got = got.await;
        let _ = slint::invoke_from_event_loop(move || {
            LOADING.set(None);
            match got {
                Ok(()) => return restart(),
                Err(e) => zp::diag::warn(format!("[app] update: {e}")),
            }
            failed(url);
            crate::settings::refresh();
        });
    });
}

fn failed(url: String) {
    let page = move |_: &crate::ui::AppWindow| open(&url);
    toast::push_action(&tr("updateInstallFailed"), Tone::Error, 8000, &tr("openRelease"), page);
}

fn verb(way: &Way) -> &'static str {
    match way {
        Way::Restart => "updateRestart",
        Way::Install(_) => "updateNow",
        Way::Page => "updateDownload",
    }
}

fn tell(auto: bool, rel: &Release, way: Way) {
    if let Release::Newer { tag, .. } = rel {
        let title = tr("updateDialogTitle").replace("{tag}", tag);
        crate::bell::add(crate::bell::Kind::Update, &format!("update:{tag}"), &title, "");
    }
    match rel {
        // okno z nowościami raz na wersję, kolejne sprawdzenia przypominają już tylko dymkiem
        Release::Newer { tag, url, .. } if auto && prefs::value(SHOWN).as_deref() == Some(tag) => {
            let url = url.clone();
            let text = tr(if way == Way::Restart { "updateStaged" } else { "updateAvailableTag" });
            let label = if way == Way::Page { "openRelease" } else { verb(&way) };
            let go = move |_: &crate::ui::AppWindow| take(&way, &url);
            toast::push_action(&text.replace("{tag}", tag), Tone::Success, 20_000, &tr(label), go);
        }
        Release::Newer { tag, url, notes } => {
            let url = url.clone();
            let ask = crate::library::Ask {
                title: tr("updateDialogTitle").replace("{tag}", tag),
                notes: notes.clone(),
                cancel: tr("updateLater"),
                other: tr("updateChangelog"),
                ok: tr(verb(&way)),
                ..Default::default()
            };
            let shown = crate::library::ask_free(ask, move |_, which| match which {
                1 => take(&way, &url),
                2 => open(CHANGELOG),
                _ => {}
            });
            // zajęte innym oknem dialogowym: zapyta następne sprawdzenie
            if shown {
                prefs::put(SHOWN, tag);
            }
        }
        _ if auto => {}
        Release::Ahead(tag) => {
            let text = tr("updateAhead").replace("{current}", VERSION).replace("{tag}", tag);
            toast::push(&text, Tone::Info)
        }
        Release::Current(_) => toast::push(&tr("upToDate"), Tone::Success),
        Release::Missing => toast::push(&tr("updateNotPublished"), Tone::Info),
    }
}

/// Wersja i wynik ostatniego sprawdzenia; nowsza wersja dostaje przycisk instalacji albo strony.
pub fn fill(r: &mut SetRow) {
    let status = STATUS.with(|s| s.borrow().clone());
    let text = match &status {
        Some(Ok((Release::Newer { tag, .. }, way))) => {
            let key = if *way == Way::Restart { "updateStaged" } else { "updateAvailableTag" };
            tr(key).replace("{tag}", tag)
        }
        Some(Ok((Release::Ahead(tag), _))) => tr("updateAhead").replace("{current}", VERSION).replace("{tag}", tag),
        Some(Ok((Release::Current(tag), _))) => format!("{} ({tag})", tr("upToDate")),
        Some(Ok((Release::Missing, _))) => tr("updateNotPublished"),
        Some(Err(())) => tr("updateCheckFailed"),
        None => String::new(),
    };
    let version = format!("{} {VERSION}", tr("appVersion"));
    r.kind = 3;
    r.desc = if text.is_empty() { version } else { format!("{version} · {text}") }.into();
    let busy = BUSY.get();
    r.button = tr(if busy { "checkingUpdates" } else { "checkUpdatesShort" }).into();
    r.disabled = busy;
    if let Some(pct) = LOADING.get() {
        r.button = format!("{pct}%").into();
        r.disabled = true;
    } else if let Some(Ok((Release::Newer { .. }, way))) = status {
        r.button_2 = tr(if way == Way::Page { "openRelease" } else { verb(&way) }).into();
    }
}

pub fn press(id: &str, which: i32) -> bool {
    if id != "updates" {
        return false;
    }
    let newer = STATUS.with(|s| match s.borrow().as_ref() {
        Some(Ok((Release::Newer { url, .. }, way))) => Some((url.clone(), way.clone())),
        _ => None,
    });
    match newer {
        Some((url, way)) if which == 2 => take(&way, &url),
        _ => run(false),
    }
    true
}

/// Link „Strona pobierania”: konkretne nowsze wydanie, jeśli je znaleziono.
pub fn release_url() -> String {
    STATUS.with(|s| match s.borrow().as_ref() {
        Some(Ok((Release::Newer { url, .. }, _))) => url.clone(),
        _ => release_check::RELEASES.to_string(),
    })
}
