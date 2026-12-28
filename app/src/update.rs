// Aktualizacje: sprawdzenie przy starcie, po powrocie do okna, co 6 h i na żądanie, pobranie i instalacja.
use crate::toast::{self, Tone};
use crate::ui::{AppWindow, SetRow, Upd, UpdNote};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel, Weak};
use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};
use zenith_player_lib::release_check::{self, Release};
use zenith_player_lib::updater::{self, Package};
use zenith_player_lib::{self as zp, prefs};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const SHOWN: &str = "zenith_update_shown";
const LATEST: &str = "https://github.com/tonieninja/zenith-player/releases/latest";
const CHANGELOG: &str = "https://github.com/tonieninja/zenith-player/blob/main/CHANGELOG.md";
// aplikacja potrafi wisieć w zasobniku tygodniami, więc samo sprawdzenie przy starcie by nie wystarczyło
const EVERY: Duration = Duration::from_secs(6 * 3600);
// tuż po starcie systemu sieci jeszcze nie ma, a następne sprawdzenie wypadłoby za 6 h
const AGAIN: [u64; 3] = [60, 300, 1200];
// powrót do okna sprawdza od nowa najwyżej co godzinę, a o tej samej wersji przypomina raz na dobę
const FRESH: Duration = Duration::from_secs(3600);
const REMIND: Duration = Duration::from_secs(24 * 3600);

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
    static RETRY: Cell<usize> = const { Cell::new(0) };
    static CHECKED: Cell<Option<Instant>> = const { Cell::new(None) };
    // ostatnia wiadomość: wersja, czy była już pobrana i kiedy
    static TOLD: RefCell<Option<(String, bool, Instant)>> = const { RefCell::new(None) };
    static WINDOW: RefCell<Weak<AppWindow>> = RefCell::new(Weak::default());
    // co zrobi główny przycisk otwartego okna nowej wersji
    static OFFER: RefCell<Option<(Way, String)>> = const { RefCell::new(None) };
    // „Później” w trakcie pobierania: paczka poczeka na zamknięcie programu
    static LATER: Cell<bool> = const { Cell::new(false) };
}

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

fn beta() -> bool {
    prefs::value("zenith_beta_updates").as_deref() == Some("1")
}

pub fn boot() {
    zp::rt::spawn_blocking(|| {
        if let Some(why) = updater::clean_up(VERSION) {
            let _ = slint::invoke_from_event_loop(move || failed(LATEST.into(), &why));
        }
    });
    if cfg!(debug_assertions) || prefs::value("zenith_auto_update_check").as_deref() == Some("0") {
        return;
    }
    slint::Timer::single_shot(Duration::from_secs(4), || run(true));
    let t = slint::Timer::default();
    t.start(slint::TimerMode::Repeated, EVERY, || {
        RETRY.set(0);
        run(true);
    });
    TIMER.with(|s| *s.borrow_mut() = Some(t));
}

/// Okno wróciło na wierzch: wiadomość, której nikt nie widział, albo świeże sprawdzenie.
pub fn back() {
    if TIMER.with(|t| t.borrow().is_none()) {
        return;
    }
    // okno najpierw się pokazuje, dopiero potem o coś pyta
    slint::Timer::single_shot(Duration::from_secs(1), || {
        let known = STATUS.with(|s| s.borrow().clone());
        // po nieudanych próbach z AGAIN następne sprawdzenie wypadłoby dopiero za 6 h
        let due = CHECKED.get().map_or(RETRY.get() >= AGAIN.len(), |at| at.elapsed() > FRESH);
        if due {
            run(true);
        } else if let Some(Ok((rel @ Release::Newer { .. }, way))) = known {
            tell(true, &rel, way);
        }
    });
}

/// Po zmianie kanału albo wyłączeniu instalacji: paczka pobrana po cichu weszłaby sama przy zamknięciu.
pub fn choice_changed() {
    updater::forget();
    STATUS.with(|s| *s.borrow_mut() = None);
}

