use super::*;

pub(super) static ERR_STREAK: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub(super) static RELOADED: Mutex<Option<(String, i64)>> = Mutex::new(None);
pub(super) static WAIT_GEN: AtomicU64 = AtomicU64::new(0);

pub fn on_error() {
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

pub(super) async fn recover(i: usize, t: f64, fresh: bool) {
    let manual = MANUAL.load(Ordering::SeqCst);
    let online = reachable().await;
    if !still_on(i, manual) {
        return;
    }
    if !online {
        return resume_when_online(i, Some(t));
    }
    if fresh && resume_at(i, t, manual).await {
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

pub(super) async fn resume_at(i: usize, t: f64, manual: u64) -> bool {
    let Some(id) = h(|h| track_id(&h.plan, i)).filter(|_| engine().is_some_and(|e| e.live)) else {
        return false;
    };
    crate::heard::forget(&id);
    let url = crate::stream::get_stream_url(id, Some(true))
        .await
        .ok()
        .flatten();
    let Some(url) = url.filter(|_| still_on(i, manual)) else {
        return false;
    };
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
    if title.is_empty() || crate::local_files::is_local_id(&id) || track["upload"].is_string() {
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
    crate::host::emit(
        "zenith-stream-failed",
        serde_json::json!({ "id": id, "kind": kind, "stuck": stuck }),
    );
}

pub(super) fn resume_when_online(i: usize, at: Option<f64>) {
    let gen = WAIT_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    let manual = MANUAL.load(Ordering::SeqCst);
    crate::diag::warn(format!(
        "[zaudio] headless: no network, waiting at queue index {i}"
    ));
    h(|h| h.plan["index"] = Value::from(i as u64));
    set_starting(None);
    if at.is_none() {
        run_cmd(Cmd::ClearSrc);
    }
    save_state();
    announce(false);
    crate::rt::spawn(async move {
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
