mod casting;
mod media;
mod queue;
mod radio;
mod recover;
mod remote;
mod save;

use super::*;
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
    // ((indeks, crossfade, cichy ogon), koniec słyszalnego dźwięku): cisza na końcu pliku nie wydłuża przejścia
    tail: Option<((usize, bool, bool), Option<f64>)>,
    // pozycja z ostatniego tyknięcia; heard to sekundy faktycznie zagrane, bez przewinięć
    cur_t: f64,
    heard: f64,
    tick_at: Option<std::time::Instant>,
    // historia i dopasowanie scrobbli z Last.fm liczą odtworzenie od startu, jak zapis z okna
    started_ms: i64,
    // wersja listy utworów; okno liczy swoje edycje od niej
    queue_rev: u64,
    // Automix: siatka uderzeń końcówki grającego pliku i tempo następnego utworu
    beats: Option<(String, Option<super::tempo::Tempo>)>,
    next_bpm: Option<(String, Option<f64>)>,
    // sekunda z pliku stanu po starcie okna natywnego; pierwsze play wznawia od niej
    resume: Option<f64>,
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

/// JS zaczyna ręczną zmianę utworu; trwające automatyczne przejście ma ustąpić.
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
    // testy kładą w kolejce pliki z dysku zamiast id z YouTube
    #[cfg(test)]
    if id.starts_with("file://") {
        return Some(id.into());
    }
    engine()?;
    let own = |t: &Value| t["id"] == id && t["upload"].is_string();
    if h(|h| {
        h.plan["queue"]
            .as_array()
            .is_some_and(|q| q.iter().any(own))
    }) {
        crate::player::note_upload(id);
    }
    if let Some(u) = heard(id, false).await {
        return Some(u);
    }
    let url = crate::stream::get_stream_url(id.to_string(), None).await;
    match url.ok().flatten() {
        Some(u) => Some(u),
        None => heard(id, true).await,
    }
}

/// Adres kopii, która została na dysku po poprzednim graniu.
async fn heard(id: &str, any: bool) -> Option<String> {
    crate::heard::file(id, any)?;
    crate::stream_proxy::ensure_ready().await.ok()?;
    crate::stream_proxy::offline_url(id)
}

fn mark_started(i: usize, listened: f64) {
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
        h.moved = true;
        h.fade_started_for = None;
        h.prefetched_for = None;
        h.tail = None;
    });
    let (track, from) = h(|h| (h.plan["queue"][i].clone(), h.plan["playingFromId"].clone()));
    plugins::track_started(&track, from.as_str());
    save_state();
    announce(true);
    extend_radio();
}