async fn look(auto: bool) -> Result<(Release, Way), String> {
    let rel = release_check::check(VERSION, beta()).await?;
    if !matches!(rel, Release::Newer { .. }) || !updater::can_install() {
        return Ok((rel, Way::Page));
    }
    let Some(p) = updater::find(VERSION, beta()).await.unwrap_or_else(|e| {
        zp::diag::warn(format!("[app] update feed: {e}"));
        None
    }) else {
        return Ok((rel, Way::Page));
    };
    let staged = || updater::waiting().as_deref() == Some(p.version.as_str());
    // świeże wydanie czeka dobę na ewentualne wycofanie: Zenith o nim mówi, ale sam go nie pobiera
    let quiet = !p.held() && prefs::value("zenith_auto_update_install").as_deref() != Some("0");
    // sieć z limitem: paczka 30 MB poczeka na zwykłą albo na kliknięcie
    let free = || async { zp::rt::spawn_blocking(zp::network_metered).await.ok().flatten() != Some(true) };
    if auto && quiet && updater::can_install_quietly() && !staged() && free().await {
        if let Err(e) = updater::prepare(&p, |_| ()).await {
            zp::diag::warn(format!("[app] update download: {e}"));
        }
    }
    let way = if staged() { Way::Restart } else { Way::Install(p) };
    Ok((rel, way))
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
                Ok((rel, way)) => {
                    RETRY.set(0);
                    CHECKED.set(Some(Instant::now()));
                    STATUS.with(|s| *s.borrow_mut() = Some(Ok((rel.clone(), way.clone()))));
                    tell(auto, &rel, way);
                }
                Err(e) => {
                    zp::diag::warn(format!("[app] update check: {e}"));
                    if !auto {
                        STATUS.with(|s| *s.borrow_mut() = Some(Err(())));
                        toast::push(&tr("updateCheckFailed"), Tone::Error);
                    } else if let Some(wait) = AGAIN.get(RETRY.get()) {
                        RETRY.set(RETRY.get() + 1);
                        slint::Timer::single_shot(Duration::from_secs(*wait), || run(true));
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
        Way::Install(p) => download(p.clone(), url.to_string()),
        Way::Page => open(url),
    }
}

fn download(p: Package, url: String) {
    if LOADING.get().is_some() {
        return;
    }
    LATER.set(false);
    loading(Some(0));
    if !with_upd(|u| u.get_open()).unwrap_or(false) {
        toast::push(&tr("updateDownloading"), Tone::Info);
    }
    zp::rt::spawn(async move {
        let got = updater::prepare(&p, |pct| {
            let _ = slint::invoke_from_event_loop(move || loading(Some(pct)));
        });
        let got = got.await;
        let _ = slint::invoke_from_event_loop(move || {
            loading(None);
            match got {
                Ok(()) if LATER.take() => wait_for_exit(),
                Ok(()) => restart(),
                Err(e) => {
                    zp::diag::warn(format!("[app] update: {e}"));
                    failed(url, "");
                }
            }
        });
    });
}

fn loading(pct: Option<u8>) {
    LOADING.set(pct);
    with_upd(|u| u.set_pct(pct.map_or(-1, i32::from)));
    crate::settings::refresh();
}

/// Paczka jest na dysku, a „Później” znaczy: nie zamykaj mi teraz programu.
fn wait_for_exit() {
    let rel = STATUS.with_borrow_mut(|s| match s {
        Some(Ok((rel, way))) => {
            *way = Way::Restart;
            Some(rel.clone())
        }
        _ => None,
    });
    crate::settings::refresh();
    if let Some(rel) = rel {
        tell(true, &rel, Way::Restart);
    }
}

fn failed(url: String, why: &str) {
    let page = move |_: &crate::ui::AppWindow| open(&url);
    let text = tr("updateInstallFailed");
    let text = if why.is_empty() { text } else { format!("{text} ({why})") };
    toast::push_action(&text, Tone::Error, 12_000, &tr("openRelease"), page);
}

fn verb(way: &Way) -> &'static str {
    match way {
        Way::Restart => "updateRestart",
        Way::Install(_) => "updateNow",
        Way::Page => "updateDownload",
    }
}

fn with_upd<T>(f: impl FnOnce(&Upd) -> T) -> Option<T> {
    WINDOW.with(|w| w.borrow().upgrade()).map(|w| f(&w.global::<Upd>()))
}

/// Człony numeru i dopisek wersji próbnej.
fn parts(version: &str) -> (Vec<SharedString>, SharedString) {
    let version = version.trim_start_matches('v');
    let (core, tail) = version.split_once('-').unwrap_or((version, ""));
    (core.split('.').map(Into::into).collect(), tail.into())
}

/// Pierwsze zdanie punktu mówi, co się zmieniło, reszta to szczegóły.
fn note(line: &str) -> UpdNote {
    let (lead, text) = line.split_once(". ").unwrap_or((line.trim_end_matches('.'), ""));
    let mut c = lead.chars();
    let lead: String = c.next().into_iter().flat_map(char::to_uppercase).chain(c).collect();
    UpdNote { lead: lead.into(), text: text.into() }
}

/// false, gdy trwa już inne okno dialogowe.
fn show(rel: &Release, way: &Way) -> bool {
    let Release::Newer { tag, url, notes, published } = rel else { return false };
    let Some(w) = WINDOW.with(|w| w.borrow().upgrade()).filter(|w| !crate::keys::modal(w)) else { return false };
    let u = w.global::<Upd>();
    let (now, tail) = parts(tag);
    let facts = match published {
        Some(at) => tr("updateFacts").replace("{current}", VERSION).replace("{ago}", &crate::ago::ago(at * 1000)),
        None => format!("{} {VERSION}", tr("appVersion")),
    };
    u.set_title(tr("updateDialogTitle").replace("{tag}", tag).into());
    u.set_was(ModelRc::new(VecModel::from(parts(VERSION).0)));
    u.set_now(ModelRc::new(VecModel::from(now)));
    u.set_tail(tail);
    u.set_facts(facts.into());
    u.set_notes(ModelRc::new(VecModel::from_iter(notes.iter().map(|n| note(n)))));
    u.set_ok(tr(verb(way)).into());
    OFFER.set(Some((way.clone(), url.clone())));
    u.set_open(true);
    true
}

