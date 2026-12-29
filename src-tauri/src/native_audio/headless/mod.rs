mod casting;
mod clips;
mod media;
mod queue;
mod radio;
mod recover;
mod remote;
mod save;
mod spotify;

use super::*;
use std::collections::VecDeque;

pub use casting::*;
pub use media::*;
pub use queue::*;
pub use radio::*;
pub use recover::*;
pub use remote::*;
pub use save::*;

#[derive(Default)]
struct H {
    plan: Value,
    moved: bool,
    fade_started_for: Option<usize>,
    prefetched_for: Option<usize>,
    busy: bool,
    // zadanie, które trzyma busy; zastąpione nie może go zwolnić
    busy_gen: u64,
    tail: Option<Tail>,
    // pozycja z ostatniego tyknięcia; heard to sekundy faktycznie zagrane, bez przewinięć
    cur_t: f64,
    heard: f64,
    tick_at: Option<std::time::Instant>,
    // historia i dopasowanie scrobbli z Last.fm liczą odtworzenie od startu
    started_ms: i64,
    // wersja listy utworów; okno liczy swoje edycje od niej
    queue_rev: u64,
    // Automix: siatka uderzeń końcówki grającego pliku i tempo następnego utworu
    beats: Option<(String, Option<super::tempo::Tempo>)>,
    next_bpm: Option<(String, Option<f64>)>,
    // sekunda z pliku stanu po starcie; pierwsze play wznawia od niej
    resume: Option<f64>,
    // „Poprzedni” wraca do ostatnio granych, a nie do sąsiada w kolejce; `last` to utwór, który gra
    played: Vec<String>,
    last: Option<String>,
}

/// Końcówka grającego utworu i początek następnego, pod przejście między nimi.
struct Tail {
    // indeks, crossfade, cichy ogon
    key: (usize, bool, bool),
    // koniec słyszalnego dźwięku: cisza na końcu pliku nie wydłuża przejścia
    end: Option<f64>,
    out: Option<Env>,
    into: Option<(usize, Env)>,
}

static H_: Mutex<Option<H>> = Mutex::new(None);

fn h<R>(f: impl FnOnce(&mut H) -> R) -> R {
    let mut g = H_.lock().unwrap_or_else(|p| p.into_inner());
    f(g.get_or_insert_with(H::default))
}

/// Przejścia między utworami robi Rust także przy otwartym oknie: zminimalizowany webview potrafi zamarznąć.
pub fn driving() -> bool {
    is_headless() || h(|h| h.plan["drive"].as_bool() == Some(true))
}

static MANUAL: AtomicU64 = AtomicU64::new(0);

// (MANUAL wyboru, sekunda startu): kolejna ręczna zmiana albo pauza sama unieważnia wpis
static STARTING: Mutex<(u64, f64)> = Mutex::new((u64::MAX, 0.0));

/// Sekunda, od której zacznie wybrany utwór; Some, dopóki czeka na strumień.
fn starting() -> Option<f64> {
    let (manual, at) = *STARTING.lock().unwrap_or_else(|p| p.into_inner());
    (manual == MANUAL.load(Ordering::SeqCst)).then_some(at)
}

fn set_starting(at: Option<f64>) {
    let v = at.map_or((u64::MAX, 0.0), |t| (MANUAL.load(Ordering::SeqCst), t));
    *STARTING.lock().unwrap_or_else(|p| p.into_inner()) = v;
}

/// Pauza przed pierwszym dźwiękiem: utwór zostaje wybrany i czeka na play.
fn cancel_start() -> bool {
    let Some(at) = starting() else { return false };
    manual();
    h(|h| h.resume = Some(at).filter(|t| *t > 0.0));
    run_cmd(Cmd::ClearSrc);
    save_state();
    announce(false);
    true
}

/// Wstrzymana stacja zapełniałaby dysk, a „graj” ma dać to, co leci teraz, więc jej źródło znika od razu.
fn hush() {
    run_cmd(Cmd::Pause);
    if on_air() {
        run_cmd(Cmd::ClearSrc);
    }
}

fn pause() {
    hush();
    save_state();
    announce(false);
}

/// Stan silnika z punktu widzenia kolejki: wybrany utwór już się ładuje, choć w decku siedzi jeszcze poprzedni.
fn snapshot() -> Snapshot {
    let mut s = super::snapshot();
    if let Some(t) = starting() {
        s.t = t;
        s.d = None;
        s.paused = false;
        s.ended = false;
        s.buffering = true;
        s.has_source = true;
        s.crossfading = false;
        s.src = String::new();
    }
    s
}

/// Ręczna zmiana utworu; trwające automatyczne przejście ma ustąpić.
pub fn manual() {
    MANUAL.fetch_add(1, Ordering::SeqCst);
}

pub fn set_plan(mut plan: Value) {
    plugins::configure(&plan["plugins"]);
    h(|h| {
        // plan od okna niesie już same ustawienia; kolejka przychodzi edycjami przez edit_queue
        if plan.is_object() && plan.get("queue").is_none() {
            for k in ["queue", "index", "offset"] {
                if let Some(v) = h.plan.get(k) {
                    plan[k] = v.clone();
                }
            }
        } else {
            h.queue_rev += 1;
        }
        h.plan = plan;
        h.fade_started_for = None;
        h.prefetched_for = None;
    });
}

pub fn began() {
    h(|h| {
        h.moved = false;
        h.fade_started_for = None;
        h.prefetched_for = None;
    });
    save_state();
    now_playing(true);
    let (resume, i) = h(|h| (h.plan["playing"].as_bool().unwrap_or(false), index(&h.plan)));
    let s = snapshot();
    // utwór zaczęty jeszcze przy oknie: start z pozycji, więc wcześniejsza pauza go przesuwa
    let rate = with(|st| st.rate).unwrap_or(1.0).max(0.1);
    h(|h| h.started_ms = crate::db::now_ms() - (s.t / rate * 1000.0) as i64);
    let (track, from) = h(|h| (h.plan["queue"][i].clone(), h.plan["playingFromId"].clone()));
    plugins::began(&track, !s.paused, from.as_str());
    // okno zginęło między końcem utworu a startem następnego; bez tego zasobnik milknie
    if resume && (s.ended || !s.has_source) {
        spawn_once(start_index(i, 0.0, None));
    }
    extend_radio();
}

