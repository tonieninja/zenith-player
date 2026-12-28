use super::*;

// ucho słyszy dwa razy ciszej co 10 dB, więc połowa suwaka to -10 dB, a 20% to -23 dB
const VOLUME_CURVE: f64 = 5.0 / 3.0;

pub(super) fn volume_gain(v: f64) -> f64 {
    v.clamp(0.0, 1.0).powf(VOLUME_CURVE)
}

/// Położenie suwaka, które gra tak głośno, jak `v` na krzywej o wykładniku `was`.
pub fn volume_from(v: f64, was: f64) -> f64 {
    v.clamp(0.0, 1.0).powf(was / VOLUME_CURVE)
}

pub(super) fn apply_volume(st: &State, i: usize) {
    let d = &st.decks[i];
    let v = if st.muted {
        0.0
    } else {
        // ponad 1 wychodzi tylko podbicie normalizacji albo utworu, a szczyty łapie limiter miksera
        (volume_gain(st.master) * st.duck * st.sleepy * d.gain * d.norm * d.tweak.gain())
            .clamp(0.0, 8.0)
    };
    d.out.set_gain(v);
    d.out.set_fade(d.gain * st.sleepy);
    crate::discord_voice::level(volume_gain(st.master));
}

pub(super) fn glide_volume(st: &State) {
    if st.volume_ms > 0 {
        for d in &st.decks {
            d.out.glide.store(st.volume_ms, Ordering::SeqCst);
        }
    }
}

// warunek sprawdzany pod blokadą silnika: wyłączenie wtyczki w trakcie callbacku nie zostawi wyciszenia
pub(super) fn set_duck(f: f64, still: impl FnOnce() -> bool) {
    let Some(e) = engine() else { return };
    let mut st = e.st.lock().unwrap_or_else(|p| p.into_inner());
    if !still() || (st.duck - f).abs() < 1e-9 {
        return;
    }
    st.duck = f;
    apply_volume(&st, 0);
    apply_volume(&st, 1);
}

/// Wygaszanie przed końcem wyłącznika czasowego, niezależne od ściszania pod głos.
pub(super) fn set_sleepy(left: f64) {
    let f = volume_gain(left);
    with(|st| {
        if st.sleepy != f {
            st.sleepy = f;
            apply_volume(st, 0);
            apply_volume(st, 1);
        }
    });
}

pub(super) fn set_playing(d: &Deck, on: bool) {
    d.out.armed.store(false, Ordering::SeqCst);
    d.out.playing.store(on, Ordering::SeqCst);
    if on {
        output::wake();
        let _ = d.tx.send(DecCmd::Wake);
        kick();
    }
}

pub(super) fn clear_deck(d: &mut Deck) {
    stop_deck(d);
    d.out.queue().flush();
}

// kolejka zostaje do następnego load_deck: mikser wygasza z niej ułamek sekundy zamiast uciąć falę w pół
pub(super) fn stop_deck(d: &mut Deck) {
    d.out.glide.store(0, Ordering::SeqCst);
    set_playing(d, false);
    if let Some(b) = d.buf.take() {
        b.cancel();
    }
    d.out.set_pos(0.0);
    d.out.starved.store(false, Ordering::SeqCst);
    d.out.drained.store(false, Ordering::SeqCst);
    let _ = d.tx.send(DecCmd::Stop);
    if !d.src.is_empty() {
        d.last = std::mem::take(&mut d.src);
    }
    d.alt = false;
    d.ready = 0;
    d.dur = None;
    d.ended = false;
    d.want_play = false;
    d.buffering = false;
    d.pending_seek = None;
    d.retune = false;
    d.errored = false;
    d.last_t = 0.0;
    d.underruns = 0;
    d.seek_at = None;
    d.tweak = SongTweak::default();
    d.gen = GEN.fetch_add(1, Ordering::SeqCst);
}

// powtórka grającego utworu czyta pobrany już plik zamiast ściągać go drugi raz
pub(super) fn open_src(st: &State, url: &str) -> Src {
    // gotowa wersja bez wokalu zastępuje strumień, a deck dalej nosi adres oryginału
    if let Some((main, sides)) = crate::karaoke::swap(url) {
        return Src {
            buf: source::open(&main),
            voice: sides.iter().map(|v| source::open(v)).collect(),
            alt: true,
        };
    }
    let buf = st
        .decks
        .iter()
        .filter(|d| d.holds(url))
        .find_map(|d| d.buf.as_ref()?.fork())
        .unwrap_or_else(|| source::open(url));
    Src {
        buf,
        voice: Vec::new(),
        alt: false,
    }
}

pub(super) struct Src {
    pub(super) buf: Arc<Buf>,
    pub(super) voice: Vec<Arc<Buf>>,
    pub(super) alt: bool,
}

