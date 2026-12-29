use super::dsp::{Eq, Feed, Limiter, Night, Peq, PeqBand, Reverb, Spread};
use super::exclusive::{self, OutFmt, Sample};
use super::scene::Scene;
use super::sinks;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicU8, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct Chunk {
    pub t0: f64,
    pub step: f64,
    pub data: Vec<f32>,
    /// Osobne ślady tej samej długości co `data`, domiksowane dopiero tutaj: wokal karaoke albo ścieżki ćwiczeń.
    pub voice: Vec<Vec<f32>>,
    pub off: usize,
}

impl Chunk {
    fn at(&self, off: usize, m: &Mix) -> [f32; 2] {
        let s = off * 2;
        let mut v = [self.data[s], self.data[s + 1]];
        if self.voice.is_empty() {
            return v;
        }
        v = v.map(|x| x * m[0]);
        for (side, g) in self.voice.iter().zip(&m[1..]) {
            if let Some(o) = side.get(s..s + 2) {
                v[0] += o[0] * g;
                v[1] += o[1] * g;
            }
        }
        v
    }
}

// głośność wokalu z karaoke; miesza ją wyjście, bo dekoder wyprzedza dźwięk o trzy sekundy
static VOCALS: AtomicU32 = AtomicU32::new(0);

pub fn set_vocals(v: f32) {
    VOCALS.store(v.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
}

/// Tyle śladów oprócz głównego ma tryb ćwiczeń: wokal, perkusja i bas.
pub const SIDES: usize = 3;
/// Głośność śladu głównego i pobocznych.
pub type Mix = [f32; SIDES + 1];

static PARTS: [AtomicU32; SIDES + 1] = [const { AtomicU32::new(0x3f80_0000) }; SIDES + 1];

pub fn set_parts(m: Mix) {
    for (to, v) in PARTS.iter().zip(m) {
        to.store(v.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
    }
}

pub fn levels(sides: usize) -> Mix {
    let of = |a: &AtomicU32| f32::from_bits(a.load(Ordering::Relaxed));
    match sides {
        SIDES => PARTS.each_ref().map(of),
        _ => [1.0, of(&VOCALS), 0.0, 0.0],
    }
}

#[derive(Default)]
pub struct Queue {
    pub chunks: VecDeque<Chunk>,
    // tyle fragmentów z początku już zagrało; zwalnia je dekoder, bo free w wątku audio bywa dłuższe niż bufor
    pub played: usize,
    pub frames: usize,
    pub eof: bool,
    pub epoch: u64,
    // z tej epoki coś już zagrało, więc po opróżnieniu kolejki jest co wygasić
    ran: bool,
    // dalszy ciąg dźwięku sprzed opróżnienia; mikser gra go cicho pod wejściem nowego
    tail: Vec<[f32; 2]>,
}

impl Queue {
    /// Pomija `n` ramek z początku; mikser zacznie od następnej.
    pub fn skip(&mut self, mut n: usize) {
        while let Some(c) = self.chunks.get_mut(self.played) {
            let take = n.min(c.data.len() / 2 - c.off);
            c.off += take;
            n -= take;
            self.frames = self.frames.saturating_sub(take);
            if c.off * 2 < c.data.len() {
                break;
            }
            self.played += 1;
        }
    }

    /// Ucina `n` ramek z końca: dopełnienie kodeka, którego nie było w nagraniu.
    pub fn cut_end(&mut self, mut n: usize) {
        while n > 0 && self.chunks.len() > self.played {
            let Some(c) = self.chunks.back_mut() else {
                break;
            };
            let take = n.min(c.data.len() / 2 - c.off);
            let left = c.data.len() - take * 2;
            c.data.truncate(left);
            c.voice.iter_mut().for_each(|v| v.truncate(left));
            n -= take;
            self.frames = self.frames.saturating_sub(take);
            if c.off * 2 < left {
                break;
            }
            self.chunks.pop_back();
        }
    }

    pub fn flush(&mut self) -> u64 {
        // drugie opróżnienie, zanim wyjście zagra cokolwiek nowego, nie może zabrać końcówki pierwszego
        if std::mem::take(&mut self.ran) {
            let rest = self.chunks.iter().skip(self.played);
            self.tail = rest
                .flat_map(|c| {
                    let mix = levels(c.voice.len());
                    (c.off..c.data.len() / 2).map(move |f| c.at(f, &mix))
                })
                .take(FADE * 2)
                .collect();
        }
        self.chunks.clear();
        self.played = 0;
        self.frames = 0;
        self.eof = false;
        self.epoch += 1;
        self.epoch
    }
}

#[derive(Default)]
pub struct DeckOut {
    pub q: Mutex<Queue>,
    // sekunda, na której użytkownik kończy ten utwór; 0 znaczy do samego końca
    stop: AtomicU64,
    pub playing: AtomicBool,
    gain: AtomicU32,
    // ile brakuje do pełnego głosu w przejściu; bit-perfect zna tylko to, bez suwaka i normalizacji
    cut: AtomicU32,
    pos: AtomicU64,
    pub starved: AtomicBool,
    pub drained: AtomicBool,
    // album bez przerw: mikser sam włącza deck w próbce, w której drugi się skończył
    pub armed: AtomicBool,
    key: AtomicU64,
    // epoka kolejki, która już zagrała; inna znaczy pierwszą próbkę po wczytaniu, przewinięciu albo otwarciu wyjścia
    heard: AtomicU64,
    // ile ms ma trwać najbliższa zmiana głośności (pauza, wznowienie, suwak); 0 to tylko ochrona przed trzaskiem
    pub glide: AtomicU32,
}

/// Format kolejki decku: częstotliwość próbek w kolejce i bity źródła (0 to źródło zmiennoprzecinkowe).
pub fn key(rate: u32, bits: u32) -> u64 {
    (rate as u64) << 8 | (bits as u64 & 0xff)
}

pub fn key_rate(k: u64) -> u32 {
    (k >> 8) as u32
}

pub fn key_bits(k: u64) -> u32 {
    (k & 0xff) as u32
}

impl DeckOut {
    /// Ile sekund dźwięku zostało do końca utworu; wiadomo dopiero, gdy dekoder doszedł do końca pliku.
    pub fn left(&self) -> Option<f64> {
        let q = self.queue();
        q.eof.then(|| q.frames as f64 / sample_rate() as f64)
    }

    pub fn set_stop(&self, at: Option<f64>) {
        self.stop
            .store(at.unwrap_or(0.0).to_bits(), Ordering::SeqCst);
    }

    pub fn stop(&self) -> Option<f64> {
        Some(f64::from_bits(self.stop.load(Ordering::SeqCst))).filter(|t| *t > 0.0)
    }

    pub fn set_key(&self, k: u64) {
        self.key.store(k, Ordering::SeqCst);
    }
    pub(super) fn key(&self) -> u64 {
        self.key.load(Ordering::Relaxed)
    }
    pub(super) fn set_fade(&self, g: f64) {
        self.cut
            .store((1.0 - g as f32).to_bits(), Ordering::Relaxed);
    }
    fn fade(&self) -> f32 {
        1.0 - f32::from_bits(self.cut.load(Ordering::Relaxed))
    }
    pub fn queue(&self) -> std::sync::MutexGuard<'_, Queue> {
        self.q.lock().unwrap_or_else(|p| p.into_inner())
    }
    pub fn set_gain(&self, g: f64) {
        self.gain.store((g as f32).to_bits(), Ordering::Relaxed);
    }
    pub(super) fn gain(&self) -> f32 {
        f32::from_bits(self.gain.load(Ordering::Relaxed))
    }
    /// Ta kolejka już grała, więc odtwarzanie to wznowienie po pauzie, a nie początek utworu.
    pub fn resumed(&self) -> bool {
        self.heard.load(Ordering::Relaxed) == self.queue().epoch
    }
    // k to 6 ms, a cała zmiana trwa pięć stałych czasowych
    fn glide_k(&self, k: f32) -> f32 {
        match self.glide.load(Ordering::Relaxed) {
            0 => k,
            ms => 1.0 - (1.0 - k).powf(30.0 / ms.max(30) as f32),
        }
    }
    pub fn pos(&self) -> f64 {
        f64::from_bits(self.pos.load(Ordering::Relaxed))
    }
    pub fn set_pos(&self, t: f64) {
        self.pos.store(t.to_bits(), Ordering::Relaxed);
    }
}

// ramki wygaszania po urwaniu, czyli 10 ms przy 48 kHz
const FADE: usize = 480;
// tor musi jeszcze oddać 5 ms z ogranicznika (do 384 kHz), inaczej koniec wygaszania zostaje w nim ucięty
const QUIET: usize = FADE + 1920;

// urwany dźwięk (seek, nowy utwór, brak sieci) gaśnie dalszym ciągiem fali; jej nagły koniec to trzask
struct Declick {
    last: [f32; 2],
    rest: [[f32; 2]; FADE],
    at: usize,
    mix: Mix,
}

impl Declick {
    const NEW: Declick = Declick {
        last: [0.0; 2],
        rest: [[0.0; 2]; FADE],
        at: QUIET,
        mix: [1.0, 0.0, 0.0, 0.0],
    };

    fn run(&mut self, out: &mut [f32]) -> bool {
        let on = self.at < QUIET;
        let rest = self.rest.get(self.at..).unwrap_or(&[]);
        for (f, v) in out.as_chunks_mut::<2>().0.iter_mut().zip(rest) {
            f[0] += v[0];
            f[1] += v[1];
        }
        self.at = (self.at + out.len() / 2).min(QUIET);
        on
    }

    /// `more` to dalszy ciąg urwanej fali, grany z głośnością `g`; bez niego gaśnie ostatnia próbka.
    fn cut(&mut self, out: &mut [f32], more: &[[f32; 2]], g: f32) -> bool {
        let mut v = std::mem::take(&mut self.last);
        if more.is_empty() && v[0].abs().max(v[1].abs()) < 1e-4 {
            return false;
        }
        for j in 0..FADE {
            v = more.get(j).map_or(v, |m| m.map(|x| x * g));
            let x = 1.0 - (j + 1) as f32 / FADE as f32;
            let fade = x * x * (3.0 - 2.0 * x);
            // poprzednie wygaszanie mogło się jeszcze nie skończyć
            let old = self.rest.get(self.at + j).copied().unwrap_or_default();
            self.rest[j] = [old[0] + v[0] * fade, old[1] + v[1] * fade];
        }
        self.at = 0;
        self.run(out)
    }
}

pub struct Mixer {
    decks: [Arc<DeckOut>; 2],
    cur: [f32; 2],
    tail: [usize; 2],
    dc: [Declick; 2],
    eq: Eq,
    eq_ver: u64,
    peq: Peq,
    peq_ver: u64,
    lim: Limiter,
    scene: Scene,
    rev: Reverb,
    night: Night,
    feed: Feed,
    spread: Spread,
    vst: super::vst::Rack,
    sr: u32,
    // strumień wyłączny: próbki bez głośności, a bez efektów także bez limitera; gra tylko deck w formacie klucza
    excl: Option<u64>,
    held: bool,
}

static REVERB_WET: AtomicU32 = AtomicU32::new(0);

pub fn set_reverb(wet: f64) {
    let wet = if wet.is_finite() {
        wet.clamp(0.0, 0.5)
    } else {
        0.0
    };
    REVERB_WET.store((wet as f32).to_bits(), Ordering::Relaxed);
}

static SCENE: AtomicU8 = AtomicU8::new(super::scene::OFF);

pub fn set_scene(kind: u8) {
    SCENE.store(kind.min(super::scene::BASS), Ordering::Relaxed);
}

static NIGHT: AtomicU8 = AtomicU8::new(0);
static MONO: AtomicBool = AtomicBool::new(false);
static BALANCE: AtomicU32 = AtomicU32::new(0);

pub fn set_listening(night: u8, mono: bool, balance: f64) {
    let balance = if balance.is_finite() {
        balance.clamp(-1.0, 1.0)
    } else {
        0.0
    };
    NIGHT.store(night, Ordering::Relaxed);
    MONO.store(mono, Ordering::Relaxed);
    BALANCE.store((balance as f32).to_bits(), Ordering::Relaxed);
}

static FEED: AtomicU8 = AtomicU8::new(0);

pub fn set_feed(strength: u8) {
    FEED.store(strength, Ordering::Relaxed);
}

/// Efekty poza korektorem, które zmieniają próbki.
fn shaped() -> bool {
    NIGHT.load(Ordering::Relaxed) > 0
        || MONO.load(Ordering::Relaxed)
        || FEED.load(Ordering::Relaxed) > 0
        || f32::from_bits(BALANCE.load(Ordering::Relaxed)) != 0.0
        || f32::from_bits(REVERB_WET.load(Ordering::Relaxed)) > 0.0
        || SCENE.load(Ordering::Relaxed) != super::scene::OFF
}

static EQ_BANDS: Mutex<(u64, Vec<f64>, f64)> = Mutex::new((0, Vec::new(), 0.0));
static PEQ: Mutex<(u64, Vec<PeqBand>, f64)> = Mutex::new((0, Vec::new(), 0.0));
static PEQ_VER: AtomicU64 = AtomicU64::new(0);

pub fn set_peq(bands: &[PeqBand], preamp: f64) {
    let mut g = PEQ.lock().unwrap_or_else(|p| p.into_inner());
    g.0 += 1;
    g.1 = bands.to_vec();
    g.2 = preamp;
    PEQ_VER.store(g.0, Ordering::SeqCst);
}
static EQ_VER: AtomicU64 = AtomicU64::new(0);

pub fn set_eq(bands: &[f64], bass: f64) {
    let mut g = EQ_BANDS.lock().unwrap_or_else(|p| p.into_inner());
    g.0 += 1;
    g.1 = bands.to_vec();
    g.2 = bass;
    EQ_VER.store(g.0, Ordering::SeqCst);
}

/// Korektor, profil słuchawek, wtyczka VST albo inny efekt zmienia próbki, więc wyłączny nie jest bit-perfect.
pub fn colored() -> bool {
    if shaped() {
        return true;
    }
    let eq = EQ_BANDS.lock().unwrap_or_else(|p| p.into_inner());
    let peq = PEQ.lock().unwrap_or_else(|p| p.into_inner());
    eq.1.iter().any(|g| *g != 0.0)
        || eq.2 != 0.0
        || !peq.1.is_empty()
        || peq.2 != 0.0
        || super::vst::live()
}

/// Podgląd refrenu grany zamiast decków, które stoją w miejscu.
struct Guest {
    pcm: Vec<f32>,
    sr: u32,
    gain: f32,
    // ramki: następna i ostatnia
    at: usize,
    end: usize,
}

static GUEST: Mutex<Option<Guest>> = Mutex::new(None);
static GUEST_ON: AtomicBool = AtomicBool::new(false);

fn guest() -> std::sync::MutexGuard<'static, Option<Guest>> {
    GUEST.lock().unwrap_or_else(|p| p.into_inner())
}