async fn resolve(id: &str) -> Option<String> {
    engine()?;
    if crate::downloads::off_limits(id) {
        return None;
    }
    let row = h(|h| {
        let q = h.plan["queue"].as_array()?;
        q.iter().find(|t| t["id"] == id).cloned()
    });
    if let Some(t) = row.clone() {
        if t["upload"].is_string() {
            crate::player::note_upload(id);
        }
        // to, co użytkownik ma na dysku, gra z pliku zamiast ze strumienia
        let id = id.to_string();
        let bound = crate::rt::spawn_blocking(move || {
            let field = |k: &str| t[k].as_str().unwrap_or("");
            crate::local_files::bind(
                &id,
                field("artist"),
                field("title"),
                t["durationSec"].as_f64(),
            )
        });
        let _ = bound.await;
    }
    // zastępuje tylko strumień z YouTube: pliki z dysku i wersje bezstratne mają pierwszeństwo jak dotąd
    if let Some(t) = row.filter(|_| !own(id)) {
        if let Some(u) = crate::spotify_source::url(&t).await {
            return Some(u);
        }
    }
    // testy kładą w kolejce pliki z dysku zamiast id z YouTube
    #[cfg(test)]
    if id.starts_with("file://") {
        return Some(id.into());
    }
    // bez źródła Spotify taki utwór gra dopiero po podmianie na dopasowany
    if crate::spotify_catalog::is_id(id) {
        return None;
    }
    if !crate::media_server::lossless::known(id) {
        return resolve_usual(id).await;
    }
    // plik z dysku jest gotowy od razu, a w wyścigu wygrałaby z nim zapisana kopia z YouTube
    if crate::media_server::lossless::file(id).is_some() {
        return match crate::media_server::lossless::url(id).await {
            Some(u) => Some(u),
            None => resolve_usual(id).await,
        };
    }
    // padnięty serwer nie może opóźnić startu: zwykły adres szykuje się obok i wygrywa, gdy serwer milczy
    let vid = id.to_string();
    let own = crate::rt::spawn(async move { crate::media_server::lossless::url(&vid).await });
    first_some(async { own.await.ok().flatten() }, resolve_usual(id)).await
}

/// Pierwsza odpowiedź z adresem; skończonej strony nikt już nie pyta, bo zakończony JoinHandle wtedy panikuje.
async fn first_some<T>(
    a: impl std::future::Future<Output = Option<T>>,
    b: impl std::future::Future<Output = Option<T>>,
) -> Option<T> {
    use futures_util::future::{select, Either};
    match select(std::pin::pin!(a), std::pin::pin!(b)).await {
        Either::Left((Some(u), _)) | Either::Right((Some(u), _)) => Some(u),
        Either::Left((None, b)) => b.await,
        Either::Right((None, a)) => a.await,
    }
}

async fn resolve_usual(id: &str) -> Option<String> {
    if let Some(u) = heard(id, false).await {
        return Some(u);
    }
    // osobne zadanie: porzucone w połowie zostawiłoby po sobie zajęty adres
    let ask = crate::rt::spawn(crate::stream::get_stream_url(id.to_string(), None));
    let url = tokio::select! {
        u = ask => u.ok().and_then(Result::ok).flatten(),
        () = cut_off(), if !crate::media_server::is_server_id(id) => {
            crate::stream::note_network_failure();
            None
        }
    };
    match url {
        Some(u) => Some(u),
        None => heard(id, true).await,
    }
}

/// Kończy się tylko bez internetu: wtedy klienci i yt-dlp próbowaliby jeszcze ok. 48 s.
async fn cut_off() {
    tokio::time::sleep(Duration::from_secs(3)).await;
    for _ in 0..2 {
        if reachable().await {
            return std::future::pending().await;
        }
    }
}

/// Adres kopii, która została na dysku po poprzednim graniu.
async fn heard(id: &str, any: bool) -> Option<String> {
    crate::heard::file(id, any)?;
    crate::stream_proxy::ensure_ready().await.ok()?;
    crate::stream_proxy::offline_url(id)
}

fn mark_started(id: &str, i: usize, listened: f64) {
    // w trakcie ładowania ktoś mógł przetasować kolejkę; usunięty z niej utwór nie rusza numeru
    let i = h(|h| place_of(&h.plan, id, i).unwrap_or_else(|| index(&h.plan)));
    if !is_headless() {
        let (track, offset) = h(|h| {
            h.plan["index"] = Value::from(i as u64);
            h.fade_started_for = None;
            h.prefetched_for = None;
            h.tail = None;
            (
                h.plan["queue"][i].clone(),
                h.plan["offset"].as_u64().unwrap_or(0),
            )
        });
        // scrobble i resztę wtyczek robi okno; Rust mówi tylko, który utwór już gra
        if engine().is_some() {
            let s = snapshot();
            let rate = with(|st| st.rate).unwrap_or(1.0);
            // mini odtwarzacz nie czeka na zamrożone okno, żeby nie pokazywać poprzedniego utworu
            crate::host::emit(
                "zenith-headless-now",
                serde_json::json!({ "track": track, "t": s.t, "d": s.d, "playing": !s.paused, "rate": rate }),
            );
            crate::host::emit(
                "zaudio-advanced",
                serde_json::json!({ "index": offset + i as u64, "track": track }),
            );
        }
        return;
    }
    crate::diag::log(format!("[zaudio] headless: started queue index {i}"));
    set_starting(None);
    log_current(listened);
    h(|h| {
        h.plan["index"] = Value::from(i as u64);
        remember(&mut h.played, &mut h.last, track_id(&h.plan, i));
        h.moved = true;
        h.fade_started_for = None;
        h.prefetched_for = None;
        h.tail = None;
    });
    let (track, from) = h(|h| (h.plan["queue"][i].clone(), h.plan["playingFromId"].clone()));
    plugins::track_started(&track, from.as_str());
    crate::live::played(id);
    save_state();
    announce(true);
    extend_radio();
}

fn own(id: &str) -> bool {
    crate::media_server::lossless::known(id) || crate::downloads::has_file(id)
}

