use super::*;

/// Okno natywne po zapisie ustawień utworu: silnik czyta je z prefs i od razu stosuje do grających decków.
pub fn song_tweaks_reload() {
    zaudio_song_tweaks(tweaks_from_prefs());
}

/// Ustawienia wszystkich utworów naraz; okno wysyła je przy starcie i po każdej zmianie.
#[tauri::command]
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

#[tauri::command]
pub fn zaudio_available() -> bool {
    available()
}

#[tauri::command]
pub fn zaudio_set_peq(bands: Vec<PeqBand>, preamp: f64) {
    output::set_peq(&bands, if preamp.is_finite() { preamp } else { 0.0 });
}

// poza wątkiem okna: start czeka, aż mikrofon się otworzy
#[tauri::command(async)]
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

#[tauri::command]
pub fn zaudio_duck_meter() -> Result<(f64, bool), String> {
    duck::meter().ok_or_else(|| "no microphone".into())
}

#[tauri::command]
pub fn zaudio_cmd(cmd: Cmd) -> Snapshot {
    run_cmd(cmd)
}

#[tauri::command]
pub async fn zaudio_play() -> Result<Snapshot, String> {
    play().await
}

#[tauri::command]
pub async fn zaudio_wait_ready(timeout_ms: u64) -> bool {
    wait_ready(timeout_ms).await
}

#[tauri::command]
pub fn zaudio_preroll(url: String) -> bool {
    preroll(&url, false)
}

/// Fala do paska przewijania; grający plik bierzemy ze spoolu decku, więc nic nie pobiera się drugi raz.
#[tauri::command]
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

#[tauri::command]
pub async fn zaudio_tail(url: String, d: f64) -> Option<f64> {
    tail_end(url, d, true, false).await
}

#[tauri::command]
pub async fn track_feel(
    webview: tauri::Webview,
    id: String,
    artist: String,
    title: String,
    duration: f64,
    tempo: bool,
    genre: bool,
) -> Result<Feel, String> {
    crate::auth_store::main_window_only(&webview)?;
    if id.is_empty() || id.len() > 64 || artist.len() > 512 || title.len() > 512 {
        return Err("bad input".into());
    }
    feel(
        &id,
        duration,
        tempo,
        genre.then_some((artist.as_str(), title.as_str())),
    )
    .await
}

#[tauri::command]
pub async fn zaudio_crossfade(url: String, seconds: f64) -> Result<Snapshot, String> {
    crossfade(url, seconds).await
}

// async, bo na Linuksie wyliczanie otwiera każde PCM i zamroziłoby wątek GTK
#[tauri::command(async)]
pub fn zaudio_output_devices() -> Vec<(String, String)> {
    output::devices()
}

#[tauri::command]
pub fn zaudio_set_output_device(name: Option<String>) {
    output::set_preferred(name);
}

// kolejka bez okna sama dobiera lokalne pliki, bo JS nie przypnie ich przy starcie utworu
pub(super) fn bind_local(tracks: &[Value]) {
    let field = |t: &Value, k: &str| t[k].as_str().unwrap_or("").to_string();
    let queue: Vec<_> = tracks
        .iter()
        .take(500)
        .map(|t| {
            (
                field(t, "id"),
                field(t, "artist"),
                field(t, "title"),
                t["durationSec"].as_f64(),
            )
        })
        .collect();
    std::thread::spawn(move || {
        if !crate::local_files::has_files() {
            return;
        }
        for (id, artist, title, dur) in &queue {
            crate::local_files::bind(id, artist, title, *dur);
        }
    });
}

#[tauri::command]
pub fn zaudio_plan(plan: Value) {
    if let Some(q) = plan["queue"].as_array() {
        bind_local(q);
    }
    headless::set_plan(plan);
}

/// Zmiana kolejki od okna; Err niesie bieżącą wersję, gdy okno liczyło zmianę od innej i musi wysłać całość.
#[tauri::command]
pub fn zaudio_queue(edit: headless::QueueEdit) -> Result<u64, u64> {
    bind_local(&edit.insert);
    headless::edit_queue(edit)
}

#[tauri::command]
pub fn zaudio_manual() {
    headless::manual();
}

// poza wątkiem okna: take_restore czeka na zapis stanu i robi fsync kilku MB
#[tauri::command(async)]
pub fn zaudio_attach() -> Value {
    HEADLESS.store(false, Ordering::SeqCst);
    headless::take_restore(snapshot())
}

#[tauri::command]
pub fn zaudio_snapshot() -> Snapshot {
    snapshot()
}

#[tauri::command]
pub fn zaudio_set_pause_on_loss(on: bool) {
    output::PAUSE_ON_LOSS.store(on, Ordering::SeqCst);
}

#[tauri::command]
pub fn zaudio_set_exclusive(on: bool) {
    exclusive::set_on(on);
    output::wake();
}
