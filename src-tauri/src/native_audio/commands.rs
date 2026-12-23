use super::*;

/// Okno po zapisie ustawień utworu: silnik czyta je z prefs i od razu stosuje do grających decków.
pub fn song_tweaks_reload() {
    zaudio_song_tweaks(tweaks_from_prefs());
}

/// Ustawienia wszystkich utworów naraz; okno wysyła je przy starcie i po każdej zmianie.
pub fn zaudio_song_tweaks(songs: HashMap<String, SongTweak>) {
    let songs = songs.into_iter().map(|(id, t)| (id, t.checked()));
    *TWEAKS.lock().unwrap_or_else(|p| p.into_inner()) = Some(songs.collect());
    let Some(e) = engine() else { return };
    let mut st = e.st.lock().unwrap_or_else(|p| p.into_inner());
    let rate = st.rate;
    for i in 0..st.decks.len() {
        let d = &mut st.decks[i];
        let new = tweak_for(&d.src);
        if d.src.is_empty() || new == d.tweak {
            continue;
        }
        let moved = (new.from, new.to) != (d.tweak.from, d.tweak.to);
        d.tweak = new;
        if moved {
            d.out.set_stop(new.to);
            // dekoder jest 3 s przed dźwiękiem, więc mógł już minąć nowy koniec albo stanąć na starym
            let at = pos_of(d);
            do_seek(d, at, rate);
        }
        apply_volume(&st, i);
    }
    let snap = snap_of(&st);
    drop(st);
    emit("durationchange", snap);
}

pub fn zaudio_set_peq(bands: Vec<PeqBand>, preamp: f64) {
    output::set_peq(&bands, if preamp.is_finite() { preamp } else { 0.0 });
}

// poza wątkiem okna: start czeka, aż mikrofon się otworzy
pub fn zaudio_duck(on: bool, level: f64, sensitivity: f64) -> Result<(), String> {
    if !on {
        duck::stop();
        return Ok(());
    }
    if !available() {
        return Err("no engine".into());
    }
    duck::configure(level, sensitivity);
    duck::start()
}

pub fn zaudio_duck_meter() -> Result<(f64, bool), String> {
    duck::meter().ok_or_else(|| "no microphone".into())
}

pub fn zaudio_cmd(cmd: Cmd) -> Snapshot {
    run_cmd(cmd)
}

/// Fala do paska przewijania; grający plik bierzemy ze spoolu decku, więc nic nie pobiera się drugi raz.
pub async fn zaudio_waveform(url: String, d: f64) -> Option<Vec<u8>> {
    if url.is_empty() || !d.is_finite() || !(5.0..=4.0 * 3600.0).contains(&d) {
        return None;
    }
    if let Some((_, w)) = WAVES.lock().ok()?.iter().find(|(u, _)| *u == url) {
        return Some(w.clone());
    }
    let shared = shared_buf(&url);
    let key = url.clone();
    let w = crate::rt::spawn_blocking(move || {
        let own = shared.is_none();
        let buf = shared.unwrap_or_else(|| source::open(&url));
        let r = decode::waveform(buf.clone(), d, 240);
        if own {
            buf.cancel();
        }
        r.ok()
    })
    .await
    .ok()
    .flatten()?;
    if let Ok(mut g) = WAVES.lock() {
        g.push((key, w.clone()));
        let n = g.len();
        g.drain(..n.saturating_sub(16));
    }
    Some(w)
}

// async, bo na Linuksie wyliczanie otwiera każde PCM i zamroziłoby wątek GTK
pub fn zaudio_output_devices() -> Vec<(String, String)> {
    output::devices()
}

pub fn zaudio_set_output_device(name: Option<String>) {
    output::set_preferred(name);
}

pub fn zaudio_snapshot() -> Snapshot {
    snapshot()
}

pub fn zaudio_set_pause_on_loss(on: bool) {
    output::PAUSE_ON_LOSS.store(on, Ordering::SeqCst);
}

pub fn zaudio_set_exclusive(on: bool) {
    exclusive::set_on(on);
    output::wake();
}