// again: adres grającego utworu przy powtórce, żeby przejście czytało już pobrany plik
async fn start_index(i: usize, fade: f64, again: Option<String>) {
    let Some(mut id) = h(|h| track_id(&h.plan, i)) else {
        return;
    };
    let headless_at_start = is_headless();
    // crossfade przestawia zegar na nowy utwór, zanim dojdziemy do zapisu poprzedniego
    let listened = h(|h| h.heard);
    let manual_at_start = MANUAL.load(Ordering::SeqCst);
    // okno wróciło, ktoś dał pauzę albo wybrał inny utwór w trakcie pobierania adresu: start grałby nie to, co UI
    let overtaken = || {
        (headless_at_start && !is_headless())
            || !driving()
            || MANUAL.load(Ordering::SeqCst) != manual_at_start
    };
    // Spotify liczy prośby o klucze, więc utwór z dysku albo z serwera domowego o nie nie pyta
    if crate::spotify_source::on() && !own(&id) {
        // klucz i adresy schodzą w tym samym czasie co odpowiednik z YouTube Music
        let track = h(|h| h.plan["queue"][i].clone());
        crate::rt::spawn(async move { crate::spotify_source::url(&track).await });
    }
    let matched = clips::settle(i).await;
    if let Some(new) = matched.clone() {
        id = new;
    }
    let mut url = match again {
        Some(u) => Some(u),
        None => resolve(&id).await,
    };
    if let Some(t) = crate::live::of_video(&id).filter(|_| url.is_none() && !overtaken()) {
        h(|h| {
            spotify::swap(&mut h.plan, &id, &t);
            h.queue_rev += 1;
        });
        id = t["id"].as_str().unwrap_or("").into();
        url = resolve(&id).await;
    }
    // odmowa wszystkich klientów i yt-dlp ani brak sieci nie zmienią się w sekundę, a pytanie trwa do minuty
    let final_no = || {
        let kind = crate::stream::stream_last_failure(Some(id.clone()));
        matches!(kind.as_deref(), Some("network" | "blocked"))
    };
    if url.is_none() && !overtaken() && !final_no() {
        url = resolve(&id).await;
    }
    // zablokowany albo skasowany utwór ma zwykle inne wydanie
    if url.is_none() && is_headless() && !overtaken() {
        let track = h(|h| h.plan["queue"][place_of(&h.plan, &id, i).unwrap_or(i)].clone());
        url = other_version(track).await;
    }
    if overtaken() {
        // po wznowieniu przejście planuje się od nowa zamiast przepaść
        h(|h| h.fade_started_for = None);
        return;
    }
    // utwór usunięty z kolejki, zanim zagrał: gra ten, który stoi teraz za bieżącym
    let Some(i) = h(|h| place_of(&h.plan, &id, i)) else {
        h(|h| h.fade_started_for = None);
        if super::snapshot().ended {
            if let Some(n) = h(|h| next_index(&h.plan)) {
                Box::pin(start_index(n, 0.0, None)).await;
            }
        }
        return;
    };
    if url.is_none() && !is_headless() {
        // okno ma zapasowe źródła (inne wydania utworu), więc porażkę oddajemy jemu
        let offset = h(|h| h.plan["offset"].as_u64().unwrap_or(0));
        if engine().is_some() {
            crate::host::emit(
                "zaudio-advance-failed",
                serde_json::json!({ "index": offset + i as u64, "id": id }),
            );
        }
        return;
    }
    let replaced = url.is_some();
    let from = url.clone();
    // sekunda wybrana, zanim przyszedł strumień; transmisja na żywo jej nie ma
    let live = crate::live::is_id(&id);
    let wanted = || starting().filter(|_| !live);
    let at = wanted().unwrap_or(0.0);
    let started = match url {
        Some(url) if fade > 0.0 && at == 0.0 => {
            match crossfade(url.clone(), fade, blend(i)).await {
                Ok(_) => true,
                // twardy start po przerwanym przejściu grałby wbrew pauzie
                Err(_) if overtaken() => {
                    h(|h| h.fade_started_for = None);
                    return;
                }
                Err(_) => {
                    run_cmd(Cmd::SetSrc { url });
                    play().await.is_ok()
                }
            }
        }
        Some(url) => {
            run_cmd(Cmd::SetSrc { url });
            if at > 0.0 {
                run_cmd(Cmd::Seek { t: at });
            }
            let played = play().await;
            // plik urwany zanikiem zasilania; bez tego każde kliknięcie trafiałoby w tę samą kopię
            let bad_copy = played.as_ref().is_err_and(|e| e == "decode error")
                && crate::heard::file(&id, true).is_some();
            if bad_copy && !overtaken() {
                crate::heard::forget(&id);
                return Box::pin(start_index(i, 0.0, None)).await;
            }
            played.is_ok()
        }
        None => {
            crate::diag::warn(format!("[zaudio] headless: no stream for {id}, skipping"));
            false
        }
    };
    if started {
        ERR_STREAK.store(0, Ordering::SeqCst);
        // nowszy wybór albo pauza zdążyły przed tym zapisem; po zwykłej pauzie utwór zostaje w decku i się liczy
        let gone = || starting().is_some() || !super::snapshot().has_source;
        if MANUAL.load(Ordering::SeqCst) != manual_at_start && gone() {
            return;
        }
        if let Some(t) = wanted().filter(|t| *t != at) {
            run_cmd(Cmd::Seek { t });
        }
        mark_started(&id, i, listened);
        return;
    }
    // pauza albo inny utwór w trakcie startu to decyzja człowieka, nie awaria
    if overtaken() {
        return;
    }
    let i = h(|h| place_of(&h.plan, &id, i)).unwrap_or(i);
    if from.is_some_and(|u| crate::spotify_source::give_up(&u)) {
        return Box::pin(start_index(i, 0.0, None)).await;
    }
    let off_limits = crate::downloads::off_limits(&id);
    // bez sieci padłby i następny, więc utwór czeka na miejscu; ogon poprzedniego bez nowego adresu dogra do końca
    if is_headless() && !off_limits && !reachable().await {
        if !overtaken() && (replaced || starting().is_some() || super::snapshot().paused) {
            resume_when_online(i, None);
        }
        return;
    }
    let kind = match matched {
        _ if off_limits => Some("notsaved".into()),
        Some(_) => crate::stream::stream_last_failure(Some(id.clone())),
        None if crate::spotify_catalog::missing(&id) => Some("nomatch".into()),
        None => None,
    };
    // limit albo „not a bot” dotyczy całego połączenia; przeskakiwanie kolejki tylko przedłużałoby blokadę
    let blocked = matches!(kind.as_deref(), Some("ratelimit" | "bot"));
    let stuck = ERR_STREAK.fetch_add(1, Ordering::SeqCst) >= 3 || blocked;
    let next = h(|h| next_after(&h.plan, i)).filter(|n| *n != i && !stuck);
    if is_headless() {
        tell_failed(&id, kind.as_deref(), next.is_none());
    }
    // odsłuch poprzedniego zapisany, zanim indeks wskaże ten nieudany
    if h(|h| index(&h.plan)) != i {
        log_current(h(|h| h.heard));
    }
    let picked = starting().is_some();
    if picked || super::snapshot().paused || next.is_some() {
        h(|h| h.plan["index"] = Value::from(i as u64));
    }
    match next {
        Some(n) => Box::pin(start_index(n, 0.0, None)).await,
        // po trzech porażkach z rzędu stajemy, zamiast przewijać kolejkę
        None => {
            set_starting(None);
            if picked || super::snapshot().paused {
                run_cmd(Cmd::ClearSrc);
            }
            save_state();
            announce(!snapshot().paused);
            if let Some(left) = crate::player::pause_left().filter(|_| blocked && is_headless()) {
                retry_after(i, left + Duration::from_secs(1));
            }
        }
    }
}

fn spawn_once(f: impl std::future::Future<Output = ()> + Send + 'static) {
    if !h(|h| h.busy) {
        spawn_now(f);
    }
}

/// Zastępuje trwające zadanie; tamto kończy samo, gdy zobaczy nowy numer MANUAL.
fn spawn_now(f: impl std::future::Future<Output = ()> + Send + 'static) {
    let gen = h(|h| {
        h.busy = true;
        h.busy_gen += 1;
        h.busy_gen
    });
    // panika w zadaniu nie może zostawić odtwarzania zajętego na zawsze
    struct Free(u64);
    impl Drop for Free {
        fn drop(&mut self) {
            h(|h| h.busy &= h.busy_gen != self.0);
        }
    }
    crate::rt::spawn(async move {
        let _free = Free(gen);
        f.await;
    });
}

/// Kształt przejścia do utworu `i`; po kliknięciu nowy ma być słychać od razu, chyba że ktoś chce pełnego przejścia.
fn blend(i: usize) -> Blend {
    h(|h| {
        let auto = h.fade_started_for == Some(i);
        let tail = h.tail.as_ref().filter(|_| auto);
        let shape = match auto || skip_fade(&h.plan) >= h.plan["crossfade"].as_f64().unwrap_or(0.0)
        {
            true => Shape::named(h.plan["crossfadeShape"].as_str().unwrap_or("")),
            false => Shape::Skip,
        };
        let into = tail.and_then(|t| t.into.as_ref()).filter(|n| n.0 == i);
        Blend {
            shape,
            out: tail.and_then(|t| t.out.clone()),
            into: into.map(|n| n.1.clone()),
        }
    })
}

pub const VOLUME_STEP: &str = "zenith_volume_step_keys";

