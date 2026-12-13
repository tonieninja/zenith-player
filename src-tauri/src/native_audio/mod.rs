mod decode;
mod dsp;
mod duck;
mod exclusive;
mod output;
mod plugins;
mod sinks;
mod source;
pub mod tempo;
pub mod vis;

pub use decode::{pcm, FileDecoder};
pub use dsp::{parse_equalizer_apo, PeqBand};
pub(crate) use plugins::{is_private, set_private, sleep_now};

pub use source::set_spool_dir;

use decode::{DecCmd, DeckEv};
use output::DeckOut;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use source::Buf;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

#[derive(Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub t: f64,
    pub d: Option<f64>,
    pub paused: bool,
    pub ready: u8,
    pub src: String,
    pub has_source: bool,
    pub crossfading: bool,
    pub ended: bool,
    pub muted: bool,
    pub buffering: bool,
    // nadawany pod blokadą stanu: okno odrzuca zdarzenie wyemitowane już po nowszej odpowiedzi na komendę
    pub seq: u64,
}

static SNAP_SEQ: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Serialize)]
struct Ev {
    #[serde(rename = "type")]
    kind: &'static str,
    snap: Snapshot,
}

struct Deck {
    out: Arc<DeckOut>,
    tx: Sender<DecCmd>,
    buf: Option<Arc<Buf>>,
    src: String,
    // bufor to wersja karaoke, więc po wyłączeniu karaoke nie wolno go użyć ponownie dla tego adresu
    alt: bool,
    ready: u8,
    dur: Option<f64>,
    ended: bool,
    gain: f64,
    want_play: bool,
    buffering: bool,
    pending_seek: Option<f64>,
    // tempo albo tonacja zmienione w trakcie wczytywania: dekoder dostał stare przy Load
    retune: bool,
    errored: bool,
    gen: u64,
    last_t: f64,
    norm: f64,
    tweak: SongTweak,
    loud_sum: f64,
    loud_n: u32,
    // przerwy w trakcie grania tego utworu; ładowanie i dobieranie danych po przewinięciu się nie liczą
    underruns: u32,
    seek_at: Option<Instant>,
}

impl Deck {
    fn new(tx: Sender<DecCmd>, out: Arc<DeckOut>) -> Self {
        Deck {
            tx,
            out,
            buf: None,
            src: String::new(),
            alt: false,
            ready: 0,
            dur: None,
            ended: false,
            gain: 1.0,
            want_play: false,
            buffering: false,
            pending_seek: None,
            retune: false,
            errored: false,
            gen: 0,
            last_t: 0.0,
            norm: 1.0,
            tweak: SongTweak::default(),
            loud_sum: 0.0,
            loud_n: 0,
            underruns: 0,
            seek_at: None,
        }
    }

    // ten sam plik bez ponownego pobierania; wersja karaoke i zepsuty bufor nie są oryginałem
    fn holds(&self, url: &str) -> bool {
        self.src == url && !self.errored && !self.alt
    }
}

struct State {
    decks: Vec<Deck>,
    active: usize,
    master: f64,
    duck: f64,
    muted: bool,
    rate: f64,
    fade_token: u64,
    fading: bool,
    norm_on: bool,
    ab: Option<(f64, f64)>,
    ab_hold_until: Option<Instant>,
}

pub struct Engine {
    st: Mutex<State>,
    app: Option<AppHandle>,
}

static ENGINE: OnceLock<Option<Engine>> = OnceLock::new();
static HEADLESS: AtomicBool = AtomicBool::new(false);
static GEN: AtomicU64 = AtomicU64::new(1);
static TICKER: OnceLock<std::thread::Thread> = OnceLock::new();

fn engine() -> Option<&'static Engine> {
    ENGINE.get().and_then(|e| e.as_ref())
}

pub fn available() -> bool {
    engine().is_some()
}

pub fn init(app: &AppHandle) {
    if start(Some(app.clone())).is_none() {
        crate::diag::warn("[zaudio] no audio output device, using webview audio".into());
        let _ = ENGINE.set(None);
    }
}

fn start(app: Option<AppHandle>) -> Option<&'static Engine> {
    if let Some(e) = ENGINE.get() {
        return e.as_ref();
    }
    if !output::start() {
        return None;
    }
    let outs = output::decks()?;
    let decks = outs
        .into_iter()
        .enumerate()
        .map(|(i, out)| Deck::new(decode::spawn(i, out.clone(), on_deck_event), out))
        .collect();
    let st = State {
        decks,
        active: 0,
        master: 0.8,
        duck: 1.0,
        muted: false,
        rate: 1.0,
        fade_token: 0,
        fading: false,
        norm_on: false,
        ab: None,
        ab_hold_until: None,
    };
    let _ = ENGINE.set(Some(Engine {
        st: Mutex::new(st),
        app,
    }));
    if let Ok(h) = std::thread::Builder::new()
        .name("zaudio-tick".into())
        .spawn(tick_loop)
    {
        let _ = TICKER.set(h.thread().clone());
    }
    engine()
}

fn kick() {
    if let Some(t) = TICKER.get() {
        t.unpark();
    }
}

fn pos_of(d: &Deck) -> f64 {
    if d.ready < 1 {
        return d.pending_seek.unwrap_or(d.last_t);
    }
    if let Some(p) = d.pending_seek {
        return p;
    }
    d.out.pos()
}

fn dur_of(d: &Deck) -> Option<f64> {
    if d.src.is_empty() || d.ready < 1 {
        return None;
    }
    let end = d.out.stop().unwrap_or(f64::INFINITY);
    d.dur.filter(|v| *v > 0.0).map(|v| v.min(end))
}

fn snap_of(st: &State) -> Snapshot {
    let d = &st.decks[st.active];
    let o = &st.decks[1 - st.active];
    Snapshot {
        t: pos_of(d),
        d: dur_of(d),
        paused: !d.want_play,
        ready: d.ready,
        src: d.src.clone(),
        has_source: !d.src.is_empty() || !o.src.is_empty() || st.fading,
        crossfading: st.fading,
        ended: d.ended,
        muted: st.muted,
        buffering: d.buffering,
        seq: SNAP_SEQ.fetch_add(1, Ordering::Relaxed) + 1,
    }
}

fn emit(e: &Engine, kind: &'static str, snap: Snapshot) {
    if HEADLESS.load(Ordering::SeqCst) {
        return;
    }
    if let Some(app) = &e.app {
        let _ = app.emit("zaudio", Ev { kind, snap });
    }
}

// suwak w skali słuchu (połowa to ok. -18 dB); ta sama krzywa co volumeGain w dualAudio.ts
fn volume_gain(v: f64) -> f64 {
    v.clamp(0.0, 1.0).powi(3)
}

fn apply_volume(st: &State, i: usize) {
    let d = &st.decks[i];
    let v = if st.muted {
        0.0
    } else {
        // ponad 1 wychodzi tylko podbicie normalizacji albo utworu, a szczyty łapie limiter miksera
        (volume_gain(st.master) * st.duck * d.gain * d.norm * d.tweak.gain()).clamp(0.0, 8.0)
    };
    d.out.set_gain(v);
}

// warunek sprawdzany pod blokadą silnika: wyłączenie wtyczki w trakcie callbacku nie zostawi wyciszenia
fn set_duck(f: f64, still: impl FnOnce() -> bool) {
    let Some(e) = engine() else { return };
    let mut st = e.st.lock().unwrap_or_else(|p| p.into_inner());
    if !still() || (st.duck - f).abs() < 1e-9 {
        return;
    }
    st.duck = f;
    apply_volume(&st, 0);
    apply_volume(&st, 1);
}

fn set_playing(d: &Deck, on: bool) {
    d.out.armed.store(false, Ordering::SeqCst);
    d.out.playing.store(on, Ordering::SeqCst);
    if on {
        output::wake();
        let _ = d.tx.send(DecCmd::Wake);
        kick();
    }
}

fn clear_deck(d: &mut Deck) {
    stop_deck(d);
    d.out.queue().flush();
}

