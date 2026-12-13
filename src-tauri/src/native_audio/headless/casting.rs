use super::*;

pub(super) static CAST_DONE: AtomicBool = AtomicBool::new(false);

/// Bez okna kolejkę na telewizorze prowadzi silnik; telewizor powtarza stan co kilka sekund, więc koniec liczy się raz.
pub fn on_cast(s: &crate::cast::Status) {
    let finished = s.player == "IDLE" && s.idle == "FINISHED";
    if !finished {
        CAST_DONE.store(false, Ordering::SeqCst);
        return;
    }
    // koniec obsłużony już przez okno nie może przeskoczyć drugi raz, gdy okno zaraz potem zniknie
    if CAST_DONE.swap(true, Ordering::SeqCst)
        || !is_headless()
        || plugins::stop_here(at_queue_end())
    {
        return;
    }
    let n = h(|h| match loop_mode(&h.plan).as_str() {
        "one" => Some(index(&h.plan)),
        _ => next_index(&h.plan),
    });
    if let Some(n) = n {
        cast_at(n);
    }
}

pub(super) fn cast_at(i: usize) {
    let Some(app) = engine().and_then(|e| e.app.clone()) else {
        return;
    };
    let track = h(|h| h.plan["queue"][i].clone());
    let listened = crate::cast::live().map_or(0.0, |c| c.time);
    tauri::async_runtime::spawn(async move {
        let Err(e) = crate::cast::load_track(app, &track).await else {
            ERR_STREAK.store(0, Ordering::SeqCst);
            return mark_started(i, listened);
        };
        crate::diag::warn(format!("[zaudio] headless: cast load failed: {e}"));
        if !is_headless() || crate::cast::live().is_none() {
            return;
        }
        // bez okna nikt inny nie ruszy kolejki; bez sieci i po trzech porażkach z rzędu stajemy na tym utworze
        h(|h| h.plan["index"] = Value::from(i as u64));
        if !reachable().await || ERR_STREAK.fetch_add(1, Ordering::SeqCst) >= 3 {
            save_state();
            announce(false);
            return;
        }
        if let Some(n) = h(|h| next_index(&h.plan)).filter(|n| *n != i) {
            cast_at(n);
        }
    });
}

/// Co zrobić z „graj/pauza”, gdy gra telewizor: po końcu utworu albo błędzie nie ma już sesji do wznowienia.
pub fn cast_toggle(player: &str) -> &'static str {
    match player {
        "PLAYING" | "BUFFERING" => "pause",
        "PAUSED" => "play",
        _ => "load",
    }
}

// telewizor gra zamiast komputera, więc pauza, przewijanie i głośność idą do niego; lokalny silnik stoi
pub(super) fn cast_action(action: &str) -> bool {
    let Some(c) = crate::cast::live() else {
        return false;
    };
    let cmd = |op: &str, v: f64| {
        let _ = crate::cast::cast_cmd(op.into(), Some(v));
    };
    let seek = |t: f64| {
        cmd(
            "seek",
            if c.duration > 0.0 {
                t.min(c.duration)
            } else {
                t
            },
        )
    };
    let again = || cast_at(h(|h| index(&h.plan)));
    match action {
        "toggle-play" => match cast_toggle(&c.player) {
            "load" => again(),
            op => cmd(op, 0.0),
        },
        "prev" if c.time > 3.0 && cast_toggle(&c.player) == "load" => again(),
        "prev" if c.time > 3.0 => seek(0.0),
        "seek-forward" => seek(c.time + 10.0),
        "seek-back" => seek((c.time - 10.0).max(0.0)),
        "volume-up" => cmd("volume", (c.volume + 0.05).min(1.0)),
        "volume-down" => cmd("volume", (c.volume - 0.05).max(0.0)),
        "mute" => cmd("mute", if c.muted { 0.0 } else { 1.0 }),
        _ => {
            let num = |p: &str| action.strip_prefix(p).and_then(|v| v.parse::<f64>().ok());
            if let Some(t) = num("seek:").filter(|t| t.is_finite() && *t >= 0.0) {
                seek(t);
            } else if let Some(v) = num("volume:") {
                cmd("volume", v.clamp(0.0, 1.0));
            } else {
                return false;
            }
        }
    }
    true
}