/// O ile zmienia głośność jedno naciśnięcie skrótu.
fn volume_step() -> f64 {
    let own = crate::prefs::value(VOLUME_STEP).and_then(|v| v.parse::<f64>().ok());
    own.filter(|v| (0.01..=0.2).contains(v)).unwrap_or(0.05)
}

/// Ile sekund trwa przejście po ręcznej zmianie utworu.
pub fn skip_fade(p: &Value) -> f64 {
    let cf = p["crossfade"].as_f64().unwrap_or(0.0);
    p["crossfadeSkip"]
        .as_f64()
        .unwrap_or(1.2)
        .clamp(0.0, cf.max(0.0))
}

/// Jak rozkręca się następny utwór: cichy wstęp dłużej trzyma stary na wierzchu.
async fn listen_ahead(url: String, next: usize) {
    let env = intro(url).await;
    h(|h| {
        if let Some(t) = &mut h.tail {
            t.into = env.map(|e| (next, e));
        }
    });
}

// przenikanie mogło ruszyć, zanim przyszedł adres; następny tick spróbuje jeszcze raz
fn preroll_or_retry(url: &str, lead: bool, next: usize) {
    if !preroll(url, lead) {
        h(|h| {
            if h.prefetched_for == Some(next) {
                h.prefetched_for = None;
            }
        });
    }
}

/// Adres utworu z poprzedniego razu jest gotowy, zanim ktoś naciśnie „graj”.
fn warm_saved() {
    let Some(id) = h(|h| track_id(&h.plan, index(&h.plan))) else {
        return;
    };
    warm(vec![id]);
}

// (wersja kolejki, indeks), dla których adresy następnych utworów już są albo właśnie się pobierają
static WARM: Mutex<(u64, usize)> = Mutex::new((u64::MAX, 0));

/// Adres i początek utworu; adres zapamiętany z poprzedniego razu sam nie daje ani dźwięku, ani połączenia.
async fn prepare(id: &str) -> Option<()> {
    let url = resolve(id).await?;
    let up = crate::stream_proxy::current_upstream(id);
    // SABR i HLS nie mają pliku, z którego dałoby się wziąć początek
    let file =
        |up: &crate::stream_proxy::Upstream| !crate::sabr::is(&up.url) && !crate::hls::is(&up.url);
    if let Some(up) = up.filter(file).filter(|_| url.contains("/zenith/")) {
        crate::player::fetch_head(&up.url, &up.user_agent).await;
    }
    Some(())
}

/// Adresy z wyprzedzeniem dla utworów, w które ktoś zaraz może kliknąć (pierwsze wyniki szukania).
pub fn warm(ids: Vec<String>) {
    crate::rt::spawn(async move {
        if !crate::quality::may_guess().await {
            return;
        }
        for id in ids {
            if starting().is_some() || prepare(&id).await.is_none() {
                return;
            }
        }
    });
}

/// Przycisk myszy wciśnięty na utworze albo karcie: zagra albo otworzy się po puszczeniu, więc to już nie zgadywanie.
pub fn press(id: String) {
    if crate::innertube::is_page_id(&id) {
        crate::rt::spawn(async move { crate::innertube::near_page(&id, true) });
        return;
    }
    if starting().is_some() {
        return;
    }
    super::output::soon();
    // znany adres bez początku w pamięci pytałby serwer dopiero po puszczeniu przycisku
    crate::rt::spawn(async move { prepare(&id).await });
}

/// Kursor stanął na utworze albo karcie: do kliknięcia zostaje zwykle kilkaset ms, tyle co adres albo strona.
pub fn near(id: String) {
    // osobno utwory i strony, żeby przeglądanie okładek nie zabrało zapytań utworom
    static ASKED: [Mutex<VecDeque<(String, Instant)>>; 2] =
        [const { Mutex::new(VecDeque::new()) }; 2];
    let page = crate::innertube::is_page_id(&id);
    let mut asked = ASKED[usize::from(page)]
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    if starting().is_some() || !may_ask(&mut asked, &id, Instant::now()) {
        return;
    }
    match page {
        true => drop(crate::rt::spawn(async move {
            crate::innertube::near_page(&id, false)
        })),
        false => warm(vec![id]),
    }
}

// przeglądanie długiej listy myszą nie może zamienić się w serię zapytań do YouTube
const GUESSES: usize = 10;

pub(super) fn may_ask(asked: &mut VecDeque<(String, Instant)>, id: &str, now: Instant) -> bool {
    asked.retain(|(_, at)| now.duration_since(*at) < Duration::from_secs(60));
    if asked.len() >= GUESSES || asked.iter().any(|(was, _)| was == id) {
        return false;
    }
    asked.push_back((id.to_string(), now));
    true
}

/// 25 następnych: playlisty często nie podają znacznika „E”, więc trzeba o niego dopytać.
fn drop_explicit() {
    static ASKED: Mutex<Vec<String>> = Mutex::new(Vec::new());
    if !is_headless() || !crate::filters::hide_explicit() {
        return;
    }
    let ids = |tracks: &[Value]| -> Vec<String> {
        let id = |t: &Value| t["id"].as_str().map(str::to_string);
        tracks.iter().filter_map(id).collect()
    };
    let mut tracks = upcoming(25).1;
    {
        let mut asked = ASKED.lock().unwrap_or_else(|p| p.into_inner());
        tracks.retain(|t| {
            t["explicit"] != true
                && t["id"]
                    .as_str()
                    .is_some_and(|id| !asked.iter().any(|a| a == id))
        });
        asked.extend(ids(&tracks));
        // starsze i tak wypadły już z kolejki
        let extra = asked.len().saturating_sub(500);
        asked.drain(..extra);
    }
    if tracks.is_empty() {
        return;
    }
    crate::rt::spawn(async move {
        let asked_now = ids(&tracks);
        let (bad, complete) = crate::innertube::explicit_native(tracks).await;
        // bez sieci część nie dostała odpowiedzi; znane siedzą w pamięci, więc drugie pytanie dotyczy tylko reszty
        if !complete {
            let mut asked = ASKED.lock().unwrap_or_else(|p| p.into_inner());
            asked.retain(|a| !asked_now.contains(a));
        }
        if !bad.is_empty() && h(|h| remove_ahead(&mut h.plan, &mut h.queue_rev, &bad)) {
            save_state();
        }
    });
}

/// Pobrane i wszystkie bajty grającego utworu.
fn loaded(st: &mut State) -> (u64, Option<u64>) {
    let buf = st.decks[st.active].buf.as_ref();
    buf.map(|b| b.progress()).unwrap_or_default()
}

/// Pierwsze sekundy łącza należą do grającego utworu, chyba że jest już pobrany: wtedy szybkie „dalej” też gra od razu.
pub(super) fn link_free(t: f64, (have, total): (u64, Option<u64>)) -> bool {
    t > 3.0 || total.is_some_and(|total| have >= total)
}