/// ZENITH_VIEW=update: okno z opisem ostatniego wydania, do zrzutów.
pub fn preview() {
    zp::rt::spawn(async {
        let rel = release_check::check("5.0.0", false).await;
        let _ = slint::invoke_from_event_loop(move || {
            show(&rel.unwrap_or(Release::Missing), &Way::Page);
        });
    });
}

pub fn install(w: &AppWindow) {
    WINDOW.with(|x| *x.borrow_mut() = w.as_weak());
    w.global::<Upd>().on_answer(|which| {
        if which == 2 {
            return open(CHANGELOG);
        }
        let offer = OFFER.with_borrow(Clone::clone);
        // pobieranie widać w oknie, więc ono zostaje do restartu
        if which != 1 || !matches!(offer, Some((Way::Install(_), _))) {
            with_upd(|u| u.set_open(false));
            LATER.set(LOADING.get().is_some());
        }
        if let (1, Some((way, url))) = (which, offer) {
            take(&way, &url);
        }
    });
}

fn tell(auto: bool, rel: &Release, way: Way) {
    if let Release::Newer { tag, .. } = rel {
        let title = tr("updateDialogTitle").replace("{tag}", tag);
        crate::bell::add(crate::bell::Kind::Update, &format!("update:{tag}"), &title, "");
        let staged = way == Way::Restart;
        let said = |t: &(String, bool, Instant)| t.0 == *tag && t.1 == staged && t.2.elapsed() < REMIND;
        // w zasobniku i za innym oknem nikt tego nie zobaczy; wtedy czeka na back()
        if auto && (TOLD.with_borrow(|t| t.as_ref().is_some_and(said)) || !crate::engine::focused()) {
            return;
        }
        // okno z opisem raz na wersję, potem przypomina już tylko dymek
        let again = auto && prefs::value(SHOWN).as_deref() == Some(tag);
        if again {
            remind(tag, rel, way);
        } else if show(rel, &way) {
            prefs::put(SHOWN, tag);
        } else {
            // zajęte innym oknem dialogowym: zapyta następnym razem
            return;
        }
        TOLD.set(Some((tag.clone(), staged, Instant::now())));
        return;
    }
    match rel {
        _ if auto => {}
        Release::Ahead(tag) => {
            let text = tr("updateAhead").replace("{current}", VERSION).replace("{tag}", tag);
            toast::push(&text, Tone::Info)
        }
        Release::Current(_) => toast::push(&tr("upToDate"), Tone::Success),
        _ => toast::push(&tr("updateNotPublished"), Tone::Info),
    }
}

fn remind(tag: &str, rel: &Release, way: Way) {
    let text = tr(if way == Way::Restart { "updateStaged" } else { "updateAvailableTag" });
    let label = if way == Way::Page { "openRelease" } else { verb(&way) };
    let rel = rel.clone();
    toast::push_action(&text.replace("{tag}", tag), Tone::Success, 20_000, &tr(label), move |_| act(&rel, &way));
}

/// Przycisk poza oknem nowej wersji; pobieranie otwiera okno, bo tam widać jego postęp.
fn act(rel: &Release, way: &Way) {
    if matches!(way, Way::Install(_)) {
        show(rel, way);
    }
    if let Release::Newer { url, .. } = rel {
        take(way, url);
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
        Some(Ok((Release::Current(_), _))) => tr("upToDate"),
        Some(Ok((Release::Missing, _))) => tr("updateNotPublished"),
        Some(Err(())) => tr("updateCheckFailed"),
        None => String::new(),
    };
    let version = format!("{} {VERSION}", tr("appVersion"));
    r.kind = 3;
    r.note = if text.is_empty() { version } else { format!("{version} · {text}") }.into();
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
    let known = STATUS.with(|s| s.borrow().clone());
    match known {
        Some(Ok((rel @ Release::Newer { .. }, way))) if which == 2 => act(&rel, &way),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_opens_with_its_first_sentence() {
        let n = note("less memory. The column shows 15 MB. It was 28");
        assert_eq!((n.lead.as_str(), n.text.as_str()), ("Less memory", "The column shows 15 MB. It was 28"));
        let n = note("Undo works.");
        assert_eq!((n.lead.as_str(), n.text.as_str()), ("Undo works", ""));
        let (core, tail) = parts("v5.10.0-beta.2");
        assert_eq!((core.join("."), tail.as_str()), ("5.10.0".into(), "beta.2"));
    }
}
