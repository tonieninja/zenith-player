use super::*;

pub(super) static ERR_STREAK: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

// (utwór, start odtworzenia): świeży adres dostaje tylko pierwszy błąd danego odtworzenia, jak w oknie
pub(super) static RELOADED: Mutex<Option<(String, i64)>> = Mutex::new(None);
pub(super) static WAIT_GEN: AtomicU64 = AtomicU64::new(0);

pub fn on_error() {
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
    tauri::async_runtime::spawn_blocking(super::source::youtube_reachable)
        .await
        .unwrap_or(false)
}

pub(super) fn still_on(i: usize, manual: u64) -> bool {
    is_headless() && MANUAL.load(Ordering::SeqCst) == manual && h(|h| index(&h.plan)) == i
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
    let (Some(id), Some(app)) = (
        h(|h| track_id(&h.plan, i)),
        engine().and_then(|e| e.app.clone()),
    ) else {
        return false;
    };
    let url = crate::stream::get_stream_url(app, id, Some(true))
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
    save_state();
    announce(true);
    true
}

/// Bez sieci utwór zostaje na swoim miejscu i co 5 s pyta YouTube; po powrocie sieci gra od tej samej sekundy.
pub(super) fn resume_when_online(i: usize, at: Option<f64>) {
    let gen = WAIT_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    let manual = MANUAL.load(Ordering::SeqCst);
    crate::diag::warn(format!(
        "[zaudio] headless: no network, waiting at queue index {i}"
    ));
    h(|h| h.plan["index"] = Value::from(i as u64));
    // nierozpoczęty utwór nie może zapisać pozycji ani zagrać z play końcówki poprzedniego
    if at.is_none() {
        run_cmd(Cmd::ClearSrc);
    }
    save_state();
    announce(false);
    tauri::async_runtime::spawn(async move {
        // shortcut: po 10 minutach bez sieci utwór zostaje wstrzymany i dalej wznawia go dopiero play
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