/// Adresy następnych utworów z wyprzedzeniem, więc „dalej” gra od razu, zamiast dopiero pytać YouTube.
fn warm_next() {
    let place = || h(|h| (h.queue_rev, index(&h.plan)));
    let here = place();
    let was = std::mem::replace(&mut *WARM.lock().unwrap_or_else(|p| p.into_inner()), here);
    if was == here || spotify::settle_ahead(here.1) {
        return;
    }
    drop_explicit();
    let depth = crate::prefs::value("zenith_preload_depth").and_then(|v| v.parse().ok());
    let tracks = h(|h| ahead(&h.plan, depth.unwrap_or(2).clamp(1, 3)));
    crate::rt::spawn(async move {
        if !crate::quality::may_guess().await {
            return;
        }
        for t in tracks {
            if place() != here || starting().is_some() {
                return;
            }
            crate::media_server::lossless::look_up(&t, None).await;
            // jeden po drugim i tylko, póki kolejka stoi: kliknięty utwór nie może czekać za zapasem
            let id = t["id"].as_str().unwrap_or("");
            if place() != here || starting().is_some() || prepare(id).await.is_none() {
                return;
            }
        }
    });
}

/// Grający utwór z YouTube dostaje w tle wersję bezstratną, która przejmuje go w tym samym miejscu.
fn upgrade_current(s: &Snapshot) {
    // utwór, wybór użytkownika i ile razy już próbowano
    static ASKED: Mutex<Option<(String, u64, u8)>> = Mutex::new(None);
    let t = current_track();
    let Some(id) = t["id"].as_str().map(String::from) else {
        return;
    };
    let manual = MANUAL.load(Ordering::SeqCst);
    // adres z „/server/” albo „/lossless/” to już najlepsze, co jest
    if !s.src.contains("/zenith/") && !s.src.contains("/offline/") {
        return;
    }
    {
        let mut a = ASKED.lock().unwrap_or_else(|p| p.into_inner());
        let tries = a
            .as_ref()
            .filter(|a| a.0 == id && a.1 == manual)
            .map_or(0, |a| a.2);
        // 200 to trwająca próba albo odpowiedź „nie ma”
        if tries >= 3 {
            return;
        }
        *a = Some((id.clone(), manual, 200 + tries));
    }
    if super::playing_format().is_some_and(|f| f.2 > 0) {
        return;
    }
    let d = s.d;
    crate::rt::spawn(async move {
        if !crate::media_server::lossless::look_up(&t, d).await {
            return;
        }
        let Some(url) = crate::media_server::lossless::url(&id).await else {
            return;
        };
        if MANUAL.load(Ordering::SeqCst) != manual || current_track()["id"] != id.as_str() {
            return;
        }
        match take_over(&url).await {
            Ok(()) => crate::diag::log(format!("[zaudio] {id} goes on from a lossless copy")),
            // przewinięcie albo wolna sieć w złej chwili: jeszcze dwie próby, z przerwą
            Err(e) => {
                crate::diag::debug(format!("[zaudio] lossless copy of {id} waits: {e}"));
                tokio::time::sleep(Duration::from_secs(10)).await;
                let mut a = ASKED.lock().unwrap_or_else(|p| p.into_inner());
                if let Some(a) = a.as_mut().filter(|a| a.0 == id && a.1 == manual) {
                    a.2 = a.2.saturating_sub(199);
                }
            }
        }
    });
}

pub fn on_tick(s: &Snapshot) {
    // to jeszcze poprzedni utwór, a kolejka wskazuje już wybrany
    if starting().is_some() {
        return;
    }
    h(|h| {
        let wall = h.tick_at.map_or(0.0, |at| at.elapsed().as_secs_f64());
        if !s.paused {
            h.heard += heard_step(h.cur_t, s.t, wall);
        }
        h.cur_t = s.t;
        h.tick_at = Some(std::time::Instant::now());
    });
    if is_headless() && !s.paused {
        save_place(s.t);
    }
    if is_headless() {
        now_playing(false);
        super::decks::set_sleepy(plugins::sleep_fade());
        match plugins::tick(s) {
            Some(plugins::Act::Seek(t)) => return seek_to(t),
            Some(plugins::Act::Next) => return action("next"),
            Some(plugins::Act::Pause) => {
                pause();
                // na pauzie zegar stoi, więc głośność wraca tutaj, gdy końcówka już wybrzmiała
                crate::rt::spawn(async {
                    tokio::time::sleep(Duration::from_millis(300)).await;
                    super::decks::set_sleepy(plugins::sleep_fade());
                });
                return;
            }
            None => {}
        }
    }
    // także na pauzie: wtedy zamiany nikt nie usłyszy, a po wznowieniu gra już lepsza wersja
    if is_headless() && s.t > 3.0 {
        upgrade_current(s);
    }
    // pętla A-B przy końcu utworu nie może zostać przerwana przejściem do następnego
    if s.paused || with(|st| st.ab.is_some()).unwrap_or(false) {
        return;
    }
    if is_headless() && link_free(s.t, with(loaded).unwrap_or_default()) {
        warm_next();
    }
    // stop po tym utworze: przejście nie może zacząć następnego przed końcem
    if plugins::sleep_holds(end_here()) {
        return;
    }
    let Some(d) = s.d else { return };
    let (cf, gapless, loop_one, cur, next, fade_for, pre_for, seen) = h(|h| {
        (
            h.plan["crossfade"].as_f64().unwrap_or(0.0),
            h.plan["gapless"].as_bool().unwrap_or(false),
            loop_mode(&h.plan) == "one",
            index(&h.plan),
            next_index(&h.plan),
            h.fade_started_for,
            h.prefetched_for,
            h.tail.as_ref().map(|t| t.key),
        )
    });
    // powtórka utworu to też przejście: crossfade albo gapless w samego siebie
    let Some(next) = (if loop_one { Some(cur) } else { next }) else {
        if d - s.t < 40.0 {
            late_radio();
        }
        return;
    };
    // bez crossfade zszywa każde przejście; z nim tylko album, a dopięte po nim radio dostaje crossfade
    let gapless = gapless && (cf <= 0.0 || h(|h| stitched(&h.plan, cur, next)));
    let fading = cf > 0.0 && !gapless;
    let trim = decode::TRIM_TAILS.load(Ordering::Relaxed);
    // zwykłą powtórkę bez przenikania robi seek w on_ended, więc nie ma czego wczytywać
    if loop_one && !fading && !gapless && !trim {
        return;
    }
    let rate = with(|st| st.rate).unwrap_or(1.0).max(0.1);
    let key = (cur, fading, trim);
    let next_d = h(|h| h.plan["queue"][next]["durationSec"].as_f64());
    let cap = fade_cap(cf, d / rate, next_d.map(|n| n / rate));
    let end = h(|h| {
        let t = h.tail.as_ref().filter(|t| t.key == key)?;
        let last = t.end.filter(|e| *e > 0.0).map_or(d, |e| e.min(d));
        let Some(out) = t.out.as_ref().filter(|_| fading) else {
            return Some(last);
        };
        let into = t.into.as_ref().filter(|n| n.0 == next).map(|n| &n.1);
        let secs = cap * rate;
        let e = blend::end(out, into, last, d, secs);
        // kto przewinął dalej, niż przejście miało ruszyć, chce usłyszeć końcówkę
        let passed = s.t > e - secs + rate && fade_for != Some(next);
        Some(if passed { last } else { e })
    })
    .unwrap_or(d);
    // czas ścienny: przy 2× prędkości 6 s utworu mija w 3 s, a crossfade liczy się w sekundach zegara
    let remaining = (end - s.t) / rate;
    // długość z metadanych bywa dłuższa niż dźwięk i zostawiała ok. 350 ms ciszy między utworami albumu
    let left = with(|st| st.decks[st.active].out.left()).flatten();
    let remaining = left.map_or(remaining, |l| l.min(remaining));
    if (fading || trim) && d - s.t < cf + 35.0 && seen != Some(key) {
        let new = Tail {
            key,
            end: None,
            out: None,
            into: None,
        };
        h(|h| h.tail = Some(new));
        let src = s.src.clone();
        crate::rt::spawn(async move {
            let (end, out) = tail_end(src, d, fading, trim).await;
            h(|h| {
                if let Some(t) = h.tail.as_mut().filter(|t| t.key == key) {
                    (t.end, t.out) = (end, out);
                }
            });
        });
    }
    let again = Some(s.src.clone()).filter(|u| loop_one && !u.is_empty());
    let lead = if fading { cf + 30.0 } else { 12.0 };
    // w trakcie przenikania drugi deck jest zajęty i preroll by przepadł, więc czekamy na jego koniec
    let busy = with(|st| st.fading).unwrap_or(false);
    if remaining < lead && pre_for != Some(next) && !busy {
        h(|h| h.prefetched_for = Some(next));
        if let Some(u) = &again {
            preroll_or_retry(u, fading, next);
            if fading {
                crate::rt::spawn(listen_ahead(u.clone(), next));
            }
        } else if let Some(id) = h(|h| track_id(&h.plan, next)).filter(|id| !crate::live::is_id(id))
        {
            // stacji tu nie ma, bo wczytana z wyprzedzeniem pobierałaby się dalej także na pauzie
            crate::rt::spawn(async move {
                let id = clips::settle(next).await.unwrap_or(id);
                // przejście bez wczytanego decku startuje z opóźnieniem i ucina koniec poprzedniego
                let url = match resolve(&id).await {
                    None if is_headless() => {
                        other_version(h(|h| h.plan["queue"][next].clone())).await
                    }
                    u => u,
                };
                if let Some(u) = url {
                    preroll_or_retry(&u, fading, next);
                    if fading {
                        listen_ahead(u, next).await;
                    }
                }
            });
        }
    }
    let automix = fading && h(|h| h.plan["automix"].as_bool().unwrap_or(false));
    let cap = if automix && d - s.t < cf + 25.0 {
        automix_cap(cap, rate, end, d, &s.src, next)
    } else {
        cap
    };
    // cichy ogon bez crossfade (album bez przerw, zwykłe przejście) kończy szybkie cięcie tam, gdzie muzyka gaśnie
    let fade = if trim && !fading && end < d {
        (remaining <= 0.0).then_some(0.0)
    } else {
        auto_fade(cap, gapless, remaining)
    };
    if let Some(fade) = fade {
        if !s.crossfading && fade_for != Some(next) {
            h(|h| h.fade_started_for = Some(next));
            spawn_once(start_index(next, fade, again));
        }
    } else if automix
        && !s.crossfading
        && fade_for != Some(next)
        && remaining > cap
        && remaining - cap < 0.3
    {
        // tyknięcia co ~240 ms minęłyby uderzenie, więc start czeka na nie sam
        let (wait, t0) = (remaining - cap, s.t);
        h(|h| h.fade_started_for = Some(next));
        spawn_once(async move {
            tokio::time::sleep(Duration::from_secs_f64(wait)).await;
            let now = snapshot();
            if now.paused || (now.t - t0 - wait * rate).abs() > 0.3 {
                h(|h| h.fade_started_for = None);
                return;
            }
            start_index(next, cap, again).await
        });
    }
}

