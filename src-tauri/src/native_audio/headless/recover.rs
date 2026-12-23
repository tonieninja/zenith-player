use super::*;

pub(super) static ERR_STREAK: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

// (utwór, start odtworzenia): świeży adres dostaje tylko pierwszy błąd danego odtworzenia, jak w oknie
pub(super) static RELOADED: Mutex<Option<(String, i64)>> = Mutex::new(None);
pub(super) static WAIT_GEN: AtomicU64 = AtomicU64::new(0);

pub fn on_error() {
    // start wybranego utworu sam wie o swoim błędzie, a poprzedni już nikogo nie obchodzi
    if starting().is_some() {
        return;
    }
    let (i, t, key) = h(|h| {
        let i = index(&h.plan);
        (
            i,
            h.cur_t,
            track_id(&h.plan, i).map(|id| (id, h.started_ms)),
        )
    });
    let prev = std::mem::replace(
        &mut *RELOADED.lock().unwrap_or_else(|p| p.into_inner()),
        key.clone(),
    );
    spawn_once(recover(i, t, key.is_some() && prev != key));
}

pub(super) async fn reachable() -> bool {
    crate::rt::spawn_blocking(super::source::youtube_reachable)
        .await
        .unwrap_or(false)
}

pub(super) fn still_on(i: usize, manual: u64) -> bool {
    is_headless() && MANUAL.load(Ordering::SeqCst) == manual && h(|h| index(&h.plan)) == i
}

/// Ten sam utwór nadal bieżący, choćby tasowanie przestawiło go na inny numer.
pub(super) fn still_playing(id: &str, manual: u64) -> bool {
    let on = h(|h| track_id(&h.plan, index(&h.plan)));
    is_headless() && MANUAL.load(Ordering::SeqCst) == manual && on.as_deref() == Some(id)
}

/// Jak okno po zerwanym strumieniu: świeży adres i ta sama sekunda, bez sieci czekanie, a dopiero potem następny.
pub(super) async fn recover(i: usize, t: f64, fresh: bool) {
    let manual = MANUAL.load(Ordering::SeqCst);
    // bez sieci rozwiązywanie adresu kręciłoby się do 45 s, a i tak niczego nie da
    let online = reachable().await;
    if !still_on(i, manual) {
        return;
    }
    if !online {
        return resume_when_online(i, Some(t));
    }
    if fresh && resume_at(i, t, manual, true).await {
        return;
    }
    if ERR_STREAK.load(Ordering::SeqCst) >= 3 {
        save_state();
        announce(false);
        return;
    }
    match h(|h| next_index(&h.plan)) {
        Some(n) => Box::pin(start_index(n, 0.0, None)).await,
        None => {
            save_state();
            announce(false);
        }
    }
}

/// `broken`: granie właśnie padło, więc kopia na dysku i zapamiętany adres są podejrzane.
pub(super) async fn resume_at(i: usize, t: f64, manual: u64, broken: bool) -> bool {
    let Some(id) = h(|h| track_id(&h.plan, i)).filter(|_| engine().is_some_and(|e| e.live)) else {
        return false;
    };
    let id = spotify::settle(i).await.unwrap_or(id);
    let live = crate::live::is_id(&id);
    let here = id.clone();
    let url = if broken {
        crate::heard::forget(&id);
        let fresh = crate::stream::get_stream_url(id, Some(true)).await;
        fresh.ok().flatten()
    } else {
        resolve(&id).await
    };
    let Some(url) = url.filter(|_| still_playing(&here, manual)) else {
        return false;
    };
    // pasek mógł się przesunąć, zanim przyszedł strumień
    let t = if live { 0.0 } else { starting().unwrap_or(t) };
    run_cmd(Cmd::SetSrc { url });
    run_cmd(Cmd::Seek { t });
    if play().await.is_err() {
        return false;
    }
    ERR_STREAK.store(0, Ordering::SeqCst);
    set_starting(None);
    save_state();
    announce(true);
    true
}