pub(super) fn known_loudness(url: &str) -> Option<f64> {
    crate::player::loudness_db(url.rsplit('/').next()?)
}

pub(super) static NORM_LEVEL: Mutex<dsp::NormLevel> = Mutex::new(dsp::NormLevel::Normal);

pub(super) fn norm_level() -> dsp::NormLevel {
    *NORM_LEVEL.lock().unwrap_or_else(|p| p.into_inner())
}

/// Początek, koniec i głośność, które użytkownik ustawił jednemu utworowi.
#[derive(Deserialize, Clone, Copy, Debug, Default, PartialEq)]
#[serde(default)]
pub struct SongTweak {
    pub(super) from: f64,
    pub(super) to: Option<f64>,
    pub(super) db: f64,
}

impl SongTweak {
    pub(super) fn gain(&self) -> f64 {
        10f64.powf(self.db / 20.0)
    }

    // wartości przychodzą z ustawień, także z cudzej kopii zapasowej
    pub(super) fn checked(self) -> Self {
        let real = |v: f64| if v.is_finite() { v } else { 0.0 };
        let from = real(self.from).max(0.0);
        SongTweak {
            from,
            to: self.to.filter(|t| t.is_finite() && *t > from + 1.0),
            db: real(self.db).clamp(-12.0, 12.0),
        }
    }
}

pub(super) static TWEAKS: Mutex<Option<HashMap<String, SongTweak>>> = Mutex::new(None);

/// Zapis z ustawień (zenith_song_tweaks).
pub(super) fn tweaks_from_prefs() -> HashMap<String, SongTweak> {
    crate::prefs::value("zenith_song_tweaks")
        .and_then(|v| serde_json::from_str::<HashMap<String, SongTweak>>(&v).ok())
        .unwrap_or_default()
        .into_iter()
        .map(|(id, t)| (id, t.checked()))
        .collect()
}

pub(super) fn tweak_for(url: &str) -> SongTweak {
    let id = url.rsplit('/').next().unwrap_or_default();
    let mut all = TWEAKS.lock().unwrap_or_else(|p| p.into_inner());
    all.get_or_insert_with(tweaks_from_prefs)
        .get(id)
        .copied()
        .unwrap_or_default()
}

pub(super) type Loudness = (f64, f64, u32);

/// Głośność grającego utworu, gdy `url` jest z tego samego albumu: płyta ma swoje proporcje między utworami.
pub(super) fn album_level(url: &str) -> Option<Loudness> {
    let (src, level) = with(|st| {
        let d = &st.decks[st.active];
        let src = if d.src.is_empty() { &d.last } else { &d.src };
        (src.clone(), (d.norm, d.loud_sum, d.loud_n))
    })?;
    let id = |u: &str| u.rsplit('/').next().unwrap_or_default().to_string();
    headless::same_album(&id(&src), &id(url)).then_some(level)
}

pub(super) fn keep_level(d: &mut Deck, level: Option<Loudness>) {
    if let Some(l) = level {
        (d.norm, d.loud_sum, d.loud_n) = l;
    }
}

pub(super) fn load_deck(d: &mut Deck, url: &str, src: Src, rate: f64, lead: bool) {
    clear_deck(d);
    d.alt = src.alt;
    d.tweak = tweak_for(url);
    d.out.set_stop(d.tweak.to);
    d.pending_seek = Some(d.tweak.from).filter(|t| *t > 0.0);
    let known = known_loudness(url).filter(|_| decode::NORM_ON.load(Ordering::SeqCst));
    d.norm = known.map_or(1.0, |db| norm_level().youtube_pregain(db));
    d.loud_sum = 0.0;
    // wartość głośności od YouTube jest dokładniejsza niż 12 s pomiaru od cichego intro
    d.loud_n = if known.is_some() { dsp::NORM_BLOCKS } else { 0 };
    d.src = url.to_string();
    d.buf = Some(src.buf.clone());
    let epoch = d.out.queue().epoch;
    let _ = d.tx.send(DecCmd::Load {
        buf: src.buf,
        voice: src.voice,
        gen: d.gen,
        epoch,
        rate,
        lead,
    });
}

// seek w miejscu wprowadza nowe tempo i tonację; skończony utwór zostaje skończony, play zacznie go od zera
pub(super) fn retune(decks: &mut [Deck], rate: f64) {
    for d in decks.iter_mut().filter(|d| !d.ended && !d.src.is_empty()) {
        if d.ready >= 4 {
            let t = pos_of(d);
            do_seek(d, t, rate);
        } else {
            d.retune = true;
        }
    }
}

/// Głośność wokalu w karaoke, 0–1.
pub fn set_vocals(v: f32) {
    remix(|| output::set_vocals(v));
}