/// Automix: przejście w pełnych taktach od uderzenia; dopóki tempo końcówki nie jest znane, zostaje zwykłe.
fn automix_cap(cap: f64, rate: f64, end: f64, d: f64, src: &str, next: usize) -> f64 {
    let (beats, next_bpm, entry) = h(|h| {
        (
            h.beats.clone(),
            h.next_bpm.clone(),
            h.plan["queue"][next].clone(),
        )
    });
    if beats.as_ref().map(|b| b.0.as_str()) != Some(src) {
        let src = src.to_string();
        h(|h| h.beats = Some((src.clone(), None)));
        crate::rt::spawn(async move {
            let from = (d - 30.0).max(0.0);
            let t = with_buf(src.clone(), move |buf| {
                decode::tempo(buf, from, 30.0).ok().flatten()
            })
            .await;
            h(|h| {
                if h.beats.as_ref().is_some_and(|b| b.0 == src) {
                    h.beats = Some((src, t));
                }
            });
        });
        return cap;
    }
    let id = entry["id"].as_str().unwrap_or("").to_string();
    if !id.is_empty() && next_bpm.as_ref().map(|n| &n.0) != Some(&id) {
        h(|h| h.next_bpm = Some((id.clone(), None)));
        let dur = entry["durationSec"].as_f64().unwrap_or(0.0);
        let id = id.clone();
        crate::rt::spawn(async move {
            let bpm = super::feel(&id, dur, true, None, false)
                .await
                .ok()
                .and_then(|f| f.bpm);
            h(|h| {
                if h.next_bpm.as_ref().is_some_and(|n| n.0 == id) {
                    h.next_bpm = Some((id, bpm));
                }
            });
        });
    }
    let Some(cur) = beats.and_then(|b| b.1) else {
        return cap;
    };
    let next_bpm = next_bpm.filter(|n| n.0 == id).and_then(|n| n.1);
    super::tempo::automix_fade(cap * rate, end, cur, next_bpm).map_or(cap, |f| f / rate)
}

/// Krótki utwór nie może być samym przenikaniem: najwyżej ćwierć długości bieżącego i następnego.
pub fn fade_cap(cf: f64, cur: f64, next: Option<f64>) -> f64 {
    let c = cf.min(cur / 4.0);
    next.filter(|n| *n > 0.0).map_or(c, |n| c.min(n / 4.0))
}

/// Kiedy i jak długo przenikać: album bez przerw zszywa utwory w 80 ms, crossfade bierze resztę utworu.
pub fn auto_fade(cf: f64, gapless: bool, remaining: f64) -> Option<f64> {
    if remaining.is_nan() || remaining <= 0.0 {
        return None;
    }
    if gapless {
        return (remaining <= 0.6 && remaining > 0.03).then_some(0.08);
    }
    (cf > 0.0 && remaining <= cf && remaining > 0.35).then_some(remaining.max(1.0))
}

/// Historia słuchania przy zmianie utworu.
fn log_current(listened: f64) {
    if let Some(play) = take_play(listened) {
        // baza potrafi czekać na blokadę, a woła to też wątek okna
        crate::rt::spawn_blocking(move || {
            // liczniki odtworzeń na otwartych listach
            if crate::db::log_play(&play).is_ok() {
                crate::host::emit(
                    "zenith-play",
                    serde_json::json!({ "id": play.video_id, "title": play.title }),
                );
            }
        });
    }
}

