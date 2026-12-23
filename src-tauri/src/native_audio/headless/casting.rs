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
    if !engine().is_some_and(|e| e.live) {
        return;
    }
    let listened = crate::cast::live().map_or(0.0, |c| c.time);
    crate::rt::spawn(async move {
        spotify::settle(i).await;
        let track = h(|h| h.plan["queue"][i].clone());
        let Err(e) = crate::cast::load_track(&track).await else {
            ERR_STREAK.store(0, Ordering::SeqCst);
            return mark_started(track["id"].as_str().unwrap_or(""), i, listened);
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

/// Okno zaczęło castować: lokalny silnik staje, a telewizor gra ten sam utwór od `t`.
/// Pozycję podaje okno, bo przy zmianie urządzenia gra poprzedni telewizor, a lokalny silnik stoi od dawna.
pub fn cast_here(t: f64, autoplay: bool) {
    let track = h(|h| h.plan["queue"][index(&h.plan)].clone());
    run_cmd(Cmd::Pause);
    if !track.is_object() {
        return;
    }
    crate::rt::spawn(async move {
        if let Err(e) = crate::cast::load_track_at(&track, t, autoplay).await {
            crate::diag::warn(format!("[zaudio] cast load failed: {e}"));
            crate::host::emit_to("main", "zenith-cast-failed", e);
        }
    });
}

/// Jak w YouTube Music: po rozłączeniu utwór czeka na komputerze w tym samym miejscu, spauzowany.
pub fn cast_ended(t: f64) {
    let s = snapshot();
    if s.src.is_empty() {
        return;
    }
    run_cmd(Cmd::SetSrc { url: s.src });
    run_cmd(Cmd::Seek { t });
}

/// Stan do pokazania: przy castowaniu pozycja, długość i odtwarzanie z telewizora, lokalny silnik stoi.
pub fn shown_snapshot() -> Snapshot {
    let mut s = snapshot();
    if let Some(c) = crate::cast::live() {
        s.t = c.time;
        if c.duration > 0.0 {
            s.d = Some(c.duration);
        }
        s.paused = !matches!(c.player.as_str(), "PLAYING" | "BUFFERING");
        s.buffering = c.player == "BUFFERING" || c.conn != "connected";
        s.has_source = true;
    }
    s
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