pub fn guest_start(pcm: Vec<f32>, sr: u32, gain: f32) {
    let end = pcm.len() / 2;
    *guest() = Some(Guest {
        pcm,
        sr,
        gain,
        at: 0,
        end,
    });
    GUEST_ON.store(true, Ordering::SeqCst);
    wake();
}

/// Czeka do końca podglądu, a po `alive() == false` go wygasza; false, gdy wyjście ma inną częstotliwość.
pub fn guest_wait(alive: &dyn Fn() -> bool) -> bool {
    let begun = Instant::now();
    let mut told = false;
    while GUEST_ON.load(Ordering::SeqCst) {
        if !alive() && !std::mem::replace(&mut told, true) {
            if let Some(g) = guest().as_mut() {
                g.end = g.end.min(g.at + g.sr as usize / 4);
            }
        }
        // bez karty dźwiękowej nikt nie zagra tych próbek, a własny utwór nie może stać w nieskończoność
        if begun.elapsed() > Duration::from_secs(20) {
            GUEST_ON.store(false, Ordering::SeqCst);
            *guest() = None;
            return true;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    // próbki zwalnia ten wątek, bo wątek dźwięku nie może czekać na alokator
    let done = guest().take();
    done.is_none_or(|g| g.at > 0)
}

fn mix_guest(out: &mut [f32], sr: u32, unity: bool) {
    // zajęta blokada to najwyżej jeden bufor ciszy, a czekanie zatrzymałoby dźwięk
    let Ok(mut slot) = GUEST.try_lock() else {
        return;
    };
    match slot.as_mut().filter(|g| g.sr == sr && g.at < g.end) {
        Some(g) => g.mix(out, unity),
        None => GUEST_ON.store(false, Ordering::SeqCst),
    }
}

impl Guest {
    /// Dokłada podgląd do `out`; narasta i gaśnie przez ćwierć sekundy.
    fn mix(&mut self, out: &mut [f32], unity: bool) {
        let ramp = self.sr as f32 / 4.0;
        let gain = if unity && self.gain > 0.0 {
            1.0
        } else {
            self.gain
        };
        for f in out.as_chunks_mut::<2>().0 {
            if self.at >= self.end {
                break;
            }
            let edge = (self.at.min(self.end - self.at) as f32 / ramp).min(1.0) * gain;
            f[0] += self.pcm[self.at * 2] * edge;
            f[1] += self.pcm[self.at * 2 + 1] * edge;
            self.at += 1;
        }
    }
}

impl Mixer {
    pub fn new(decks: [Arc<DeckOut>; 2], sr: u32) -> Self {
        Mixer {
            decks,
            cur: [0.0; 2],
            tail: [0; 2],
            dc: [Declick::NEW; 2],
            eq: Eq::new(&[], sr as f64),
            eq_ver: 0,
            peq: Peq::new(sr as f64),
            peq_ver: 0,
            lim: Limiter::new(sr),
            scene: Scene::new(sr),
            rev: Reverb::new(sr),
            night: Night::new(sr),
            feed: Feed::new(sr),
            spread: Spread::new(sr),
            vst: super::vst::Rack::new(sr),
            sr,
            excl: None,
            held: false,
        }
    }

    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn exclusive(mut self, key: u64) -> Self {
        self.excl = Some(key);
        self
    }

    // próbki w innej częstotliwości zagrałyby w złym tempie; zero to kolejka bez znanego formatu (testy)
    fn plays(&self, d: &DeckOut) -> bool {
        let k = d.key();
        match self.excl {
            Some(x) => k == x,
            None => k == 0 || key_rate(k) == self.sr,
        }
    }

    fn sync_eq(&mut self) {
        let v = EQ_VER.load(Ordering::Relaxed);
        if v == self.eq_ver {
            return;
        }
        if let Ok(g) = EQ_BANDS.try_lock() {
            self.eq.set(&g.1, g.2);
            self.eq_ver = g.0;
        }
    }

    fn sync_peq(&mut self) {
        // zmiana w trakcie przejścia ucięłaby gasnący profil w pół fali
        if PEQ_VER.load(Ordering::Relaxed) == self.peq_ver || self.peq.fading() {
            return;
        }
        if let Ok(g) = PEQ.try_lock() {
            self.peq.set(&g.1, g.2);
            self.peq_ver = g.0;
        }
    }

    // każdy efekt musi najpierw dojechać do zera, bo wycięty w pół przejścia trzaska
    fn untouched(&self) -> bool {
        !shaped()
            && self.eq.idle()
            && self.peq.is_flat()
            && self.scene.idle()
            && !self.rev.sounds()
            && self.night.idle()
            && self.feed.idle()
            && self.spread.idle()
            && !super::vst::live()
    }

    pub fn render(&mut self, out: &mut [f32]) -> bool {
        crate::crash::audio_beat();
        out.fill(0.0);
        self.sync_eq();
        self.sync_peq();
        super::vis::TAP.set_rate(self.sr);
        let frames = out.len() / 2;
        let k = 1.0 - (-1.0 / (0.006 * self.sr as f32)).exp();
        let unity = self.excl.is_some();
        let mut any = false;
        let mut held = false;
        let mut fades = false;
        let mut ends = [None; 2];
        // suma dwóch głośnych utworów wychodzi ponad skalę, więc na czas przejścia szczyty łapie limiter
        let blends = unity
            && self
                .decks
                .iter()
                .any(|d| d.playing.load(Ordering::Relaxed) && d.fade() < 1.0);
        let guest = GUEST_ON.load(Ordering::SeqCst);
        for (i, d) in self.decks.iter().enumerate() {
            fades |= self.dc[i].run(out);
            if guest || !d.playing.load(Ordering::Relaxed) {
                // pauza wygasza kilkadziesiąt ms zamiast uciąć falę w pół (trzask); kolejki nie zjadamy,
                // więc po wznowieniu te próbki zagrają jeszcze raz
                let mut g = self.cur[i];
                let mut n = 0;
                let fading = g > 1e-3;
                if fading {
                    let k = d.glide_k(k);
                    let q = d.queue();
                    let mut skip = self.tail[i];
                    for c in q.chunks.iter().skip(q.played) {
                        let len = c.data.len() / 2;
                        let mut off = c.off + skip.min(len - c.off.min(len));
                        skip -= off - c.off;
                        while off < len && n < frames {
                            g -= g * k;
                            let v = c.at(off, &self.dc[i].mix).map(|x| x * g);
                            out[n * 2] += v[0];
                            out[n * 2 + 1] += v[1];
                            self.dc[i].last = v;
                            off += 1;
                            n += 1;
                        }
                        if n >= frames {
                            break;
                        }
                    }
                }
                fades |= n > 0;
                self.tail[i] += n;
                self.cur[i] = if n == frames { g } else { 0.0 };
                if fading && self.cur[i] <= 1e-3 {
                    d.glide.store(0, Ordering::Relaxed);
                }
                if n < frames {
                    let mut q = d.queue();
                    let more = q.tail.get(self.tail[i]..).unwrap_or(&[]);
                    fades |= self.dc[i].cut(&mut out[n * 2..], more, g);
                    q.tail.clear();
                }
                continue;
            }
            self.tail[i] = 0;
            if !self.plays(d) {
                held = true;
                let mut q = d.queue();
                fades |= self.dc[i].cut(out, &q.tail, self.cur[i]);
                q.tail.clear();
                self.cur[i] = 0.0;
                continue;
            }
            any = true;
            ends[i] = fill(d, &mut self.cur[i], &mut self.dc[i], out, k, unity);
        }
        for i in 0..2 {
            let d = &self.decks[i];
            if guest || d.playing.load(Ordering::Relaxed) || !d.armed.load(Ordering::Relaxed) {
                continue;
            }
            let at = match ends[1 - i] {
                Some(n) => n,
                None if !self.decks[1 - i].playing.load(Ordering::Relaxed) => 0,
                None => continue,
            };
            if d.armed.swap(false, Ordering::SeqCst) {
                d.playing.store(true, Ordering::SeqCst);
                if !self.plays(d) {
                    held = true;
                    continue;
                }
                // pełna głośność od pierwszej próbki; narastanie dałoby dziurę na styku utworów
                self.cur[i] = target(d, unity);
                self.tail[i] = 0;
                any = true;
                fill(
                    d,
                    &mut self.cur[i],
                    &mut self.dc[i],
                    &mut out[at * 2..],
                    k,
                    unity,
                );
            }
        }
        any |= fades;
        // deck w innym formacie milczy, aż wątek wyjścia otworzy strumień pod niego; najpierw gaśnie poprzedni dźwięk
        let ask = held && !fades;
        if ask && !self.held {
            wake();
        }
        self.held = ask;
        if guest {
            mix_guest(out, self.sr, unity);
            any = true;
        }
        if any && !(unity && self.untouched()) {
            self.peq.process(out);
            self.eq.process(out);
            self.vst.process(out);
            self.scene.process(out, SCENE.load(Ordering::Relaxed));
            let wet = f32::from_bits(REVERB_WET.load(Ordering::Relaxed));
            if wet > 0.0 || self.rev.sounds() {
                self.rev.process(out, wet);
            } else {
                self.rev.clear();
            }
            self.night.process(out, NIGHT.load(Ordering::Relaxed));
            self.feed.process(out, FEED.load(Ordering::Relaxed));
            let balance = f32::from_bits(BALANCE.load(Ordering::Relaxed));
            self.spread
                .process(out, MONO.load(Ordering::Relaxed), balance);
            // limiter działa zawsze, przełączanie dodawałoby i zabierało 5 ms opóźnienia, czyli trzask
            self.lim.process(out);
            for s in out.iter_mut() {
                *s = s.clamp(-1.0, 1.0);
            }
        } else if any && (blends || self.excl.is_some_and(|k| key_bits(k) == 0)) {
            // Opus, AAC i MP3 po dekodowaniu wychodzą ponad skalę; format całkowity ścinałby te szczyty
            self.lim.process(out);
        } else if any {
            self.lim.delay(out);
        } else {
            self.lim.reset();
        }
        if any {
            crate::discord_voice::hear(out, self.sr, !unity);
        }
        any
    }
}

// bit-perfect zostawia głośność urządzeniu: poza przejściem mnożnik 1.0 nie zmienia żadnego bitu, a zero to wyciszenie
fn target(d: &DeckOut, unity: bool) -> f32 {
    match unity {
        true if d.gain() > 0.0 => d.fade(),
        true => 0.0,
        false => d.gain(),
    }
}

/// Tyle dźwięku musi czekać w kolejce, żeby deck ruszył po zagłodzeniu.
pub const RESTART_SECS: f64 = 0.3;
// pierwszy pakiet po przewinięciu ma czasem 5 ms; zagrany sam kończył się wygaszeniem i drugim wejściem
const FRESH_SECS: f64 = 0.06;

// zwraca ramkę, na której deck doszedł do końca pliku w tym buforze
fn fill(
    d: &DeckOut,
    cur: &mut f32,
    dc: &mut Declick,
    out: &mut [f32],
    k: f32,
    unity: bool,
) -> Option<usize> {
    let frames = out.len() / 2;
    let target = target(d, unity);
    let kg = d.glide_k(k);
    let mut q = d.queue();
    let fresh = q.frames > 0 && d.heard.load(Ordering::Relaxed) != q.epoch;
    // szybki dysk napełnia kolejkę po przewinięciu, zanim wyjście zobaczy pustkę; bez tego fala skacze w nowe miejsce
    if fresh {
        if dc.cut(out, &q.tail, *cur) {
            *cur = 0.0;
        }
        q.tail.clear();
    }
    let mut g = *cur;
    let short = |secs: f64| !q.eof && (q.frames as f64) < secs * sample_rate() as f64;
    if fresh && short(FRESH_SECS) {
        d.starved.store(true, Ordering::Relaxed);
    }
    // po zagłodzeniu czeka na zapas; grane od razu okruchy to kilkanaście przerw na sekundę, dźwięk „z mikrofali”
    if d.starved.load(Ordering::Relaxed) && short(RESTART_SECS) {
        return None;
    }
    let mut n = 0;
    while n < frames {
        let at = q.played;
        let Some(c) = q.chunks.get_mut(at) else { break };
        let avail = c.data.len() / 2 - c.off;
        let take = avail.min(frames - n);
        let mix = levels(c.voice.len());
        let ramps = g + (target - g) * kg != g
            || dc
                .mix
                .iter()
                .zip(&mix)
                .any(|(m, to)| *m + (to - *m) * k != *m);
        // głośność stoi, a ścieżka jest jedna, czyli prawie zawsze: te same bity bez rampy liczonej co próbkę
        let ramped = if !ramps && c.voice.is_empty() && take > 0 {
            let src = &c.data[c.off * 2..][..take * 2];
            for (o, s) in out[n * 2..].iter_mut().zip(src) {
                *o += s * g;
            }
            dc.last = c.at(c.off + take - 1, &dc.mix).map(|x| x * g);
            0
        } else {
            take
        };
        for f in 0..ramped {
            g += (target - g) * kg;
            for (m, to) in dc.mix.iter_mut().zip(mix) {
                *m += (to - *m) * k;
            }
            let v = c.at(c.off + f, &dc.mix).map(|x| x * g);
            out[(n + f) * 2] += v[0];
            out[(n + f) * 2 + 1] += v[1];
            dc.last = v;
        }
        if take > 0 {
            // po zmieszaniu, bo w karaoke i ćwiczeniach słupki mają pokazywać to, co słychać
            super::vis::TAP.push(take, |f| c.at(c.off + f, &dc.mix));
        }
        c.off += take;
        n += take;
        d.set_pos(c.t0 + c.off as f64 * c.step);
        if c.off * 2 >= c.data.len() {
            q.played += 1;
        }
    }
    q.frames = q.frames.saturating_sub(n);
    if n > 0 {
        q.ran = true;
        if d.heard.swap(q.epoch, Ordering::Relaxed) != q.epoch {
            crate::perf::first_sample();
        }
        if (target - g).abs() < 1e-3 {
            d.glide.store(0, Ordering::Relaxed);
        }
        // rampa w f32 staje tuż pod 1.0, a to zmieniałoby najmłodsze bity próbek
        *cur = if unity && (target - g).abs() < 1e-3 {
            target
        } else {
            g
        };
    }
    if n == frames {
        d.starved.store(false, Ordering::Relaxed);
        return None;
    }
    if q.eof {
        d.drained.store(true, Ordering::Relaxed);
        // naturalny koniec utworu; wygaszanie nałożyłoby się na następny utwór albumu bez przerw
        dc.last = [0.0; 2];
        return Some(n);
    }
    d.starved.store(true, Ordering::Relaxed);
    dc.cut(&mut out[n * 2..], &q.tail, *cur);
    q.tail.clear();
    // nowe dane po przerwie wchodzą rampą od zera, nie skokiem do pełnej głośności
    *cur = 0.0;
    None
}

enum Msg {
    Wake,
}

struct Out {
    decks: [Arc<DeckOut>; 2],
    sr: AtomicU32,
    tx: Mutex<Sender<Msg>>,
}

static OUT: OnceLock<Out> = OnceLock::new();

// bez strumienia mikser nie rusza, więc nikt inny nie zgłosi, że deck gra w ciszy
pub static NO_DEVICE: AtomicBool = AtomicBool::new(false);
// od wywołania callbacku do chwili, w której karta zagra te próbki, wg zegara sterownika (µs)
pub static LATENCY_US: AtomicU32 = AtomicU32::new(0);

pub fn decks() -> Option<[Arc<DeckOut>; 2]> {
    OUT.get().map(|o| o.decks.clone())
}

pub fn sample_rate() -> u32 {
    OUT.get()
        .map(|o| o.sr.load(Ordering::Relaxed))
        .unwrap_or(48000)
}

static PREFERRED: Mutex<Option<String>> = Mutex::new(None);

pub fn set_preferred(name: Option<String>) {
    *PREFERRED.lock().unwrap_or_else(|p| p.into_inner()) = name.filter(|n| !n.is_empty());
    exclusive::retry();
    devices_changed();
}

// zmiana listy albo domyślnego wyjścia; od startu prawda, bo urządzenie mogło zniknąć między sondą a nasłuchem
static CHANGED: AtomicBool = AtomicBool::new(true);

fn devices_changed() {
    CHANGED.store(true, Ordering::SeqCst);
    wake();
}

#[cfg(windows)]
fn watch_devices() -> Option<wasapi::DeviceEventRegistration> {
    let mut cb = wasapi::DeviceEventCallbacks::new();
    cb.set_default_device_callback(|_, _, _| devices_changed());
    cb.set_device_state_callback(|_, _| devices_changed());
    wasapi::DeviceEnumerator::new()
        .and_then(|e| e.register_notification_callback(cb))
        .inspect_err(|e| crate::diag::warn(format!("[zaudio] no device events, polling: {e}")))
        .ok()
}

/// Co ile pytać system, gdzie ma grać strumień, gdy nikt nie zgłosił zmiany.
fn recheck_every(watched: bool, want: Option<&str>, cur: Option<&str>) -> Duration {
    if watched {
        // zapas na restart usługi dźwięku, po którym powiadomienia milkną
        Duration::from_secs(30)
    } else if want.is_some() && want != cur {
        // szukanie odłączonego wyjścia wylicza wszystkie, a na Linuksie uruchamia `pactl` albo otwiera każde PCM
        Duration::from_secs(2)
    } else {
        Duration::from_millis(500)
    }
}

pub static PAUSE_ON_LOSS: AtomicBool = AtomicBool::new(false);

// strumień padł albo odjechał z `gone`, a następny byłby gdzie indziej: zniknięcie, jeśli `gone` nie ma już na liście;
// gdy wciąż jest, użytkownik sam zmienił wyjście w systemie
fn lost(gone: Option<&str>, next: Option<&str>, present: &[String]) -> bool {
    gone.is_some_and(|g| next != Some(g) && !present.iter().any(|n| n == g))
}

pub fn devices() -> sinks::Outputs {
    use cpal::traits::{DeviceTrait, HostTrait};
    #[cfg(target_os = "linux")]
    {
        let sinks = sinks::list();
        if !sinks.is_empty() {
            return sinks;
        }
    }
    // `output_devices()` z cpal pyta o dziesiątki formatów i nie zwalnia odpowiedzi: ok. 32 KB na każde wyliczenie
    let all = cpal::default_host().devices().into_iter().flatten();
    all.filter(|d| d.default_output_config().is_ok())
        .filter_map(|d| d.name().ok())
        .map(|n| (n.clone(), n))
        .collect()
}

// wybrane w ustawieniach, a gdy go nie ma (odłączone słuchawki), domyślne systemu; po podłączeniu wraca samo
fn pick_output(host: &cpal::Host) -> Option<(cpal::Device, String)> {
    use cpal::traits::{DeviceTrait, HostTrait};
    let want = PREFERRED.lock().unwrap_or_else(|p| p.into_inner()).clone();
    if let Some(sink) = want.as_ref().filter(|w| w.starts_with(sinks::PREFIX)) {
        let dev = host.default_output_device()?;
        let name = if sinks::present(sink) {
            sink.clone()
        } else {
            dev.name().ok()?
        };
        return Some((dev, name));
    }
    want.and_then(|w| {
        let is = |d: &cpal::Device| d.name().is_ok_and(|n| n == w);
        let mut all = host.devices().ok()?;
        all.find(|d| is(d) && d.default_output_config().is_ok())
    })
    .or_else(|| host.default_output_device())
    .and_then(|d| d.name().ok().map(|n| (d, n)))
}

/// Wyjście, na którym silnik zagrałby teraz.
pub fn next_output() -> Option<String> {
    pick_output(&cpal::default_host()).map(|(_, n)| n)
}

pub fn wake() {
    if let Some(o) = OUT.get() {
        let _ =
            o.tx.lock()
                .unwrap_or_else(|p| p.into_inner())
                .send(Msg::Wake);
    }
}

static SOON: Mutex<Option<Instant>> = Mutex::new(None);

/// Karta dźwiękowa otwiera się 10–30 ms, a przycisk myszy jest wciśnięty ok. 90 ms, więc zdąży przed utworem.
pub fn soon() {
    // w trybie wyłącznym format strumienia zależy od utworu, którego jeszcze nie ma
    if !exclusive::active() && crate::cast::live().is_none() {
        *SOON.lock().unwrap_or_else(|p| p.into_inner()) = Some(Instant::now());
        wake();
    }
}

fn expected() -> bool {
    let at = *SOON.lock().unwrap_or_else(|p| p.into_inner());
    at.is_some_and(|t| t.elapsed() < Duration::from_secs(1))
}

fn any_playing(d: &[Arc<DeckOut>; 2]) -> bool {
    GUEST_ON.load(Ordering::SeqCst) || d.iter().any(|d| d.playing.load(Ordering::Relaxed))
}

// strumień wyłączny idzie za formatem grającego decku; inny format (następny utwór albumu) to nowy strumień,
// a skończony utwór, który jeszcze nie zgasł, nie może przełączyć go z powrotem
fn wanted(decks: &[Arc<DeckOut>; 2], cur: Option<u64>) -> Option<u64> {
    if !exclusive::active() {
        return None;
    }
    decks
        .iter()
        .filter(|d| d.playing.load(Ordering::Relaxed) && !d.drained.load(Ordering::Relaxed))
        .filter(|d| d.key() != 0)
        .map(|d| exclusive::target(d.key()))
        .find(|k| Some(*k) != cur)
        .or(cur)
}

pub fn start() {
    if OUT.get().is_some() {
        return;
    }
    let fake = std::env::var("ZENITH_AUDIO_SINK").as_deref() == Ok("fake");
    let (tx, rx) = channel::<Msg>();
    let decks = [Arc::new(DeckOut::default()), Arc::new(DeckOut::default())];
    let _ = OUT.set(Out {
        decks: decks.clone(),
        sr: AtomicU32::new(48000),
        tx: Mutex::new(tx),
    });
    std::thread::Builder::new()
        .name("zaudio-out".into())
        .spawn(move || {
            // silnik startuje też bez karty (słuchawki podłączone później), więc pyta o nią dopiero ten wątek
            if !fake {
                if let (Some(sr), Some(o)) = (probe_device(), OUT.get()) {
                    o.sr.store(sr, Ordering::Relaxed);
                }
            }
            #[cfg(windows)]
            let watch = if fake { None } else { watch_devices() };
            #[cfg(windows)]
            let watched = watch.is_some();
            #[cfg(not(windows))]
            let watched = false;
            let mut asked = Instant::now();
            let mut dev: Option<Opened> = None;
            let mut idle_since: Option<Instant> = None;
            let mut gone: Option<String> = None;
            let (mut stall, mut tick) = (Stall::default(), Instant::now());
            let mut told: Option<Instant> = None;
            loop {
                let playing = any_playing(&decks) || expected();
                if playing {
                    idle_since = None;
                    let cur = dev.as_ref().and_then(|d| d.key);
                    let want = wanted(&decks, cur);
                    if dev.as_ref().is_some_and(|d| {
                        d.broken() || d.moved(watched, &mut asked) || d.key != want
                    }) {
                        gone = dev.take().and_then(|d| d.name);
                    }
                    if dev.is_none() && gone.is_some() && PAUSE_ON_LOSS.load(Ordering::SeqCst) {
                        let next = pick_output(&cpal::default_host()).map(|(_, n)| n);
                        let present: Vec<_> = devices().into_iter().map(|(id, _)| id).collect();
                        if lost(gone.as_deref(), next.as_deref(), &present) {
                            gone = None;
                            super::headless::pause_local();
                            continue;
                        }
                    }
                    if dev.is_none() {
                        for d in &decks {
                            d.heard.store(u64::MAX, Ordering::Relaxed);
                        }
                        crate::mark("device open start");
                        dev = Device::open(&decks, fake, want);
                        crate::mark("device open end");
                        if dev.is_some() {
                            gone = None;
                        }
                        // wyjście, które milczy także po ponownym otwarciu, to dla słuchacza brak wyjścia
                        NO_DEVICE.store(dev.is_none() || stall.tries > 1, Ordering::SeqCst);
                        if let (Some(d), Some(o)) = (&dev, OUT.get()) {
                            o.sr.store(d.sr, Ordering::Relaxed);
                            super::outputs::opened(d.name.as_deref());
                        }
                    }
                } else {
                    // play po pauzie to świadomy wybór nowego wyjścia, nie zniknięcie starego
                    gone = None;
                    if dev.is_some() {
                        let since = *idle_since.get_or_insert_with(Instant::now);
                        if since.elapsed() > Duration::from_secs(4) {
                            dev = None;
                            idle_since = None;
                            exclusive::retry();
                        }
                    }
                }
                // po uśpieniu komputera pętla budzi się po długiej przerwie, która nie jest zawieszeniem
                let watching = playing && dev.is_some() && tick.elapsed() < Duration::from_secs(3);
                tick = Instant::now();
                // najwyżej raz na minutę, bo przy stale zajętym procesorze byłoby po kilka na sekundę
                if told.is_none_or(|t| t.elapsed() > Duration::from_secs(60)) {
                    let late = EMPTY.swap(0, Ordering::Relaxed);
                    if late > 0 {
                        told = Some(tick);
                        crate::diag::warn(format!("[zaudio] output ran empty {late} time(s)"));
                    }
                }
                match stall.check(crate::crash::audio_beats(), tick, watching) {
                    Some((true, d)) => {
                        if stall.tries == 1 {
                            crate::crash::audio_hang(d);
                        }
                        // sterownik zrestartowany w trakcie nie budzi już starego strumienia
                        dev = None;
                    }
                    Some((false, d)) => {
                        NO_DEVICE.store(dev.is_none(), Ordering::SeqCst);
                        crate::diag::warn(format!(
                            "{} audio output is back after {:.1} s",
                            crate::crash::HANG,
                            d.as_secs_f64()
                        ));
                    }
                    None => {}
                }
                // blokada uśpienia żyje tyle co otwarte urządzenie, czyli do 4 s po pauzie, jak na Windows
                crate::sleep_inhibit::hold(dev.is_some() && !fake);
                let wait = if dev.is_some() || playing {
                    Duration::from_millis(if dev.is_none() { 1500 } else { 500 })
                } else {
                    Duration::from_secs(3600)
                };
                match rx.recv_timeout(wait) {
                    Ok(Msg::Wake) | Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            }
        })
        .ok();
}

/// Wywołanie zwrotne wyjścia stoi, gdy licznik buforów nie rośnie mimo grania: sterownik albo zakleszczenie w mikserze.
#[derive(Default)]
struct Stall {
    n: u64,
    since: Option<Instant>,
    // ile razy strumień poszedł już do otwarcia od nowa; raport idzie tylko za pierwszym
    tries: u32,
}

impl Stall {
    const LIMIT: Duration = Duration::from_secs(5);

    /// `Some((true, ile))` każe otworzyć strumień od nowa, `Some((false, ile))` to powrót.
    fn check(&mut self, n: u64, now: Instant, watching: bool) -> Option<(bool, Duration)> {
        if !watching || n != self.n {
            let since = self.since.unwrap_or(now);
            let moved = n != self.n;
            // pauza w trakcie milczenia to jeszcze nie powrót, ten widać dopiero po buforach
            let back = (moved && self.tries > 0).then(|| (false, now - since));
            if moved {
                self.tries = 0;
            }
            // zegar rusza od pierwszego sprawdzenia, w którym coś gra, a nie od pauzy
            (self.n, self.since) = (n, watching.then_some(now));
            return back;
        }
        let since = *self.since.get_or_insert(now);
        if now - since > Self::LIMIT * (self.tries + 1) {
            self.tries += 1;
            return Some((true, now - since));
        }
        None
    }
}

fn probe_device() -> Option<u32> {
    use cpal::traits::DeviceTrait;
    let (dev, _) = pick_output(&cpal::default_host())?;
    let cfg = dev.default_output_config().ok()?;
    Some(cfg.sample_rate().0)
}

enum Device {
    Real {
        _stream: cpal::Stream,
        broken: Arc<AtomicBool>,
    },
    #[cfg(any(windows, target_os = "linux"))]
    Excl(exclusive::device::Stream),
    Fake {
        stop: Arc<AtomicBool>,
        // częstotliwość z ustawień systemu, przy której je otwarto; inna znaczy zmianę w trakcie grania
        sr: u32,
    },
}

/// Częstotliwość atrapy wyjścia; testy zmieniają ją w trakcie grania jak użytkownik w panelu dźwięku.
pub static FAKE_SR: AtomicU32 = AtomicU32::new(48000);

impl Drop for Device {
    fn drop(&mut self) {
        if let Device::Fake { stop, .. } = self {
            stop.store(true, Ordering::SeqCst);
        }
    }
}

struct Opened {
    dev: Device,
    sr: u32,
    name: Option<String>,
    // format strumienia wyłącznego; None to współdzielony
    key: Option<u64>,
}

impl Opened {
    // strumień cpal zostaje przy urządzeniu, na którym go otwarto; słuchawki BT inaczej grałyby dopiero po pauzie
    fn moved(&self, watched: bool, asked: &mut Instant) -> bool {
        let want = PREFERRED.lock().unwrap_or_else(|p| p.into_inner()).clone();
        let every = recheck_every(watched, want.as_deref(), self.name.as_deref());
        if !CHANGED.swap(false, Ordering::SeqCst) && asked.elapsed() < every {
            return false;
        }
        *asked = Instant::now();
        // ALSA widzi otwarte przez nas hw: jako zajęte i gubi je z listy, co co 500 ms otwierało strumień od nowa
        if want.is_some() && want == self.name {
            // serwer dźwięku sam przenosi strumień na głośniki, więc bez pytania pauza by nie zadziałała
            return PAUSE_ON_LOSS.load(Ordering::SeqCst)
                && want.is_some_and(|w| w.starts_with(sinks::PREFIX) && !sinks::present(&w));
        }
        self.name.is_some()
            && pick_output(&cpal::default_host()).is_some_and(|(_, n)| Some(n) != self.name)
    }
}

impl std::ops::Deref for Opened {
    type Target = Device;
    fn deref(&self) -> &Device {
        &self.dev
    }
}

impl Device {
    fn broken(&self) -> bool {
        match self {
            Device::Real { broken, .. } => broken.load(Ordering::Relaxed),
            #[cfg(any(windows, target_os = "linux"))]
            Device::Excl(s) => s.broken.load(Ordering::Relaxed),
            Device::Fake { sr, .. } => *sr != FAKE_SR.load(Ordering::Relaxed),
        }
    }

    fn open(decks: &[Arc<DeckOut>; 2], fake: bool, want: Option<u64>) -> Option<Opened> {
        if fake {
            return open_fake(decks, want);
        }
        #[cfg(any(windows, target_os = "linux"))]
        if let Some(o) = want.and_then(|k| open_exclusive(decks, k)) {
            return Some(o);
        }
        open_cpal(decks)
    }
}

fn open_fake(decks: &[Arc<DeckOut>; 2], want: Option<u64>) -> Option<Opened> {
    use std::io::Write;
    static OPENED: AtomicU32 = AtomicU32::new(0);
    let shared = FAKE_SR.load(Ordering::Relaxed);
    let sr = want.map_or(shared, key_rate);
    let stop = Arc::new(AtomicBool::new(false));
    let s = stop.clone();
    let mut mixer = Mixer::new(decks.clone(), sr);
    if let Some(k) = want {
        mixer = mixer.exclusive(k);
    }
    // testy bez głośników: surowe f32 stereo po całym łańcuchu efektów; każde następne otwarcie ma własny plik
    let mut tap = std::env::var_os("ZENITH_AUDIO_TAP")
        .and_then(|mut p| {
            match OPENED.fetch_add(1, Ordering::Relaxed) {
                0 => {}
                n => p.push(format!(".{n}")),
            }
            std::fs::File::create(p).ok()
        })
        .map(std::io::BufWriter::new);
    std::thread::Builder::new()
        .name("zaudio-null".into())
        .spawn(move || {
            let n = sr as usize / 100;
            let mut buf = vec![0f32; n * 2];
            let start = Instant::now();
            let mut done = 0u64;
            while !s.load(Ordering::SeqCst) {
                mixer.render(&mut buf);
                if let Some(t) = tap.as_mut() {
                    let bytes: Vec<u8> = buf.iter().flat_map(|v| v.to_le_bytes()).collect();
                    let _ = t.write_all(&bytes);
                }
                done += n as u64;
                let due = start + Duration::from_micros(done * 1_000_000 / u64::from(sr));
                if let Some(w) = due.checked_duration_since(Instant::now()) {
                    std::thread::sleep(w);
                }
            }
        })
        .ok()?;
    exclusive::set_out(OutFmt {
        exclusive: want.is_some(),
        rate: sr,
        sample: Sample::F32,
    });
    Some(Opened {
        dev: Device::Fake { stop, sr: shared },
        sr,
        name: None,
        key: want,
    })
}

// odmowa urządzenia nie zostawia ciszy: zapisujemy powód dla okna i gra zwykły strumień współdzielony
#[cfg(any(windows, target_os = "linux"))]
fn open_exclusive(decks: &[Arc<DeckOut>; 2], want: u64) -> Option<Opened> {
    let (_, name) = pick_output(&cpal::default_host())?;
    match exclusive::device::open(decks.clone(), name.clone(), want) {
        Ok((stream, o)) => {
            exclusive::set_out(o);
            Some(Opened {
                dev: Device::Excl(stream),
                sr: o.rate,
                name: Some(name),
                key: Some(key(o.rate, key_bits(want))),
            })
        }
        Err(reason) => {
            exclusive::fail(reason);
            None
        }
    }
}

fn open_cpal(decks: &[Arc<DeckOut>; 2]) -> Option<Opened> {
    use cpal::traits::{DeviceTrait, StreamTrait};
    let (dev, name) = pick_output(&cpal::default_host())?;
    // cpal otwiera PCM już przy pytaniu o format i używa go ponownie, więc kierunek obowiązuje od tego miejsca
    let _route = sinks::Route::to(&name);
    let sup = dev.default_output_config().ok()?;
    let sr = sup.sample_rate().0;
    let ch = sup.channels() as usize;
    let base: cpal::StreamConfig = sup.config();
    let broken = Arc::new(AtomicBool::new(false));
    let build_with = |cfg: &cpal::StreamConfig| {
        let b = broken.clone();
        let err = move |e: cpal::StreamError| {
            crate::diag::warn(format!("[zaudio] output error: {e}"));
            b.store(true, Ordering::Relaxed);
        };
        let mixer = Mixer::new(decks.clone(), sr);
        match sup.sample_format() {
            cpal::SampleFormat::F32 => build::<f32>(&dev, cfg, ch, mixer, err),
            cpal::SampleFormat::F64 => build::<f64>(&dev, cfg, ch, mixer, err),
            cpal::SampleFormat::I8 => build::<i8>(&dev, cfg, ch, mixer, err),
            cpal::SampleFormat::I16 => build::<i16>(&dev, cfg, ch, mixer, err),
            cpal::SampleFormat::I32 => build::<i32>(&dev, cfg, ch, mixer, err),
            cpal::SampleFormat::I64 => build::<i64>(&dev, cfg, ch, mixer, err),
            cpal::SampleFormat::U8 => build::<u8>(&dev, cfg, ch, mixer, err),
            cpal::SampleFormat::U16 => build::<u16>(&dev, cfg, ch, mixer, err),
            cpal::SampleFormat::U32 => build::<u32>(&dev, cfg, ch, mixer, err),
            cpal::SampleFormat::U64 => build::<u64>(&dev, cfg, ch, mixer, err),
            other => {
                crate::diag::error(format!("[zaudio] unsupported sample format {other:?}"));
                None
            }
        }
    };
    #[cfg_attr(windows, allow(unused_mut))]
    let mut fixed = None;
    // ALSA/CoreAudio domyślnie budzą wątek co kilka ms; ~43 ms bufora to kilka razy mniej wybudzeń.
    // WASAPI ma własny okres
    #[cfg(not(windows))]
    if let cpal::SupportedBufferSize::Range { min, max } = *sup.buffer_size() {
        if min <= max {
            let cfg = cpal::StreamConfig {
                buffer_size: cpal::BufferSize::Fixed(2048u32.clamp(min, max)),
                ..base.clone()
            };
            fixed = build_with(&cfg);
        }
    }
    let stream = match fixed {
        Some(s) => s,
        None => build_with(&base)?,
    };
    if let Err(e) = stream.play() {
        crate::diag::error(format!("[zaudio] output play failed: {e}"));
        return None;
    }
    // wyjście otwiera się od nowa po każdej pauzie, a mikser potrafi w tym czasie zmienić częstotliwość
    crate::diag::log(format!(
        "[zaudio] output {name}: {sr} Hz, {ch} ch, {:?}",
        sup.sample_format()
    ));
    exclusive::set_out(OutFmt {
        exclusive: false,
        rate: sr,
        sample: match sup.sample_format() {
            cpal::SampleFormat::F32 | cpal::SampleFormat::F64 => Sample::F32,
            cpal::SampleFormat::I32
            | cpal::SampleFormat::I64
            | cpal::SampleFormat::U32
            | cpal::SampleFormat::U64 => Sample::I32,
            _ => Sample::I16,
        },
    });
    Some(Opened {
        dev: Device::Real {
            _stream: stream,
            broken,
        },
        sr,
        name: Some(name),
        key: None,
    })
}

/// Ile razy karta nie doczekała się dźwięku, bo wątek wyjścia ruszył za późno.
static EMPTY: AtomicU32 = AtomicU32::new(0);

/// cpal 0.15 podaje SetThreadPriority numer wątku zamiast uchwytu, więc bez tego wątek gra ze zwykłym priorytetem.
#[cfg(windows)]
pub(super) fn urgent() {
    use windows_sys::Win32::System::Threading::{
        GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL,
    };
    // SAFETY: pseudo-uchwyt bieżącego wątku, którego się nie zamyka
    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL) };
}

fn build<T>(
    dev: &cpal::Device,
    cfg: &cpal::StreamConfig,
    ch: usize,
    mut mixer: Mixer,
    err: impl FnMut(cpal::StreamError) + Send + 'static,
) -> Option<cpal::Stream>
where
    T: cpal::SizedSample + cpal::FromSample<f32>,
{
    use cpal::traits::DeviceTrait;
    let mut scratch: Vec<f32> = vec![0.0; 4096 * 2];
    let (mut calls, mut full, mut last) = (0u32, 0usize, 0usize);
    dev.build_output_stream(
        cfg,
        move |data: &mut [T], info: &cpal::OutputCallbackInfo| {
            #[cfg(windows)]
            if calls == 0 {
                urgent();
            }
            // pierwsze wywołania napełniają bufor karty; później prośba o cały znaczy, że zdążył się opróżnić
            calls = calls.saturating_add(1);
            if cfg!(windows) && calls > 8 && data.len() >= full && last < full {
                EMPTY.fetch_add(1, Ordering::Relaxed);
            }
            (full, last) = (full.max(data.len()), data.len());
            let ts = info.timestamp();
            if let Some(l) = ts.playback.duration_since(&ts.callback) {
                LATENCY_US.store(
                    l.as_micros().min(u32::MAX as u128) as u32,
                    Ordering::Relaxed,
                );
            }
            let frames = data.len() / ch.max(1);
            if scratch.len() < frames * 2 {
                scratch.resize(frames * 2, 0.0);
            }
            let mix = &mut scratch[..frames * 2];
            mixer.render(mix);
            for (f, out) in data.chunks_exact_mut(ch.max(1)).enumerate() {
                let (l, r) = (mix[f * 2], mix[f * 2 + 1]);
                match ch {
                    1 => out[0] = T::from_sample((l + r) * 0.5),
                    // tor miksera jest stereo (dekoder zgrywa pliki 5.1), więc na 5.1 gra przednia para
                    _ => {
                        out[0] = T::from_sample(l);
                        out[1] = T::from_sample(r);
                        for o in out.iter_mut().skip(2) {
                            *o = T::from_sample(0.0);
                        }
                    }
                }
            }
        },
        err,
        None,
    )
    .map_err(|e| crate::diag::error(format!("[zaudio] output open failed: {e}")))
    .ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::cell::Cell;

    // liczy operacje na stercie osobno w każdym wątku; poza tym zwykły alokator systemu
    struct Counting;

    thread_local! {
        static HEAP_OPS: Cell<usize> = const { Cell::new(0) };
    }

    fn heap_op() {
        let _ = HEAP_OPS.try_with(|c| c.set(c.get() + 1));
    }

    // SAFETY: każde wywołanie idzie do System z tym samym Layout, a licznik w Cell nie alokuje i nie panikuje
    unsafe impl GlobalAlloc for Counting {
        unsafe fn alloc(&self, l: Layout) -> *mut u8 {
            heap_op();
            System.alloc(l)
        }
        unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
            heap_op();
            System.alloc_zeroed(l)
        }
        unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
            heap_op();
            System.dealloc(p, l)
        }
    }

    #[global_allocator]
    static ALLOC: Counting = Counting;

    #[test]
    fn the_system_is_asked_rarely_once_it_reports_changes_itself() {
        let ms = |watched, want, cur| recheck_every(watched, want, cur).as_millis();
        assert_eq!(ms(true, Some("USB"), Some("Speakers")), 30_000);
        assert_eq!(ms(false, None, Some("Speakers")), 500);
        assert_eq!(ms(false, Some("USB"), Some("USB")), 500);
        assert_eq!(ms(false, Some("USB"), Some("Speakers")), 2_000);
    }

    #[test]
    fn the_audio_callback_neither_allocates_nor_frees() {
        use super::super::dsp::PeqKind;
        let a = deck_with(960, 0.2);
        a.queue().chunks.push_back(Chunk {
            t0: 10.02,
            step: 1.0 / 48000.0,
            data: vec![0.2; 4800 * 2],
            ..Chunk::default()
        });
        a.queue().frames += 4800;
        a.set_gain(1.0);
        a.playing.store(true, Ordering::Relaxed);
        let mut m = Mixer::new([a.clone(), Arc::new(DeckOut::default())], 48000);
        let mut out = vec![0f32; 480 * 2];
        let mut peq = Peq::new(48000.0);
        let band = PeqBand {
            kind: PeqKind::Peak,
            freq: 1000.0,
            gain: 3.0,
            q: 1.0,
        };
        m.render(&mut out);
        let before = HEAP_OPS.with(Cell::get);
        // drugi render kończy pierwszy fragment, trzeci gra z kolejnego
        m.render(&mut out);
        m.render(&mut out);
        peq.set(&[band; 3], -3.0);
        peq.set(&[], 0.0);
        assert_eq!(
            HEAP_OPS.with(Cell::get),
            before,
            "the audio thread touched the heap"
        );
        assert_eq!(
            a.queue().played,
            1,
            "the finished chunk waits for the decoder"
        );
    }

    fn deck_with(frames: usize, v: f32) -> Arc<DeckOut> {
        let d = Arc::new(DeckOut::default());
        d.queue().chunks.push_back(Chunk {
            t0: 10.0,
            step: 1.0 / 48000.0,
            data: vec![v; frames * 2],
            ..Chunk::default()
        });
        d.queue().frames = frames;
        d
    }

    // ustawienia korektora są globalne, więc mierzy osobny proces, żeby nie zmienić wyników sąsiednich testów
    #[test]
    fn equalizer_and_headphone_profile_reach_the_output() {
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--nocapture", "measures_the_output_curve"])
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(text.contains("1 passed"), "{text}");
    }

    #[test]
    #[ignore = "sets the global equalizer; started by the test above"]
    fn measures_the_output_curve() {
        #[derive(serde::Deserialize)]
        struct Profile {
            preamp: f64,
            bands: Vec<PeqBand>,
        }
        #[derive(serde::Deserialize)]
        struct Fixture {
            bands: Vec<f64>,
            bass: f64,
            peq: Profile,
            hz: Vec<f64>,
            db: Vec<f64>,
        }
        let f: Fixture = serde_json::from_str(include_str!("equalizer.json")).unwrap();
        let level = |v: &[f32]| (v.iter().map(|s| (*s as f64).powi(2)).sum::<f64>()).sqrt();
        let gain = |hz: f64| {
            let d = deck_with(96_000, 0.0);
            for (i, fr) in d.queue().chunks[0]
                .data
                .as_chunks_mut::<2>()
                .0
                .iter_mut()
                .enumerate()
            {
                let t = i as f64 / 48_000.0;
                *fr = [0.02 * (std::f64::consts::TAU * hz * t).sin() as f32; 2];
            }
            let dry = d.queue().chunks[0].data[96_000..].to_vec();
            d.set_gain(1.0);
            d.playing.store(true, Ordering::Relaxed);
            let mut m = Mixer::new([d, Arc::new(DeckOut::default())], 48_000);
            let mut out = vec![0f32; 96_000 * 2];
            for part in out.chunks_mut(960) {
                m.render(part);
            }
            20.0 * (level(&out[96_000..]) / level(&dry)).log10()
        };
        assert!(gain(1000.0).abs() < 0.01, "no equalizer, no change");
        set_eq(&f.bands, f.bass);
        set_peq(&f.peq.bands, f.peq.preamp);
        let got: Vec<f64> = f.hz.iter().map(|&hz| gain(hz)).collect();
        println!("curve {got:.2?}");
        assert_eq!(f.db.len(), got.len());
        // krzywa jest ta sama, tylko cała niżej o zapas pod podbicia
        let room = 20.0 * super::super::dsp::headroom(&f.bands).log10();
        for ((hz, g), want) in f.hz.iter().zip(&got).zip(&f.db) {
            assert!(
                (g - room - want).abs() < 0.1,
                "{hz} Hz: {g}, expected {want}"
            );
        }
    }

    #[test]
    fn only_a_vanished_output_counts_as_lost() {
        let list = |n: &[&str]| n.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let speakers = Some("Speakers");
        // słuchawki odłączone: następne byłyby głośniki, a słuchawek nie ma na liście
        assert!(lost(Some("Buds"), speakers, &list(&["Speakers"])));
        assert!(
            lost(Some("Buds"), None, &list(&[])),
            "no output left at all"
        );
        // użytkownik przełączył domyślne wyjście w systemie: słuchawki wciąż są podłączone
        assert!(!lost(Some("Buds"), speakers, &list(&["Buds", "Speakers"])));
        // ten sam sprzęt po zmianie formatu albo chwilowym błędzie
        assert!(!lost(Some("Buds"), Some("Buds"), &list(&[])));
        assert!(!lost(None, speakers, &list(&["Speakers"])));
    }

    #[test]
    fn a_stalled_output_is_reopened_until_it_returns() {
        let t0 = Instant::now();
        let at = |s: u64| t0 + Duration::from_secs(s);
        let mut s = Stall::default();
        assert_eq!(s.check(1, at(0), true), None);
        assert_eq!(s.check(1, at(4), true), None);
        assert_eq!(
            s.check(1, at(6), true),
            Some((true, Duration::from_secs(6)))
        );
        assert_eq!((s.tries, s.check(1, at(9), true)), (1, None));
        // nowy strumień też milczy: następna próba, ale już bez raportu
        assert!(s.check(1, at(11), true).is_some_and(|(again, _)| again) && s.tries == 2);
        assert_eq!(
            s.check(2, at(21), true),
            Some((false, Duration::from_secs(21)))
        );
        assert_eq!(s.tries, 0);
        // pauza i przerwa po uśpieniu zerują zegar zamiast liczyć je jako zawieszenie
        assert_eq!(s.check(2, at(40), false), None);
        assert_eq!(s.check(2, at(45), true), None);
        assert_eq!(s.check(2, at(49), true), None);
        assert!(s.check(2, at(51), true).is_some_and(|(again, _)| again));
        assert_eq!((s.check(2, at(52), false), s.tries), (None, 1));
        assert_eq!(s.check(2, at(60), true), None);
        assert_eq!(
            s.check(3, at(61), true),
            Some((false, Duration::from_secs(1)))
        );
    }

    #[test]
    fn the_guest_swells_and_fades_without_a_step() {
        let mut g = Guest {
            pcm: vec![1.0; 2 * 48000],
            sr: 48000,
            gain: 0.5,
            at: 0,
            end: 48000,
        };
        let mut out = vec![0.0; 2 * 50000];
        g.mix(&mut out, false);
        assert!(max_step(&out) < 0.001, "{}", max_step(&out));
        assert_eq!((out[2 * 24000], out[2 * 49000]), (0.5, 0.0));
        assert_eq!(g.at, 48000);
    }

    #[test]
    fn mixes_both_decks_with_ramped_gain() {
        let a = deck_with(48000, 0.5);
        let b = deck_with(48000, 0.5);
        a.set_gain(1.0);
        b.set_gain(0.0);
        a.playing.store(true, Ordering::Relaxed);
        b.playing.store(true, Ordering::Relaxed);
        let mut m = Mixer::new([a.clone(), b.clone()], 48000);
        let mut out = vec![0f32; 4800 * 2];
        m.render(&mut out);
        assert!(out[0] < 0.05, "gain ramps in, no click: {}", out[0]);
        assert!((out[out.len() - 1] - 0.5).abs() < 0.01);
        assert!((a.pos() - 10.1).abs() < 1e-6);
        b.set_gain(1.0);
        m.render(&mut out);
        let ceil = super::super::dsp::LIMIT_CEIL;
        assert!(
            (out[out.len() - 1] - ceil).abs() < 0.01,
            "sum above ceiling is limited"
        );
    }

    #[test]
    fn reports_starve_and_drain() {
        let a = deck_with(100, 0.1);
        a.set_gain(1.0);
        a.playing.store(true, Ordering::Relaxed);
        let mut m = Mixer::new([a.clone(), Arc::new(DeckOut::default())], 48000);
        let mut out = vec![0f32; 480 * 2];
        m.render(&mut out);
        assert!(a.starved.load(Ordering::Relaxed));
        assert!(!a.drained.load(Ordering::Relaxed));
        a.queue().eof = true;
        m.render(&mut out);
        assert!(a.drained.load(Ordering::Relaxed));
    }

    #[test]
    fn paused_deck_keeps_its_queue() {
        let a = deck_with(1000, 0.3);
        a.set_gain(1.0);
        let mut m = Mixer::new([a.clone(), Arc::new(DeckOut::default())], 48000);
        let mut out = vec![1f32; 480 * 2];
        assert!(!m.render(&mut out));
        assert!(out.iter().all(|s| *s == 0.0));
        assert_eq!(a.queue().frames, 1000);
    }

    #[test]
    fn armed_deck_starts_on_the_sample_the_other_ends() {
        let a = deck_with(100, 0.2);
        a.queue().eof = true;
        a.set_gain(1.0);
        a.playing.store(true, Ordering::Relaxed);
        let b = deck_with(1000, 0.7);
        b.set_gain(1.0);
        assert!(a.left().is_some_and(|s| s > 0.0) && b.left().is_none());
        b.armed.store(true, Ordering::Relaxed);
        let mut m = Mixer::new([a.clone(), b.clone()], 48000);
        m.cur[0] = 1.0;
        let mut out = vec![0f32; 960 * 2];
        m.render(&mut out);
        assert!(b.playing.load(Ordering::Relaxed) && !b.armed.load(Ordering::Relaxed));
        assert!(a.drained.load(Ordering::Relaxed));
        assert_eq!(b.queue().frames, 1000 - 860);
        // 239 ramek to linia opóźnienia limitera; potem 100 ramek starego utworu i od razu nowy, bez ciszy
        let left: Vec<f32> = out.iter().step_by(2).copied().collect();
        assert!(left[239..339].iter().all(|v| (v - 0.2).abs() < 0.01));
        assert!(left[339..].iter().all(|v| (v - 0.7).abs() < 0.01));
    }

    #[test]
    fn pause_fades_out_without_eating_queue() {
        let a = deck_with(48000, 0.5);
        a.set_gain(1.0);
        a.playing.store(true, Ordering::Relaxed);
        let mut m = Mixer::new([a.clone(), Arc::new(DeckOut::default())], 48000);
        let mut out = vec![0f32; 4800 * 2];
        m.render(&mut out);
        let left = a.queue().frames;
        a.playing.store(false, Ordering::Relaxed);
        // limiter oddaje najpierw 5 ms ze swojej linii opóźnienia, dalej ma być już tylko opadanie
        let mut all = Vec::new();
        let mut buf = vec![0f32; 128 * 2];
        while m.render(&mut buf) {
            all.extend(buf.iter().step_by(2).copied());
            assert!(all.len() < 48000, "tail ends");
        }
        assert!(all[0] > 0.45);
        assert!(
            all.windows(2).all(|w| w[1] <= w[0] + 1e-6),
            "no jump back up"
        );
        assert!(*all.last().unwrap() < 0.01);
        assert!(m.tail[0] > 0);
        assert_eq!(a.queue().frames, left);
    }

    #[test]
    fn a_long_pause_fade_lasts_as_long_as_asked_and_then_is_forgotten() {
        let a = deck_with(96000, 0.5);
        a.set_gain(1.0);
        a.playing.store(true, Ordering::Relaxed);
        let mut m = Mixer::new([a.clone(), Arc::new(DeckOut::default())], 48000);
        m.render(&mut vec![0f32; 9600 * 2]);
        assert!(a.resumed());
        a.glide.store(280, Ordering::Relaxed);
        a.playing.store(false, Ordering::Relaxed);
        let mut buf = vec![0f32; 480 * 2];
        for _ in 0..14 {
            m.render(&mut buf);
        }
        assert!((0.05..0.1).contains(&m.cur[0]), "140 ms: {}", m.cur[0]);
        while m.render(&mut buf) {}
        assert_eq!(a.glide.load(Ordering::Relaxed), 0);
        a.glide.store(280, Ordering::Relaxed);
        a.playing.store(true, Ordering::Relaxed);
        for _ in 0..14 {
            m.render(&mut buf);
        }
        assert!((0.9..0.95).contains(&m.cur[0]), "140 ms: {}", m.cur[0]);
    }

    fn render_left(m: &mut Mixer, frames: usize, all: &mut Vec<f32>) -> bool {
        let mut buf = vec![0f32; frames * 2];
        let on = m.render(&mut buf);
        all.extend(buf.iter().step_by(2).copied());
        on
    }

    fn max_step(all: &[f32]) -> f32 {
        all.windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0, f32::max)
    }

    #[test]
    fn the_vocal_slider_acts_at_once_and_without_a_step() {
        let a = deck_with(48000, 0.2);
        a.queue().chunks[0].voice = vec![vec![0.4; 48000 * 2]];
        a.set_gain(1.0);
        a.playing.store(true, Ordering::Relaxed);
        let mut m = Mixer::new([a, Arc::new(DeckOut::default())], 48000);
        let mut all = Vec::new();
        let mut level = |v: f32| {
            set_vocals(v);
            render_left(&mut m, 4800, &mut all);
            let last = *all.last().unwrap();
            (last * 100.0).round() / 100.0
        };
        assert_eq!([level(0.0), level(0.5), level(1.0)], [0.2, 0.4, 0.6]);
        assert!(max_step(&all[300..]) < 0.01);
    }

    #[test]
    fn practice_levels_reach_every_track_and_leave_plain_songs_alone() {
        let a = deck_with(48000, 0.1);
        let sides = [0.2, 0.3, 0.05].map(|v| vec![v; 48000 * 2]);
        a.queue().chunks[0].voice = sides.to_vec();
        a.set_gain(1.0);
        a.playing.store(true, Ordering::Relaxed);
        let mut m = Mixer::new([a, Arc::new(DeckOut::default())], 48000);
        let mut level = |mix: Mix| {
            set_parts(mix);
            let mut all = Vec::new();
            render_left(&mut m, 4800, &mut all);
            (all.last().unwrap() * 100.0).round() / 100.0
        };
        assert_eq!(level([1.0; 4]), 0.65);
        assert_eq!(level([1.0, 0.0, 1.0, 1.0]), 0.45);
        assert_eq!(level([0.0, 0.0, 0.5, 0.0]), 0.15);
        let plain = Chunk {
            data: vec![0.5; 2],
            ..Chunk::default()
        };
        assert_eq!(plain.at(0, &[0.0; 4]), [0.5; 2]);
        set_parts([1.0; 4]);
    }

    #[test]
    fn seek_flush_fades_out_and_new_data_ramps_in() {
        after_a_seek(480);
        // dane po przewinięciu zdążyły przed następnym buforem wyjścia
        after_a_seek(0);
    }

    #[test]
    fn a_wave_cut_in_the_middle_does_not_break() {
        let sine = |from: f64| Chunk {
            step: 1.0 / 48000.0,
            data: (0..96_000)
                .map(|n| {
                    0.4 * ((from + (n / 2) as f64 / 48.0) * std::f64::consts::TAU).sin() as f32
                })
                .collect(),
            ..Chunk::default()
        };
        for gap in [0, 480] {
            let a = deck_with(48000, 0.0);
            a.queue().chunks[0] = sine(0.0);
            a.set_gain(1.0);
            a.playing.store(true, Ordering::Relaxed);
            let mut m = Mixer::new([a.clone(), Arc::new(DeckOut::default())], 48000);
            let mut all = Vec::new();
            // 36 to ćwierć okresu za szczytem, czyli przejście przez zero, gdzie fala jest najbardziej stroma
            render_left(&mut m, 4836, &mut all);
            let mut q = a.queue();
            q.flush();
            // drugie przewinięcie przed następnym buforem
            q.flush();
            drop(q);
            render_left(&mut m, gap, &mut all);
            let mut q = a.queue();
            q.chunks.push_back(sine(0.3));
            q.frames = 48000;
            drop(q);
            render_left(&mut m, 4800, &mut all);
            let bend = all[2400..]
                .windows(3)
                .map(|w| (w[2] - 2.0 * w[1] + w[0]).abs())
                .fold(0.0, f32::max);
            assert!(bend < 0.014, "gap {gap}: {bend}");
        }
    }

    fn after_a_seek(gap: usize) {
        let a = deck_with(48000, 0.5);
        a.set_gain(1.0);
        a.playing.store(true, Ordering::Relaxed);
        let mut m = Mixer::new([a.clone(), Arc::new(DeckOut::default())], 48000);
        let mut all = Vec::new();
        render_left(&mut m, 4800, &mut all);
        a.queue().flush();
        render_left(&mut m, gap, &mut all);
        assert_eq!(a.starved.load(Ordering::Relaxed), gap > 0);
        let mut q = a.queue();
        q.chunks.push_back(Chunk {
            t0: 2.0,
            step: 1.0 / 48000.0,
            data: vec![-0.5; 48000 * 2],
            ..Chunk::default()
        });
        q.frames = 48000;
        drop(q);
        render_left(&mut m, 4800, &mut all);
        assert!(
            max_step(&all[300..]) < 0.01,
            "no click: {}",
            max_step(&all[300..])
        );
        assert!((all.last().unwrap() + 0.5).abs() < 0.01);
    }

    fn ramp_deck(frames: usize, k: u64) -> Arc<DeckOut> {
        let d = deck_with(frames, 0.0);
        let mut q = d.queue();
        for (j, s) in q.chunks[0].data.iter_mut().enumerate() {
            *s = ((j * 7919) % 65536) as f32 / 32768.0 - 1.0;
        }
        drop(q);
        d.set_key(k);
        d
    }

    #[test]
    fn a_starved_deck_waits_for_a_reserve_instead_of_playing_crumbs() {
        let a = deck_with(480, 0.5);
        a.set_gain(1.0);
        a.playing.store(true, Ordering::Relaxed);
        let mut m = Mixer::new([a.clone(), Arc::new(DeckOut::default())], 48000);
        let mut all = Vec::new();
        render_left(&mut m, 960, &mut all);
        assert!(a.starved.load(Ordering::Relaxed));
        let feed = |frames: usize, eof: bool| {
            let mut q = a.queue();
            q.chunks.push_back(Chunk {
                step: 1.0 / 48000.0,
                data: vec![0.5; frames * 2],
                ..Chunk::default()
            });
            q.frames += frames;
            q.eof = eof;
        };
        feed(4800, false);
        render_left(&mut m, 960, &mut all);
        assert_eq!(a.queue().frames, 4800, "a tenth of a second is not enough");
        feed(4800, true);
        render_left(&mut m, 960, &mut all);
        assert_eq!(
            a.queue().frames,
            9600 - 960,
            "the end of a file plays however short"
        );
    }

    #[test]
    fn the_first_crumb_after_a_seek_waits_for_the_rest() {
        let a = deck_with(48000, 0.5);
        a.set_gain(1.0);
        a.playing.store(true, Ordering::Relaxed);
        let mut m = Mixer::new([a.clone(), Arc::new(DeckOut::default())], 48000);
        let mut all = Vec::new();
        render_left(&mut m, 4800, &mut all);
        let feed = |frames: usize| {
            let mut q = a.queue();
            q.chunks.push_back(Chunk {
                step: 1.0 / 48000.0,
                data: vec![0.5; frames * 2],
                ..Chunk::default()
            });
            q.frames += frames;
        };
        a.queue().flush();
        feed(240);
        render_left(&mut m, 960, &mut all);
        assert_eq!(a.queue().frames, 240, "5 ms on its own is a click");
        feed(48000);
        render_left(&mut m, 960, &mut all);
        assert_eq!(a.queue().frames, 48240 - 960);
    }

    // ogranicznik stoi w torze zawsze, więc nawet niezmienione próbki wychodzą 5 ms później
    const LATE: usize = (44100 / 200 - 1) * 2;

    #[test]
    fn exclusive_mixer_passes_samples_untouched() {
        let k = key(44100, 16);
        let a = ramp_deck(48000, k);
        let want = a.queue().chunks[0].data.clone();
        // suwak głośności, normalizacja i ducking nie działają: liczy się tylko, czy deck jest wyciszony
        a.set_gain(0.3);
        a.playing.store(true, Ordering::Relaxed);
        let mut m = Mixer::new([a.clone(), Arc::new(DeckOut::default())], 44100).exclusive(k);
        let mut out = vec![0f32; 480 * 2];
        for _ in 0..20 {
            m.render(&mut out);
        }
        assert_eq!(
            out,
            want[19 * 960 - LATE..20 * 960 - LATE],
            "after the ramp-in every bit is kept"
        );
        m.eq.set(&[-12.0; 15], 0.0);
        let level = |v: &[f32]| v.iter().map(|x| x * x).sum::<f32>();
        for _ in 0..40 {
            m.render(&mut out);
        }
        assert!(
            level(&out) < level(&want[59 * 960..60 * 960]) * 0.2,
            "the equalizer works in exclusive mode too"
        );
        m.eq.set(&[], 0.0);
        for _ in 0..30 {
            m.render(&mut out);
        }
        assert_eq!(
            out,
            want[89 * 960 - LATE..90 * 960 - LATE],
            "a flat one is bit-perfect again"
        );
        a.set_gain(0.0);
        for _ in 0..20 {
            m.render(&mut out);
        }
        assert!(
            out.iter().all(|s| s.abs() < 1e-3),
            "zero volume still mutes"
        );
    }

    #[test]
    fn exclusive_mode_blends_two_songs_and_is_exact_again_after_the_fade() {
        let k = key(44100, 16);
        let (a, b) = (ramp_deck(48000, k), ramp_deck(48000, k));
        let want = b.queue().chunks[0].data.clone();
        for c in &mut a.queue().chunks {
            c.data.fill(0.9);
        }
        for (d, fade) in [(&a, 0.8), (&b, 0.6)] {
            d.set_gain(0.3);
            d.set_fade(fade);
            d.playing.store(true, Ordering::Relaxed);
        }
        let mut m = Mixer::new([a.clone(), b.clone()], 44100).exclusive(k);
        let mut out = vec![0f32; 480 * 2];
        for _ in 0..20 {
            m.render(&mut out);
        }
        // stary to stałe 0,9, nowy to szum wokół zera: średnia pokazuje pierwszy, rozrzut drugi
        let mean = out.iter().sum::<f32>() / out.len() as f32;
        let (low, high) = out
            .iter()
            .fold((1f32, -1f32), |r, s| (r.0.min(*s), r.1.max(*s)));
        assert!(
            mean > 0.4 && high - low > 0.5 && high <= 1.0,
            "{mean} {low} {high}"
        );
        // koniec przejścia: stary deck milknie, a nowy wraca do bitów z pliku
        a.playing.store(false, Ordering::Relaxed);
        b.set_fade(1.0);
        for _ in 0..40 {
            m.render(&mut out);
        }
        assert_eq!(out, want[59 * 960 - LATE..60 * 960 - LATE]);
    }

    #[test]
    fn exclusive_mode_tames_peaks_only_in_lossy_songs() {
        for (bits, tamed) in [(0, true), (16, false)] {
            let k = key(44100, bits);
            let a = ramp_deck(48000, k);
            for c in &mut a.queue().chunks {
                c.data.fill(1.2);
            }
            a.set_gain(1.0);
            a.playing.store(true, Ordering::Relaxed);
            let mut m = Mixer::new([a, Arc::new(DeckOut::default())], 44100).exclusive(k);
            let mut out = vec![0f32; 960];
            for _ in 0..20 {
                m.render(&mut out);
            }
            assert_eq!(out.iter().all(|s| s.abs() < 1.0), tamed, "{bits} bits");
        }
    }

    #[test]
    fn exclusive_gapless_is_exact_and_a_new_format_waits_for_its_stream() {
        let k = key(44100, 16);
        let a = ramp_deck(100, k);
        a.queue().eof = true;
        a.set_gain(1.0);
        a.playing.store(true, Ordering::Relaxed);
        let b = ramp_deck(1000, key(96000, 24));
        b.set_gain(1.0);
        b.armed.store(true, Ordering::Relaxed);
        let mut m = Mixer::new([a.clone(), b.clone()], 44100).exclusive(k);
        m.cur[0] = 1.0;
        let mut out = vec![0f32; 480 * 2];
        m.render(&mut out);
        assert!(b.playing.load(Ordering::Relaxed), "the album moves on");
        assert_eq!(
            b.queue().frames,
            1000,
            "nothing of it played at the wrong rate"
        );
        assert!(out[LATE + 200..].iter().all(|s| *s == 0.0));

        let a = ramp_deck(100, k);
        a.queue().eof = true;
        a.set_gain(1.0);
        a.playing.store(true, Ordering::Relaxed);
        let b = ramp_deck(1000, k);
        let next = b.queue().chunks[0].data.clone();
        b.set_gain(1.0);
        b.armed.store(true, Ordering::Relaxed);
        let mut m = Mixer::new([a.clone(), b.clone()], 44100).exclusive(k);
        m.cur[0] = 1.0;
        m.render(&mut out);
        assert_eq!(
            out[LATE + 200..],
            next[..760 - LATE],
            "same format follows on the next sample"
        );
    }

    #[test]
    fn shared_mixer_holds_a_deck_decoded_for_another_rate() {
        let a = deck_with(4800, 0.5);
        a.set_key(key(44100, 0));
        a.set_gain(1.0);
        a.playing.store(true, Ordering::Relaxed);
        let mut m = Mixer::new([a.clone(), Arc::new(DeckOut::default())], 48000);
        let mut out = vec![0f32; 480 * 2];
        assert!(!m.render(&mut out));
        assert_eq!(a.queue().frames, 4800);
        a.set_key(key(48000, 0));
        assert!(m.render(&mut out));
    }

    #[test]
    fn clear_while_playing_or_pausing_fades_out() {
        for pause_first in [false, true] {
            let a = deck_with(48000, 0.5);
            a.set_gain(1.0);
            a.playing.store(true, Ordering::Relaxed);
            let mut m = Mixer::new([a.clone(), Arc::new(DeckOut::default())], 48000);
            let mut all = Vec::new();
            render_left(&mut m, 4800, &mut all);
            if pause_first {
                a.playing.store(false, Ordering::Relaxed);
                render_left(&mut m, 128, &mut all);
            }
            a.playing.store(false, Ordering::Relaxed);
            a.queue().flush();
            while render_left(&mut m, 128, &mut all) {
                assert!(all.len() < 48000, "tail ends");
            }
            assert!(
                max_step(&all[300..]) < 0.01,
                "no click: {}",
                max_step(&all[300..])
            );
            assert!(all.last().unwrap().abs() < 1e-3);
        }
    }
}