/// Tryb ćwiczeń: reszta, wokal, perkusja i bas, 0–1.
pub fn set_parts(m: output::Mix) {
    remix(|| output::set_parts(m));
}

/// Przy zmienionym tempie osobne ślady są już w próbkach, więc trzeba je zrobić od nowa.
fn remix(set: impl FnOnce()) {
    let now = || (output::levels(1), output::levels(output::SIDES));
    let was = now();
    set();
    let Some(e) = engine() else { return };
    let mut st = e.st.lock().unwrap_or_else(|p| p.into_inner());
    let rate = st.rate;
    let plain = (rate - 1.0).abs() < 1e-3 && decode::PITCH_CENTS.load(Ordering::SeqCst) == 0;
    if plain || was == now() {
        return;
    }
    for d in st.decks.iter_mut().filter(|d| d.alt) {
        retune(std::slice::from_mut(d), rate);
    }
}

pub(super) fn do_seek(d: &mut Deck, t: f64, rate: f64) {
    // powrót na początek to powrót tam, gdzie utwór zaczyna się dla użytkownika
    let t = if t < 0.5 { d.tweak.from } else { t };
    d.last_t = t;
    d.ended = false;
    if d.ready < 1 {
        d.pending_seek = Some(t);
        return;
    }
    d.pending_seek = None;
    d.seek_at = Some(Instant::now());
    let epoch = d.out.queue().flush();
    d.out.set_pos(t);
    d.out.drained.store(false, Ordering::SeqCst);
    let _ = d.tx.send(DecCmd::Seek { t, epoch, rate });
    // dopiero po send: wybudzony dekoder musi zastać seek w kanale, inaczej znów zaśnie na sieci
    if let Some(b) = &d.buf {
        b.interrupt();
    }
}

pub(super) fn on_deck_event(i: usize, gen: u64, ev: DeckEv) {
    let Some(e) = engine() else { return };
    let mut st = e.st.lock().unwrap_or_else(|p| p.into_inner());
    if st.decks[i].gen != gen {
        return;
    }
    let is_active = st.active == i;
    let rate = st.rate;
    let norm_on = st.norm_on;
    let mut out: Vec<&'static str> = Vec::new();
    let mut norm_changed = false;
    let mut broke_playing = false;
    {
        let d = &mut st.decks[i];
        match ev {
            DeckEv::Ready(dur) => {
                if d.ready < 4 && !d.src.is_empty() {
                    d.dur = dur;
                    d.ready = 4;
                    let t = d.pending_seek.take().unwrap_or(0.0);
                    if std::mem::take(&mut d.retune) || t > 0.05 {
                        do_seek(d, t, rate);
                    }
                    out.extend(["loadedmetadata", "durationchange", "canplay"]);
                    if d.want_play && !d.buffering {
                        set_playing(d, true);
                    }
                }
            }
            DeckEv::Duration(v) => {
                d.dur = Some(v);
                out.push("durationchange");
            }
            DeckEv::Level(db) => {
                // deck wczytany zawczasu mierzy się przed startem, żeby crossfade nie zaczynał od złej głośności
                if norm_on && d.loud_n < dsp::NORM_BLOCKS {
                    if let Some(g) =
                        dsp::norm_update(&mut d.loud_sum, &mut d.loud_n, db, norm_level())
                    {
                        let cur = 20.0 * d.norm.max(1e-4).log10();
                        // niegrający deck jest wyciszony, więc skok do pomiaru nie będzie słyszalny
                        let next = if d.want_play {
                            cur + (g - cur).clamp(-1.0, 1.0)
                        } else {
                            g
                        };
                        d.norm = 10f64.powf(next / 20.0);
                        norm_changed = true;
                    }
                }
            }
            DeckEv::Error(msg) => {
                if !d.src.is_empty() && !d.errored {
                    crate::diag::error(format!("[zaudio] deck{i} error: {msg}"));
                    broke_playing = fail(d);
                    out.push("error");
                }
            }
        }
    }
    if norm_changed && st.norm_on && !st.fading {
        apply_volume(&st, i);
    }
    if out.is_empty() || !is_active {
        return;
    }
    let snap = snap_of(&st);
    drop(st);
    for k in out {
        emit(k, snap.clone());
    }
    // zapauzowany utwór naprawi dopiero „Odtwórz”; ratowanie go teraz włączyłoby muzykę samo
    if broke_playing && HEADLESS.load(Ordering::SeqCst) {
        std::thread::spawn(headless::on_error);
    }
}

/// Zatrzymuje zepsuty deck; true, gdy miał grać.
pub(super) fn fail(d: &mut Deck) -> bool {
    d.errored = true;
    set_playing(d, false);
    std::mem::take(&mut d.want_play)
}