// kolejka zostaje do następnego load_deck: mikser wygasza z niej ułamek sekundy zamiast uciąć falę w pół
fn stop_deck(d: &mut Deck) {
    set_playing(d, false);
    if let Some(b) = d.buf.take() {
        b.cancel();
    }
    d.out.set_pos(0.0);
    d.out.starved.store(false, Ordering::SeqCst);
    d.out.drained.store(false, Ordering::SeqCst);
    let _ = d.tx.send(DecCmd::Stop);
    d.src.clear();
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
fn open_src(st: &State, url: &str) -> Src {
    // gotowa wersja bez wokalu zastępuje strumień, a deck dalej nosi adres oryginału
    if let Some((backing, vocals)) = crate::karaoke::swap(url) {
        return Src {
            buf: source::open(&backing),
            voice: vocals.map(|v| source::open(&v)),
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
        voice: None,
        alt: false,
    }
}

struct Src {
    buf: Arc<Buf>,
    voice: Option<Arc<Buf>>,
    alt: bool,
}

fn known_loudness(url: &str) -> Option<f64> {
    crate::player::loudness_db(url.rsplit('/').next()?)
}

static NORM_LEVEL: Mutex<dsp::NormLevel> = Mutex::new(dsp::NormLevel::Normal);

fn norm_level() -> dsp::NormLevel {
    *NORM_LEVEL.lock().unwrap_or_else(|p| p.into_inner())
}

/// Początek, koniec i głośność, które użytkownik ustawił jednemu utworowi.
#[derive(Deserialize, Clone, Copy, Debug, Default, PartialEq)]
#[serde(default)]
pub struct SongTweak {
    from: f64,
    to: Option<f64>,
    db: f64,
}

impl SongTweak {
    fn gain(&self) -> f64 {
        10f64.powf(self.db / 20.0)
    }

    // wartości przychodzą z localStorage, także z cudzej kopii zapasowej
    fn checked(self) -> Self {
        let real = |v: f64| if v.is_finite() { v } else { 0.0 };
        let from = real(self.from).max(0.0);
        SongTweak {
            from,
            to: self.to.filter(|t| t.is_finite() && *t > from + 1.0),
            db: real(self.db).clamp(-12.0, 12.0),
        }
    }
}

static TWEAKS: Mutex<Option<HashMap<String, SongTweak>>> = Mutex::new(None);

fn tweak_for(url: &str) -> SongTweak {
    let id = url.rsplit('/').next().unwrap_or_default();
    let all = TWEAKS.lock().unwrap_or_else(|p| p.into_inner());
    all.as_ref()
        .and_then(|m| m.get(id).copied())
        .unwrap_or_default()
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
    emit(e, "durationchange", snap);
}

fn load_deck(d: &mut Deck, url: &str, src: Src, rate: f64, lead: bool) {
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
fn retune(decks: &mut [Deck], rate: f64) {
    for d in decks.iter_mut().filter(|d| !d.ended && !d.src.is_empty()) {
        if d.ready >= 4 {
            let t = pos_of(d);
            do_seek(d, t, rate);
        } else {
            d.retune = true;
        }
    }
}

/// Głośność wokalu w karaoke, 0–1. Przy zmienionym tempie wokal jest już w próbkach, więc trzeba je zrobić od nowa.
pub fn set_vocals(v: f32) {
    let was = output::vocals();
    output::set_vocals(v);
    let Some(e) = engine() else { return };
    let mut st = e.st.lock().unwrap_or_else(|p| p.into_inner());
    let rate = st.rate;
    let plain = (rate - 1.0).abs() < 1e-3 && decode::PITCH_CENTS.load(Ordering::SeqCst) == 0;
    if plain || (was - output::vocals()).abs() < 1e-3 {
        return;
    }
    for d in st.decks.iter_mut().filter(|d| d.alt) {
        retune(std::slice::from_mut(d), rate);
    }
}

fn do_seek(d: &mut Deck, t: f64, rate: f64) {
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

fn on_deck_event(i: usize, gen: u64, ev: DeckEv) {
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
                    d.errored = true;
                    d.want_play = false;
                    set_playing(d, false);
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
    let errored = out.contains(&"error");
    let snap = snap_of(&st);
    drop(st);
    for k in out {
        emit(e, k, snap.clone());
    }
    // bez okna nikt nie słucha zdarzenia error, więc to Rust musi przejść dalej
    if errored && HEADLESS.load(Ordering::SeqCst) {
        std::thread::spawn(headless::on_error);
    }
}

fn watch_decks(e: &Engine) {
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
            // jedno zacięcie bywa winą procesora, a plik z dysku albo cały w pamięci nie mówi nic o sieci
            let loading = d.buf.as_ref().is_some_and(|b| match b.progress() {
                (have, Some(total)) => have < total,
                _ => true,
            });
            if d.underruns == 2 && !no_dev && !seeked && loading && d.src.contains("/zenith/") {
                crate::quality::note_stall();
            }
            out.push("waiting");
        } else if d.buffering {
            let q = d.out.queue();
            let enough = q.eof || q.frames as f64 >= 0.3 * output::sample_rate() as f64;
            drop(q);
            if enough && !no_dev {
                d.buffering = false;
                d.out.starved.store(false, Ordering::SeqCst);
                out.push("canplay");
            }
        }
    }
    if out.is_empty() {
        return;
    }
    let snap = snap_of(&st);
    drop(st);
    for k in out {
        emit(e, k, snap.clone());
    }
    if ended && headless::driving() {
        std::thread::spawn(headless::on_ended);
    }
}

pub fn ab_range(a: Option<f64>, b: Option<f64>) -> Option<(f64, f64)> {
    match (a, b) {
        (Some(a), Some(b)) if a.is_finite() && b.is_finite() && a >= 0.0 && b > a + 0.2 => {
            Some((a, b))
        }
        _ => None,
    }
}

pub fn ab_jump(ab: Option<(f64, f64)>, t: f64) -> Option<f64> {
    let (a, b) = ab?;
    (t >= b - 0.03).then_some(a)
}

const TICK_MS: u64 = 50;
const SLOW_TICK_MS: u64 = 250;
const UPDATE_MS: u64 = 240;

fn busy(st: &State) -> bool {
    st.fading || st.decks.iter().any(|d| d.want_play)
}

// 50 ms potrzebne tylko przy pętli A-B, przejściu, buforowaniu i tuż przed końcem; poza tym 4 pobudki/s
fn needs_fast_tick(st: &State) -> bool {
    let d = &st.decks[st.active];
    let near_end = dur_of(d).is_some_and(|dur| dur - pos_of(d) < 1.5);
    st.ab.is_some()
        || st.fading
        || near_end
        || st
            .decks
            .iter()
            .any(|d| d.buffering || d.out.armed.load(Ordering::Relaxed))
}

fn tick_loop() {
    let Some(e) = engine() else { return };
    let mut last_update = Instant::now();
    loop {
        let fast = {
            let st = e.st.lock().unwrap_or_else(|p| p.into_inner());
            if !busy(&st) {
                drop(st);
                std::thread::park_timeout(Duration::from_secs(60));
                continue;
            }
            needs_fast_tick(&st)
        };
        std::thread::sleep(Duration::from_millis(if fast {
            TICK_MS
        } else {
            SLOW_TICK_MS
        }));
        watch_decks(e);
        if let (Some(note), false, Some(app)) = (
            exclusive::take_note(),
            HEADLESS.load(Ordering::SeqCst),
            &e.app,
        ) {
            let _ = app.emit("zaudio-output", note);
        }
        let mut st = e.st.lock().unwrap_or_else(|p| p.into_inner());
        // nowe urządzenie albo strumień wyłączny w innej częstotliwości: bez seeka dekoder grałby w złym tempie
        let rate = st.rate;
        for (i, d) in st.decks.iter_mut().enumerate() {
            if !d.src.is_empty() && !d.ended && d.ready >= 4 && decode::retarget(i) {
                let t = pos_of(d);
                do_seek(d, t, rate);
            }
        }
        let a = st.active;
        let d = &st.decks[a];
        if !d.want_play || d.ready < 4 || d.buffering {
            continue;
        }
        let mut looped = None;
        let held = st.ab_hold_until.is_some_and(|until| Instant::now() < until);
        if st.ab.is_some() && !st.fading && !held {
            if let Some(to) = ab_jump(st.ab, pos_of(d)) {
                let rate = st.rate;
                do_seek(&mut st.decks[a], to, rate);
                st.ab_hold_until = Some(Instant::now() + Duration::from_millis(400));
                looped = Some(to);
            }
        }
        if looped.is_none() && last_update.elapsed() < Duration::from_millis(UPDATE_MS) {
            continue;
        }
        last_update = Instant::now();
        let mut snap = snap_of(&st);
        drop(st);
        if let Some(to) = looped {
            snap.t = to;
        }
        emit(e, "timeupdate", snap.clone());
        if headless::driving() {
            headless::on_tick(&snap);
        }
    }
}

pub fn snapshot() -> Snapshot {
    engine()
        .map(|e| snap_of(&e.st.lock().unwrap_or_else(|p| p.into_inner())))
        .unwrap_or_default()
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    let e = engine()?;
    let mut st = e.st.lock().unwrap_or_else(|p| p.into_inner());
    Some(f(&mut st))
}

fn cancel_fade(st: &mut State) {
    st.fade_token += 1;
    st.fading = false;
    let a = st.active;
    st.decks[a].gain = 1.0;
    apply_volume(st, a);
}

// wczytany zawczasu, jeszcze nie grany następny utwór; deck po przejściu ma pozycję przy końcu i się nie liczy
fn fresh_preroll(d: &Deck) -> bool {
    !d.src.is_empty() && !d.errored && !d.want_play && d.buf.is_some() && pos_of(d) < 0.5
}

// wczytany albo uzbrojony następny utwór zostaje na wznowienie: drugiego prerolla przed końcem już nie będzie
fn park_other(st: &mut State, tail: bool) {
    let o = 1 - st.active;
    let d = &st.decks[o];
    let started = d.out.playing.load(Ordering::SeqCst) || d.ended;
    if tail || started || d.errored || d.src.is_empty() {
        silence_other(st);
        return;
    }
    let d = &mut st.decks[o];
    d.want_play = false;
    set_playing(d, false);
    d.gain = 0.0;
    apply_volume(st, o);
}

fn silence_other(st: &mut State) {
    let o = 1 - st.active;
    // next w trakcie przejścia ucinał wychodzący utwór bez wyciszenia (trzask)
    stop_deck(&mut st.decks[o]);
    st.decks[o].gain = 0.0;
    apply_volume(st, o);
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum Cmd {
    SetSrc {
        url: String,
    },
    ClearSrc,
    Pause,
    Seek {
        t: f64,
    },
    Volume {
        v: f64,
    },
    Muted {
        m: bool,
    },
    Rate {
        r: f64,
    },
    Pitch {
        semitones: f64,
    },
    Eq {
        bands: Vec<f64>,
        #[serde(default)]
        bass: f64,
    },
    Norm {
        on: bool,
        #[serde(default)]
        level: dsp::NormLevel,
    },
    /// Tryb nocny, dźwięk mono i balans od -1 (lewy) do 1 (prawy).
    Listening {
        night: bool,
        mono: bool,
        balance: f64,
    },
    Reverb {
        wet: f64,
    },
    SkipSilence {
        on: bool,
    },
    TrimTails {
        on: bool,
    },
    AbortAll,
    ReleaseInactive,
    Load,
    Loop {
        a: Option<f64>,
        b: Option<f64>,
    },
}

pub fn run_cmd(cmd: Cmd) -> Snapshot {
    let Some(e) = engine() else {
        return Snapshot::default();
    };
    let mut events: Vec<&'static str> = Vec::new();
    {
        let mut st = e.st.lock().unwrap_or_else(|p| p.into_inner());
        let a = st.active;
        let rate = st.rate;
        match cmd {
            Cmd::SetSrc { url } => {
                st.ab = None;
                cancel_fade(&mut st);
                if st.decks[1 - a].src == url && fresh_preroll(&st.decks[1 - a]) {
                    // bez nowego połączenia i buforowania: przerwa między utworami to jeden takt miksera
                    clear_deck(&mut st.decks[a]);
                    st.decks[a].gain = 0.0;
                    apply_volume(&st, a);
                    st.active = 1 - a;
                    st.decks[1 - a].gain = 1.0;
                    apply_volume(&st, 1 - a);
                    // nieaktywny deck nie zgłaszał gotowości, a UI czeka na nią po zmianie źródła
                    if st.decks[1 - a].ready >= 4 {
                        events.extend(["loadedmetadata", "durationchange", "canplay"]);
                    }
                } else {
                    silence_other(&mut st);
                    let buf = open_src(&st, &url);
                    load_deck(&mut st.decks[a], &url, buf, rate, false);
                    apply_volume(&st, a);
                }
            }
            Cmd::ClearSrc => {
                st.ab = None;
                cancel_fade(&mut st);
                silence_other(&mut st);
                clear_deck(&mut st.decks[a]);
            }
            Cmd::Pause => {
                let tail = st.fading;
                cancel_fade(&mut st);
                park_other(&mut st, tail);
                let d = &mut st.decks[a];
                if d.want_play {
                    // przejście czekające na adres następnego utworu nie może po pauzie zagrać samo
                    headless::manual();
                    d.last_t = pos_of(d);
                    d.want_play = false;
                    // po wznowieniu wciąż pusty bufor zgłosi waiting od nowa
                    d.buffering = false;
                    d.out.starved.store(false, Ordering::SeqCst);
                    set_playing(d, false);
                    events.push("pause");
                }
            }
            Cmd::Seek { t } => {
                do_seek(&mut st.decks[a], t, rate);
                events.push("timeupdate");
            }
            Cmd::Volume { v } => {
                st.master = v.clamp(0.0, 1.0);
                // uzbrojony deck albumu bez przerw wchodzi sam w mikserze, więc musi już znać nową głośność
                if !st.fading {
                    apply_volume(&st, 0);
                    apply_volume(&st, 1);
                }
            }
            Cmd::Muted { m } => {
                st.muted = m;
                apply_volume(&st, 0);
                apply_volume(&st, 1);
            }
            Cmd::Rate { r } => {
                let r = r.clamp(0.25, 4.0);
                let changed = (r - st.rate).abs() > 1e-6;
                st.rate = r;
                if changed {
                    retune(&mut st.decks, r);
                }
            }
            Cmd::Pitch { semitones } => {
                let cents = (semitones.clamp(-12.0, 12.0) * 100.0).round() as i32;
                if decode::PITCH_CENTS.swap(cents, Ordering::SeqCst) != cents {
                    let r = st.rate;
                    retune(&mut st.decks, r);
                }
            }
            Cmd::Eq { bands, bass } => output::set_eq(&bands, bass),
            Cmd::Reverb { wet } => output::set_reverb(wet),
            Cmd::SkipSilence { on } => decode::SKIP_SILENCE.store(on, Ordering::SeqCst),
            Cmd::TrimTails { on } => decode::TRIM_TAILS.store(on, Ordering::SeqCst),
            Cmd::Listening {
                night,
                mono,
                balance,
            } => output::set_listening(night, mono, balance),
            Cmd::Norm { on, level } => {
                let changed = !st.norm_on || norm_level() != level;
                st.norm_on = on;
                decode::NORM_ON.store(on, Ordering::SeqCst);
                *NORM_LEVEL.lock().unwrap_or_else(|p| p.into_inner()) = level;
                for i in 0..2 {
                    let d = &mut st.decks[i];
                    if !on {
                        d.norm = 1.0;
                    } else if changed {
                        let known = known_loudness(&d.src).map(|db| level.youtube_pregain(db));
                        let measured = level.measured(d.loud_sum, d.loud_n);
                        let from_db = |db: f64| 10f64.powf(db / 20.0);
                        d.norm = known.or(measured.map(from_db)).unwrap_or(1.0);
                    }
                    if !st.fading {
                        apply_volume(&st, i);
                    }
                }
            }
            Cmd::AbortAll => {
                st.ab = None;
                cancel_fade(&mut st);
                clear_deck(&mut st.decks[a]);
                // przejście bez crossfade zaczyna od AbortAll, a zaraz potem SetSrc może wziąć ten deck
                if !fresh_preroll(&st.decks[1 - a]) {
                    clear_deck(&mut st.decks[1 - a]);
                    st.decks[1 - a].gain = 1.0;
                }
                apply_volume(&st, a);
            }
            Cmd::ReleaseInactive => {
                if !st.fading {
                    silence_other(&mut st);
                }
            }
            Cmd::Loop { a: from, b: to } => {
                st.ab = ab_range(from, to);
                st.ab_hold_until = None;
            }
            Cmd::Load => {
                let d = &st.decks[a];
                // ponowny load po timeoucie play() zostawia to, co już się pobrało; zepsute pobieranie idzie od nowa
                let alive = !d.errored && d.buf.as_ref().is_some_and(|b| b.healthy());
                if !d.src.is_empty() && !alive {
                    let url = d.src.clone();
                    let wp = d.want_play;
                    let src = open_src(&st, &url);
                    let d = &mut st.decks[a];
                    load_deck(d, &url, src, rate, false);
                    d.want_play = wp;
                }
            }
        }
    }
    let snap = snapshot();
    for k in events {
        emit(e, k, snap.clone());
    }
    snap
}

pub async fn play() -> Result<Snapshot, String> {
    let e = engine().ok_or("no engine")?;
    let gen = {
        let mut st = e.st.lock().unwrap_or_else(|p| p.into_inner());
        let a = st.active;
        let rate = st.rate;
        apply_volume(&st, a);
        let d = &mut st.decks[a];
        if d.src.is_empty() {
            return Err("NotSupportedError: no source".into());
        }
        // zepsuty dekoder nigdy nie da „ready”; włączone wyjście wisiałoby w „waiting” do końca świata
        if d.errored {
            return Err("decode error".into());
        }
        if d.ended {
            d.ended = false;
            d.pending_seek = None;
            d.ready = 4;
            do_seek(d, 0.0, rate);
        }
        let was = d.want_play;
        d.want_play = true;
        if d.ready >= 4 && !d.buffering {
            set_playing(d, true);
        }
        kick();
        let g = d.gen;
        drop(st);
        if !was {
            emit(e, "play", snapshot());
        }
        g
    };
    wait_for(gen, true, Duration::from_secs(14)).await?;
    Ok(snapshot())
}

async fn wait_for(gen: u64, playing: bool, timeout: Duration) -> Result<(), String> {
    let e = engine().ok_or("no engine")?;
    let start = Instant::now();
    loop {
        {
            let st = e.st.lock().unwrap_or_else(|p| p.into_inner());
            let Some(d) = st.decks.iter().find(|d| d.gen == gen) else {
                return Err("AbortError: superseded".into());
            };
            if d.errored {
                return Err("decode error".into());
            }
            if d.ready >= 4 {
                if !playing {
                    return Ok(());
                }
                if !d.want_play {
                    return Err("AbortError: paused".into());
                }
                if d.out.playing.load(Ordering::SeqCst) || d.buffering {
                    return Ok(());
                }
            }
        }
        if start.elapsed() > timeout {
            return Err("timeout".into());
        }
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
}

pub async fn wait_ready(timeout_ms: u64) -> bool {
    let Some(gen) = with(|st| st.decks[st.active].gen) else {
        return false;
    };
    wait_for(gen, false, Duration::from_millis(timeout_ms))
        .await
        .is_ok()
}

const MIN_FADE: f64 = 0.18;

/// Długość przenikania w chwili zamiany: nie dłużej, niż gra jeszcze wychodzący utwór; po ciszy krótka rampa.
pub fn fade_len(want: f64, left: Option<f64>) -> f64 {
    left.map_or(MIN_FADE, |l| want.min(l)).max(MIN_FADE)
}

pub async fn crossfade(url: String, seconds: f64) -> Result<Snapshot, String> {
    // bit-perfect nie nakłada utworów: ręczne przejście to zmiana źródła, a album zszywa gapless (poniżej 0,1 s)
    if seconds >= 0.1 && exclusive::active() {
        run_cmd(Cmd::SetSrc { url });
        return play().await;
    }
    let e = engine().ok_or("no engine")?;
    let (token, gen, from_audible) = {
        let mut st = e.st.lock().unwrap_or_else(|p| p.into_inner());
        st.ab = None;
        st.fade_token += 1;
        st.fading = false;
        let token = st.fade_token;
        let a = st.active;
        let o = 1 - a;
        let rate = st.rate;
        // grający deck to ogon poprzedniego przejścia, a nie przygotowany początek utworu
        let prerolled = st.decks[o].src == url
            && !st.decks[o].errored
            && st.decks[o].ready >= 1
            && !st.decks[o].want_play;
        if !prerolled {
            silence_other(&mut st);
        }
        let from_audible = st.decks[a].want_play && !st.decks[a].src.is_empty();
        if !prerolled {
            let buf = open_src(&st, &url);
            load_deck(&mut st.decks[o], &url, buf, rate, seconds >= 0.1);
        }
        st.decks[o].gain = 0.0;
        apply_volume(&st, o);
        (token, st.decks[o].gen, from_audible)
    };
    let tok_ok = |e: &Engine| e.st.lock().unwrap_or_else(|p| p.into_inner()).fade_token == token;
    let fail = |e: &Engine, msg: String| {
        let mut st = e.st.lock().unwrap_or_else(|p| p.into_inner());
        if st.fade_token == token {
            silence_other(&mut st);
        }
        msg
    };
    if let Err(m) = wait_for(gen, false, Duration::from_secs(14)).await {
        return Err(fail(e, if tok_ok(e) { m } else { "superseded".into() }));
    }
    if !tok_ok(e) {
        return Err("superseded".into());
    }
    // krótkie przejście albumu: zamiast nakładać utwory, następny wchodzi dokładnie po ostatniej próbce
    let gapless = seconds < 0.1 && from_audible;
    {
        let mut st = e.st.lock().unwrap_or_else(|p| p.into_inner());
        if st.fade_token != token {
            return Err("superseded".into());
        }
        let o = 1 - st.active;
        st.decks[o].want_play = true;
        if gapless {
            st.decks[o].gain = 1.0;
            apply_volume(&st, o);
            st.decks[o].out.armed.store(true, Ordering::SeqCst);
            output::wake();
        } else {
            set_playing(&st.decks[o], true);
        }
    }
    if let Err(m) = wait_for(gen, true, Duration::from_secs(14)).await {
        return Err(fail(e, m));
    }
    if !tok_ok(e) {
        return Err("superseded".into());
    }
    let (dur, audible, g0) = {
        let mut st = e.st.lock().unwrap_or_else(|p| p.into_inner());
        // token sprawdzany pod tą samą blokadą co zamiana, inaczej pauza mogłaby wskoczyć pomiędzy
        if st.fade_token != token {
            return Err("superseded".into());
        }
        let from = st.active;
        st.active = 1 - from;
        let f = &st.decks[from];
        // adres i bufor następnego utworu mogły przyjść późno: stary zdążył dojść do końca albo prawie
        let audible = f.want_play && !f.src.is_empty();
        let left = dur_of(f).map_or(f64::INFINITY, |d| (d - pos_of(f)) / st.rate.max(0.1));
        // przejście przerwane w połowie zaczyna wyciszanie od bieżącej głośności, bez skoku do pełnej
        let g0 = f.gain;
        if gapless {
            clear_deck(&mut st.decks[from]);
            // mikser włączył deck sam, a dekoder budzi dopiero set_playing
            set_playing(&st.decks[1 - from], true);
        } else {
            st.fading = true;
        }
        (fade_len(seconds, audible.then_some(left)), audible, g0)
    };
    kick();
    emit(e, "durationchange", snapshot());
    if gapless {
        return Ok(snapshot());
    }
    std::thread::spawn(move || {
        let mut last = Instant::now();
        let mut ran = 0.0f64;
        loop {
            let mut st = e.st.lock().unwrap_or_else(|p| p.into_inner());
            // ten, kto przerwał przejście, sam sprząta decki; czyszczenie tutaj zabijało świeżo ładowany utwór
            if st.fade_token != token {
                return;
            }
            let to = st.active;
            let from = 1 - to;
            let now = Instant::now();
            // nowy utwór czeka na dane z sieci: zegar stoi, inaczej stary wygasa w ciszę zamiast w muzykę
            let stalled = st.decks[to].out.starved.load(Ordering::Relaxed)
                && !st.decks[to].errored
                && st.decks[from].want_play;
            if !stalled {
                ran += (now - last).as_secs_f64();
            }
            last = now;
            let t = (ran / dur).min(1.0);
            st.decks[to].gain = (t * std::f64::consts::FRAC_PI_2).sin();
            apply_volume(&st, to);
            if audible {
                st.decks[from].gain = g0 * (t * std::f64::consts::FRAC_PI_2).cos();
                apply_volume(&st, from);
            }
            if t >= 1.0 {
                st.fading = false;
                clear_deck(&mut st.decks[from]);
                st.decks[to].gain = 1.0;
                apply_volume(&st, to);
                return;
            }
            drop(st);
            std::thread::sleep(Duration::from_millis(16));
        }
    });
    Ok(snapshot())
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

pub fn preroll(url: &str, lead: bool) -> bool {
    let Some(e) = engine() else { return false };
    let mut st = e.st.lock().unwrap_or_else(|p| p.into_inner());
    if st.fading || url.is_empty() {
        return false;
    }
    let o = 1 - st.active;
    if st.decks[o].src == url && !st.decks[o].errored {
        return true;
    }
    let rate = st.rate;
    let buf = open_src(&st, url);
    load_deck(&mut st.decks[o], url, buf, rate, lead);
    st.decks[o].want_play = false;
    st.decks[o].gain = 0.0;
    apply_volume(&st, o);
    true
}

static WAVES: Mutex<Vec<(String, Vec<u8>)>> = Mutex::new(Vec::new());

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
    let w = tauri::async_runtime::spawn_blocking(move || {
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

/// Koniec słyszalnej muzyki: `fade` szuka wygaszenia pod crossfade, `trim` długiego cichego ogona.
pub async fn tail_end(url: String, d: f64, fade: bool, trim: bool) -> Option<f64> {
    if url.is_empty() || !d.is_finite() || d < 30.0 {
        return None;
    }
    with_buf(url, move |buf| {
        decode::audible_end(buf, d, fade, trim).ok().flatten()
    })
    .await
}

// grający albo przygotowany plik leży już w spoolu decku; osobne pobieranie dublowało ruch
fn shared_buf(url: &str) -> Option<Arc<source::Buf>> {
    let e = engine()?;
    let st = e.st.lock().unwrap_or_else(|p| p.into_inner());
    st.decks
        .iter()
        .find(|deck| deck.holds(url))
        .and_then(|deck| deck.buf.clone())
        .filter(|b| b.healthy())
}

async fn with_buf<R: Send + 'static>(
    url: String,
    f: impl FnOnce(Arc<source::Buf>) -> Option<R> + Send + 'static,
) -> Option<R> {
    let shared = shared_buf(&url);
    tauri::async_runtime::spawn_blocking(move || {
        let own = shared.is_none();
        let buf = shared.unwrap_or_else(|| source::open(&url));
        let r = f(buf.clone());
        if own {
            buf.cancel();
        }
        r
    })
    .await
    .ok()
    .flatten()
}

#[derive(serde::Serialize, Clone, Debug, PartialEq)]
pub struct Feel {
    pub bpm: Option<f64>,
    pub genre: Option<String>,
}

/// Tempo i gatunek utworu na życzenie; każdy liczy się raz, potem czyta z bazy.
pub async fn feel(
    id: &str,
    duration: f64,
    tempo: bool,
    genre: Option<(&str, &str)>,
) -> Result<Feel, String> {
    let mut known = crate::db::with(|c| crate::db::feel_get(c, id))?;
    if tempo && !known.analyzed {
        let app = engine().and_then(|e| e.app.clone()).ok_or("no engine")?;
        let url = crate::stream::get_stream_url(app, id.to_string(), None)
            .await?
            .ok_or("no stream")?;
        // minuta od 30. sekundy omija intro; krótki utwór idzie od początku
        let from = if duration > 100.0 { 30.0 } else { 0.0 };
        let t = with_buf(url, move |buf| decode::tempo(buf, from, 60.0).ok())
            .await
            .ok_or("decode")?;
        let id = id.to_string();
        known.bpm = t.map(|t| t.bpm);
        crate::db::with(move |c| {
            crate::db::feel_put_tempo(c, &id, t.map(|t| t.bpm), t.map(|t| t.beat))
        })?;
    }
    if let (Some((artist, title)), None) = (genre, &known.genre) {
        let g = crate::link_import::deezer_genre(artist, title)
            .await?
            .unwrap_or_default();
        let (id, g2) = (id.to_string(), g.clone());
        crate::db::with(move |c| crate::db::feel_put_genre(c, &id, &g2))?;
        known.genre = Some(g);
    }
    Ok(Feel {
        bpm: known.bpm,
        genre: known.genre.filter(|g| !g.is_empty()),
    })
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
fn bind_local(tracks: &[Value]) {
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
pub fn zaudio_attach(app: AppHandle) -> Value {
    HEADLESS.store(false, Ordering::SeqCst);
    let _ = app;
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

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Nerd {
    codec: Option<&'static str>,
    sample_rate: Option<u32>,
    channels: Option<usize>,
    output_rate: u32,
    output_bits: u32,
    output_float: bool,
    exclusive: bool,
    bit_perfect: bool,
    bitrate_kbps: Option<u32>,
    mime: String,
    buffered_secs: f64,
    downloaded_pct: Option<f64>,
    latency_ms: f64,
    underruns: u32,
}

// średnia z rozmiaru pliku i długości: kontener dokłada ~1%, a VBR i tak nie ma jednej wartości
fn avg_kbps(bytes: Option<u64>, secs: Option<f64>) -> Option<u32> {
    let (b, s) = bytes.zip(secs.filter(|s| *s > 0.0))?;
    Some((b as f64 * 8.0 / s / 1000.0).round() as u32)
}

pub fn nerd(src: &str) -> Option<Nerd> {
    let e = engine()?;
    let st = e.st.lock().unwrap_or_else(|p| p.into_inner());
    let (i, d) = st
        .decks
        .iter()
        .enumerate()
        .find(|(_, d)| !src.is_empty() && d.src == src)?;
    let fmt = decode::fmt_of(i);
    let out_sr = output::sample_rate();
    let o = exclusive::out();
    // tempo i tonacja przechodzą przez resampler i WSOLA, więc wtedy próbki też nie są oryginalne
    let untouched =
        (st.rate - 1.0).abs() < 1e-6 && decode::PITCH_CENTS.load(Ordering::Relaxed) == 0;
    let (have, total) = d.buf.as_ref().map_or((0, None), |b| b.progress());
    let frames = d.out.queue().frames;
    Some(Nerd {
        codec: fmt.map(|f| f.codec),
        sample_rate: fmt.map(|f| f.sr),
        channels: fmt.map(|f| f.ch).filter(|c| *c > 0),
        output_rate: out_sr,
        output_bits: o.sample.bits(),
        output_float: o.sample == exclusive::Sample::F32,
        exclusive: o.exclusive,
        bit_perfect: untouched
            && fmt.is_some_and(|f| exclusive::bit_perfect(f.sr, f.bits, f.ch, o)),
        bitrate_kbps: avg_kbps(total, d.dur),
        mime: d.buf.as_ref().map(|b| b.mime()).unwrap_or_default(),
        buffered_secs: frames as f64 / out_sr.max(1) as f64,
        downloaded_pct: total
            .filter(|t| *t > 0)
            .map(|t| (have as f64 * 100.0 / t as f64).min(100.0)),
        latency_ms: output::LATENCY_US.load(Ordering::Relaxed) as f64 / 1000.0,
        underruns: d.underruns,
    })
}

pub fn is_headless() -> bool {
    HEADLESS.load(Ordering::SeqCst)
}

pub fn set_headless(on: bool) {
    HEADLESS.store(on, Ordering::SeqCst);
    if on {
        headless::began();
    }
}

pub mod headless {
    use super::*;

    #[derive(Default)]
    struct H {
        plan: Value,
        moved: bool,
        fade_started_for: Option<usize>,
        prefetched_for: Option<usize>,
        busy: bool,
        // ((indeks, crossfade, cichy ogon), koniec słyszalnego dźwięku): cisza na końcu pliku nie wydłuża przejścia
        tail: Option<((usize, bool, bool), Option<f64>)>,
        // pozycja z ostatniego tyknięcia; heard to sekundy faktycznie zagrane, bez przewinięć
        cur_t: f64,
        heard: f64,
        tick_at: Option<std::time::Instant>,
        // historia i dopasowanie scrobbli z Last.fm liczą odtworzenie od startu, jak zapis z okna
        started_ms: i64,
        // wersja listy utworów; okno liczy swoje edycje od niej
        queue_rev: u64,
        // Automix: siatka uderzeń końcówki grającego pliku i tempo następnego utworu
        beats: Option<(String, Option<super::tempo::Tempo>)>,
        next_bpm: Option<(String, Option<f64>)>,
    }
    static H_: Mutex<Option<H>> = Mutex::new(None);

    fn h<R>(f: impl FnOnce(&mut H) -> R) -> R {
        let mut g = H_.lock().unwrap_or_else(|p| p.into_inner());
        f(g.get_or_insert_with(H::default))
    }

    /// Przejścia między utworami robi Rust także przy otwartym oknie: zminimalizowany webview potrafi zamarznąć.
    pub fn driving() -> bool {
        is_headless() || h(|h| h.plan["drive"].as_bool() == Some(true))
    }

    static MANUAL: AtomicU64 = AtomicU64::new(0);

    /// JS zaczyna ręczną zmianę utworu; trwające automatyczne przejście ma ustąpić.
    pub fn manual() {
        MANUAL.fetch_add(1, Ordering::SeqCst);
    }

    pub fn set_plan(mut plan: Value) {
        plugins::configure(&plan["plugins"]);
        h(|h| {
            // plan od okna niesie już same ustawienia; kolejka przychodzi edycjami przez edit_queue
            if plan.is_object() && plan.get("queue").is_none() {
                for k in ["queue", "index", "offset"] {
                    if let Some(v) = h.plan.get(k) {
                        plan[k] = v.clone();
                    }
                }
            } else {
                h.queue_rev += 1;
            }
            h.plan = plan;
            h.fade_started_for = None;
            h.prefetched_for = None;
        });
    }

    // dłuższej kolejki nikt nie przewinie, a każdy zapis stanu niesie ją całą
    const MAX_QUEUE: usize = 10_000;

    #[derive(serde::Deserialize, Debug)]
    #[serde(rename_all = "camelCase")]
    pub struct QueueEdit {
        pub base: u64,
        #[serde(default)]
        pub full: bool,
        #[serde(default)]
        pub start: usize,
        #[serde(default)]
        pub delete: usize,
        #[serde(default)]
        pub insert: Vec<Value>,
        pub index: Option<usize>,
    }

    /// Indeks przychodzi tylko, gdy zmieniło go okno: przejście zrobione właśnie przez Rust nie może się cofnąć.
    pub fn edit_queue(e: QueueEdit) -> Result<u64, u64> {
        h(|h| {
            let (rev, reset) = apply_edit(&mut h.plan, &mut h.queue_rev, e)?;
            if reset {
                h.fade_started_for = None;
                h.prefetched_for = None;
                h.tail = None;
            }
            Ok(rev)
        })
    }

    /// Zwraca nową wersję i to, czy przygotowane przejście dotyczy już innego utworu.
    pub fn apply_edit(plan: &mut Value, rev: &mut u64, e: QueueEdit) -> Result<(u64, bool), u64> {
        if !e.full && e.base != *rev {
            return Err(*rev);
        }
        if !plan.is_object() {
            *plan = Value::Object(Default::default());
        }
        if !plan["queue"].is_array() {
            plan["queue"] = Value::Array(Vec::new());
        }
        let cur = index(plan);
        let q = plan["queue"].as_array_mut().expect("ustawione wyżej");
        let touched = e.full || e.delete > 0 || !e.insert.is_empty();
        let mut i = cur;
        if e.full {
            *q = e.insert;
        } else if touched {
            let start = e.start.min(q.len());
            let end = start.saturating_add(e.delete).min(q.len());
            let added = e.insert.len();
            q.splice(start..end, e.insert);
            // wstawka przed bieżącym utworem przesuwa go, nawet gdy okno nie podało nowego indeksu
            if cur >= end {
                i = cur + added - (end - start);
            }
        }
        q.truncate(MAX_QUEUE);
        let i = e.index.unwrap_or(i).min(q.len().saturating_sub(1));
        plan["index"] = Value::from(i as u64);
        plan["offset"] = Value::from(0u64);
        if touched {
            *rev += 1;
        }
        Ok((*rev, touched || i != cur))
    }

    pub fn began() {
        h(|h| {
            h.moved = false;
            h.fade_started_for = None;
            h.prefetched_for = None;
        });
        save_state();
        now_playing(true);
        let (resume, i) = h(|h| (h.plan["playing"].as_bool().unwrap_or(false), index(&h.plan)));
        let s = snapshot();
        // utwór zaczęty jeszcze przy oknie: start z pozycji, więc wcześniejsza pauza go przesuwa
        let rate = with(|st| st.rate).unwrap_or(1.0).max(0.1);
        h(|h| h.started_ms = crate::db::now_ms() - (s.t / rate * 1000.0) as i64);
        plugins::began(&h(|h| h.plan["queue"][i].clone()), !s.paused);
        // okno zginęło między końcem utworu a startem następnego; bez tego zasobnik milknie
        if resume && (s.ended || !s.has_source) {
            spawn_once(start_index(i, 0.0, None));
        }
        extend_radio();
    }

    static LAST_NOW_MS: AtomicU64 = AtomicU64::new(0);

    fn unix_ms() -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0)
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
        let Some(app) = engine().and_then(|e| e.app.clone()) else {
            return;
        };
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
        let _ = app.emit(
            "zenith-headless-now",
            serde_json::json!({ "track": track, "t": s.t, "d": s.d, "playing": !s.paused, "rate": rate }),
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

    fn queue_len(p: &Value) -> usize {
        p["queue"].as_array().map(|a| a.len()).unwrap_or(0)
    }
    fn index(p: &Value) -> usize {
        p["index"].as_u64().unwrap_or(0) as usize
    }
    fn loop_mode(p: &Value) -> String {
        p["loopMode"].as_str().unwrap_or("off").to_string()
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

    /// Ostatni utwór kolejki dla „stop po kolejce”; powtarzany w kółko utwór też nigdy jej nie kończy.
    fn at_queue_end() -> bool {
        h(|h| loop_mode(&h.plan) == "one" || index(&h.plan) + 1 >= queue_len(&h.plan))
    }
    fn next_index(p: &Value) -> Option<usize> {
        let n = queue_len(p);
        let i = index(p);
        if i + 1 < n {
            Some(i + 1)
        } else if loop_mode(p) == "all" && n > 0 {
            Some(0)
        } else {
            None
        }
    }
    fn prev_index(p: &Value) -> Option<usize> {
        let n = queue_len(p);
        let i = index(p);
        if i > 0 {
            Some(i - 1)
        } else if loop_mode(p) == "all" && n > 0 {
            Some(n - 1)
        } else {
            None
        }
    }
    fn track_id(p: &Value, i: usize) -> Option<String> {
        p["queue"][i]["id"].as_str().map(String::from)
    }

    /// Utwory na pewno z różnych wydań; bez danych o albumie zostaje gapless, jak przed tym sprawdzeniem.
    pub fn other_album(a: &Value, b: &Value) -> bool {
        let key = |t: &Value, k: &str| t[k].as_str().filter(|s| !s.is_empty()).map(String::from);
        match (key(a, "albumId"), key(b, "albumId")) {
            (Some(x), Some(y)) => x != y,
            _ => matches!((key(a, "album"), key(b, "album")), (Some(x), Some(y)) if x != y),
        }
    }

    async fn resolve(id: &str) -> Option<String> {
        let e = engine()?;
        crate::stream::get_stream_url(e.app.clone()?, id.to_string(), None)
            .await
            .ok()
            .flatten()
    }

    fn mark_started(i: usize, listened: f64) {
        if !is_headless() {
            let (track, offset) = h(|h| {
                h.plan["index"] = Value::from(i as u64);
                h.fade_started_for = None;
                h.prefetched_for = None;
                h.tail = None;
                (
                    h.plan["queue"][i].clone(),
                    h.plan["offset"].as_u64().unwrap_or(0),
                )
            });
            // scrobble i resztę wtyczek robi okno; Rust mówi tylko, który utwór już gra
            if let Some(app) = engine().and_then(|e| e.app.clone()) {
                let s = snapshot();
                let rate = with(|st| st.rate).unwrap_or(1.0);
                // mini odtwarzacz nie czeka na zamrożone okno, żeby nie pokazywać poprzedniego utworu
                let _ = app.emit(
                    "zenith-headless-now",
                    serde_json::json!({ "track": track, "t": s.t, "d": s.d, "playing": !s.paused, "rate": rate }),
                );
                let _ = app.emit(
                    "zaudio-advanced",
                    serde_json::json!({ "index": offset + i as u64, "track": track }),
                );
            }
            return;
        }
        crate::diag::log(format!("[zaudio] headless: started queue index {i}"));
        log_current(listened);
        h(|h| {
            h.plan["index"] = Value::from(i as u64);
            h.moved = true;
            h.fade_started_for = None;
            h.prefetched_for = None;
            h.tail = None;
        });
        plugins::track_started(&h(|h| h.plan["queue"][i].clone()));
        save_state();
        announce(true);
        extend_radio();
    }

    static RADIO_BUSY: AtomicBool = AtomicBool::new(false);
    static RADIO_RETRY: AtomicU64 = AtomicU64::new(0);

    /// Bez okna nikt inny nie dociągnie radia: 2 utwory przed końcem Rust dokleja do 25 nowych z radia bieżącego.
    // shortcut: bez zapasowego szukania podobnych, gdy radio jest puste; dodać, jeśli kolejka bez okna będzie stawać
    fn extend_radio() {
        let Some(app) = engine().and_then(|e| e.app.clone()) else {
            return;
        };
        let (cfg, seed, wanted) = h(|h| {
            let i = index(&h.plan);
            let left = queue_len(&h.plan).saturating_sub(i + 1);
            let wanted = left <= 2 && h.plan["loopMode"] != "all" && h.plan["radio"].is_object();
            (h.plan["radio"].clone(), h.plan["queue"][i].clone(), wanted)
        });
        let Some(id) = seed["id"].as_str().map(str::to_string) else {
            return;
        };
        // po utworze czy po kolejce i tak stajemy, a dopięte radio odsunęłoby koniec kolejki
        if !wanted || plugins::sleep_holds(true) || RADIO_BUSY.swap(true, Ordering::SeqCst) {
            return;
        }
        tauri::async_runtime::spawn(async move {
            let found = match crate::innertube::radio_for(&app, &id, &cfg).await {
                Ok(found) => {
                    RADIO_RETRY.store(0, Ordering::SeqCst);
                    found
                }
                // bez ponowienia odmowa YouTube lub brak sieci zatrzymałyby granie na końcu kolejki na dobre
                Err(e) => {
                    let wait = 30u64 << RADIO_RETRY.fetch_add(1, Ordering::SeqCst).min(4);
                    crate::diag::warn(format!(
                        "[zaudio] headless: radio failed ({e}), retry in {wait}s"
                    ));
                    tokio::time::sleep(Duration::from_secs(wait)).await;
                    RADIO_BUSY.store(false, Ordering::SeqCst);
                    if is_headless() {
                        extend_radio();
                    }
                    return;
                }
            };
            let mut picked = smart_pick(&seed, found, &cfg);
            if cfg["hideExplicit"] == true {
                picked = crate::innertube::without_explicit(&app, picked).await;
            }
            RADIO_BUSY.store(false, Ordering::SeqCst);
            let added = h(|h| {
                let (at, was_last) = append_radio(&mut h.plan, &mut h.queue_rev, &id, picked)?;
                if was_last {
                    h.fade_started_for = None;
                    h.prefetched_for = None;
                    h.tail = None;
                }
                was_last.then_some(at)
            });
            save_state();
            // kolejka skończyła się w trakcie pobierania, więc gra pierwszy doklejony
            if let Some(at) = added {
                if snapshot().ended {
                    spawn_once(start_index(at, 0.0, None));
                }
            }
        });
    }

    // ten sam ranking co w oknie: bez remiksów tej samej piosenki, świeżo granych i blokowanych wykonawców
    fn smart_pick(seed: &Value, found: Vec<Value>, cfg: &Value) -> Vec<Value> {
        let cand = |t: &Value| crate::db::Cand {
            id: t["id"].as_str().unwrap_or("").into(),
            title: t["title"].as_str().unwrap_or("").into(),
            artist: t["artist"].as_str().unwrap_or("").into(),
        };
        let exclude: Vec<String> = h(|h| {
            let q = h.plan["queue"].as_array().map(Vec::as_slice).unwrap_or(&[]);
            q.iter()
                .skip(q.len().saturating_sub(200))
                .filter_map(|t| t["id"].as_str().map(str::to_string))
                .collect()
        });
        let blocked: Vec<String> =
            serde_json::from_value(cfg["blocked"].clone()).unwrap_or_default();
        let ids = crate::db::smart_queue(
            cand(seed),
            found.iter().map(cand).collect(),
            exclude,
            blocked,
            25,
        );
        ids.iter()
            .filter_map(|id| found.iter().find(|t| t["id"] == id.as_str()).cloned())
            .collect()
    }

    /// Indeks pierwszego doklejonego i to, czy bieżący był ostatni; inna kolejka w międzyczasie nic nie dostaje.
    pub fn append_radio(
        plan: &mut Value,
        rev: &mut u64,
        seed: &str,
        more: Vec<Value>,
    ) -> Option<(usize, bool)> {
        let q = plan["queue"].as_array()?;
        if !q.iter().any(|t| t["id"] == seed) {
            return None;
        }
        let fresh: Vec<Value> = more
            .into_iter()
            .filter(|t| !q.iter().any(|x| x["id"] == t["id"]))
            .take(25)
            .map(|mut t| {
                t["similar"] = true.into();
                t
            })
            .collect();
        let n = q.len();
        if fresh.is_empty() {
            return None;
        }
        let was_last = index(plan) + 1 >= n;
        let e = QueueEdit {
            base: *rev,
            full: false,
            start: n,
            delete: 0,
            insert: fresh,
            index: None,
        };
        apply_edit(plan, rev, e).ok()?;
        Some((n, was_last))
    }

    // again: adres grającego utworu przy powtórce, żeby przejście czytało już pobrany plik
    async fn start_index(i: usize, fade: f64, again: Option<String>) {
        let Some(id) = h(|h| track_id(&h.plan, i)) else {
            return;
        };
        let headless_at_start = is_headless();
        // crossfade przestawia zegar na nowy utwór, zanim dojdziemy do zapisu poprzedniego
        let listened = h(|h| h.heard);
        let manual_at_start = MANUAL.load(Ordering::SeqCst);
        let mut url = match again {
            Some(u) => Some(u),
            None => resolve(&id).await,
        };
        if url.is_none() {
            url = resolve(&id).await;
        }
        // okno wróciło, ktoś dał pauzę albo wybrał inny utwór w trakcie pobierania adresu: start grałby nie to, co UI
        let overtaken = || {
            (headless_at_start && !is_headless())
                || !driving()
                || MANUAL.load(Ordering::SeqCst) != manual_at_start
        };
        if overtaken() {
            // po wznowieniu przejście planuje się od nowa zamiast przepaść
            h(|h| h.fade_started_for = None);
            return;
        }
        if url.is_none() && !is_headless() {
            // okno ma zapasowe źródła (inne wydania utworu), więc porażkę oddajemy jemu
            let offset = h(|h| h.plan["offset"].as_u64().unwrap_or(0));
            if let Some(app) = engine().and_then(|e| e.app.clone()) {
                let _ = app.emit(
                    "zaudio-advance-failed",
                    serde_json::json!({ "index": offset + i as u64, "id": id }),
                );
            }
            return;
        }
        let replaced = url.is_some();
        let started = match url {
            Some(url) if fade > 0.0 => match crossfade(url.clone(), fade).await {
                Ok(_) => true,
                // twardy start po przerwanym przejściu grałby wbrew pauzie
                Err(_) if overtaken() => {
                    h(|h| h.fade_started_for = None);
                    return;
                }
                Err(_) => {
                    run_cmd(Cmd::SetSrc { url });
                    play().await.is_ok()
                }
            },
            Some(url) => {
                run_cmd(Cmd::SetSrc { url });
                play().await.is_ok()
            }
            None => {
                crate::diag::warn(format!("[zaudio] headless: no stream for {id}, skipping"));
                false
            }
        };
        if started {
            ERR_STREAK.store(0, Ordering::SeqCst);
            mark_started(i, listened);
            return;
        }
        // bez sieci padłby i następny, więc utwór czeka na miejscu; ogon poprzedniego bez nowego adresu dogra do końca
        if is_headless() && !reachable().await {
            if !overtaken() && (replaced || snapshot().paused) {
                resume_when_online(i, None);
            }
            return;
        }
        // po trzech porażkach z rzędu stajemy, zamiast przewijać kolejkę
        if ERR_STREAK.fetch_add(1, Ordering::SeqCst) >= 3 {
            save_state();
            announce(false);
            return;
        }
        if let Some(n) = h(|h| {
            h.plan["index"] = Value::from(i as u64);
            next_index(&h.plan)
        }) {
            if n != i {
                Box::pin(start_index(n, 0.0, None)).await;
            }
        }
    }

    fn spawn_once(f: impl std::future::Future<Output = ()> + Send + 'static) {
        if h(|h| std::mem::replace(&mut h.busy, true)) {
            return;
        }
        tauri::async_runtime::spawn(async move {
            f.await;
            h(|h| h.busy = false);
        });
    }

    // przenikanie mogło ruszyć, zanim przyszedł adres; następny tick spróbuje jeszcze raz
    fn preroll_or_retry(url: &str, lead: bool, next: usize) {
        if !preroll(url, lead) {
            h(|h| {
                if h.prefetched_for == Some(next) {
                    h.prefetched_for = None;
                }
            });
        }
    }

    pub fn on_tick(s: &Snapshot) {
        h(|h| {
            let wall = h.tick_at.map_or(0.0, |at| at.elapsed().as_secs_f64());
            if !s.paused {
                h.heard += heard_step(h.cur_t, s.t, wall);
            }
            h.cur_t = s.t;
            h.tick_at = Some(std::time::Instant::now());
        });
        // przy otwartym oknie wyłącznik czasowy, SponsorBlock i reszta wtyczek działają w JS
        if is_headless() {
            now_playing(false);
            match plugins::tick(s) {
                Some(plugins::Act::Seek(t)) => return seek_to(t),
                Some(plugins::Act::Next) => return action("next"),
                Some(plugins::Act::Pause) => {
                    run_cmd(Cmd::Pause);
                    save_state();
                    announce(false);
                    return;
                }
                None => {}
            }
        }
        // pętla A-B przy końcu utworu nie może zostać przerwana przejściem do następnego
        if s.paused || with(|st| st.ab.is_some()).unwrap_or(false) {
            return;
        }
        // stop po tym utworze: przejście nie może zacząć następnego przed końcem
        if plugins::sleep_holds(at_queue_end()) {
            return;
        }
        let Some(d) = s.d else { return };
        let (cf, gapless, loop_one, cur, next, fade_for, pre_for, tail) = h(|h| {
            (
                h.plan["crossfade"].as_f64().unwrap_or(0.0),
                h.plan["gapless"].as_bool().unwrap_or(false),
                loop_mode(&h.plan) == "one",
                index(&h.plan),
                next_index(&h.plan),
                h.fade_started_for,
                h.prefetched_for,
                h.tail,
            )
        });
        // bit-perfect nie miesza dwóch utworów, więc zamiast przenikania przejście zszywa je bez przerwy
        let (cf, gapless) = if exclusive::active() {
            (0.0, gapless || cf > 0.0)
        } else {
            (cf, gapless)
        };
        // powtórka utworu to też przejście: crossfade albo gapless w samego siebie
        let Some(next) = (if loop_one { Some(cur) } else { next }) else {
            return;
        };
        // bez crossfade zszywa każde przejście; z nim tylko album, a dopięte po nim radio dostaje crossfade
        let gapless = gapless
            && (cf <= 0.0 || !h(|h| other_album(&h.plan["queue"][cur], &h.plan["queue"][next])));
        let fading = cf > 0.0 && !gapless;
        let trim = decode::TRIM_TAILS.load(Ordering::Relaxed);
        // zwykłą powtórkę bez przenikania robi seek w on_ended, więc nie ma czego wczytywać
        if loop_one && !fading && !gapless && !trim {
            return;
        }
        let rate = with(|st| st.rate).unwrap_or(1.0).max(0.1);
        let key = (cur, fading, trim);
        let known_end = tail.filter(|t| t.0 == key).and_then(|t| t.1);
        let end = known_end.filter(|e| *e > 0.0).map_or(d, |e| e.min(d));
        // czas ścienny: przy 2× prędkości 6 s utworu mija w 3 s, a crossfade liczy się w sekundach zegara
        let remaining = (end - s.t) / rate;
        if (fading || trim) && d - s.t < cf + 25.0 && tail.map(|t| t.0) != Some(key) {
            h(|h| h.tail = Some((key, None)));
            let src = s.src.clone();
            tauri::async_runtime::spawn(async move {
                let end = tail_end(src, d, fading, trim).await;
                h(|h| {
                    if h.tail.is_some_and(|t| t.0 == key) {
                        h.tail = Some((key, end));
                    }
                });
            });
        }
        let again = Some(s.src.clone()).filter(|u| loop_one && !u.is_empty());
        let lead = if fading { cf + 20.0 } else { 12.0 };
        // w trakcie przenikania drugi deck jest zajęty i preroll by przepadł, więc czekamy na jego koniec
        let busy = with(|st| st.fading).unwrap_or(false);
        if remaining < lead && pre_for != Some(next) && !busy {
            h(|h| h.prefetched_for = Some(next));
            if let Some(u) = &again {
                preroll_or_retry(u, fading, next);
            } else if let Some(id) = h(|h| track_id(&h.plan, next)) {
                tauri::async_runtime::spawn(async move {
                    // przejście bez wczytanego decku startuje z opóźnieniem i ucina koniec poprzedniego
                    if let Some(u) = resolve(&id).await {
                        preroll_or_retry(&u, fading, next);
                    }
                });
            }
        }
        let next_d = h(|h| h.plan["queue"][next]["durationSec"].as_f64());
        let cap = fade_cap(cf, d / rate, next_d.map(|n| n / rate));
        let automix = fading && h(|h| h.plan["automix"].as_bool().unwrap_or(false));
        let cap = if automix && d - s.t < cf + 25.0 {
            automix_cap(cap, rate, end, d, &s.src, next)
        } else {
            cap
        };
        // cichy ogon bez crossfade (album bez przerw, zwykłe przejście) kończy szybkie cięcie tam, gdzie muzyka gaśnie
        let fade = if trim && !fading && end < d {
            (remaining <= 0.0).then_some(0.0)
        } else {
            auto_fade(cap, gapless, remaining)
        };
        if let Some(fade) = fade {
            if !s.crossfading && fade_for != Some(next) {
                h(|h| h.fade_started_for = Some(next));
                spawn_once(start_index(next, fade, again));
            }
        } else if automix
            && !s.crossfading
            && fade_for != Some(next)
            && remaining > cap
            && remaining - cap < 0.3
        {
            // tyknięcia co ~240 ms minęłyby uderzenie, więc start czeka na nie sam
            let (wait, t0) = (remaining - cap, s.t);
            h(|h| h.fade_started_for = Some(next));
            spawn_once(async move {
                tokio::time::sleep(Duration::from_secs_f64(wait)).await;
                let now = snapshot();
                if now.paused || (now.t - t0 - wait * rate).abs() > 0.3 {
                    h(|h| h.fade_started_for = None);
                    return;
                }
                start_index(next, cap, again).await
            });
        }
    }

    /// Automix: przejście w pełnych taktach od uderzenia; dopóki tempo końcówki nie jest znane, zostaje zwykłe.
    fn automix_cap(cap: f64, rate: f64, end: f64, d: f64, src: &str, next: usize) -> f64 {
        let (beats, next_bpm, entry) = h(|h| {
            (
                h.beats.clone(),
                h.next_bpm.clone(),
                h.plan["queue"][next].clone(),
            )
        });
        if beats.as_ref().map(|b| b.0.as_str()) != Some(src) {
            let src = src.to_string();
            h(|h| h.beats = Some((src.clone(), None)));
            tauri::async_runtime::spawn(async move {
                let from = (d - 30.0).max(0.0);
                let t = with_buf(src.clone(), move |buf| {
                    decode::tempo(buf, from, 30.0).ok().flatten()
                })
                .await;
                h(|h| {
                    if h.beats.as_ref().is_some_and(|b| b.0 == src) {
                        h.beats = Some((src, t));
                    }
                });
            });
            return cap;
        }
        let id = entry["id"].as_str().unwrap_or("").to_string();
        if !id.is_empty() && next_bpm.as_ref().map(|n| &n.0) != Some(&id) {
            h(|h| h.next_bpm = Some((id.clone(), None)));
            let dur = entry["durationSec"].as_f64().unwrap_or(0.0);
            let id = id.clone();
            tauri::async_runtime::spawn(async move {
                let bpm = super::feel(&id, dur, true, None)
                    .await
                    .ok()
                    .and_then(|f| f.bpm);
                h(|h| {
                    if h.next_bpm.as_ref().is_some_and(|n| n.0 == id) {
                        h.next_bpm = Some((id, bpm));
                    }
                });
            });
        }
        let Some(cur) = beats.and_then(|b| b.1) else {
            return cap;
        };
        let next_bpm = next_bpm.filter(|n| n.0 == id).and_then(|n| n.1);
        super::tempo::automix_fade(cap * rate, end, cur, next_bpm).map_or(cap, |f| f / rate)
    }

    /// Krótki utwór nie może być samym przenikaniem: najwyżej ćwierć długości bieżącego i następnego.
    pub fn fade_cap(cf: f64, cur: f64, next: Option<f64>) -> f64 {
        let c = cf.min(cur / 4.0);
        next.filter(|n| *n > 0.0).map_or(c, |n| c.min(n / 4.0))
    }

    /// Kiedy i jak długo przenikać: album bez przerw zszywa utwory w 80 ms, crossfade bierze resztę utworu.
    pub fn auto_fade(cf: f64, gapless: bool, remaining: f64) -> Option<f64> {
        if remaining.is_nan() || remaining <= 0.0 {
            return None;
        }
        if gapless {
            return (remaining <= 0.6 && remaining > 0.03).then_some(0.08);
        }
        (cf > 0.0 && remaining <= cf && remaining > 0.35).then_some(remaining.max(1.0))
    }

    static ERR_STREAK: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    // (utwór, start odtworzenia): świeży adres dostaje tylko pierwszy błąd danego odtworzenia, jak w oknie
    static RELOADED: Mutex<Option<(String, i64)>> = Mutex::new(None);
    static WAIT_GEN: AtomicU64 = AtomicU64::new(0);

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

    async fn reachable() -> bool {
        tauri::async_runtime::spawn_blocking(super::source::youtube_reachable)
            .await
            .unwrap_or(false)
    }

    fn still_on(i: usize, manual: u64) -> bool {
        is_headless() && MANUAL.load(Ordering::SeqCst) == manual && h(|h| index(&h.plan)) == i
    }

    /// Jak okno po zerwanym strumieniu: świeży adres i ta sama sekunda, bez sieci czekanie, a dopiero potem następny.
    async fn recover(i: usize, t: f64, fresh: bool) {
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

    async fn resume_at(i: usize, t: f64, manual: u64) -> bool {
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
    fn resume_when_online(i: usize, at: Option<f64>) {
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
                    WAIT_GEN.load(Ordering::SeqCst) == gen
                        && still_on(i, manual)
                        && snapshot().paused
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

    /// Bez okna historię słuchania zapisuje Rust; przy oknie robi to JS przy zmianie utworu.
    fn log_current(listened: f64) {
        let track = h(|h| h.plan["queue"][index(&h.plan)].clone());
        let s = |k: &str| track[k].as_str().unwrap_or("").to_string();
        if plugins::keeps_history() {
            let _ = crate::db::log_play(&crate::db::PlayIn {
                video_id: s("id"),
                title: s("title"),
                artist: s("artist"),
                album: track["album"].as_str().map(String::from),
                duration: track["durationSec"].as_f64(),
                listened,
                at: Some(h(|h| h.started_ms)).filter(|&t| t > 0),
            });
        }
        h(|h| {
            h.cur_t = 0.0;
            h.heard = 0.0;
            h.tick_at = None;
            h.started_ms = crate::db::now_ms();
        });
    }

    /// Skok dalej, niż zdążyłoby zagrać 2× szybciej od poprzedniego odczytu (+1 s zapasu), to przewinięcie.
    pub(super) fn heard_step(prev: f64, t: f64, wall_secs: f64) -> f64 {
        (t - prev).min(wall_secs * 2.0 + 1.0).max(0.0)
    }

    pub fn on_ended() {
        ERR_STREAK.store(0, Ordering::SeqCst);
        if is_headless() {
            log_current(h(|h| h.heard));
        }
        let (loop_one, next) = h(|h| (loop_mode(&h.plan) == "one", next_index(&h.plan)));
        if plugins::stop_here(at_queue_end()) {
            save_state();
            announce(false);
            return;
        }
        if loop_one {
            run_cmd(Cmd::Seek { t: 0.0 });
            tauri::async_runtime::spawn(async {
                let _ = play().await;
                now_playing(true);
            });
            return;
        }
        match next {
            Some(n) => spawn_once(start_index(n, 0.0, None)),
            None => {
                save_state();
                announce(false);
            }
        }
    }

    pub fn action(action: &str) {
        if cast_action(action) {
            return;
        }
        match action {
            "toggle-play" => {
                if snapshot().paused {
                    if !snapshot().has_source {
                        // podwójne kliknięcie nie może uruchomić dwóch startów naraz
                        let i = h(|h| index(&h.plan));
                        spawn_once(async move {
                            start_index(i, 0.0, None).await;
                            save_state();
                            announce(!snapshot().paused);
                        });
                    } else {
                        tauri::async_runtime::spawn(async {
                            // zerwany strumień nie ruszy z tego samego adresu: świeży i ta sama sekunda
                            if play().await.is_err() {
                                let (i, t) = h(|h| (index(&h.plan), h.cur_t));
                                return spawn_once(recover(i, t, true));
                            }
                            save_state();
                            announce(true);
                        });
                    }
                } else {
                    run_cmd(Cmd::Pause);
                    save_state();
                    announce(false);
                }
            }
            "next" => {
                if let Some(n) = h(|h| next_index(&h.plan)) {
                    play_at(n);
                }
            }
            "prev" => {
                if snapshot().t > 3.0 {
                    seek_to(0.0);
                } else if let Some(p) = h(|h| prev_index(&h.plan)) {
                    play_at(p);
                }
            }
            "seek-forward" => {
                let s = snapshot();
                seek_to(s.d.map_or(s.t + 10.0, |d| (s.t + 10.0).min(d)));
            }
            "seek-back" => seek_to((snapshot().t - 10.0).max(0.0)),
            // skróty głośności działają w zasobniku tak samo jak przy otwartym oknie, krok 5%
            "volume-up" | "volume-down" => {
                let step = if action == "volume-up" { 0.05 } else { -0.05 };
                let v = with(|st| st.master).unwrap_or(0.8);
                run_cmd(Cmd::Volume {
                    v: (v + step).clamp(0.0, 1.0),
                });
            }
            "mute" => {
                let m = with(|st| st.muted).unwrap_or(false);
                run_cmd(Cmd::Muted { m: !m });
            }
            _ => {
                if let Some(t) = action
                    .strip_prefix("seek:")
                    .and_then(|v| v.parse::<f64>().ok())
                {
                    if t.is_finite() && t >= 0.0 {
                        seek_to(t);
                    }
                } else if let Some(v) = action
                    .strip_prefix("volume:")
                    .and_then(|v| v.parse::<f64>().ok())
                {
                    run_cmd(Cmd::Volume {
                        v: v.clamp(0.0, 1.0),
                    });
                    media_meta(!snapshot().paused);
                } else if let Some(m) = action.strip_prefix("loop:") {
                    // okno odbudowane z zasobnika czyta tryb z planu, więc zmiana z panelu przetrwa
                    h(|h| {
                        if let Some(o) = h.plan.as_object_mut() {
                            o.insert("loopMode".into(), m.into());
                        }
                    });
                    media_meta(!snapshot().paused);
                } else if let Some(app) = engine().and_then(|e| e.app.clone()) {
                    // polubienie potrzebuje konta z JS, a tasowanie kolejki żyje we frontendzie
                    crate::windows::wake_for(&app, "zenith-tray-action", action);
                }
            }
        }
    }

    fn play_at(i: usize) {
        if crate::cast::live().is_some() {
            cast_at(i);
            return;
        }
        let cf = h(|h| h.plan["crossfade"].as_f64().unwrap_or(0.0));
        spawn_once(start_index(
            i,
            if snapshot().has_source { cf } else { 0.0 },
            None,
        ));
    }

    static CAST_DONE: AtomicBool = AtomicBool::new(false);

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

    fn cast_at(i: usize) {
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
    fn cast_action(action: &str) -> bool {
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

    pub fn plan_value(key: &str) -> Value {
        h(|h| h.plan[key].clone())
    }

    /// Stan dla pilota w telefonie, gdy okna nie ma: ten sam kształt, który wysyła okno.
    pub fn remote_state() -> Value {
        let mut v = h(|h| remote_view(&h.plan));
        if let Some(c) = crate::cast::live() {
            v["isPlaying"] = (c.player == "PLAYING" || c.player == "BUFFERING").into();
            v["position"] = c.time.into();
            v["duration"] = c.duration.into();
            v["volume"] = c.volume.into();
            v["muted"] = c.muted.into();
            v["sleepLeft"] = plugins::sleep_left().into();
            return v;
        }
        let s = snapshot();
        v["isPlaying"] = (!s.paused && s.has_source).into();
        v["position"] = s.t.into();
        v["duration"] = s.d.unwrap_or(0.0).into();
        v["volume"] = with(|st| st.master).unwrap_or(0.8).into();
        v["muted"] = s.muted.into();
        v["sleepLeft"] = plugins::sleep_left().into();
        v
    }

    /// Bieżący utwór, kilka następnych i sekunda do przekazania na inny komputer; None, gdy kolejka jest pusta.
    pub fn handoff_view(next: usize) -> Option<Value> {
        let (track, rest) = h(|h| {
            let q = h.plan["queue"].as_array()?;
            let i = index(&h.plan);
            let rest: Vec<Value> = q.iter().skip(i + 1).take(next * 2).cloned().collect();
            Some((q.get(i)?.clone(), rest))
        })?;
        let st = remote_state();
        Some(serde_json::json!({ "track": track, "next": rest, "position": st["position"] }))
    }

    /// Część z planu: bieżący utwór z dużą okładką i okno 300 utworów kolejki wokół niego, jak w oknie.
    pub fn remote_view(plan: &Value) -> Value {
        let small = |t: &Value| {
            let cover = t["coverSmall"].as_str().or(t["cover"].as_str());
            serde_json::json!({ "id": t["id"], "title": t["title"], "artist": t["artist"], "cover": cover.unwrap_or("") })
        };
        let q = plan["queue"].as_array().map(Vec::as_slice).unwrap_or(&[]);
        let i = index(plan);
        let start = if q.len() > 300 {
            i.saturating_sub(50).min(q.len() - 300)
        } else {
            0
        };
        let track = q.get(i).filter(|t| t.is_object()).map(|t| {
            let mut r = small(t);
            r["cover"] = t["coverLarge"]
                .as_str()
                .or(t["cover"].as_str())
                .unwrap_or("")
                .into();
            r
        });
        serde_json::json!({
            "type": "state",
            "track": track,
            "isPlaying": false,
            "position": 0.0,
            "duration": 0.0,
            "volume": 0.8,
            "muted": false,
            "liked": false,
            "shuffle": plan["shuffle"].as_bool().unwrap_or(false),
            "queue": q.iter().skip(start).take(300).map(small).collect::<Vec<_>>(),
            "queueOffset": start,
            "queueIndex": i,
            "sleepLeft": 0,
        })
    }

    // id chroni przed skokiem w zły utwór, gdy kolejka zmieniła się, zanim telefon dostał stan
    pub fn jump_target(q: &[Value], at: Option<usize>, id: Option<&str>) -> Option<usize> {
        match (at, id) {
            (Some(i), Some(id)) if q.get(i).and_then(|t| t["id"].as_str()) == Some(id) => Some(i),
            (_, Some(id)) => q.iter().position(|t| t["id"].as_str() == Some(id)),
            (Some(i), None) => (i < q.len()).then_some(i),
            _ => None,
        }
    }

    // pusta kolejka nie ma „po bieżącym”, więc utwór staje się jedynym i zaczyna grać, jak w oknie
    // jak w oknie: przywrócona kolejka bez wczytanego utworu dostaje dopisany utwór, zamiast zniknąć
    pub fn insert_edit(plan: &Value, rev: u64, track: Value, next: bool) -> QueueEdit {
        let n = queue_len(plan);
        let after = (index(plan) + 1).min(n);
        // jak w oknie: dołożone grają przed resztą źródła, w kolejności dokładania
        let end = (after..n).find(|&i| plan["queue"][i]["added"] != true);
        QueueEdit {
            base: rev,
            full: false,
            start: if next { after } else { end.unwrap_or(n) },
            delete: 0,
            insert: vec![track],
            index: (n == 0).then_some(0),
        }
    }

    fn insert_track(t: &Value, next: bool) {
        let track = serde_json::json!({
            "id": t["id"], "type": "track", "title": t["title"], "artist": t["artist"],
            "cover": t["cover"], "coverSmall": t["cover"], "coverLarge": t["cover"],
            "added": true,
        });
        let (empty, ok) = h(|h| {
            let empty = queue_len(&h.plan) == 0;
            let e = insert_edit(&h.plan, h.queue_rev, track, next);
            let ok = apply_edit(&mut h.plan, &mut h.queue_rev, e).is_ok();
            if ok {
                h.fade_started_for = None;
                h.prefetched_for = None;
                h.tail = None;
            }
            (empty, ok)
        });
        save_state();
        if empty && ok {
            spawn_once(async {
                start_index(0, 0.0, None).await;
                save_state();
                announce(true);
            });
        }
    }

    /// Stan dla lokalnego API: utwór z planu i zegar silnika, z oknem i bez niego.
    pub fn api_state() -> Value {
        let (track, i, n) = h(|h| {
            let i = index(&h.plan);
            (h.plan["queue"][i].clone(), i, queue_len(&h.plan))
        });
        let s = snapshot();
        let cover = track["coverLarge"].as_str().or(track["cover"].as_str());
        serde_json::json!({
            "track": track.is_object().then(|| serde_json::json!({
                "id": track["id"], "title": track["title"], "artist": track["artist"],
                "album": track["album"], "cover": cover,
            })),
            "position": s.t,
            "duration": s.d,
            "playing": !s.paused && s.has_source,
            "muted": s.muted,
            "volume": with(|st| st.master).unwrap_or(0.8),
            "index": i,
            "queueLength": n,
        })
    }

    /// Komendy pilota, wtyczek i lokalnego API bez okna; polubienie, tasowanie i „graj teraz” potrzebują okna, więc false.
    pub fn api_command(c: &Value) -> bool {
        let v = c["value"].as_f64().unwrap_or(0.0);
        let paused = match crate::cast::live() {
            Some(c) => c.player != "PLAYING" && c.player != "BUFFERING",
            None => snapshot().paused,
        };
        match c["cmd"].as_str().unwrap_or("") {
            "toggle" => action("toggle-play"),
            "play" | "pause" => {
                if paused == (c["cmd"] == "play") {
                    action("toggle-play");
                }
            }
            "next" => action("next"),
            "prev" => action("prev"),
            "mute" => action("mute"),
            "seek" if crate::cast::live().is_some() => action(&format!("seek:{v}")),
            "seek" => seek_to(snapshot().d.map_or(v, |d| v.min(d))),
            "volume" if crate::cast::live().is_some() => action(&format!("volume:{v}")),
            "volume" => {
                run_cmd(Cmd::Volume {
                    v: v.clamp(0.0, 1.0),
                });
            }
            "loop" => {
                let next = match h(|h| h.plan["loopMode"].as_str().map(str::to_string)).as_deref() {
                    Some("all") => "one",
                    Some("one") => "off",
                    _ => "all",
                };
                action(&format!("loop:{next}"));
            }
            "jump" => {
                let at = c["index"].as_u64().map(|i| i as usize);
                let i = h(|h| jump_target(h.plan["queue"].as_array()?, at, c["id"].as_str()));
                if let Some(i) = i {
                    play_at(i);
                }
            }
            "addTrack" | "playNextTrack" => insert_track(&c["track"], c["cmd"] == "playNextTrack"),
            _ => return false,
        }
        crate::remote::publish_headless();
        true
    }

    // pasek i tekst w mini liczą czas od ostatniego wpisu, więc po skoku muszą go dostać od razu
    fn seek_to(t: f64) {
        plugins::on_seek(t);
        run_cmd(Cmd::Seek { t });
        save_state();
        announce(!snapshot().paused);
    }

    // pauza bez polecenia użytkownika (uśpienie, zniknięte wyjście) dotyczy grania na komputerze, nie telewizora
    pub fn pause_local() {
        if !available() || snapshot().paused {
            return;
        }
        run_cmd(Cmd::Pause);
        if is_headless() {
            save_state();
            announce(false);
        }
    }

    fn announce(playing: bool) {
        if !is_headless() {
            return;
        }
        crate::remote::publish_headless();
        crate::room::broadcast_headless(&api_state());
        plugins::play_state(playing);
        discord_presence(playing);
        media_meta(playing);
        now_playing(true);
    }

    // bez okna nikt inny nie powie panelowi multimediów systemu, że gra już następny utwór
    fn media_meta(playing: bool) {
        let (on, track, mode, shuffle) = h(|h| {
            (
                h.plan["mediaSession"].as_bool().unwrap_or(false),
                h.plan["queue"][index(&h.plan)].clone(),
                loop_mode(&h.plan),
                h.plan["shuffle"].as_bool(),
            )
        });
        let Some(app) = engine().and_then(|e| e.app.clone()) else {
            return;
        };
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
            app,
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

    fn discord_presence(playing: bool) {
        let (cid, track, context, paused_text) = h(|h| {
            (
                h.plan["discordClientId"].as_str().map(String::from),
                h.plan["queue"][index(&h.plan)].clone(),
                h.plan["playingFrom"].as_str().map(String::from),
                h.plan["discordPaused"].as_str().map(String::from),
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
            paused_text,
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

    // zapis stanu przychodzi z kilku wątków, a take_restore przepisuje plik; jedna blokada na oba
    static STATE_SAVE: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn state_path() -> Option<std::path::PathBuf> {
        let e = engine()?;
        let dir = e.app.as_ref()?.path().app_data_dir().ok()?;
        let _ = std::fs::create_dir_all(&dir);
        Some(dir.join("headless_state.json"))
    }

    pub fn save_state() {
        let Some(p) = state_path() else { return };
        // blokada już przed migawką, bo take_restore wpadał między nią a zapis i wracało stare „ext”
        let _g = STATE_SAVE.lock().unwrap_or_else(|e| e.into_inner());
        let s = snapshot();
        #[derive(serde::Serialize)]
        #[serde(rename_all = "camelCase")]
        struct Saved<'a> {
            plan: &'a Value,
            progress: f64,
            was_playing: bool,
            moved: bool,
            ext: Value,
            saved_at: u64,
        }
        let ext = plugins::persist();
        let saved_at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        // z pożyczonego planu, bo json! kopiował całą kolejkę (kilka MB) przy każdym seeku i utworze w zasobniku
        let bytes = h(|h| {
            serde_json::to_vec(&Saved {
                plan: &h.plan,
                progress: s.t,
                was_playing: !s.paused,
                moved: h.moved,
                ext,
                saved_at,
            })
        });
        let Ok(bytes) = bytes else { return };
        if let Err(e) = crate::fsx::write_atomic(&p, bytes) {
            crate::diag::warn(format!("[zenith] engine state not saved: {e}"));
        }
    }

    /// Pozycja przed historią: zapis odtworzenia zeruje licznik bieżącego utworu.
    pub fn save_on_quit() {
        save_state();
        log_current(h(|h| h.heard));
    }

    /// Zapisany stan i liczniki; te od razu wypadają z pliku, żeby nie liczyć ich drugi raz.
    pub(super) fn read_saved(p: &std::path::Path) -> (Value, Option<Value>) {
        let mut disk = std::fs::read_to_string(p)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or(Value::Null);
        let ext = disk.as_object_mut().and_then(|o| o.remove("ext"));
        if ext.is_some() {
            let _ = crate::fsx::write_atomic(p, disk.to_string());
        }
        (disk, ext)
    }

    pub fn take_restore(s: Snapshot) -> Value {
        let (disk, ext) = {
            // wszystko pod blokadą zapisu, inaczej liczniki oddane oknu wracały jeszcze raz do pliku
            let _g = STATE_SAVE.lock().unwrap_or_else(|e| e.into_inner());
            let (disk, saved) = state_path().map(|p| read_saved(&p)).unwrap_or_default();
            // te z pliku liczą się tylko po starcie aplikacji
            (disk, plugins::take().or(saved))
        };
        h(|h| {
            serde_json::json!({
                "plan": h.plan,
                "moved": std::mem::replace(&mut h.moved, false),
                "pending": h.busy,
                "volume": with(|st| st.master),
                "snap": s,
                "disk": disk,
                "ext": ext,
            })
        })
    }
}

#[cfg(test)]
mod fade_tests {
    use super::headless::{
        append_radio, apply_edit, auto_fade, cast_toggle, insert_edit, jump_target, read_saved,
        remote_view, QueueEdit,
    };

    #[test]
    fn saved_counters_are_taken_once_and_a_cut_off_file_is_an_empty_state() {
        use serde_json::{json, Value};
        let p = std::env::temp_dir().join(format!("zenith-state-{}.json", std::process::id()));
        let full = json!({ "plan": { "index": 2 }, "progress": 41.5, "ext": { "plays": 3 } });
        std::fs::write(&p, full.to_string()).unwrap();
        let rest = json!({ "plan": { "index": 2 }, "progress": 41.5 });
        assert_eq!(read_saved(&p), (rest.clone(), Some(json!({ "plays": 3 }))));
        assert_eq!(read_saved(&p), (rest, None));
        let text = full.to_string();
        std::fs::write(&p, &text[..text.len() / 2]).unwrap();
        assert_eq!(read_saved(&p), (Value::Null, None));
        std::fs::remove_file(&p).unwrap();
        assert_eq!(read_saved(&p), (Value::Null, None));
    }

    #[test]
    fn a_phone_add_extends_a_restored_queue_instead_of_replacing_it() {
        use serde_json::{json, Value};
        let ids = |p: &Value| -> Vec<String> {
            p["queue"]
                .as_array()
                .unwrap()
                .iter()
                .map(|t| t["id"].as_str().unwrap().to_string())
                .collect()
        };
        let mut plan = json!({ "queue": [{"id": "a"}, {"id": "b"}, {"id": "c"}], "index": 1 });
        let mut rev = 4;
        for (id, next) in [("x", false), ("z", false), ("y", true)] {
            let e = insert_edit(&plan, rev, json!({"id": id, "added": true}), next);
            assert!(apply_edit(&mut plan, &mut rev, e).is_ok());
        }
        assert_eq!(ids(&plan), ["a", "b", "y", "x", "z", "c"]);
        assert_eq!(plan["index"], 1);

        let (mut empty, mut rev) = (Value::Null, 0);
        let e = insert_edit(&empty, rev, json!({"id": "z"}), true);
        assert!(apply_edit(&mut empty, &mut rev, e).is_ok());
        assert_eq!(
            (ids(&empty), empty["index"].as_u64()),
            (vec!["z".into()], Some(0))
        );
    }

    #[test]
    fn play_on_a_tv_that_finished_loads_the_track_again() {
        assert_eq!(cast_toggle("PLAYING"), "pause");
        assert_eq!(cast_toggle("BUFFERING"), "pause");
        assert_eq!(cast_toggle("PAUSED"), "play");
        // po FINISHED albo błędzie odbiornik odrzuca PLAY, bo nie ma już sesji multimediów
        assert_eq!(cast_toggle("IDLE"), "load");
        assert_eq!(cast_toggle(""), "load");
    }

    #[test]
    fn radio_appends_only_new_songs_and_only_to_the_queue_it_was_asked_for() {
        use serde_json::json;
        let mut plan = json!({ "queue": [{"id": "a"}, {"id": "b"}], "index": 1 });
        let mut rev = 3;
        let more = vec![json!({"id": "a"}), json!({"id": "c"}), json!({"id": "d"})];
        assert_eq!(
            append_radio(&mut plan, &mut rev, "b", more.clone()),
            Some((2, true))
        );
        assert_eq!(plan["queue"].as_array().unwrap().len(), 4);
        assert_eq!(
            (plan["queue"][2]["id"].as_str(), rev, plan["index"].as_u64()),
            (Some("c"), 4, Some(1))
        );
        assert_eq!(plan["queue"][2]["similar"], true);
        assert_eq!(
            append_radio(&mut plan, &mut rev, "gone", more.clone()),
            None
        );
        assert_eq!(append_radio(&mut plan, &mut rev, "b", more), None);
        assert_eq!(rev, 4);
    }

    #[test]
    fn the_phone_sees_a_300_track_window_around_the_current_song_and_jumps_by_id() {
        use serde_json::json;
        let q: Vec<_> = (0..400)
            .map(|i| json!({"id": format!("t{i}"), "title": "x", "cover": "s", "coverLarge": "L"}))
            .collect();
        let v = remote_view(&json!({ "queue": q, "index": 360, "shuffle": true }));
        assert!(v.to_string().starts_with(r#"{"type":"state""#));
        assert_eq!(
            (v["queueOffset"].as_u64(), v["queueIndex"].as_u64()),
            (Some(100), Some(360))
        );
        assert_eq!(v["queue"].as_array().unwrap().len(), 300);
        assert_eq!(
            (v["track"]["id"].as_str(), v["track"]["cover"].as_str()),
            (Some("t360"), Some("L"))
        );
        assert_eq!(v["queue"][0]["cover"], "s");
        assert!(remote_view(&json!({}))["track"].is_null());

        assert_eq!(jump_target(&q, Some(5), Some("t5")), Some(5));
        assert_eq!(jump_target(&q, Some(5), Some("t9")), Some(9));
        assert_eq!(jump_target(&q, Some(5), Some("gone")), None);
        assert_eq!(jump_target(&q, Some(400), None), None);
    }

    #[test]
    fn queue_edits_splice_shift_the_current_track_and_reject_stale_bases() {
        use serde_json::{json, Value};
        let t = |id: &str| json!({"id": id});
        let ids = |p: &Value| -> Vec<String> {
            p["queue"]
                .as_array()
                .unwrap()
                .iter()
                .map(|t| t["id"].as_str().unwrap().to_string())
                .collect()
        };
        let edit = |base, full, start, delete, insert: Vec<Value>, index| QueueEdit {
            base,
            full,
            start,
            delete,
            insert,
            index,
        };
        let index = |p: &Value| p["index"].as_u64().unwrap() as usize;
        let (mut plan, mut rev) = (Value::Null, 0u64);
        assert_eq!(
            apply_edit(
                &mut plan,
                &mut rev,
                edit(9, true, 0, 0, vec![t("a"), t("b"), t("c")], Some(1))
            ),
            Ok((1, true))
        );
        assert_eq!(ids(&plan), ["a", "b", "c"]);
        // dwa utwory wstawione przed bieżącym przesuwają go o dwa
        assert_eq!(
            apply_edit(
                &mut plan,
                &mut rev,
                edit(1, false, 0, 0, vec![t("x"), t("y")], None)
            ),
            Ok((2, true))
        );
        assert_eq!(
            (ids(&plan), index(&plan)),
            (
                vec!["x".into(), "y".into(), "a".into(), "b".into(), "c".into()],
                3
            )
        );
        // dopisanie na końcu nie rusza bieżącego, więc przygotowane przejście zostaje
        assert_eq!(
            apply_edit(
                &mut plan,
                &mut rev,
                edit(2, false, 5, 0, vec![t("z")], None)
            ),
            Ok((3, true))
        );
        assert_eq!(index(&plan), 3);
        // sam skok nie zmienia wersji listy
        assert_eq!(
            apply_edit(&mut plan, &mut rev, edit(3, false, 0, 0, vec![], Some(5))),
            Ok((3, true))
        );
        assert_eq!(
            apply_edit(&mut plan, &mut rev, edit(3, false, 0, 0, vec![], None)),
            Ok((3, false))
        );
        // stara baza: okno musi wysłać całość
        assert_eq!(
            apply_edit(&mut plan, &mut rev, edit(1, false, 0, 1, vec![], None)),
            Err(3)
        );
        assert_eq!(ids(&plan).len(), 6);
        // usunięcie bieżącego zostawia indeks w zakresie
        assert_eq!(
            apply_edit(&mut plan, &mut rev, edit(3, false, 4, 99, vec![], None)),
            Ok((4, true))
        );
        assert_eq!((ids(&plan).len(), index(&plan)), (4, 3));
    }

    #[test]
    fn crossfade_starts_inside_the_window_and_takes_the_rest() {
        assert_eq!(auto_fade(6.0, false, 7.0), None);
        assert_eq!(auto_fade(6.0, false, 5.0), Some(5.0));
        assert_eq!(auto_fade(6.0, false, 0.6), Some(1.0));
        assert_eq!(auto_fade(6.0, false, 0.3), None);
        assert_eq!(auto_fade(0.0, false, 2.0), None);
    }

    #[test]
    fn short_tracks_keep_most_of_their_time_at_full_volume() {
        use super::headless::fade_cap;
        assert_eq!(fade_cap(6.0, 200.0, Some(180.0)), 6.0);
        assert_eq!(fade_cap(12.0, 20.0, None), 5.0);
        assert_eq!(fade_cap(12.0, 200.0, Some(8.0)), 2.0);
        assert_eq!(
            fade_cap(6.0, 200.0, Some(0.0)),
            6.0,
            "unknown length is not zero"
        );
        assert_eq!(fade_cap(0.0, 200.0, None), 0.0);
        assert_eq!(auto_fade(fade_cap(12.0, 8.0, None), false, 5.0), None);
        assert_eq!(auto_fade(fade_cap(12.0, 8.0, None), false, 1.5), Some(1.5));
    }

    #[test]
    fn fade_never_outlasts_the_outgoing_track() {
        use super::fade_len;
        assert_eq!(fade_len(6.0, Some(f64::INFINITY)), 6.0);
        assert_eq!(
            fade_len(6.0, Some(2.5)),
            2.5,
            "late start fits what is left"
        );
        assert_eq!(fade_len(1.0, Some(0.6)), 0.6);
        assert_eq!(fade_len(6.0, Some(0.02)), 0.18, "still a ramp, no click");
        assert_eq!(fade_len(6.0, None), 0.18, "after silence no slow creep in");
    }

    #[test]
    fn trim_tails_switch_comes_from_the_window() {
        let cmd: super::Cmd =
            serde_json::from_value(serde_json::json!({ "op": "trimTails", "on": true })).unwrap();
        assert!(matches!(cmd, super::Cmd::TrimTails { on: true }));
    }

    #[test]
    fn gapless_album_stitches_at_the_very_end() {
        assert_eq!(auto_fade(6.0, true, 5.0), None);
        assert_eq!(auto_fade(0.0, true, 0.5), Some(0.08));
        assert_eq!(auto_fade(0.0, true, 0.01), None);
    }

    #[test]
    fn radio_after_an_album_is_another_album() {
        use super::headless::other_album;
        use serde_json::json;
        let a = json!({ "album": "You Suffer", "albumId": "MPREb_1" });
        assert!(!other_album(
            &a,
            &json!({ "album": "You Suffer", "albumId": "MPREb_1" })
        ));
        assert!(other_album(
            &a,
            &json!({ "album": "FUTURE PAST", "albumId": "MPREb_2" })
        ));
        assert!(other_album(&a, &json!({ "album": "FUTURE PAST" })));
        assert!(!other_album(&a, &json!({ "title": "no album data" })));
        assert!(!other_album(&json!({}), &json!({ "album": "" })));
    }
}

#[cfg(test)]
mod ab_tests {
    use super::{ab_jump, ab_range};

    #[test]
    fn range_needs_b_after_a() {
        assert_eq!(ab_range(Some(10.0), Some(25.0)), Some((10.0, 25.0)));
        assert_eq!(ab_range(Some(10.0), Some(10.1)), None);
        assert_eq!(ab_range(Some(25.0), Some(10.0)), None);
        assert_eq!(ab_range(Some(10.0), None), None);
        assert_eq!(ab_range(Some(f64::NAN), Some(20.0)), None);
    }

    #[test]
    fn jumps_back_to_a_at_b() {
        let ab = Some((10.0, 25.0));
        assert_eq!(ab_jump(ab, 20.0), None);
        assert_eq!(ab_jump(ab, 24.98), Some(10.0));
        assert_eq!(ab_jump(ab, 40.0), Some(10.0));
        assert_eq!(ab_jump(None, 40.0), None);
    }
}

#[cfg(test)]
mod engine_tests {
    use super::*;

    #[test]
    fn a_seek_counts_only_what_could_have_played_since_the_last_tick() {
        assert_eq!(headless::heard_step(10.0, 10.5, 0.5), 0.5);
        assert_eq!(headless::heard_step(10.0, 230.0, 0.5), 2.0);
        assert_eq!(headless::heard_step(230.0, 5.0, 0.5), 0.0);
        assert_eq!(headless::heard_step(5.0, 65.0, 60.0), 60.0);
    }

    #[test]
    fn the_volume_slider_follows_the_cubic_curve() {
        assert_eq!(volume_gain(0.5), 0.125);
        assert_eq!(volume_gain(1.5), 1.0);
        assert_eq!(volume_gain(-0.2), 0.0);
    }

    fn url(name: &str) -> String {
        let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(name);
        format!("file://{}", p.display())
    }

    async fn until(secs: f64, f: impl Fn(&Snapshot) -> bool) -> Snapshot {
        let start = Instant::now();
        loop {
            let s = snapshot();
            if f(&s) || start.elapsed().as_secs_f64() > secs {
                return s;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    fn gains() -> (f64, f64) {
        with(|st| (st.decks[0].gain, st.decks[1].gain)).unwrap()
    }

    #[test]
    fn a_song_keeps_its_own_start_end_and_volume() {
        let tweak = |from, to, db| SongTweak { from, to, db }.checked();
        assert_eq!(tweak(-3.0, Some(0.5), 40.0), tweak(0.0, None, 12.0));
        assert_eq!(
            tweak(f64::NAN, Some(f64::INFINITY), f64::NAN),
            SongTweak::default()
        );
        let (tx, rx) = std::sync::mpsc::channel();
        let mut d = Deck::new(tx, Arc::new(DeckOut::default()));
        d.tweak = tweak(12.0, Some(90.0), -6.0);
        d.out.set_stop(d.tweak.to);
        (d.src, d.dur, d.ready) = ("https://x/a".into(), Some(200.0), 4);
        assert_eq!(dur_of(&d), Some(90.0));
        assert!((d.tweak.gain() - 0.501).abs() < 1e-3);
        let mut sent = |t: f64| {
            do_seek(&mut d, t, 1.0);
            match rx.try_recv().unwrap() {
                DecCmd::Seek { t, .. } => t,
                _ => unreachable!(),
            }
        };
        // powrót na początek zaczyna od wybranego miejsca, a każde inne miejsce zostaje dostępne
        assert_eq!([sent(0.0), sent(5.0), sent(40.0)], [12.0, 5.0, 40.0]);
    }

    #[test]
    fn only_the_untouched_original_is_shared_with_the_waveform_and_replays() {
        let (tx, _rx) = std::sync::mpsc::channel();
        let mut d = Deck::new(tx, Arc::new(DeckOut::default()));
        d.src = "https://x/a".into();
        assert!(d.holds("https://x/a") && !d.holds("https://x/b"));
        d.alt = true;
        assert!(
            !d.holds("https://x/a"),
            "the karaoke version is not the original"
        );
        d.alt = false;
        d.errored = true;
        assert!(!d.holds("https://x/a"));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn plays_seeks_loops_and_crossfades_end_to_end() {
        std::env::set_var("ZENITH_AUDIO_SINK", "fake");
        assert!(start(None).is_some());

        run_cmd(Cmd::SetSrc {
            url: url("tone.webm"),
        });
        assert!(wait_ready(5000).await);
        let s = play().await.unwrap();
        assert!(!s.paused);
        assert!((s.d.unwrap() - 3.0).abs() < 0.1, "{:?}", s.d);
        tokio::time::sleep(Duration::from_millis(600)).await;
        let t = snapshot().t;
        assert!(t > 0.35 && t < 0.9, "position moves in real time: {t}");
        let n = nerd(&s.src).expect("stats for the playing deck");
        assert_eq!((n.codec, n.sample_rate), (Some("opus"), Some(48000)));
        assert!(n.channels.is_some() && n.bitrate_kbps.is_some_and(|k| k > 0));
        assert_eq!(n.downloaded_pct, Some(100.0));
        assert!(nerd("").is_none());

        output::NO_DEVICE.store(true, Ordering::SeqCst);
        let s = until(1.0, |s| s.buffering).await;
        assert!(s.buffering, "no output device shows waiting");
        tokio::time::sleep(Duration::from_millis(400)).await;
        assert!(snapshot().buffering, "waiting holds instead of flapping");
        output::NO_DEVICE.store(false, Ordering::SeqCst);
        let s = until(1.0, |s| !s.buffering).await;
        assert!(!s.buffering && !s.paused, "device back resumes");
        assert_eq!(
            nerd(&s.src).map(|n| n.underruns),
            Some(0),
            "no device is not an underrun"
        );
        run_cmd(Cmd::Seek { t: 0.4 });

        // tak pauzuje uśpienie systemu i zniknięte wyjście
        headless::pause_local();
        assert!(snapshot().paused, "sleep pauses the engine");
        let a = snapshot().t;
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!((snapshot().t - a).abs() < 0.02, "paused position holds");
        play().await.unwrap();

        run_cmd(Cmd::Loop {
            a: Some(1.0),
            b: Some(1.6),
        });
        let mut wraps = 0;
        let mut last = snapshot().t;
        let start_t = Instant::now();
        while wraps < 2 && start_t.elapsed() < Duration::from_secs(5) {
            tokio::time::sleep(Duration::from_millis(30)).await;
            let t = snapshot().t;
            if t + 0.3 < last {
                wraps += 1;
                assert!((0.95..1.3).contains(&t), "wrapped to {t}");
            }
            last = t;
        }
        assert_eq!(wraps, 2, "A-B loop wraps twice");
        run_cmd(Cmd::Loop { a: None, b: None });

        run_cmd(Cmd::Rate { r: 2.0 });
        let a = snapshot().t;
        tokio::time::sleep(Duration::from_millis(400)).await;
        let moved = snapshot().t - a;
        assert!(moved > 0.55 && moved < 1.0, "double speed moved {moved}");
        run_cmd(Cmd::Rate { r: 1.0 });

        run_cmd(Cmd::Eq {
            bands: vec![6.0; 15],
            bass: 6.0,
        });
        run_cmd(Cmd::Eq {
            bands: vec![0.0; 15],
            bass: 0.0,
        });

        run_cmd(Cmd::Seek { t: 2.7 });
        let s = until(3.0, |s| s.ended).await;
        assert!(s.ended && s.paused, "track ends after seek near the end");
        assert!(s.t > 2.8, "{}", s.t);
        // nowe tempo albo tonacja po końcu nie może skasować końca, bo play zacząłby od ostatniej sekundy
        run_cmd(Cmd::Rate { r: 1.25 });
        run_cmd(Cmd::Pitch { semitones: 2.0 });
        assert!(snapshot().ended, "a finished track stays finished");
        run_cmd(Cmd::Rate { r: 1.0 });
        run_cmd(Cmd::Pitch { semitones: 0.0 });

        play().await.unwrap();
        let t = until(1.0, |s| s.t > 0.2).await.t;
        assert!(t < 1.0, "play after end restarts: {t}");

        assert!(preroll(&url("tone.m4a"), true));
        // pauza przed końcem utworu nie może zgubić wczytanego następnego
        run_cmd(Cmd::Pause);
        assert!(with(|st| st.decks[1 - st.active].src.ends_with("tone.m4a")).unwrap());
        play().await.unwrap();
        crossfade(url("tone.m4a"), 0.6).await.unwrap();
        let s = snapshot();
        assert!(s.crossfading && s.src.ends_with("tone.m4a"));
        tokio::time::sleep(Duration::from_millis(250)).await;
        let (g0, g1) = gains();
        assert!(
            g0 > 0.05 && g0 < 0.99 && g1 > 0.05 && g1 < 0.99,
            "mid fade {g0} {g1}"
        );
        let s = until(2.0, |s| !s.crossfading).await;
        assert!(!s.crossfading && !s.paused);
        let (g0, g1) = gains();
        assert!((g0 - 1.0).abs() < 1e-9 || (g1 - 1.0).abs() < 1e-9);
        assert!(with(|st| st.decks[1 - st.active].src.is_empty()).unwrap());

        crossfade(url("tone.webm"), 0.3).await.unwrap();
        let s = until(2.0, |s| !s.crossfading).await;
        assert!(s.src.ends_with("tone.webm") && !s.paused);

        // powtórka w siebie: drugi deck czyta ten sam plik, a przenikanie mieści się w 0,4 s, które zostały
        let me = url("tone.webm");
        run_cmd(Cmd::Seek { t: 2.6 });
        assert!(preroll(&me, true));
        let t0 = Instant::now();
        crossfade(me.clone(), 4.0).await.unwrap();
        let s = until(3.0, |s| !s.crossfading).await;
        let took = t0.elapsed();
        assert!(took < Duration::from_millis(1500), "fade took {took:?}");
        assert!(s.src == me && !s.paused && s.t < 1.5, "repeat at {}", s.t);
        assert!(with(|st| st.decks[1 - st.active].src.is_empty()).unwrap());

        // album bez przerw: głośność zmieniona po uzbrojeniu następnego decku gra już w nim
        run_cmd(Cmd::Seek { t: 2.2 });
        let next = tokio::spawn(crossfade(url("tone.m4a"), 0.0));
        tokio::time::sleep(Duration::from_millis(300)).await;
        run_cmd(Cmd::Volume { v: 0.5 });
        next.await.unwrap().unwrap();
        let g = with(|st| st.decks[st.active].out.gain()).unwrap();
        assert!(snapshot().src.ends_with("tone.m4a"));
        assert!(
            (g - volume_gain(0.5) as f32).abs() < 1e-6,
            "gapless deck gain {g}"
        );
        run_cmd(Cmd::Volume { v: 0.8 });

        // tempo ustawione, zanim plik się wczytał, obowiązuje od pierwszej próbki
        run_cmd(Cmd::SetSrc {
            url: url("tone.webm"),
        });
        run_cmd(Cmd::Rate { r: 2.0 });
        assert!(wait_ready(5000).await);
        play().await.unwrap();
        let a = snapshot().t;
        tokio::time::sleep(Duration::from_millis(400)).await;
        let moved = snapshot().t - a;
        assert!(
            moved > 0.55 && moved < 1.0,
            "speed set while loading moved {moved}"
        );
        run_cmd(Cmd::Rate { r: 1.0 });

        run_cmd(Cmd::SetSrc {
            url: "file:///nope/missing.webm".into(),
        });
        let r = play().await;
        assert!(r.is_err(), "missing file reports an error");

        run_cmd(Cmd::AbortAll);
        let s = snapshot();
        assert!(!s.has_source && s.paused);
    }
}