// again: adres grającego utworu przy powtórce, żeby przejście czytało już pobrany plik
async fn start_index(i: usize, fade: f64, again: Option<String>) {
    let Some(id) = h(|h| track_id(&h.plan, i)) else {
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
    let mut url = match again {
        Some(u) => Some(u),
        None => resolve(&id).await,
    };
    if url.is_none() && !overtaken() {
        url = resolve(&id).await;
    }
    // stare okno samo szuka innego wydania
    if url.is_none() && is_headless() && !overtaken() {
        url = other_version(h(|h| h.plan["queue"][i].clone())).await;
    }
    if overtaken() {
        // po wznowieniu przejście planuje się od nowa zamiast przepaść
        h(|h| h.fade_started_for = None);
        return;
    }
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
    let started = match url {
        Some(url) if fade > 0.0 => match crossfade(url.clone(), fade).await {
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
        },
        Some(url) => {
            run_cmd(Cmd::SetSrc { url });
            play().await.is_ok()
        }
        None => {
            crate::diag::warn(format!("[zaudio] headless: no stream for {id}, skipping"));
            false
        }
    };
    if started {
        ERR_STREAK.store(0, Ordering::SeqCst);
        mark_started(i, listened);
        return;
    }
    // pauza albo inny utwór w trakcie startu to decyzja człowieka, nie awaria
    if overtaken() {
        return;
    }
    // bez sieci padłby i następny, więc utwór czeka na miejscu; ogon poprzedniego bez nowego adresu dogra do końca
    if is_headless() && !reachable().await {
        if !overtaken() && (replaced || starting().is_some() || super::snapshot().paused) {
            tell_failed(&id, Some("network"), true);
            resume_when_online(i, None);
        }
        return;
    }
    let kind = crate::stream::stream_last_failure(Some(id.clone()));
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
    crate::rt::spawn(async move {
        f.await;
        h(|h| h.busy &= h.busy_gen != gen);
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

// (wersja kolejki, indeks), dla których adresy następnych utworów już są albo właśnie się pobierają
/// Adres utworu z poprzedniego razu jest gotowy, zanim ktoś naciśnie „graj”.
fn warm_saved() {
    let Some(id) = h(|h| track_id(&h.plan, index(&h.plan))) else {
        return;
    };
    crate::rt::spawn(async move { resolve(&id).await });
}

static WARM: Mutex<(u64, usize)> = Mutex::new((u64::MAX, 0));

/// Adresy następnych utworów z wyprzedzeniem, więc „dalej” gra od razu, zamiast dopiero pytać YouTube.
fn warm_next() {
    let place = || h(|h| (h.queue_rev, index(&h.plan)));
    let here = place();
    let was = std::mem::replace(&mut *WARM.lock().unwrap_or_else(|p| p.into_inner()), here);
    if was == here {
        return;
    }
    let depth = crate::prefs::value("zenith_preload_depth").and_then(|v| v.parse().ok());
    let ids = h(|h| ahead(&h.plan, depth.unwrap_or(2).clamp(1, 3)));
    crate::rt::spawn(async move {
        for id in ids {
            // jeden po drugim i tylko, póki kolejka stoi: kliknięty utwór nie może czekać za zapasem
            if place() != here || starting().is_some() || resolve(&id).await.is_none() {
                return;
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
    // przy otwartym oknie wyłącznik czasowy, SponsorBlock i reszta wtyczek działają w JS
    if is_headless() {
        now_playing(false);
        match plugins::tick(s) {
            Some(plugins::Act::Seek(t)) => return seek_to(t),
            Some(plugins::Act::Next) => return action("next"),
            Some(plugins::Act::Pause) => {
                run_cmd(Cmd::Pause);
                save_state();
                announce(false);
                return;
            }
            None => {}
        }
    }
    // pętla A-B przy końcu utworu nie może zostać przerwana przejściem do następnego
    if s.paused || with(|st| st.ab.is_some()).unwrap_or(false) {
        return;
    }
    // pierwsze sekundy należą do grającego utworu: łącze ma napełnić jego bufor
    if is_headless() && s.t > 3.0 {
        warm_next();
    }
    // stop po tym utworze: przejście nie może zacząć następnego przed końcem
    if plugins::sleep_holds(at_queue_end()) {
        return;
    }
    let Some(d) = s.d else { return };
    let (cf, gapless, loop_one, cur, next, fade_for, pre_for, tail) = h(|h| {
        (
            h.plan["crossfade"].as_f64().unwrap_or(0.0),
            h.plan["gapless"].as_bool().unwrap_or(false),
            loop_mode(&h.plan) == "one",
            index(&h.plan),
            next_index(&h.plan),
            h.fade_started_for,
            h.prefetched_for,
            h.tail,
        )
    });
    // bit-perfect nie miesza dwóch utworów, więc zamiast przenikania przejście zszywa je bez przerwy
    let (cf, gapless) = if exclusive::active() {
        (0.0, gapless || cf > 0.0)
    } else {
        (cf, gapless)
    };
    // powtórka utworu to też przejście: crossfade albo gapless w samego siebie
    let Some(next) = (if loop_one { Some(cur) } else { next }) else {
        return;
    };
    // bez crossfade zszywa każde przejście; z nim tylko album, a dopięte po nim radio dostaje crossfade
    let gapless = gapless
        && (cf <= 0.0 || !h(|h| other_album(&h.plan["queue"][cur], &h.plan["queue"][next])));
    let fading = cf > 0.0 && !gapless;
    let trim = decode::TRIM_TAILS.load(Ordering::Relaxed);
    // zwykłą powtórkę bez przenikania robi seek w on_ended, więc nie ma czego wczytywać
    if loop_one && !fading && !gapless && !trim {
        return;
    }
    let rate = with(|st| st.rate).unwrap_or(1.0).max(0.1);
    let key = (cur, fading, trim);
    let known_end = tail.filter(|t| t.0 == key).and_then(|t| t.1);
    let end = known_end.filter(|e| *e > 0.0).map_or(d, |e| e.min(d));
    // czas ścienny: przy 2× prędkości 6 s utworu mija w 3 s, a crossfade liczy się w sekundach zegara
    let remaining = (end - s.t) / rate;
    if (fading || trim) && d - s.t < cf + 25.0 && tail.map(|t| t.0) != Some(key) {
        h(|h| h.tail = Some((key, None)));
        let src = s.src.clone();
        crate::rt::spawn(async move {
            let end = tail_end(src, d, fading, trim).await;
            h(|h| {
                if h.tail.is_some_and(|t| t.0 == key) {
                    h.tail = Some((key, end));
                }
            });
        });
    }
    let again = Some(s.src.clone()).filter(|u| loop_one && !u.is_empty());
    let lead = if fading { cf + 20.0 } else { 12.0 };
    // w trakcie przenikania drugi deck jest zajęty i preroll by przepadł, więc czekamy na jego koniec
    let busy = with(|st| st.fading).unwrap_or(false);
    if remaining < lead && pre_for != Some(next) && !busy {
        h(|h| h.prefetched_for = Some(next));
        if let Some(u) = &again {
            preroll_or_retry(u, fading, next);
        } else if let Some(id) = h(|h| track_id(&h.plan, next)) {
            crate::rt::spawn(async move {
                // przejście bez wczytanego decku startuje z opóźnieniem i ucina koniec poprzedniego
                let url = match resolve(&id).await {
                    None if is_headless() => {
                        other_version(h(|h| h.plan["queue"][next].clone())).await
                    }
                    u => u,
                };
                if let Some(u) = url {
                    preroll_or_retry(&u, fading, next);
                }
            });
        }
    }
    let next_d = h(|h| h.plan["queue"][next]["durationSec"].as_f64());
    let cap = fade_cap(cf, d / rate, next_d.map(|n| n / rate));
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
            let bpm = super::feel(&id, dur, true, None)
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

/// Bez okna historię słuchania zapisuje Rust; przy oknie robi to JS przy zmianie utworu.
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
    let play = plugins::keeps_history().then(|| crate::db::PlayIn {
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
    if plugins::stop_here(at_queue_end()) {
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
            if snapshot().paused {
                if !snapshot().has_source {
                    if h(|h| queue_len(&h.plan)) == 0 {
                        return;
                    }
                    let (i, at) = h(|h| (index(&h.plan), h.resume.take()));
                    manual();
                    let manual = MANUAL.load(Ordering::SeqCst);
                    set_starting(Some(at.unwrap_or(0.0)));
                    spawn_now(async move {
                        let resumed = match at {
                            Some(t) => resume_at(i, t, manual).await,
                            None => false,
                        };
                        if !resumed && MANUAL.load(Ordering::SeqCst) == manual {
                            start_index(i, 0.0, None).await;
                        }
                        started(manual);
                        save_state();
                        announce(!snapshot().paused);
                    });
                } else {
                    crate::rt::spawn(async {
                        // zerwany strumień nie ruszy z tego samego adresu: świeży i ta sama sekunda
                        if play().await.is_err() {
                            let (i, t) = h(|h| (index(&h.plan), h.cur_t));
                            return spawn_once(recover(i, t, true));
                        }
                        save_state();
                        announce(true);
                    });
                }
            } else {
                run_cmd(Cmd::Pause);
                save_state();
                announce(false);
            }
        }
        "next" => {
            if let Some(n) = h(|h| next_index(&h.plan)) {
                play_at(n);
            }
        }
        "prev" => {
            if snapshot().t > 3.0 {
                seek_to(0.0);
            } else if let Some(p) = h(|h| prev_index(&h.plan)) {
                play_at(p);
            }
        }
        "seek-forward" => {
            let s = snapshot();
            seek_to(s.d.map_or(s.t + 10.0, |d| (s.t + 10.0).min(d)));
        }
        "seek-back" => seek_to((snapshot().t - 10.0).max(0.0)),
        // skróty głośności działają w zasobniku tak samo jak przy otwartym oknie, krok 5%
        "volume-up" | "volume-down" => {
            let step = if action == "volume-up" { 0.05 } else { -0.05 };
            set_volume(with(|st| st.master).unwrap_or(0.8) + step);
        }
        "mute" => {
            let m = with(|st| st.muted).unwrap_or(false);
            run_cmd(Cmd::Muted { m: !m });
            now_playing(true);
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
                media_meta(!snapshot().paused);
            } else {
                // polubienie potrzebuje konta z JS, a tasowanie kolejki żyje we frontendzie
                crate::host::deliver("zenith-tray-action", action, true);
            }
        }
    }
}

fn set_volume(v: f64) {
    if !v.is_finite() {
        return;
    }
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

/// Okno natywne gra nową kolejkę od utworu `i`; `from` to nazwa półki, z której ją puszczono.
pub fn play_queue(queue: Vec<Value>, i: usize, from: Option<&str>) {
    // zanim zniknie stara kolejka, bo potem jej odsłuch zapisałby się nowemu utworowi
    log_current(h(|h| h.heard));
    h(|h| {
        h.plan["queue"] = Value::from(queue);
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

/// Okno natywne zmienia kolejność kolejki (tasowanie); utwór na `i` to ten, który już gra.
pub fn reorder_queue(queue: Vec<Value>, i: usize) {
    h(|h| {
        h.plan["queue"] = Value::from(queue);
        h.plan["index"] = Value::from(i as u64);
        h.queue_rev += 1;
        h.fade_started_for = None;
        h.prefetched_for = None;
    });
}

/// Okno natywne przeskakuje do utworu `i` obecnej kolejki (lista „Następne”).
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
    let manual_at = MANUAL.load(Ordering::SeqCst);
    spawn_now(async move {
        if !resume_at(i, at.max(0.0), manual_at).await {
            start_index(i, 0.0, None).await;
        }
        if !playing {
            run_cmd(Cmd::Pause);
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
    let Some(id) = id.filter(|_| crate::cast::live().is_none()) else {
        return;
    };
    crate::rt::spawn(async move {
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

// MANUAL_FADE_SECS: po kliknięciu nowy utwór ma być słychać od razu, a nie po pełnym przenikaniu
const MANUAL_FADE: f64 = 0.35;

/// Wybór utworu: kolejka od razu wskazuje nowy, a start poprzednio wybranego ustępuje.
fn play_at(i: usize) {
    let again = starting().is_some();
    manual();
    if crate::cast::live().is_some() {
        cast_at(i);
        return;
    }
    let old = super::snapshot();
    let cf = h(|h| h.plan["crossfade"].as_f64().unwrap_or(0.0));
    let fade = if old.has_source && !old.paused {
        cf.min(MANUAL_FADE)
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