static TWICE: AtomicBool = AtomicBool::new(false);
// (od kiedy deck gra bez urządzenia, czy użytkownik już o tym wie)
static ALONE: Mutex<Option<(Instant, bool)>> = Mutex::new(None);

/// Prawda raz na brak urządzenia; 2 s, bo zwykła zmiana wyjścia też na chwilę zostawia silnik bez niego.
pub(super) fn alone_too_long(
    since: &mut Option<(Instant, bool)>,
    alone: bool,
    now: Instant,
) -> bool {
    if !alone {
        *since = None;
        return false;
    }
    let (at, told) = since.get_or_insert((now, false));
    let due = !*told && now.saturating_duration_since(*at) >= Duration::from_secs(2);
    *told |= due;
    due
}

pub(super) fn watch_decks(e: &Engine) {
    let mut st = e.st.lock().unwrap_or_else(|p| p.into_inner());
    let active = st.active;
    let mut out: Vec<&'static str> = Vec::new();
    let mut ended = false;
    // album bez przerw: następny już gra, więc koniec poprzedniego to nie pauza ani koniec kolejki
    let next = &st.decks[1 - active];
    let taken_over = next.want_play && next.out.playing.load(Ordering::SeqCst);
    for (i, d) in st.decks.iter_mut().enumerate() {
        if d.out.drained.swap(false, Ordering::SeqCst) && !d.src.is_empty() && !d.ended {
            d.last_t = pos_of(d);
            d.ended = true;
            d.want_play = false;
            set_playing(d, false);
            if i == active && !taken_over {
                out.extend(["timeupdate", "pause", "ended"]);
                ended = true;
            }
            continue;
        }
        if i != active || d.ready < 4 || !d.want_play {
            continue;
        }
        // bez urządzenia kolejka i tak jest pełna; samo „enough” przełączałoby waiting i canplay co tyknięcie
        let no_dev = output::NO_DEVICE.load(Ordering::SeqCst);
        let starved = d.out.starved.load(Ordering::SeqCst) || no_dev;
        if starved && !d.buffering {
            d.buffering = true;
            let seeked = d
                .seek_at
                .is_some_and(|t| t.elapsed() < Duration::from_secs(2));
            d.underruns += u32::from(!no_dev && !seeked);
            // zgłoszenie „dźwięk jak mikrofala” (18.12): bez tego wpisu nie widać, czy deck się zacina
            if !no_dev && !seeked && (d.underruns <= 2 || d.underruns % 10 == 0) {
                crate::diag::warn(format!(
                    "[zaudio] deck{i} ran dry at {:.1} s ({} this song)",
                    pos_of(d),
                    d.underruns
                ));
            }
            // jedno zacięcie bywa winą procesora, a plik z dysku albo cały w pamięci nie mówi nic o sieci
            let loading = d.buf.as_ref().is_some_and(|b| match b.progress() {
                (have, Some(total)) => have < total,
                _ => true,
            });
            if d.underruns == 2
                && !no_dev
                && !seeked
                && loading
                && ["/zenith/", "/server/"].iter().any(|k| d.src.contains(k))
            {
                crate::quality::note_stall(&d.src);
            }
            out.push("waiting");
        } else if d.buffering {
            let q = d.out.queue();
            let enough =
                q.eof || q.frames as f64 >= output::RESTART_SECS * output::sample_rate() as f64;
            drop(q);
            if enough && !no_dev {
                d.buffering = false;
                d.out.starved.store(false, Ordering::SeqCst);
                out.push("canplay");
            }
        }
    }
    // dwa decki z tym samym nagraniem przesuniętym o kilka ms dają filtr grzebieniowy, czyli dźwięk „z mikrofali”
    let (a, b) = (&st.decks[0], &st.decks[1]);
    let twice = !a.src.is_empty()
        && a.src == b.src
        && a.out.playing.load(Ordering::SeqCst)
        && b.out.playing.load(Ordering::SeqCst);
    if twice && !TWICE.swap(true, Ordering::Relaxed) {
        crate::diag::warn(format!(
            "[zaudio] both decks play the same song: deck0 at {:.1} s, deck1 at {:.1} s",
            pos_of(a),
            pos_of(b)
        ));
    } else if !twice {
        TWICE.store(false, Ordering::Relaxed);
    }
    let waits = st.decks[active].want_play && output::NO_DEVICE.load(Ordering::SeqCst);
    let tell = alone_too_long(
        &mut ALONE.lock().unwrap_or_else(|p| p.into_inner()),
        waits,
        Instant::now(),
    );
    if out.is_empty() && !tell {
        return;
    }
    let snap = snap_of(&st);
    drop(st);
    if tell {
        crate::host::emit("zaudio-no-device", ());
    }
    for k in out {
        emit(k, snap.clone());
    }
    if ended && headless::driving() {
        std::thread::spawn(headless::on_ended);
    }
}
