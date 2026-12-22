use super::*;

pub(super) static LAST_NOW_MS: AtomicU64 = AtomicU64::new(0);

pub(super) fn unix_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Tytuł i wykonawca tego, co właśnie gra; okno wysyła tu kolejkę przy każdej zmianie.
pub fn playing_now() -> Option<(String, String)> {
    let s = snapshot();
    if !s.has_source || s.paused {
        return None;
    }
    let t = h(|h| h.plan["queue"][index(&h.plan)].clone());
    Some((
        t["title"].as_str()?.to_string(),
        t["artist"].as_str()?.to_string(),
    ))
}

/// Bez okna głównego mini odtwarzacz i nakładki biorą utwór i zegar stąd; między zmianami wystarczy co 5 s.
pub fn now_playing(force: bool) {
    // spóźniony wpis z Rusta przełączyłby mini w tryb bez okna, choć okno już wróciło
    if !is_headless() {
        return;
    }
    let now = unix_ms();
    if !force && now.saturating_sub(LAST_NOW_MS.load(Ordering::SeqCst)) < 5000 {
        return;
    }
    if engine().is_none() {
        return;
    }
    let track = h(|h| h.plan["queue"][index(&h.plan)].clone());
    if !track.is_object() {
        return;
    }
    LAST_NOW_MS.store(now, Ordering::SeqCst);
    let s = snapshot();
    #[cfg(windows)]
    {
        crate::thumbbar::headless_playing(!s.paused);
        let art = match track["id"].as_str() {
            Some(id) if crate::local_files::is_local_id(id) => {
                format!("{}{id}", crate::cover_cache::LOCAL)
            }
            _ => track["coverLarge"]
                .as_str()
                .or_else(|| track["cover"].as_str())
                .unwrap_or("")
                .to_string(),
        };
        crate::thumbbar::headless_cover(&art);
    }
    let rate = with(|st| st.rate).unwrap_or(1.0);
    crate::host::emit(
        "zenith-headless-now",
        serde_json::json!({
            "track": track, "t": s.t, "d": s.d, "playing": !s.paused, "rate": rate,
            "volume": shown_volume(),
        }),
    );
}

/// Przyciski mini odtwarzacza; polubienie mini okno zapisuje samo.
pub fn mini_action(name: &str) {
    match name
        .strip_prefix("seek:")
        .and_then(|v| v.parse::<f64>().ok())
    {
        Some(t) if t.is_finite() => seek_to(t.max(0.0)),
        Some(_) => {}
        None => action(name),
    }
}

/// Bieżący utwór dla menu zasobnika; plan zna kolejkę także przy otwartym oknie.
pub fn now_line() -> String {
    h(|h| {
        let t = &h.plan["queue"][index(&h.plan)];
        let title = t["title"].as_str().unwrap_or("").trim();
        let artist = t["artist"].as_str().unwrap_or("").trim();
        match (title.is_empty(), artist.is_empty()) {
            (true, _) => String::new(),
            (false, true) => title.to_string(),
            _ => format!("{title} — {artist}"),
        }
    })
}

// pauza bez polecenia użytkownika (uśpienie, zniknięte wyjście) dotyczy grania na komputerze, nie telewizora
pub fn pause_local() {
    if !available() || cancel_start() || snapshot().paused {
        return;
    }
    run_cmd(Cmd::Pause);
    if is_headless() {
        save_state();
        announce(false);
    }
}

pub(super) fn announce(playing: bool) {
    if !is_headless() {
        return;
    }
    crate::remote::publish_headless();
    crate::room::broadcast_headless(&api_state());
    crate::together::changed();
    plugins::play_state(playing);
    discord_presence(playing);
    media_meta(playing);
    now_playing(true);
}

// bez okna nikt inny nie powie panelowi multimediów systemu, że gra już następny utwór
pub(super) fn media_meta(playing: bool) {
    let (on, track, mode, shuffle) = h(|h| {
        (
            h.plan["mediaSession"].as_bool().unwrap_or(false),
            h.plan["queue"][index(&h.plan)].clone(),
            loop_mode(&h.plan),
            h.plan["shuffle"].as_bool(),
        )
    });
    if !engine().is_some_and(|e| e.live) {
        return;
    }
    if !on {
        return;
    }
    let s = snapshot();
    let art = track["coverLarge"]
        .as_str()
        .or_else(|| track["cover"].as_str())
        .filter(|u| u.starts_with("http"))
        .map(String::from)
        .or_else(|| crate::cover_cache::local_art(track["id"].as_str()?.to_string()));
    crate::mpris_update(
        track["title"].as_str().map(String::from),
        track["artist"]
            .as_str()
            .map(|a| crate::scrobble_clean::credited_artist(a).to_string()),
        art,
        playing && !s.paused,
        s.t,
        s.d.unwrap_or(0.0),
        with(|st| st.master),
        None,
        Some(mode),
        shuffle,
        track["id"].as_str().map(String::from),
        track["album"]
            .as_str()
            .filter(|a| !a.is_empty())
            .map(String::from),
        track["id"]
            .as_str()
            .filter(|id| crate::downloads::valid_id(id) && !crate::local_files::is_local_id(id))
            .map(|id| format!("https://music.youtube.com/watch?v={id}")),
    );
}

/// Okno natywne zmieniło ustawienia Discorda: status od razu, a po wyłączeniu wtyczki znika z profilu.
pub fn discord_refresh() {
    if h(|h| h.plan["discordClientId"].is_string()) {
        discord_presence(!snapshot().paused);
    } else {
        crate::rt::spawn(async {
            let _ = crate::discord::discord_clear_presence().await;
        });
    }
}

pub(super) fn discord_presence(playing: bool) {
    let (cid, track, context) = h(|h| {
        (
            h.plan["discordClientId"].as_str().map(String::from),
            h.plan["queue"][index(&h.plan)].clone(),
            h.plan["playingFrom"].as_str().map(String::from),
        )
    });
    let Some(client_id) = cid.filter(|_| !plugins::is_private()) else {
        return;
    };
    let s = snapshot();
    let payload = crate::discord::PresencePayload {
        client_id,
        title: track["title"].as_str().unwrap_or("").to_string(),
        artist: track["artist"].as_str().unwrap_or("").to_string(),
        duration: s.d.unwrap_or(0.0),
        position: s.t,
        is_playing: playing && !s.paused,
        cover_url: track["coverLarge"]
            .as_str()
            .or_else(|| track["cover"].as_str())
            .map(String::from),
        context,
        album: track["album"].as_str().map(String::from),
        track_url: track["id"]
            .as_str()
            .filter(|id| !crate::local_files::is_local_id(id))
            .map(|id| format!("https://music.youtube.com/watch?v={id}")),
    };
    // zawieszony Discord trzyma najwyżej jeden wątek, bo kolejne zdarzenia tylko podmieniają najświeższy stan
    static LATEST: Mutex<Option<crate::discord::PresencePayload>> = Mutex::new(None);
    static BUSY: AtomicBool = AtomicBool::new(false);
    let latest = || LATEST.lock().unwrap_or_else(|p| p.into_inner());
    *latest() = Some(payload);
    if BUSY.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(move || loop {
        let next = latest().take();
        if let Some(p) = next {
            let _ = crate::discord::discord_update_presence(p);
            continue;
        }
        BUSY.store(false, Ordering::SeqCst);
        // stan wpisany między take a store nie może czekać na następne zdarzenie
        if latest().is_none() || BUSY.swap(true, Ordering::SeqCst) {
            break;
        }
    });
}