/// Odsłuch bieżącego utworu do zapisania; liczniki ruszają od zera.
fn take_play(listened: f64) -> Option<crate::db::PlayIn> {
    let track = h(|h| h.plan["queue"][index(&h.plan)].clone());
    let s = |k: &str| track[k].as_str().unwrap_or("").to_string();
    // wybrany utwór ze Spotify bez dopasowania i bez źródła niczego nie zagrał, a stacja radiowa to nie utwór
    let silent = |id: &str| crate::spotify_catalog::is_id(id) && !crate::spotify_source::has(id);
    let foreign = |id: &str| silent(id) || crate::live::is_id(id);
    let keep = plugins::keeps_history() && !foreign(&s("id"));
    let play = keep.then(|| crate::db::PlayIn {
        video_id: s("id"),
        title: s("title"),
        artist: s("artist"),
        album: track["album"].as_str().map(String::from),
        duration: track["durationSec"].as_f64(),
        listened,
        at: Some(h(|h| h.started_ms)).filter(|&t| t > 0),
    });
    h(|h| {
        h.cur_t = 0.0;
        h.heard = 0.0;
        h.tick_at = None;
        h.started_ms = crate::db::now_ms();
    });
    play
}

/// Skok dalej, niż zdążyłoby zagrać 2× szybciej od poprzedniego odczytu (+1 s zapasu), to przewinięcie.
pub(super) fn heard_step(prev: f64, t: f64, wall_secs: f64) -> f64 {
    (t - prev).min(wall_secs * 2.0 + 1.0).max(0.0)
}

pub fn on_ended() {
    if starting().is_some() {
        return;
    }
    ERR_STREAK.store(0, Ordering::SeqCst);
    if is_headless() {
        log_current(h(|h| h.heard));
    }
    let (loop_one, next) = h(|h| (loop_mode(&h.plan) == "one", next_index(&h.plan)));
    if plugins::stop_here(end_here()) {
        save_state();
        announce(false);
        return;
    }
    if loop_one {
        run_cmd(Cmd::Seek { t: 0.0 });
        crate::rt::spawn(async {
            let _ = play().await;
            now_playing(true);
        });
        return;
    }
    match next {
        Some(n) => spawn_once(start_index(n, 0.0, None)),
        None => {
            save_state();
            announce(false);
            // kolejka skrócona w trakcie ostatniego utworu nie zdążyła poprosić o radio; doklejone zagra samo
            if is_headless() {
                extend_radio();
            }
        }
    }
}

pub fn action(action: &str) {
    if cast_action(action) {
        return;
    }
    match action {
        "toggle-play" if cancel_start() => {}
        "toggle-play" => {
            crate::mark("toggle-play");
            if snapshot().paused {
                if !snapshot().has_source {
                    if h(|h| queue_len(&h.plan)) == 0 {
                        return;
                    }
                    super::output::soon();
                    let (i, at) = h(|h| (index(&h.plan), h.resume.take()));
                    manual();
                    let manual = MANUAL.load(Ordering::SeqCst);
                    set_starting(Some(at.unwrap_or(0.0)));
                    spawn_now(async move {
                        let resumed = match at {
                            Some(t) => resume_at(i, t, manual, false).await,
                            None => false,
                        };
                        let mine = || MANUAL.load(Ordering::SeqCst) == manual;
                        if !resumed && mine() {
                            // bez sieci sekunda zostaje, bo odcinek zatrzymany w 40. minucie ruszyłby od zera
                            if at.is_some() && !reachable().await {
                                if mine() {
                                    h(|h| h.resume = at);
                                    resume_when_online(i, at);
                                }
                                return;
                            }
                            start_index(i, 0.0, None).await;
                        }
                        started(manual);
                        save_state();
                        announce(!snapshot().paused);
                    });
                } else {
                    crate::rt::spawn(async {
                        // zerwany strumień nie ruszy z tego samego adresu: świeży i ta sama sekunda
                        match play().await {
                            // pauza w trakcie wczytywania sama ogłosiła stan
                            Err(e) if e.starts_with("AbortError") => return,
                            Err(_) => {
                                let (i, t) = h(|h| (index(&h.plan), h.cur_t));
                                return spawn_once(recover(i, t, true));
                            }
                            Ok(_) => {}
                        }
                        save_state();
                        announce(true);
                    });
                }
            } else {
                pause();
            }
        }
        "next" => {
            if let Some(n) = h(|h| next_index(&h.plan)) {
                play_at(n);
            } else if is_headless() {
                radio::next_from_radio();
            }
        }
        "prev" => {
            if shown_position(&snapshot()) > 3.0 && !on_air() {
                seek_to(0.0);
            } else if let Some(p) = h(|h| go_back(&mut h.played, &h.plan)) {
                h(|h| h.last = None);
                play_at(p);
            }
        }
        "seek-forward" => {
            let s = snapshot();
            let to = shown_position(&s) + 10.0;
            seek_to(s.d.map_or(to, |d| to.min(d)));
        }
        "seek-back" => seek_to((shown_position(&snapshot()) - 10.0).max(0.0)),
        // skróty głośności działają w zasobniku tak samo jak przy otwartym oknie
        "volume-up" | "volume-down" => {
            let way = if action == "volume-up" { 1.0 } else { -1.0 };
            set_volume(with(|st| st.master).unwrap_or(0.8) + way * volume_step());
        }
        "mute" => {
            let (m, v) = with(|st| (st.muted, st.master)).unwrap_or((false, 0.8));
            // suwak na zerze też wygląda jak wyciszenie, więc klik ma oddać dźwięk
            if v <= 0.0 {
                // osobno, bo `set_volume` bierze tę samą blokadę
                let last = LOUD.lock().unwrap_or_else(|p| p.into_inner()).0;
                set_volume(last);
            } else {
                run_cmd(Cmd::Muted { m: !m });
                now_playing(true);
            }
        }
        _ => {
            if let Some(t) = action
                .strip_prefix("seek:")
                .and_then(|v| v.parse::<f64>().ok())
            {
                if t.is_finite() && t >= 0.0 {
                    seek_to(t);
                }
            } else if let Some(v) = action
                .strip_prefix("volume:")
                .and_then(|v| v.parse::<f64>().ok())
            {
                set_volume(v);
            } else if let Some(m) = action.strip_prefix("loop:") {
                // okno odbudowane z zasobnika czyta tryb z planu, więc zmiana z panelu przetrwa
                h(|h| {
                    if let Some(o) = h.plan.as_object_mut() {
                        o.insert("loopMode".into(), m.into());
                    }
                });
                save_state();
                media_meta(!shown_snapshot().paused);
            } else {
                crate::host::deliver("zenith-tray-action", action, true);
            }
        }
    }
    // głośność i wyciszenie z okna widać też w telefonie
    crate::remote::publish_changed();
}

/// Głośność, która trwała choć sekundę (ściąganie suwaka do zera mija wszystkie po drodze), i ta bieżąca.
static LOUD: Mutex<(f64, Option<(f64, Instant)>)> = Mutex::new((0.5, None));

fn loudness(v: f64) {
    let mut s = LOUD.lock().unwrap_or_else(|p| p.into_inner());
    match s.1.replace((v, Instant::now())) {
        Some((was, at)) if was > 0.0 && at.elapsed() >= Duration::from_secs(1) => s.0 = was,
        // pierwszy ruch suwaka po starcie: okno zapisuje nową głośność dopiero po nas
        None => {
            let saved = crate::prefs::value("zenith_volume").and_then(|v| v.parse().ok());
            s.0 = saved.filter(|v| *v > 0.0).unwrap_or(s.0);
        }
        _ => {}
    }
}