/// To samo nagranie pod innym id, gdy YouTube nie odda strumienia tego: piosenka, teledysk, a na końcu wyszukiwarka.
pub(super) async fn other_version(track: Value) -> Option<String> {
    // przejście pyta o nie dwa razy: przy wczytywaniu z wyprzedzeniem i przy starcie
    static LAST: Mutex<Option<(String, String)>> = Mutex::new(None);
    let s = |k: &str| track[k].as_str().unwrap_or("").to_string();
    let (id, title, artist) = (s("id"), s("title"), s("artist"));
    let elsewhere = crate::local_files::is_local_id(&id) || crate::spotify_catalog::is_id(&id);
    if title.is_empty() || elsewhere || track["upload"].is_string() {
        return None;
    }
    let last = LAST.lock().unwrap_or_else(|p| p.into_inner()).clone();
    if let Some((_, url)) = last.filter(|l| l.0 == id) {
        return Some(url);
    }
    // ta sama blokada zatrzyma każde wydanie, a szukanie tylko dołoży zapytań
    let kind = crate::stream::stream_last_failure(Some(id.clone()));
    if matches!(kind.as_deref(), Some("ratelimit" | "bot" | "network")) {
        return None;
    }
    let ids =
        crate::innertube::other_versions_native(id.clone(), title.clone(), artist.clone()).await;
    let bypass = crate::prefs::value("zenith_age_bypass").as_deref() != Some("0");
    // długość nieznana wyszukiwarce: teledysk bywa dłuższy o więcej, niż dopuszcza jej filtr
    let url = crate::stream::resolve_alternate_stream(
        id.clone(),
        format!("{title} {artist}"),
        Some(title),
        None,
        Some(bypass),
        Some(ids),
    )
    .await
    .ok()
    .flatten()?;
    *LAST.lock().unwrap_or_else(|p| p.into_inner()) = Some((id, url.clone()));
    Some(url)
}

/// Okno mówi, czemu utwór nie zagrał; `stuck`, gdy kolejka nie idzie dalej sama.
pub(super) fn tell_failed(id: &str, kind: Option<&str>, stuck: bool) {
    // przerwa po odmowie, po której utwór ruszy sam
    let stands = starting().is_some() || snapshot().paused;
    let refused = stands && matches!(kind, Some("ratelimit" | "bot"));
    let wait = crate::player::pause_left().filter(|_| refused);
    crate::host::emit(
        "zenith-stream-failed",
        serde_json::json!({ "id": id, "kind": kind, "stuck": stuck, "wait": wait.map(|w| w.as_secs()) }),
    );
}

/// Koniec przerwy po odmowie YouTube, na który czeka utwór: (numer czekania, pozycja, MANUAL, kiedy).
static RETRY: Mutex<Option<(u64, usize, u64, std::time::Instant)>> = Mutex::new(None);

/// Za ile zatrzymany utwór ruszy sam; None, gdy nic nie czeka albo ktoś wybrał już co innego.
pub fn retry_left() -> Option<Duration> {
    let (gen, i, manual, at) = (*RETRY.lock().unwrap_or_else(|p| p.into_inner()))?;
    let waiting = WAIT_GEN.load(Ordering::SeqCst) == gen && still_on(i, manual);
    (waiting && snapshot().paused).then(|| at.saturating_duration_since(std::time::Instant::now()))
}

/// YouTube kazał poczekać, więc utwór stoi i rusza sam po przerwie zamiast ją przedłużać.
pub(super) fn retry_after(i: usize, mut wait: Duration) {
    let gen = WAIT_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    let manual = MANUAL.load(Ordering::SeqCst);
    crate::rt::spawn(async move {
        loop {
            let at = std::time::Instant::now() + wait;
            *RETRY.lock().unwrap_or_else(|p| p.into_inner()) = Some((gen, i, manual, at));
            tokio::time::sleep(wait).await;
            if retry_left().is_none() || WAIT_GEN.load(Ordering::SeqCst) != gen {
                return;
            }
            // odmowa innego zapytania mogła w tym czasie przerwę przedłużyć
            match crate::player::pause_left() {
                Some(more) => wait = more + Duration::from_secs(1),
                None => return spawn_once(start_index(i, 0.0, None)),
            }
        }
    });
}

/// Bez sieci utwór zostaje na swoim miejscu i co 5 s pyta YouTube; po powrocie sieci gra od tej samej sekundy.
pub(super) fn resume_when_online(i: usize, at: Option<f64>) {
    let gen = WAIT_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    let manual = MANUAL.load(Ordering::SeqCst);
    crate::diag::warn(format!(
        "[zaudio] headless: no network, waiting at queue index {i}"
    ));
    h(|h| h.plan["index"] = Value::from(i as u64));
    set_starting(None);
    // nierozpoczęty utwór nie może zapisać pozycji ani zagrać z play końcówki poprzedniego
    if at.is_none() {
        run_cmd(Cmd::ClearSrc);
    }
    save_state();
    announce(false);
    crate::rt::spawn(async move {
        // po 10 minutach bez sieci utwór zostaje wstrzymany i dalej wznawia go dopiero play
        for _ in 0..120 {
            tokio::time::sleep(Duration::from_secs(5)).await;
            let waiting = || {
                WAIT_GEN.load(Ordering::SeqCst) == gen && still_on(i, manual) && snapshot().paused
            };
            if !waiting() {
                return;
            }
            if reachable().await && waiting() {
                spawn_once(async move {
                    match at {
                        Some(t) => recover(i, t, true).await,
                        None => start_index(i, 0.0, None).await,
                    }
                });
                return;
            }
        }
    });
}
