use super::*;

pub(super) static ERR_STREAK: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

static RELOADED: Mutex<Option<((String, i64), f64)>> = Mutex::new(None);
pub(super) static WAIT_GEN: AtomicU64 = AtomicU64::new(0);

pub fn on_error() {
    if starting().is_some() {
        return;
    }
    let (i, t, now) = h(|h| {
        let i = index(&h.plan);
        let key = track_id(&h.plan, i).map(|id| (id, h.started_ms));
        (i, h.cur_t, key.map(|k| (k, h.heard)))
    });
    let fresh = {
        let mut last = RELOADED.lock().unwrap_or_else(|p| p.into_inner());
        let fresh = again(last.as_ref(), now.as_ref());
        *last = now;
        fresh
    };
    spawn_once(recover(i, t, fresh));
}

fn again<K: PartialEq>(last: Option<&(K, f64)>, now: Option<&(K, f64)>) -> bool {
    now.is_some_and(|(k, heard)| last.is_none_or(|(was, at)| was != k || heard - at >= 60.0))
}

pub(super) async fn reachable() -> bool {
    crate::rt::spawn_blocking(super::source::youtube_reachable)
        .await
        .unwrap_or(false)
}

pub(super) fn still_on(i: usize, manual: u64) -> bool {
    is_headless() && MANUAL.load(Ordering::SeqCst) == manual && h(|h| index(&h.plan)) == i
}

pub(super) fn still_playing(id: &str, manual: u64) -> bool {
    let on = h(|h| track_id(&h.plan, index(&h.plan)));
    is_headless() && MANUAL.load(Ordering::SeqCst) == manual && on.as_deref() == Some(id)
}

pub(super) async fn recover(i: usize, t: f64, fresh: bool) {
    let manual = MANUAL.load(Ordering::SeqCst);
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
    if MANUAL.load(Ordering::SeqCst) != manual {
        return;
    }
    let next = h(|h| next_index(&h.plan)).filter(|_| ERR_STREAK.load(Ordering::SeqCst) < 3);
    if let Some(id) = h(|h| track_id(&h.plan, i)) {
        let kind = crate::stream::stream_last_failure(Some(id.clone()));
        tell_failed(&id, kind.as_deref(), next.is_none());
    }
    match next {
        Some(n) => Box::pin(start_index(n, 0.0, None)).await,
        None => {
            save_state();
            announce(false);
        }
    }
}

pub(super) async fn resume_at(i: usize, t: f64, manual: u64, broken: bool) -> bool {
    let Some(id) = h(|h| track_id(&h.plan, i)).filter(|_| engine().is_some_and(|e| e.live)) else {
        return false;
    };
    let id = spotify::settle(i).await.unwrap_or(id);
    let live = crate::live_radio::is_id(&id);
    let here = id.clone();
    let url = if broken {
        crate::played_cache::forget(&id);
        let fresh = crate::stream::get_stream_url(id, Some(true)).await;
        fresh.ok().flatten()
    } else {
        resolve(&id).await
    };
    let Some(url) = url.filter(|_| still_playing(&here, manual)) else {
        return false;
    };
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

pub(super) async fn other_version(track: Value) -> Option<String> {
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
    let kind = crate::stream::stream_last_failure(Some(id.clone()));
    if matches!(kind.as_deref(), Some("ratelimit" | "bot" | "network")) {
        return None;
    }
    let ids =
        crate::innertube::other_versions_native(id.clone(), title.clone(), artist.clone()).await;
    let bypass = crate::prefs::value("zenith_age_bypass").as_deref() != Some("0");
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

pub(super) fn tell_failed(id: &str, kind: Option<&str>, stuck: bool) {
    let stands = starting().is_some() || snapshot().paused;
    let refused = stands && matches!(kind, Some("ratelimit" | "bot"));
    let wait = crate::player::pause_left().filter(|_| refused);
    crate::host::emit(
        "zenith-stream-failed",
        serde_json::json!({ "id": id, "kind": kind, "stuck": stuck, "wait": wait.map(|w| w.as_secs()) }),
    );
}

static RETRY: Mutex<Option<(u64, usize, u64, std::time::Instant)>> = Mutex::new(None);

pub fn retry_left() -> Option<Duration> {
    let (gen, i, manual, at) = (*RETRY.lock().unwrap_or_else(|p| p.into_inner()))?;
    let waiting = WAIT_GEN.load(Ordering::SeqCst) == gen && still_on(i, manual);
    (waiting && snapshot().paused).then(|| at.saturating_duration_since(std::time::Instant::now()))
}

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
            match crate::player::pause_left() {
                Some(more) => wait = more + Duration::from_secs(1),
                None => return spawn_once(start_index(i, 0.0, None)),
            }
        }
    });
}

fn next_check(waited: Duration) -> Duration {
    (waited / 10).clamp(Duration::from_secs(5), Duration::from_secs(60))
}

pub(super) fn resume_when_online(i: usize, at: Option<f64>) {
    let gen = WAIT_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    let manual = MANUAL.load(Ordering::SeqCst);
    crate::diag::warn(format!(
        "[zaudio] headless: no network, waiting at queue index {i}"
    ));
    let id = h(|h| {
        h.plan["index"] = Value::from(i as u64);
        track_id(&h.plan, i)
    });
    tell_failed(id.as_deref().unwrap_or(""), Some("network"), true);
    set_starting(None);
    if at.is_none() {
        run_cmd(Cmd::ClearSrc);
    }
    save_state();
    announce(false);
    crate::rt::spawn(async move {
        let since = Instant::now();
        loop {
            tokio::time::sleep(next_check(since.elapsed())).await;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_song_gets_a_fresh_link_again_after_a_minute_of_music() {
        let at = |id: &'static str, heard: f64| (id, heard);
        assert!(again(None, Some(&at("a", 5.0))));
        assert!(!again(Some(&at("a", 5.0)), Some(&at("a", 40.0))));
        assert!(again(Some(&at("a", 5.0)), Some(&at("a", 65.0))));
        assert!(again(Some(&at("a", 5.0)), Some(&at("b", 6.0))));
        assert!(!again::<&str>(None, None));
    }

    #[test]
    fn waiting_for_the_network_asks_less_and_less_often() {
        let gap = |secs| next_check(Duration::from_secs(secs)).as_secs();
        assert_eq!([gap(0), gap(50), gap(300), gap(86_400)], [5, 5, 30, 60]);
    }
}