fn set_volume(v: f64) {
    if !v.is_finite() {
        return;
    }
    loudness(v);
    run_cmd(Cmd::Volume {
        v: v.clamp(0.0, 1.0),
    });
    // suwak ruszony przy wyciszeniu ma być słyszalny, tak jak w oknie głównym
    if v > 0.0 && snapshot().muted {
        run_cmd(Cmd::Muted { m: false });
    }
    media_meta(!snapshot().paused);
    now_playing(true);
}

/// Okno gra nową kolejkę od utworu `i`; `from` to nazwa półki, z której ją puszczono.
pub fn play_queue(queue: Vec<Value>, i: usize, from: Option<&str>) {
    // zanim zniknie stara kolejka, bo potem jej odsłuch zapisałby się nowemu utworowi
    log_current(h(|h| h.heard));
    let (queue, i) = around(queue, i);
    h(|h| {
        h.plan["queue"] = Value::from(slim_all(queue));
        h.plan["index"] = Value::from(i as u64);
        h.plan["offset"] = Value::from(0);
        h.plan["shuffle"] = Value::from(false);
        h.plan["playingFrom"] = from.map_or(Value::Null, Value::from);
        h.queue_rev += 1;
        h.fade_started_for = None;
        h.prefetched_for = None;
    });
    play_at(i);
}

/// Grający utwór w innej wersji (teledysk zamiast piosenki i z powrotem); nowa wersja startuje od sekundy `at`.
pub fn swap_current(track: Value, at: f64) {
    let (i, rev) = h(|h| (index(&h.plan), h.queue_rev));
    let edit = QueueEdit {
        base: rev,
        full: false,
        start: i,
        delete: 1,
        insert: vec![track],
        index: Some(i),
    };
    if edit_queue(edit).is_err() {
        return;
    }
    let playing = !snapshot().paused;
    manual();
    if !playing {
        // wczytana od razu odzywała się na chwilę przed pauzą, więc czeka na „Odtwórz”
        h(|h| h.resume = Some(at).filter(|t| *t > 0.0));
        run_cmd(Cmd::ClearSrc);
        save_state();
        announce(false);
        return;
    }
    let manual_at = MANUAL.load(Ordering::SeqCst);
    spawn_now(async move {
        if !resume_at(i, at.max(0.0), manual_at, false).await {
            start_index(i, 0.0, None).await;
        }
        save_state();
        announce(!snapshot().paused);
    });
}

/// Grający film w innym języku, od tej samej sekundy; `dub` to id ścieżki z `dubs::of`.
pub fn switch_dub(dub: &str) {
    let (i, id) = h(|h| (index(&h.plan), track_id(&h.plan, index(&h.plan))));
    let Some(id) = id else {
        return;
    };
    let was = crate::dubs::chosen(&id);
    crate::dubs::choose(&id, dub);
    manual();
    let manual = MANUAL.load(Ordering::SeqCst);
    spawn_now(async move {
        crate::heard::forget(&id);
        let url = crate::stream::get_stream_url(id.clone(), Some(true)).await;
        let Some(url) = url.ok().flatten() else {
            // stara ścieżka gra dalej, więc wybór też wraca do niej
            crate::dubs::choose(&id, was.as_deref().unwrap_or(""));
            let kind = crate::stream::stream_last_failure(Some(id.clone()));
            return tell_failed(&id, kind.as_deref(), true);
        };
        if !still_on(i, manual) {
            return;
        }
        let s = snapshot();
        let ab = with(|st| st.ab).flatten();
        // adres jest ten sam, więc bez tego silnik wziąłby gotowy plik w starym języku
        run_cmd(Cmd::ClearSrc);
        run_cmd(Cmd::SetSrc { url });
        if let Some((a, b)) = ab {
            run_cmd(Cmd::Loop {
                a: Some(a),
                b: Some(b),
            });
        }
        run_cmd(Cmd::Seek {
            t: shown_position(&s),
        });
        if !s.paused {
            let _ = play().await;
        }
        save_state();
        announce(!snapshot().paused);
    });
}

/// Karaoke podmienia źródło dopiero przy otwarciu, więc grający utwór otwiera się od nowa w tym samym miejscu.
pub fn reopen() {
    let s = snapshot();
    if !s.has_source || s.src.is_empty() {
        return;
    }
    run_cmd(Cmd::SetSrc { url: s.src });
    run_cmd(Cmd::Seek { t: s.t });
    if !s.paused {
        crate::rt::spawn(async {
            let _ = play().await;
        });
    }
}

pub fn jump(i: usize) {
    play_at(i);
}

/// Utwór na `i` wczytany na pauzie (po usunięciu bieżącego z kolejki): pasek zna jego długość, a play rusza od razu.
pub fn load_paused(i: usize) {
    manual();
    run_cmd(Cmd::ClearSrc);
    let (id, manual) = h(|h| {
        h.resume = None;
        (track_id(&h.plan, i), MANUAL.load(Ordering::SeqCst))
    });
    let Some(id) = id.filter(|id| crate::cast::live().is_none() && !crate::live::is_id(id)) else {
        return;
    };
    crate::rt::spawn(async move {
        let id = spotify::settle(i).await.unwrap_or(id);
        // play wciśnięte w trakcie pobierania adresu samo wczytało ten utwór
        if let Some(url) = resolve(&id)
            .await
            .filter(|_| still_on(i, manual) && !snapshot().has_source)
        {
            run_cmd(Cmd::SetSrc { url });
            let (track, from) =
                h(|h| (h.plan["queue"][i].clone(), h.plan["playingFromId"].clone()));
            plugins::began(&track, false, from.as_str());
        }
    });
}

/// Przed usunięciem bieżącego z kolejki: potem jego odsłuch zapisałby się następnemu utworowi.
pub fn log_removed() {
    log_current(h(|h| h.heard));
}

/// Wybór utworu: kolejka od razu wskazuje nowy, a start poprzednio wybranego ustępuje.
fn play_at(i: usize) {
    crate::mark("play");
    let again = starting().is_some();
    manual();
    if crate::cast::live().is_some() {
        cast_at(i);
        return;
    }
    super::output::soon();
    let old = super::snapshot();
    let fade = if old.has_source && !old.paused {
        h(|h| skip_fade(&h.plan))
    } else {
        0.0
    };
    log_current(h(|h| h.heard));
    h(|h| {
        h.plan["index"] = Value::from(i as u64);
        h.resume = None;
        h.fade_started_for = None;
        h.prefetched_for = None;
        h.tail = None;
    });
    set_starting(Some(0.0));
    if fade <= 0.0 {
        run_cmd(Cmd::ClearSrc);
    }
    crate::host::emit("zenith-track", Value::Null);
    let manual = MANUAL.load(Ordering::SeqCst);
    spawn_now(async move {
        // seria szybkich kliknięć „następny” pyta YouTube tylko o ostatni utwór
        if again {
            tokio::time::sleep(Duration::from_millis(150)).await;
        }
        if MANUAL.load(Ordering::SeqCst) == manual {
            start_index(i, fade, None).await;
            started(manual);
        }
    });
}

/// Koniec czekania na strumień, o ile nikt nie wybrał w tym czasie czegoś innego.
fn started(manual: u64) {
    if MANUAL.load(Ordering::SeqCst) == manual {
        set_starting(None);
        crate::host::emit("zenith-track", Value::Null);
    }
}
