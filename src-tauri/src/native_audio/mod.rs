#[cfg(test)]
mod ab_tests;
mod analysis;
pub mod blend;
mod chorus;
mod clock;
mod commands;
pub mod cutoff;
mod decks;
mod decode;
pub(crate) mod dsp;
mod duck;
#[cfg(test)]
mod engine_tests;
mod exclusive;
mod faad;
#[cfg(test)]
mod fade_tests;
mod gapless;
pub mod headless;
mod output;
mod outputs;
mod plugins;
mod scene;
mod sinks;
mod source;
#[cfg(test)]
mod tap_tests;
pub mod tempo;
mod transport;
pub mod vis;
#[cfg_attr(not(windows), path = "vst_none.rs")]
pub mod vst;

pub use analysis::*;
use blend::{Blend, Env, Shape};
pub use chorus::chorus_preview;
pub use clock::*;
pub use commands::*;
pub use decks::*;
pub(crate) use decode::last_frame;
pub use decode::{pcm, sampled_loudness, FileDecoder};
use decode::{DecCmd, DeckEv};
pub use dsp::{bass_band, parse_equalizer_apo, peq_gain, NormLevel, PeqBand};
use output::DeckOut;
pub use outputs::*;
pub use plugins::SEGMENTS;
pub use plugins::{is_private, set_sleep_native, sleep_now};
pub(crate) use plugins::{missed_listens, scrobble_threshold, set_private};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use source::Buf;
pub use source::{set_spool_dir, youtube_reachable};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
pub use transport::*;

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
    // ostatni utwór po zatrzymaniu; jego głośność przejmuje następny z tego samego albumu
    last: String,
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
            last: String::new(),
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
    sleepy: f64,
    muted: bool,
    rate: f64,
    fade_token: u64,
    fading: bool,
    norm_on: bool,
    pause_ms: u32,
    resume_ms: u32,
    volume_ms: u32,
    ab: Option<(f64, f64)>,
    ab_hold_until: Option<Instant>,
}

pub struct Engine {
    st: Mutex<State>,
    /// false w testach: bez scrobbli, radia i wysyłania na zewnątrz.
    live: bool,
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

pub fn init() {
    if start(true).is_none() {
        crate::diag::warn("[zaudio] engine did not start".into());
        let _ = ENGINE.set(None);
    }
}

fn start(live: bool) -> Option<&'static Engine> {
    if let Some(e) = ENGINE.get() {
        return e.as_ref();
    }
    output::start();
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
        sleepy: 1.0,
        muted: false,
        rate: 1.0,
        fade_token: 0,
        fading: false,
        norm_on: false,
        pause_ms: 0,
        resume_ms: 0,
        volume_ms: 0,
        ab: None,
        ab_hold_until: None,
    };
    let _ = ENGINE.set(Some(Engine {
        st: Mutex::new(st),
        live,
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

fn emit(kind: &'static str, snap: Snapshot) {
    if HEADLESS.load(Ordering::SeqCst) {
        return;
    }
    crate::host::emit("zaudio", Ev { kind, snap });
}

pub fn snapshot() -> Snapshot {
    engine()
        .map(|e| snap_of(&e.st.lock().unwrap_or_else(|p| p.into_inner())))
        .unwrap_or_default()
}

/// Wartość suwaka głośności (0–1), zanim silnik nałoży krzywą.
pub fn master_volume() -> f64 {
    with(|st| st.master).unwrap_or(0.8)
}

/// Tempo odtwarzania (1 to normalne); okno tym tempem prowadzi wypełnianie karaoke.
/// Sekundy, o które próbki oddane karcie wyprzedzają to, co słychać.
pub fn output_latency() -> f64 {
    f64::from(output::LATENCY_US.load(Ordering::Relaxed)) / 1e6
}

pub fn playback_rate() -> f64 {
    with(|st| st.rate).unwrap_or(1.0)
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    let e = engine()?;
    let mut st = e.st.lock().unwrap_or_else(|p| p.into_inner());
    Some(f(&mut st))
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
