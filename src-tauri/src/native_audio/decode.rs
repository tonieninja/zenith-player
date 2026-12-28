use super::blend::{self, Env};
use super::dsp::{
    downmix, norm_update, to_stereo, vorbis_layout, Loudness, NormLevel, Resampler, Wsola,
};
use super::gapless::{self, Edit};
use super::output::{Chunk, DeckOut};
use super::source::{Buf, Reader};
use std::io::{Read, Seek, SeekFrom};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use symphonia::core::audio::{Channels, SampleBuffer};
use symphonia::core::codecs::{
    CodecParameters, Decoder, CODEC_TYPE_AAC, CODEC_TYPE_ALAC, CODEC_TYPE_MP3, CODEC_TYPE_NULL,
    CODEC_TYPE_OPUS, CODEC_TYPE_VORBIS,
};
use symphonia::core::errors::Error as SymError;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo};
use symphonia::core::io::{MediaSource, MediaSourceStream, MediaSourceStreamOptions};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use symphonia::core::sample::SampleFormat;
use symphonia::core::units::{Time, TimeBase};

pub static NORM_ON: AtomicBool = AtomicBool::new(false);
// tonacja w centach; sesja czyta ją przy otwarciu i przewinięciu, więc zmianę wprowadza seek w miejscu, jak przy tempie
pub static PITCH_CENTS: AtomicI32 = AtomicI32::new(0);
pub static SKIP_SILENCE: AtomicBool = AtomicBool::new(false);
pub static TRIM_TAILS: AtomicBool = AtomicBool::new(false);
// -50 dBFS w szczycie: cisza po kodeku stratnym nie jest cyfrowym zerem, a wyciszenia schodzą niżej dopiero na końcu
const SILENCE_PEAK: f32 = 0.0032;
// (krótsza pauza w utworze zostaje, próg szczytu)
static SILENCE: Mutex<(f64, f32)> = Mutex::new((0.3, SILENCE_PEAK));
static TAIL_DB: Mutex<f64> = Mutex::new(-45.0);

pub fn skip_silence(on: bool, keep: f64, peak: f64) {
    let peak = 10f64.powf(peak.clamp(-70.0, -30.0) / 20.0) as f32;
    *SILENCE.lock().unwrap_or_else(|p| p.into_inner()) = (keep.clamp(0.1, 10.0), peak);
    SKIP_SILENCE.store(on, Ordering::SeqCst);
}

pub fn tail_db() -> f64 {
    *TAIL_DB.lock().unwrap_or_else(|p| p.into_inner())
}

pub fn trim_tails(on: bool, db: f64) {
    *TAIL_DB.lock().unwrap_or_else(|p| p.into_inner()) = db.clamp(-70.0, -25.0);
    TRIM_TAILS.store(on, Ordering::SeqCst);
}

fn pitch_now() -> f64 {
    2f64.powf(PITCH_CENTS.load(Ordering::Relaxed) as f64 / 1200.0)
}
/// Pakiet innej ścieżki, uszkodzony albo przerwany: nie ma czego grać, dekodować dalej.
const NOTHING: f64 = f64::NEG_INFINITY;
const AHEAD_SECS: f64 = 3.0;
/// Następny utwór czeka nieraz kilka minut, a 1,5 s starcza, zanim start obudzi jego dekoder.
const WAITING_SECS: f64 = 1.5;
const PREROLL_SECS: f64 = 0.1;

pub enum DecCmd {
    Load {
        buf: Arc<Buf>,
        voice: Vec<Arc<Buf>>,
        gen: u64,
        epoch: u64,
        rate: f64,
        lead: bool,
    },
    Seek {
        t: f64,
        epoch: u64,
        rate: f64,
    },
    Stop,
    Wake,
}

#[derive(Debug)]
pub enum DeckEv {
    Ready(Option<f64>),
    Duration(f64),
    Level(f64),
    Error(String),
}

pub type Sink = fn(usize, u64, DeckEv);

// pliki 5.1 i 7.1 to kilka strumieni w pakiecie, których zwykły dekoder nie rozbierze
enum Opus {
    One(*mut opusic_sys::OpusDecoder),
    Many(*mut opusic_sys::OpusMSDecoder),
}

// SAFETY: stan dekodera Opus nie jest związany z wątkiem i należy tylko do tej wartości
unsafe impl Send for Opus {}

impl Opus {
    fn new(h: &OpusHead) -> Result<Self, String> {
        let mut err = 0;
        let ch = h.ch as i32;
        let d = match &h.streams {
            // SAFETY: err to zmienna lokalna; null sprawdzany niżej
            None => Opus::One(unsafe { opusic_sys::opus_decoder_create(48000, ch, &mut err) }),
            // SAFETY: map ma ch wpisów, czego wymaga opus_multistream_decoder_create; null sprawdzany niżej
            Some((streams, coupled, map)) => Opus::Many(unsafe {
                opusic_sys::opus_multistream_decoder_create(
                    48000,
                    ch,
                    *streams,
                    *coupled,
                    map.as_ptr(),
                    &mut err,
                )
            }),
        };
        let null = match d {
            Opus::One(p) => p.is_null(),
            Opus::Many(p) => p.is_null(),
        };
        if null || err != 0 {
            return Err(format!("opus init {err}"));
        }
        Ok(d)
    }

    fn decode(&mut self, pkt: &[u8], pcm: &mut [f32], ch: usize) -> Result<usize, String> {
        let (data, len, out, frames) = (
            pkt.as_ptr(),
            pkt.len() as i32,
            pcm.as_mut_ptr(),
            (pcm.len() / ch) as i32,
        );
        // SAFETY: ch to liczba kanałów dekodera, więc frames×ch próbek mieści się w pcm
        let n = unsafe {
            match self {
                Opus::One(p) => opusic_sys::opus_decode_float(*p, data, len, out, frames, 0),
                Opus::Many(p) => {
                    opusic_sys::opus_multistream_decode_float(*p, data, len, out, frames, 0)
                }
            }
        };
        if n < 0 {
            return Err(format!("opus {n}"));
        }
        Ok(n as usize)
    }
}

impl Drop for Opus {
    fn drop(&mut self) {
        match self {
            // SAFETY: wskaźnik z opus_decoder_create niszczony raz; null po nieudanym create opus pomija
            Opus::One(p) => unsafe { opusic_sys::opus_decoder_destroy(*p) },
            // SAFETY: wskaźnik z opus_multistream_decoder_create niszczony raz; null opus pomija
            Opus::Many(p) => unsafe { opusic_sys::opus_multistream_decoder_destroy(*p) },
        }
    }
}

enum Dec {
    Sym(Box<dyn symphonia::core::codecs::Decoder>),
    Opus {
        d: Opus,
        ch: usize,
        skip: usize,
        pre: usize,
        mix: Vec<[f32; 2]>,
    },
}

pub struct Session {
    buf: Arc<Buf>,
    gen: u64,
    epoch: u64,
    rate: f64,
    pitch: f64,
    fmt: Box<dyn FormatReader>,
    dec: Dec,
    track: u32,
    tb: TimeBase,
    src_sr: u32,
    out_sr: u32,
    rs: Option<Resampler>,
    ws: Option<Wsola>,
    trim: Option<f64>,
    // dopełnienie kodeka z mp4; czas utworu liczy się od końca tego na początku
    edit: Option<Edit>,
    quiet: usize,
    // utwór wchodzący w crossfade zaczyna od pierwszej słyszalnej próbki, inaczej w środku przejścia jest dziura
    lead: bool,
    t_next: f64,
    dur: Option<f64>,
    guessed: bool,
    eof: bool,
    ready: bool,
    loud: Loudness,
    errors: u32,
    stereo: Vec<f32>,
    // współczynniki zgrywania do stereo liczone raz na układ kanałów, nie na każdy pakiet
    mix: (Channels, Vec<[f32; 2]>),
    pcm: Vec<f32>,
    staged: Vec<f32>,
    // bufory wielokrotnego użytku: bez nich dwie alokacje na każdy pakiet (~50 na sekundę)
    sb: Option<SampleBuffer<f32>>,
    rs_out: Vec<f32>,
    played: Vec<Chunk>,
    voice: Vec<Voice>,
}

/// Dodatkowy plik grany równo z głównym: wokal zapisany przez karaoke albo ścieżka trybu ćwiczeń.
struct Voice {
    s: Box<Session>,
    rs: Option<Resampler>,
    // numer pierwszej próbki w `buf`, licząc od początku utworu
    at: i64,
    buf: Vec<f32>,
    // próbki wyrównane do bieżącego pakietu i te same po zmianie częstotliwości
    side: Vec<f32>,
    out: Vec<f32>,
}

/// Wszystkie ślady razem przy bieżących poziomach: rozciąganie tempa potrzebuje jednej fali.
fn blend(main: &[f32], sides: &[&[f32]]) -> Vec<f32> {
    let m = super::output::levels(sides.len());
    let side = |i: usize| {
        let all = sides.iter().zip(&m[1..]);
        all.map(|(s, g)| s.get(i).map_or(0.0, |x| x * g))
            .sum::<f32>()
    };
    let one = |(i, x): (usize, &f32)| x * m[0] + side(i);
    main.iter().enumerate().map(one).collect()
}

impl Voice {
    fn open(buf: Arc<Buf>, from: f64, sr: u32, out_sr: u32) -> Result<Self, String> {
        let s = Session::open(buf, 0, 0, 1.0, out_sr)?;
        if s.src_sr != sr {
            return Err("vocal track in another sample rate".into());
        }
        let mut v = Voice {
            s: Box::new(s),
            rs: None,
            at: 0,
            buf: Vec::new(),
            side: Vec::new(),
            out: Vec::new(),
        };
        if from > 0.0 {
            v.s.seek(from, 0, 1.0, out_sr)?;
        }
        Ok(v)
    }

    /// Dokładnie `n` ramek od czasu `pts` do `side`; czego w pliku brakuje, zostaje ciszą.
    fn read(&mut self, pts: f64, n: usize) {
        let sr = self.s.src_sr as f64;
        let start = (pts * sr).round() as i64;
        let held = |v: &Self| v.at + (v.buf.len() / 2) as i64;
        let mut skipped = 0;
        while held(self) < start + n as i64 && skipped < 100 {
            match self.s.decode_packet() {
                Ok(Some(p)) if p >= 0.0 && !self.s.stereo.is_empty() => {
                    let at = (p * sr).round() as i64;
                    if at != held(self) {
                        self.buf.clear();
                        self.at = at;
                    }
                    self.buf.extend_from_slice(&self.s.stereo);
                }
                Ok(Some(_)) => skipped += 1,
                _ => break,
            }
        }
        let old = (start - self.at).clamp(0, (self.buf.len() / 2) as i64);
        self.buf.drain(..old as usize * 2);
        self.at += old;
        self.side.clear();
        self.side.resize(n * 2, 0.0);
        let lead = (self.at - start).clamp(0, n as i64) as usize * 2;
        self.side[lead..]
            .iter_mut()
            .zip(&self.buf)
            .for_each(|(o, v)| *o = *v);
    }

    /// Gotowe próbki bez `cut` ramek z początku.
    fn ready(&mut self, cut: usize) -> &[f32] {
        let src = &self.side[cut * 2..];
        let Some(r) = &mut self.rs else { return src };
        self.out.clear();
        r.process(src, &mut self.out);
        &self.out
    }
}

struct OpusHead {
    ch: usize,
    skip: usize,
    streams: Option<(i32, i32, Vec<u8>)>,
}

// rodzina mapowania 0 to mono albo stereo w jednym strumieniu, każda inna niesie tabelę strumieni (RFC 7845 5.1.1)
fn opus_head(extra: Option<&[u8]>) -> OpusHead {
    let stereo = |skip| OpusHead {
        ch: 2,
        skip,
        streams: None,
    };
    let Some(h) = extra.filter(|h| h.len() >= 12 && &h[..8] == b"OpusHead") else {
        return stereo(312);
    };
    let ch = h[9].max(1) as usize;
    let skip = u16::from_le_bytes([h[10], h[11]]) as usize;
    match h.get(18) {
        Some(&f) if f != 0 && h.len() >= 21 + ch => OpusHead {
            ch,
            skip,
            streams: Some((h[19] as i32, h[20] as i32, h[21..21 + ch].to_vec())),
        },
        _ => OpusHead {
            ch: ch.min(2),
            skip,
            streams: None,
        },
    }
}

fn hint_kind(mime: &str) -> Option<&'static str> {
    let m = mime.to_ascii_lowercase();
    let is = |names: &[&str]| names.iter().any(|n| m.contains(n));
    Some(match () {
        _ if is(&["webm", "matroska"]) => "webm",
        _ if is(&["mp4", "m4a", "aac"]) => "m4a",
        _ if is(&["mpeg", "mp3"]) => "mp3",
        _ if is(&["ogg", "opus"]) => "ogg",
        _ if is(&["flac"]) => "flac",
        _ if is(&["wav"]) => "wav",
        _ => return None,
    })
}

fn hint_for(mime: &str) -> Hint {
    let mut h = Hint::new();
    if let Some(kind) = hint_kind(mime) {
        h.with_extension(kind);
    }
    h
}

// symphonia panikuje na części uszkodzonych plików; bez tego jeden zły utwór zamyka całą aplikację
fn guard<T>(f: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f))
        .unwrap_or_else(|_| Err("decoder panic".into()))
}

fn open_format(buf: &Arc<Buf>) -> Result<Box<dyn FormatReader>, String> {
    buf.wait_header()?;
    let r = Reader::new(buf.clone());
    let len = r.byte_len();
    let r = crate::probe::Checked::new(r, len);
    let opened = r.opened.clone();
    let r = crate::probe::Adts::new(r, buf.mime().to_ascii_lowercase().contains("aac"));
    let mss = MediaSourceStream::new(Box::new(r), MediaSourceStreamOptions::default());
    let fo = FormatOptions {
        enable_gapless: true,
        ..Default::default()
    };
    let fmt = guard(|| {
        crate::probe::get()
            .format(
                &hint_for(&buf.mime()),
                mss,
                &fo,
                &MetadataOptions::default(),
            )
            .map(|p| p.format)
            .map_err(|e| format!("probe: {e}"))
    });
    opened.store(true, Ordering::Relaxed);
    fmt
}

fn make_dec(fmt: &dyn FormatReader) -> Result<(Dec, u32, TimeBase, u32, Option<f64>), String> {
    let t = fmt
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
        .ok_or("no audio track")?;
    let p = &t.codec_params;
    let tb = p
        .time_base
        .unwrap_or_else(|| TimeBase::new(1, p.sample_rate.unwrap_or(48000)));
    let dur = p.n_frames.map(|n| {
        let tm = tb.calc_time(n);
        tm.seconds as f64 + tm.frac
    });
    if p.codec == CODEC_TYPE_OPUS {
        let h = opus_head(p.extra_data.as_deref());
        let d = Opus::new(&h)?;
        return Ok((
            Dec::Opus {
                d,
                ch: h.ch,
                skip: h.skip,
                pre: h.skip,
                mix: downmix(vorbis_layout(h.ch)),
            },
            t.id,
            tb,
            48000,
            dur,
        ));
    }
    let d = guard(|| super::faad::open(p).map_err(|e| format!("codec: {e}")))?;
    let sr = decoded_rate(d.as_ref(), p);
    Ok((Dec::Sym(d), t.id, tb, sr, dur))
}

// nagłówek HE-AAC podaje częstotliwość po SBR albo samego rdzenia, a prawdę zna tylko dekoder
fn decoded_rate(d: &dyn Decoder, p: &CodecParameters) -> u32 {
    let real = d.last_decoded().spec().rate;
    match p.sample_rate {
        _ if p.codec == CODEC_TYPE_AAC && real > 0 => real,
        sr => sr.unwrap_or(44100),
    }
}

const TAIL_SPAN: f64 = 25.0;
const TAIL_BLOCK: f64 = 0.1;

/// Głośność w dB co 0,1 s od `from` do `to`.
pub fn loudness(buf: Arc<Buf>, from: f64, to: f64) -> Result<Vec<(f64, f64)>, String> {
    let mut s = Session::open(buf, 0, 0, 1.0, 48000)?;
    if from > 0.0 {
        s.seek(from, 0, 1.0, 48000)?;
    }
    let sr = s.src_sr as f64;
    let per = ((sr * TAIL_BLOCK) as usize).max(1);
    let mut blocks: Vec<(f64, f64)> = Vec::new();
    let (mut acc, mut n, mut start) = (0.0f64, 0usize, None::<f64>);
    let mut skipped = 0u32;
    while let Some(pts) = s.decode_packet()? {
        if pts < 0.0 {
            skipped += 1;
            if skipped > 10_000 {
                break;
            }
            continue;
        }
        if pts >= to {
            break;
        }
        for (i, fr) in s.stereo.as_chunks::<2>().0.iter().enumerate() {
            let at = pts + i as f64 / sr;
            if at < from {
                continue;
            }
            let b0 = *start.get_or_insert(at);
            acc += (fr[0] as f64).powi(2) + (fr[1] as f64).powi(2);
            n += 1;
            if n >= per {
                blocks.push((b0, 10.0 * (acc / (2 * n) as f64).max(1e-12).log10()));
                acc = 0.0;
                n = 0;
                start = None;
            }
        }
    }
    Ok(blocks)
}

/// Koniec słyszalnej muzyki i, pod przenikanie, przebieg głośności końcówki.
pub fn audible_end(
    buf: Arc<Buf>,
    d: f64,
    fade: bool,
    trim: bool,
) -> Result<(Option<f64>, Option<Env>), String> {
    let span = if fade { blend::SPAN } else { TAIL_SPAN };
    let blocks = loudness(buf, (d - span).max(0.0), f64::INFINITY)?;
    let near = blocks.partition_point(|b| b.0 < d - TAIL_SPAN);
    let fade_end = fade.then(|| pick_end(&blocks[near..], d)).flatten();
    let trim_end = trim.then(|| quiet_end(&blocks[near..], d)).flatten();
    let env = fade.then(|| Env::new(&blocks)).flatten();
    Ok((fade_end.into_iter().chain(trim_end).reduce(f64::min), env))
}

/// Głośność (RMS) w `bins` równych odcinkach czasu, 0..255 względem najgłośniejszego, do paska z falą.
pub fn waveform(buf: Arc<Buf>, d: f64, bins: usize) -> Result<Vec<u8>, String> {
    let mut s = Session::open(buf, 0, 0, 1.0, 48000)?;
    let sr = s.src_sr as f64;
    let mut acc = vec![(0.0f64, 0u32); bins];
    let mut skipped = 0u32;
    while let Some(pts) = s.decode_packet()? {
        if pts < 0.0 {
            skipped += 1;
            if skipped > 10_000 {
                break;
            }
            continue;
        }
        for (i, fr) in s.stereo.as_chunks::<2>().0.iter().enumerate() {
            let b = ((pts + i as f64 / sr) / d * bins as f64) as usize;
            let Some(slot) = acc.get_mut(b) else {
                break;
            };
            slot.0 += (fr[0] as f64).powi(2) + (fr[1] as f64).powi(2);
            slot.1 += 2;
        }
    }
    Ok(wave_levels(&acc))
}

fn counted(buf: &Arc<Buf>, track: u32, tb: TimeBase) -> Option<f64> {
    let tm = tb.calc_time(last_frame(&mut *open_format(buf).ok()?, track)?);
    Some(tm.seconds as f64 + tm.frac)
}

/// Nagrania z OBS i ffmpeg w kawałkach nie mają długości w nagłówku, więc podają ją pakiety.
pub(crate) fn last_frame(fmt: &mut dyn FormatReader, track: u32) -> Option<u64> {
    let mut end = 0;
    loop {
        match guard(|| Ok(fmt.next_packet())).ok()? {
            Ok(p) if p.track_id() == track => end = end.max(p.ts() + p.dur()),
            Ok(_) => {}
            Err(SymError::IoError(_)) => break,
            Err(_) => return None,
        }
    }
    (end > 0).then_some(end)
}

/// Długość utworu w sekundach z nagłówka pliku.
pub fn length(buf: Arc<Buf>) -> Result<f64, String> {
    let s = Session::open(buf, 0, 0, 1.0, 48000)?;
    s.dur
        .filter(|d| *d > 1.0)
        .ok_or_else(|| "no duration".into())
}

/// `span` sekund od `from` w pamięci: stereo f32 w `sr` Hz.
pub fn clip(
    buf: Arc<Buf>,
    from: f64,
    span: f64,
    sr: u32,
    stop: &dyn Fn() -> bool,
) -> Result<Vec<f32>, String> {
    let mut s = Session::open(buf, 0, 0, 1.0, 48000)?;
    if from > 0.0 {
        s.seek(from, 0, 1.0, 48000)?;
    }
    let mut rs = match s.src_sr == sr {
        true => None,
        false => Some(super::dsp::Resampler::new(s.src_sr, sr).ok_or("resampler")?),
    };
    let len = 2 * (span * f64::from(sr)) as usize;
    let mut out = Vec::with_capacity(len);
    let mut skipped = 0u32;
    while let Some(pts) = s.decode_packet()? {
        if stop() {
            return Ok(Vec::new());
        }
        // po przewinięciu dekoder oddaje jeszcze kawałek sprzed celu
        let early = ((from - pts).max(0.0) * f64::from(s.src_sr)) as usize * 2;
        if pts < 0.0 || early >= s.stereo.len() {
            skipped += 1;
            if skipped > 10_000 {
                break;
            }
            continue;
        }
        match rs.as_mut() {
            Some(r) => r.process(&s.stereo[early..], &mut out),
            None => out.extend_from_slice(&s.stereo[early..]),
        }
        if out.len() >= len {
            break;
        }
    }
    out.truncate(len);
    Ok(out)
}

/// Cały utwór kawałkami do `sink`, stereo f32 w `sr` Hz; `stop` przerywa, gdy wynik nie jest już potrzebny.
pub fn pcm(
    url: &str,
    sr: u32,
    max_secs: u32,
    stop: &dyn Fn() -> bool,
    sink: &mut dyn FnMut(&[f32]) -> Result<(), String>,
) -> Result<(), String> {
    let buf = super::source::open(url);
    let r = pcm_from(buf.clone(), sr, max_secs, stop, sink);
    buf.cancel();
    r
}

fn pcm_from(
    buf: Arc<Buf>,
    sr: u32,
    max_secs: u32,
    stop: &dyn Fn() -> bool,
    sink: &mut dyn FnMut(&[f32]) -> Result<(), String>,
) -> Result<(), String> {
    let mut s = Session::open(buf, 0, 0, 1.0, 48000)?;
    let mut rs = match s.src_sr == sr {
        true => None,
        false => Some(super::dsp::Resampler::new(s.src_sr, sr).ok_or("resampler")?),
    };
    let cap = 2 * sr as usize * max_secs as usize;
    let (mut out, mut total) = (Vec::new(), 0);
    let mut skipped = 0u32;
    while let Some(pts) = s.decode_packet()? {
        if stop() {
            return Err("cancelled".into());
        }
        if pts < 0.0 {
            skipped += 1;
            if skipped > 10_000 {
                break;
            }
            continue;
        }
        let got = match rs.as_mut() {
            Some(r) => {
                out.clear();
                r.process(&s.stereo, &mut out);
                &out
            }
            None => &s.stereo,
        };
        total += got.len();
        if total > cap {
            return Err("too long".into());
        }
        sink(got)?;
    }
    out.clear();
    if let Some(r) = &mut rs {
        r.finish(&mut out);
    }
    sink(&out)
}

/// Tempo z `span` sekund od `from`; intro i outro często nie mają bębnów, więc analiza bierze środek utworu.
pub fn tempo(buf: Arc<Buf>, from: f64, span: f64) -> Result<Option<super::tempo::Tempo>, String> {
    let mut s = Session::open(buf, 0, 0, 1.0, 48000)?;
    if from > 0.0 {
        s.seek(from, 0, 1.0, 48000)?;
    }
    let mut o = super::tempo::Onsets::new(s.src_sr);
    let mut skipped = 0u32;
    while let Some(pts) = s.decode_packet()? {
        if pts < 0.0 {
            skipped += 1;
            if skipped > 10_000 {
                break;
            }
            continue;
        }
        if pts >= from + span {
            break;
        }
        if pts >= from {
            o.feed(&s.stereo, pts);
        }
    }
    Ok(o.finish())
}

/// Cały plik z dysku jako kolejne pakiety stereo f32 w częstotliwości źródła, do zapisu w innym formacie.
pub struct FileDecoder {
    s: Session,
    skipped: u32,
}

/// Głośność pliku bez tagu z kilku miejsc utworu, względem -14 LUFS jak wartość od YouTube.
pub fn sampled_loudness(path: &std::path::Path) -> Option<f64> {
    // start utworu na to czeka, więc powolny format (APE) kończy z mniejszą próbką
    const BUDGET: Duration = Duration::from_millis(80);
    const BLOCKS: usize = 3;
    let began = std::time::Instant::now();
    let mut d = FileDecoder::stream(path).ok()?;
    let sr = d.sample_rate();
    let eighth = d.frames()? as f64 / f64::from(sr) / 8.0;
    let (mut sum, mut n) = (0.0, 0);
    for (i, part) in [4.0, 2.0, 6.0, 1.0, 5.0, 3.0, 7.0].into_iter().enumerate() {
        if i > 0 && began.elapsed() > BUDGET {
            break;
        }
        d.seek(eighth * part).ok()?;
        let mut loud = Loudness::new(sr);
        let mut heard = 0;
        while heard < BLOCKS {
            let Some(p) = d.next_packet().ok()? else {
                break;
            };
            for db in loud.feed(p) {
                norm_update(&mut sum, &mut n, db, NormLevel::Normal);
                heard += 1;
            }
        }
    }
    (n > 0).then(|| 10.0 * (sum / f64::from(n)).log10() + 14.0)
}

impl FileDecoder {
    pub fn open(path: &std::path::Path) -> Result<Self, String> {
        // plik trafia w całości do pamięci; 1 GiB to wiele godzin nagrania
        if std::fs::metadata(path).map_err(|e| e.to_string())?.len() > 1 << 30 {
            return Err("file too big".into());
        }
        let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
        let mime = crate::downloads::sniff_mime(&bytes[..bytes.len().min(12)]);
        let s = Session::open(Buf::from_bytes(bytes, mime), 0, 0, 1.0, 48000)?;
        Ok(Self { s, skipped: 0 })
    }

    /// Jak `open`, ale czyta z dysku na bieżąco, bo cała płyta w jednym pliku ma setki MB.
    pub fn stream(path: &std::path::Path) -> Result<Self, String> {
        let buf = super::source::open(&format!("file://{}", path.display()));
        let mut s = Session::open(buf, 0, 0, 1.0, 48000)?;
        s.set_out_sr(s.src_sr);
        Ok(Self { s, skipped: 0 })
    }

    pub fn sample_rate(&self) -> u32 {
        self.s.src_sr
    }

    /// Głębia próbek z pliku; 0 przy formacie stratnym.
    pub fn bits(&self) -> u32 {
        self.s.describe().bits
    }

    pub fn frames(&self) -> Option<u64> {
        let d = self.s.duration()?;
        Some((d * f64::from(self.s.src_sr)).round() as u64)
    }

    /// Następny pakiet może się zaczynać trochę przed `t`.
    pub fn seek(&mut self, t: f64) -> Result<(), String> {
        self.skipped = 0;
        self.s.seek(t, 0, 1.0, self.s.src_sr)
    }

    /// Następny pakiet (może być pusty); None na końcu pliku.
    pub fn next_packet(&mut self) -> Result<Option<&[f32]>, String> {
        Ok(self.next_at()?.map(|p| p.1))
    }

    /// Jak `next_packet`, razem z sekundą, od której się zaczyna.
    pub fn next_at(&mut self) -> Result<Option<(f64, &[f32])>, String> {
        loop {
            match self.s.decode_packet()? {
                None => return Ok(None),
                Some(pts) if pts < 0.0 => {
                    self.skipped += 1;
                    if self.skipped > 10_000 {
                        return Ok(None);
                    }
                }
                Some(pts) => return Ok(Some((pts, &self.s.stereo))),
            }
        }
    }
}

// pierwiastek z RMS podnosi ciche fragmenty, żeby głośny master nie wyglądał jak jednolity klocek
fn wave_levels(acc: &[(f64, u32)]) -> Vec<u8> {
    let rms: Vec<f64> = acc
        .iter()
        .map(|(sum, n)| {
            if *n > 0 {
                (sum / *n as f64).sqrt()
            } else {
                0.0
            }
        })
        .collect();
    let max = rms.iter().cloned().fold(0.0, f64::max);
    if max <= 1e-6 {
        return vec![0; acc.len()];
    }
    rms.iter()
        .map(|r| ((r / max).sqrt() * 255.0).round() as u8)
        .collect()
}

// crossfade startuje tam, gdzie muzyka cichnie, a nie na końcu pliku z ciszą
pub fn pick_end(blocks: &[(f64, f64)], d: f64) -> Option<f64> {
    let peak = blocks.iter().map(|b| b.1).fold(f64::MIN, f64::max);
    if peak < -60.0 {
        return None;
    }
    let floor = (peak - 30.0).max(-50.0);
    let last = blocks.iter().rev().find(|b| b.1 > floor)?;
    let end = (last.0 + TAIL_BLOCK).max(d - 20.0);
    (d - end >= 1.0).then_some(end)
}

const QUIET_TAIL_SECS: f64 = 1.5;

// próg bezwzględny, nie względem szczytu: cichy, ale wciąż grający utwór nie traci zakończenia
pub fn quiet_end(blocks: &[(f64, f64)], d: f64) -> Option<f64> {
    let floor = tail_db();
    let last = blocks.iter().rev().find(|b| b.1 > floor)?;
    let end = last.0 + TAIL_BLOCK;
    (d - end >= QUIET_TAIL_SECS).then_some(end)
}

impl Session {
    pub fn open(
        buf: Arc<Buf>,
        gen: u64,
        epoch: u64,
        rate: f64,
        out_sr: u32,
    ) -> Result<Self, String> {
        let fmt = open_format(&buf)?;
        let (dec, track, tb, src_sr, dur) = make_dec(fmt.as_ref())?;
        let mut r = Reader::new(buf.clone());
        let edit = match (hint_kind(&buf.mime()), r.byte_len()) {
            (Some("m4a"), Some(len)) => gapless::mp4_edit(&mut r, len),
            _ => None,
        };
        // długość z edit list bierzemy tylko wtedy, gdy różni się od kontenera o samo dopełnienie
        let real = |d: &f64| {
            edit.and_then(|e| e.len)
                .filter(|l| (0.0..0.5).contains(&(d - l)))
        };
        // plik w kawałkach zapisuje w nagłówku długość 0
        let dur = dur.filter(|d| *d > 0.0).map(|d| real(&d).unwrap_or(d));
        let on_disk = dur.is_none() && super::source::on_disk(&buf);
        let dur = dur.or_else(|| on_disk.then(|| counted(&buf, track, tb)).flatten());
        let mut s = Session {
            buf,
            gen,
            epoch,
            rate,
            pitch: pitch_now(),
            fmt,
            dec,
            track,
            tb,
            src_sr,
            out_sr,
            rs: None,
            ws: None,
            trim: None,
            edit,
            quiet: usize::MAX,
            lead: false,
            t_next: 0.0,
            dur,
            guessed: false,
            eof: false,
            ready: false,
            loud: Loudness::new(src_sr),
            errors: 0,
            stereo: Vec::new(),
            mix: (Channels::empty(), Vec::new()),
            pcm: Vec::new(),
            staged: Vec::new(),
            sb: None,
            rs_out: Vec::new(),
            played: Vec::new(),
            voice: Vec::new(),
        };
        s.reset_dsp();
        Ok(s)
    }

    fn reset_dsp(&mut self) {
        // wyższa tonacja: resampler gra źródło szybciej i wyżej, a WSOLA oddaje tę nadwyżkę tempa
        let from = (self.src_sr as f64 * self.pitch).round() as u32;
        self.rs = Resampler::new(from, self.out_sr);
        let stretch = self.rate / self.pitch;
        self.ws = ((stretch - 1.0).abs() > 1e-3).then(|| Wsola::new(stretch, self.out_sr));
        self.loud = Loudness::new(self.src_sr);
        for v in &mut self.voice {
            v.rs = Resampler::new(from, self.out_sr);
        }
    }

    // bez śladu wokalu zostaje sam podkład, czyli suwak działa jak dawny przełącznik
    fn add_voice(&mut self, all: Vec<Arc<Buf>>, from: f64) {
        let open = |b| Voice::open(b, from, self.src_sr, self.out_sr);
        self.voice = all
            .into_iter()
            .map(open)
            .collect::<Result<_, _>>()
            .unwrap_or_else(|e| {
                crate::diag::warn(format!("[zaudio] no separate tracks: {e}"));
                Vec::new()
            });
        self.reset_dsp();
    }

    pub fn duration(&self) -> Option<f64> {
        self.dur
    }

    // tryb wyłączny gra w częstotliwości źródła, którą znamy dopiero po otwarciu pliku
    fn set_out_sr(&mut self, sr: u32) {
        if sr != self.out_sr {
            self.out_sr = sr;
            self.reset_dsp();
        }
    }

    fn describe(&self) -> Fmt {
        let (codec, ch, bits) = match &self.dec {
            Dec::Opus { ch, .. } => ("opus", *ch, 0),
            Dec::Sym(d) => {
                let p = d.codec_params();
                let name = symphonia::default::get_codecs()
                    .get_codec(p.codec)
                    .map_or("?", |c| c.short_name);
                // stratne kodeki oddają f32, a mp4 i mkv i tak wpisują im głębię z nagłówka kontenera
                let lossy = [CODEC_TYPE_AAC, CODEC_TYPE_MP3, CODEC_TYPE_VORBIS].contains(&p.codec);
                let bits = match p.sample_format {
                    _ if lossy => 0,
                    Some(SampleFormat::F32) => 0,
                    Some(SampleFormat::F64) => 64,
                    // mp4 nie podaje głębi ALAC w opisie ścieżki, stoi dopiero w nagłówku kodeka
                    _ if p.codec == CODEC_TYPE_ALAC => {
                        let head = p.extra_data.as_deref().unwrap_or_default();
                        head.get(5).map_or(0, |b| u32::from(*b))
                    }
                    _ => p.bits_per_sample.unwrap_or(0),
                };
                (name, p.channels.map_or(0, |c| c.count()), bits)
            }
        };
        Fmt {
            codec,
            sr: self.src_sr,
            ch,
            bits,
            out_sr: self.out_sr,
        }
    }

    fn key(&self) -> u64 {
        super::output::key(self.out_sr, self.describe().bits)
    }

    pub fn seek(&mut self, t: f64, epoch: u64, rate: f64, out_sr: u32) -> Result<(), String> {
        self.epoch = epoch;
        self.rate = rate;
        self.pitch = pitch_now();
        self.out_sr = out_sr;
        self.eof = false;
        self.errors = 0;
        self.fmt = open_format(&self.buf)?;
        let (dec, track, tb, src_sr, dur) = make_dec(self.fmt.as_ref())?;
        if let Dec::Opus {
            d, ch, pre, mix, ..
        } = dec
        {
            self.dec = Dec::Opus {
                d,
                ch,
                skip: if t <= 0.0 { pre } else { 0 },
                pre,
                mix,
            };
        } else {
            self.dec = dec;
        }
        self.track = track;
        self.tb = tb;
        self.src_sr = src_sr;
        self.dur = self.dur.or(dur);
        let from = (t - PREROLL_SECS).max(0.0);
        if from > 0.0 {
            let to = SeekTo::Time {
                time: Time::from(from + self.lead_in()),
                track_id: Some(track),
            };
            if let Err(e) = guard(|| Ok(self.fmt.seek(SeekMode::Accurate, to)))? {
                // bufor czeka na brakujące bajty, więc koniec strumienia przy seeku to naprawdę koniec utworu
                let past_end = match &e {
                    SymError::SeekError(_) => true,
                    SymError::IoError(io) => io.kind() == std::io::ErrorKind::UnexpectedEof,
                    _ => false,
                };
                if !past_end {
                    return Err(format!("seek: {e}"));
                }
                self.eof = true;
            }
        }
        self.trim = (t > 0.0).then_some(t);
        self.quiet = usize::MAX;
        self.lead &= t <= 0.0;
        self.t_next = t;
        let voice = std::mem::take(&mut self.voice);
        self.add_voice(voice.iter().map(|v| v.s.buf.clone()).collect(), from);
        Ok(())
    }

    fn lead_in(&self) -> f64 {
        self.edit.map_or(0.0, |e| e.lead)
    }

    /// Sekundy dopełnienia za ostatnią próbką nagrania; wołane, gdy plik jest już przeczytany do końca.
    fn padding(&self) -> f64 {
        if let Some(len) = self.edit.and_then(|e| e.len) {
            return Some(self.t_next - len)
                .filter(|p| (0.0..0.2).contains(p))
                .unwrap_or(0.0);
        }
        if !matches!(self.dec, Dec::Opus { .. }) || hint_kind(&self.buf.mime()) != Some("webm") {
            return 0.0;
        }
        // blok z dopełnieniem jest ostatni, a za nim stoi najwyżej spis pozycji
        let mut r = Reader::new(self.buf.clone());
        let from = r.byte_len().unwrap_or(0).saturating_sub(64 << 10);
        let mut tail = Vec::new();
        match r
            .seek(SeekFrom::Start(from))
            .and_then(|_| r.read_to_end(&mut tail))
        {
            Ok(_) => gapless::webm_padding(&tail),
            Err(_) => 0.0,
        }
    }

    // seek za ostatnią próbkę kończy utwór od razu; bez flagi w kolejce wyjście czekałoby bez końca
    pub fn finish_if_past_end(&self, out: &DeckOut) {
        if self.eof {
            let mut q = out.queue();
            if q.epoch == self.epoch {
                q.eof = true;
            }
        }
    }

    fn decode_packet(&mut self) -> Result<Option<f64>, String> {
        guard(|| self.read_packet())
    }

    fn read_packet(&mut self) -> Result<Option<f64>, String> {
        let pkt = match self.fmt.next_packet() {
            Ok(p) => p,
            Err(SymError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                return Ok(None)
            }
            Err(SymError::IoError(e)) if self.buf.cancelled() => return Err(e.to_string()),
            // czekający już w kanale seek otwiera format od nowa, więc urwany pakiet nie ma znaczenia
            Err(SymError::IoError(e)) if super::source::preempted(&e) => return Ok(Some(NOTHING)),
            // zerwane pobieranie to błąd, nie koniec utworu; inaczej aplikacja przeskakuje zamiast wznowić
            Err(SymError::IoError(e)) => return Err(e.to_string()),
            Err(SymError::ResetRequired) => {
                let (dec, ..) = make_dec(self.fmt.as_ref())?;
                self.dec = dec;
                return Ok(Some(NOTHING));
            }
            Err(e) => {
                if self.buf.cancelled() {
                    return Err("cancelled".into());
                }
                crate::diag::warn(format!("[zaudio] demux stopped: {e}"));
                return Ok(None);
            }
        };
        if pkt.track_id() != self.track {
            return Ok(Some(NOTHING));
        }
        let tm = self.tb.calc_time(pkt.ts());
        let pts = tm.seconds as f64 + tm.frac - self.lead_in();
        self.stereo.clear();
        match &mut self.dec {
            Dec::Sym(d) => match d.decode(&pkt) {
                Ok(buf) => {
                    let spec = *buf.spec();
                    let ch = spec.channels.count();
                    let sb = match &mut self.sb {
                        Some(sb) if sb.capacity() >= buf.capacity() * ch => sb,
                        slot => slot.insert(SampleBuffer::<f32>::new(buf.capacity() as u64, spec)),
                    };
                    sb.copy_interleaved_ref(buf);
                    if self.mix.0 != spec.channels {
                        self.mix = (spec.channels, downmix(spec.channels.iter()));
                    }
                    to_stereo(sb.samples(), ch, &self.mix.1, &mut self.stereo);
                    self.errors = 0;
                    if pts < 0.0 {
                        // rozbieg kodeka sprzed pierwszej próbki nagrania
                        let n = (-pts * self.src_sr as f64).round() as usize * 2;
                        self.stereo.drain(..n.min(self.stereo.len()));
                        return Ok(Some(if self.stereo.is_empty() { NOTHING } else { 0.0 }));
                    }
                }
                Err(SymError::DecodeError(e)) => {
                    self.bad_packet(pts, e);
                    if self.errors > 50 {
                        return Err("too many decode errors".into());
                    }
                    return Ok(Some(NOTHING));
                }
                Err(e) => return Err(format!("decode: {e}")),
            },
            Dec::Opus {
                d, ch, skip, mix, ..
            } => {
                // 5760 próbek na kanał to najdłuższa ramka Opus (120 ms)
                if self.pcm.len() < 5760 * *ch {
                    self.pcm.resize(5760 * *ch, 0.0);
                }
                match d.decode(&pkt.data, &mut self.pcm, *ch) {
                    Ok(n) => {
                        let n = n.saturating_sub(pkt.trim_end as usize);
                        let cut = (*skip).min(n);
                        *skip -= cut;
                        to_stereo(&self.pcm[cut * *ch..n * *ch], *ch, mix, &mut self.stereo);
                        self.errors = 0;
                        return Ok(Some(pts));
                    }
                    Err(e) => {
                        self.bad_packet(pts, &e);
                        if self.errors > 50 {
                            return Err(e);
                        }
                        return Ok(Some(NOTHING));
                    }
                }
            }
        }
        Ok(Some(pts))
    }

    // pominięty pakiet to krótka dziura w dźwięku; pierwszy z serii trafia do dziennika
    fn bad_packet(&mut self, at: f64, e: &str) {
        self.errors += 1;
        if self.errors == 1 {
            crate::diag::warn(format!("[zaudio] packet at {at:.2} s skipped: {e}"));
        }
    }

    /// Koniec pliku: próbki, które trzymały jeszcze filtry, a potem odcięte dopełnienie kodeka.
    fn finish(&mut self, out: &DeckOut, whole: bool) {
        let padding = if whole { self.padding() } else { 0.0 };
        let mut rest = std::mem::take(&mut self.rs_out);
        rest.clear();
        if let Some(r) = &mut self.rs {
            r.finish(&mut rest);
        }
        let left = |v: &mut Voice| {
            let mut out = Vec::new();
            if let Some(r) = &mut v.rs {
                r.finish(&mut out);
            }
            out
        };
        let mut voice: Vec<Vec<f32>> = self.voice.iter_mut().map(left).collect();
        self.staged.clear();
        if let Some(w) = &mut self.ws {
            if !voice.is_empty() {
                rest = blend(&rest, &voice.iter().map(Vec::as_slice).collect::<Vec<_>>());
                voice.clear();
            }
            w.process(&rest, &mut self.staged);
            w.finish(&mut self.staged);
        } else {
            self.staged.extend_from_slice(&rest);
        }
        self.rs_out = rest;
        self.queue_staged(voice, out);
        let mut q = out.queue();
        if q.epoch == self.epoch {
            q.cut_end((padding * self.out_sr as f64 / self.rate).round() as usize);
        }
    }

    pub fn step(&mut self, out: &DeckOut, levels: &mut Vec<f64>) -> Result<bool, String> {
        let before_stop = |pts: &f64| out.stop().is_none_or(|t| *pts < t);
        let got = self.decode_packet()?;
        let whole = got.is_none();
        let Some(pts) = got.filter(before_stop) else {
            self.eof = true;
            self.finish(out, whole);
            if self.dur.is_none() {
                self.dur = Some(self.t_next);
                self.guessed = true;
            }
            let mut q = out.queue();
            if q.epoch == self.epoch {
                q.eof = true;
            }
            return Ok(false);
        };
        if pts < 0.0 || self.stereo.is_empty() {
            return Ok(true);
        }
        for v in &mut self.voice {
            v.read(pts, self.stereo.len() / 2);
        }
        let mut src: &[f32] = &self.stereo;
        // ramki odcięte z początku pakietu, te same we wszystkich śladach
        let mut cut = 0;
        if let Some(t) = self.trim {
            let n = src.len() / 2;
            let end = pts + n as f64 / self.src_sr as f64;
            if end <= t {
                return Ok(true);
            }
            let drop = (((t - pts) * self.src_sr as f64).max(0.0) as usize).min(n);
            src = &src[drop * 2..];
            cut += drop;
            self.trim = None;
        }
        if self.lead {
            let n = src.len() / 2;
            let loud = |v: &[f32], i: usize| {
                v.get(i * 2..i * 2 + 2)
                    .is_some_and(|f| f[0].abs().max(f[1].abs()) >= SILENCE_PEAK)
            };
            let side = |i| self.voice.iter().any(|v| loud(&v.side, cut + i));
            let first = (0..n).find(|&i| loud(src, i) || side(i));
            let skip = first.unwrap_or(n);
            self.t_next += skip as f64 / self.src_sr as f64;
            src = &src[skip * 2..];
            cut += skip;
            if first.is_none() {
                return Ok(true);
            }
            self.lead = false;
        }
        if SKIP_SILENCE.load(Ordering::Relaxed) {
            let (keep, peak) = *SILENCE.lock().unwrap_or_else(|p| p.into_inner());
            let n = src.len() / 2;
            let sides = self.voice.iter().flat_map(|v| &v.side[cut * 2..]);
            if src.iter().chain(sides).all(|s| s.abs() < peak) {
                self.quiet = self.quiet.saturating_add(n);
                if self.quiet > (self.src_sr as f64 * keep) as usize {
                    // pozycja przeskakuje razem z ciszą, więc tekst i pasek zostają zgrane z plikiem
                    self.t_next += n as f64 / self.src_sr as f64;
                    return Ok(true);
                }
            } else {
                self.quiet = 0;
            }
        }
        if NORM_ON.load(Ordering::Relaxed) {
            levels.extend(self.loud.feed(src));
        }
        self.staged.clear();
        let resampled: &[f32] = match self.rs.as_mut() {
            Some(r) => {
                self.rs_out.clear();
                r.process(src, &mut self.rs_out);
                &self.rs_out
            }
            None => src,
        };
        let sides: Vec<&[f32]> = self.voice.iter_mut().map(|v| v.ready(cut)).collect();
        let mut voice = Vec::new();
        match self.ws.as_mut() {
            Some(w) if sides.is_empty() => w.process(resampled, &mut self.staged),
            // WSOLA skleja falę w miejscach dobranych do jej kształtu, więc dwa osobne ślady rozjechałyby się w fazie
            Some(w) => w.process(&blend(resampled, &sides), &mut self.staged),
            None => {
                self.staged.extend_from_slice(resampled);
                voice.extend(sides.iter().map(|s| s.to_vec()));
            }
        }
        self.queue_staged(voice, out);
        Ok(true)
    }

    fn queue_staged(&mut self, voice: Vec<Vec<f32>>, out: &DeckOut) {
        let n = self.staged.len() / 2;
        if n == 0 {
            return;
        }
        let step = self.rate / self.out_sr as f64;
        let chunk = Chunk {
            t0: self.t_next,
            step,
            data: std::mem::take(&mut self.staged),
            voice,
            off: 0,
        };
        self.t_next += n as f64 * step;
        let mut q = out.queue();
        if q.epoch == self.epoch {
            q.chunks.push_back(chunk);
            q.frames += n;
        }
        // pod blokadą tylko przenosimy, pamięć zwalnia się po jej puszczeniu, żeby nie wstrzymywać miksera
        let done = q.played;
        self.played.extend(q.chunks.drain(..done));
        q.played = 0;
        drop(q);
        self.played.clear();
    }
}

pub fn spawn(i: usize, out: Arc<DeckOut>, sink: Sink) -> Sender<DecCmd> {
    let (tx, rx) = channel();
    std::thread::Builder::new()
        .name(format!("zaudio-dec{i}"))
        .spawn(move || worker(i, out, rx, sink))
        .ok();
    tx
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fmt {
    pub codec: &'static str,
    pub sr: u32,
    pub ch: usize,
    pub bits: u32,
    pub out_sr: u32,
}

// format otwartej sesji każdego decka; Nerd Stats czyta go bez pytania wątku dekodera
static FMT: [Mutex<Option<Fmt>>; 2] = [const { Mutex::new(None) }; 2];

pub fn fmt_of(i: usize) -> Option<Fmt> {
    *FMT.get(i)?.lock().unwrap_or_else(|p| p.into_inner())
}

fn set_fmt(i: usize, f: Option<Fmt>) {
    if let Some(m) = FMT.get(i) {
        *m.lock().unwrap_or_else(|p| p.into_inner()) = f;
    }
}

/// Wyjście chce teraz innej częstotliwości dla źródła decku `i` (nowe urządzenie, tryb wyłączny); zapis od razu,
/// żeby kolejne tyknięcie nie zlecało drugiego seeka, zanim dekoder zrobi pierwszy.
pub fn retarget(i: usize) -> bool {
    let Some(m) = FMT.get(i) else { return false };
    let mut g = m.lock().unwrap_or_else(|p| p.into_inner());
    let Some(f) = g.as_mut() else { return false };
    let want = super::exclusive::rate_for(f.sr);
    let stale = f.out_sr != want;
    f.out_sr = want;
    stale
}

fn worker(i: usize, out: Arc<DeckOut>, rx: Receiver<DecCmd>, sink: Sink) {
    let mut s: Option<Session> = None;
    let mut levels = Vec::new();
    loop {
        let ahead = if out.playing.load(Ordering::Relaxed) {
            AHEAD_SECS
        } else {
            WAITING_SECS
        };
        let full = s
            .as_ref()
            .is_none_or(|s| s.eof || out.queue().frames as f64 >= ahead * s.out_sr as f64);
        let cmd = if !full {
            match rx.try_recv() {
                Ok(c) => Some(c),
                Err(std::sync::mpsc::TryRecvError::Empty) => None,
                Err(_) => return,
            }
        } else if s.as_ref().is_some_and(|s| !s.eof) && out.playing.load(Ordering::Relaxed) {
            // 3 s zapasu w kolejce: dolewka co 0,5 s wystarcza nawet przy 2× prędkości
            match rx.recv_timeout(Duration::from_millis(500)) {
                Ok(c) => Some(c),
                Err(RecvTimeoutError::Timeout) => None,
                Err(_) => return,
            }
        } else {
            match rx.recv() {
                Ok(c) => Some(c),
                Err(_) => return,
            }
        };
        match cmd {
            Some(DecCmd::Load {
                buf,
                voice,
                gen,
                epoch,
                rate,
                lead,
            }) => {
                s = None;
                set_fmt(i, None);
                out.set_key(0);
                match Session::open(buf.clone(), gen, epoch, rate, super::output::sample_rate()) {
                    Ok(mut n) => {
                        n.set_out_sr(super::exclusive::rate_for(n.src_sr));
                        n.lead = lead;
                        if !voice.is_empty() {
                            n.add_voice(voice, 0.0);
                        }
                        out.set_key(n.key());
                        set_fmt(i, Some(n.describe()));
                        s = Some(n)
                    }
                    Err(e) => {
                        if !buf.cancelled() {
                            crate::diag::warn(format!("[zaudio] deck{i} open failed: {e}"));
                            sink(i, gen, DeckEv::Error(e));
                        }
                    }
                }
                continue;
            }
            Some(DecCmd::Seek { t, epoch, rate }) => {
                if let Some(cur) = s.as_mut() {
                    let started = std::time::Instant::now();
                    let sr = super::exclusive::rate_for(cur.src_sr);
                    if let Err(e) = cur.seek(t, epoch, rate, sr) {
                        // nowszy seek przerwał ten w czasie czekania na sieć; zrobi go od nowa następna komenda
                        if out.queue().epoch != epoch {
                            continue;
                        }
                        if !cur.buf.cancelled() {
                            sink(i, cur.gen, DeckEv::Error(e));
                        }
                        s = None;
                    } else {
                        out.set_key(cur.key());
                        set_fmt(i, Some(cur.describe()));
                        cur.finish_if_past_end(&out);
                        if cur.eof && !cur.ready {
                            cur.ready = true;
                            sink(i, cur.gen, DeckEv::Ready(cur.duration()));
                        }
                        crate::diag::debug(format!(
                            "[zaudio] deck{i} seek {t:.2} took {:?}",
                            started.elapsed()
                        ));
                    }
                }
                continue;
            }
            Some(DecCmd::Stop) => {
                s = None;
                continue;
            }
            Some(DecCmd::Wake) => continue,
            None => {}
        }
        let Some(cur) = s.as_mut() else { continue };
        if cur.eof {
            continue;
        }
        let res = cur.step(&out, &mut levels);
        let gen = cur.gen;
        for db in levels.drain(..) {
            sink(i, gen, DeckEv::Level(db));
        }
        match res {
            Ok(more) => {
                let queued = out.queue().frames;
                if !cur.ready && (queued > 0 || !more) {
                    cur.ready = true;
                    crate::mark(format!("deck{i} ready"));
                    sink(i, gen, DeckEv::Ready(cur.duration()));
                }
                if !more && cur.guessed {
                    if let Some(d) = cur.duration() {
                        sink(i, gen, DeckEv::Duration(d));
                    }
                }
            }
            Err(e) => {
                if !cur.buf.cancelled() {
                    crate::diag::error(format!("[zaudio] deck{i} decode failed: {e}"));
                    sink(i, gen, DeckEv::Error(e));
                }
                s = None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wave_levels_scale_to_the_loudest_bin() {
        let w = wave_levels(&[(0.0, 0), (1.0, 4), (4.0, 4), (16.0, 4)]);
        assert_eq!(w[0], 0);
        assert_eq!(w[3], 255);
        assert!(w[1] < w[2] && w[2] < w[3]);
        assert_eq!(wave_levels(&[(0.0, 2); 3]), vec![0, 0, 0]);
    }

    #[test]
    fn waveform_of_a_steady_tone_is_flat_and_ends_with_the_file() {
        let w = waveform(fixture("tone.webm"), 6.0, 60).unwrap();
        assert_eq!(w.len(), 60);
        assert!(w[2..25].iter().all(|&v| v > 240), "{w:?}");
        assert!(w[35..].iter().all(|&v| v == 0), "{w:?}");
    }

    fn fixture(name: &str) -> Arc<Buf> {
        let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(name);
        let mime = match name.rsplit('.').next() {
            Some("webm") => "audio/webm",
            Some("flac") => "audio/flac",
            Some("ogg") => "audio/ogg",
            _ => "audio/mp4",
        };
        Buf::from_bytes(std::fs::read(p).unwrap(), mime)
    }

    fn drain(s: &mut Session, out: &DeckOut) -> Vec<f32> {
        let mut lv = Vec::new();
        while s.step(out, &mut lv).unwrap() {}
        let mut v = Vec::new();
        for c in out.queue().chunks.iter() {
            v.extend_from_slice(&c.data);
        }
        v
    }

    fn tone_hz(v: &[f32], sr: f64) -> f64 {
        let mono: Vec<f32> = v.iter().step_by(2).cloned().collect();
        let zc = mono
            .windows(2)
            .filter(|w| w[0] < 0.0 && w[1] >= 0.0)
            .count() as f64;
        zc / (mono.len() as f64 / sr)
    }

    fn rms_db(v: &[f32]) -> f64 {
        let p = v.iter().map(|x| (*x as f64).powi(2)).sum::<f64>() / v.len() as f64;
        10.0 * p.log10()
    }

    #[test]
    fn decodes_opus_webm_and_aac_mp4() {
        for name in ["tone.webm", "tone.m4a"] {
            let out = DeckOut::default();
            let mut s = Session::open(fixture(name), 1, 0, 1.0, 48000).unwrap();
            let d = s.duration().unwrap_or(0.0);
            let v = drain(&mut s, &out);
            let secs = v.len() as f64 / 2.0 / 48000.0;
            assert!((secs - 3.0).abs() < 0.1, "{name}: {secs}s");
            assert!(d == 0.0 || (d - 3.0).abs() < 0.1, "{name}: dur {d}");
            let mid = &v[48000..48000 * 4];
            let hz = tone_hz(mid, 48000.0);
            assert!((hz - 1000.0).abs() < 10.0, "{name}: {hz} Hz");
            let db = rms_db(mid);
            assert!((db + 30.1).abs() < 0.5, "{name}: {db} dB");
            assert!(out.queue().eof);
        }
    }

    #[test]
    fn files_play_without_the_codec_padding() {
        // tyle ramek 48 kHz miało nagranie, zanim koder dołożył swoje
        for (name, want) in [
            ("tone.webm", 144_000),
            ("surround51.m4a", 48_000),
            ("surround51.webm", 48_000),
        ] {
            let out = DeckOut::default();
            let mut s = Session::open(fixture(name), 1, 0, 1.0, 48000).unwrap();
            let got = drain(&mut s, &out).len() as i64 / 2;
            assert!((got - want).abs() <= 48, "{name}: {got} frames");
        }
    }

    fn stereo_wav(sr: u32, samples: &[f32]) -> Arc<Buf> {
        let data: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
        let mut b = Vec::new();
        b.extend_from_slice(b"RIFF");
        b.extend((36 + data.len() as u32).to_le_bytes());
        b.extend_from_slice(b"WAVEfmt ");
        b.extend(16u32.to_le_bytes());
        b.extend([3u16.to_le_bytes(), 2u16.to_le_bytes()].concat());
        b.extend([sr.to_le_bytes(), (sr * 8).to_le_bytes()].concat());
        b.extend([8u16.to_le_bytes(), 32u16.to_le_bytes()].concat());
        b.extend_from_slice(b"data");
        b.extend((data.len() as u32).to_le_bytes());
        b.extend(data);
        Buf::from_bytes(b, "audio/wav")
    }

    #[test]
    fn a_tone_cut_into_two_files_joins_without_a_click() {
        for (sr, rate) in [
            (44_100u32, 1.0),
            (96_000, 1.0),
            (48_000, 1.25),
            (44_100, 0.85),
        ] {
            let n = sr as usize * 2 + 137;
            let tone: Vec<f32> = (0..n * 2)
                .map(|i| {
                    ((i / 2) as f64 * 440.0 * std::f64::consts::TAU / sr as f64).sin() as f32 * 0.4
                })
                .collect();
            let mut all = Vec::new();
            let (a, b) = tone.split_at(sr as usize * 2 + 62);
            for part in [a, b] {
                let out = DeckOut::default();
                let mut s = Session::open(stereo_wav(sr, part), 1, 0, rate, 48000).unwrap();
                all.extend(drain(&mut s, &out));
            }
            let frames = all.len() as f64 / 2.0;
            let want = n as f64 / sr as f64 / rate * 48000.0;
            assert!(
                (frames - want).abs() < 4.0,
                "{sr} ×{rate}: {frames} frames, want {want}"
            );
            let left: Vec<f32> = all.iter().step_by(2).copied().collect();
            // druga różnica sinusa jest mała wszędzie, a trzask to jej skok
            let bend = |w: &[f32]| (w[0] - 2.0 * w[1] + w[2]).abs();
            let mid = left.len() / 2;
            let usual = left[4800..14400].windows(3).map(bend).fold(0.0, f32::max);
            let join = left[mid - 4800..mid + 4800]
                .windows(3)
                .map(bend)
                .fold(0.0, f32::max);
            assert!(
                join < usual * 6.0 + 1e-3,
                "{sr} ×{rate}: {join} at the join, {usual} elsewhere"
            );
        }
    }

    // pół sekundy tonu tylko w centrum, potem pół sekundy tylko w lewym tylnym (−20 dBFS szczytu)
    #[test]
    fn surround_files_keep_centre_and_rear_in_stereo() {
        for name in [
            "surround51.webm",
            "surround51.flac",
            "surround51.ogg",
            "surround51.m4a",
        ] {
            let out = DeckOut::default();
            let mut s = Session::open(fixture(name), 1, 0, 1.0, 48000).unwrap();
            assert_eq!(s.describe().ch, 6, "{name}");
            let v = drain(&mut s, &out);
            let side = |from: f64, to: f64, r: usize| -> Vec<f32> {
                let at = |t: f64| (t * 48000.0) as usize * 2;
                v[at(from)..at(to)]
                    .iter()
                    .skip(r)
                    .step_by(2)
                    .copied()
                    .collect()
            };
            // ton −23 dB RMS, a centrum i tył wchodzą −3 dB
            let (cl, cr) = (rms_db(&side(0.1, 0.4, 0)), rms_db(&side(0.1, 0.4, 1)));
            assert!(
                (cl + 26.0).abs() < 1.0 && (cr + 26.0).abs() < 1.0,
                "{name}: centre {cl} {cr}"
            );
            let (bl, br) = (rms_db(&side(0.6, 0.9, 0)), rms_db(&side(0.6, 0.9, 1)));
            assert!((bl + 26.0).abs() < 1.0, "{name}: rear left {bl}");
            assert!(br < -50.0, "{name}: rear left leaks right {br}");
        }
    }

    #[test]
    fn the_decoder_frees_what_the_mixer_already_played() {
        let out = DeckOut::default();
        let mut s = Session::open(fixture("tone.webm"), 1, 0, 1.0, 48000).unwrap();
        let mut lv = Vec::new();
        while out.queue().chunks.len() < 3 {
            assert!(s.step(&out, &mut lv).unwrap());
        }
        let n = out.queue().chunks.len();
        out.queue().played = 2;
        while out.queue().played > 0 {
            assert!(s.step(&out, &mut lv).unwrap());
        }
        assert_eq!(out.queue().chunks.len(), n - 1);
    }

    #[test]
    fn seek_lands_on_the_right_time() {
        for name in ["tone.webm", "tone.m4a"] {
            let out = DeckOut::default();
            let mut s = Session::open(fixture(name), 1, 0, 1.0, 48000).unwrap();
            let epoch = out.queue().flush();
            s.seek(2.0, epoch, 1.0, 48000).unwrap();
            let v = drain(&mut s, &out);
            let secs = v.len() as f64 / 2.0 / 48000.0;
            assert!((secs - 1.0).abs() < 0.1, "{name}: {secs}s left after seek");
            assert!((out.queue().chunks[0].t0 - 2.0).abs() < 1e-6);
            let epoch = out.queue().flush();
            s.seek(0.5, epoch, 1.0, 48000).unwrap();
            let v = drain(&mut s, &out);
            let secs = v.len() as f64 / 2.0 / 48000.0;
            assert!(
                (secs - 2.5).abs() < 0.1,
                "{name}: {secs}s after seeking back"
            );
        }
    }

    #[test]
    fn seek_past_the_end_finishes_the_track() {
        for name in ["tone.webm", "tone.m4a"] {
            let out = DeckOut::default();
            let mut s = Session::open(fixture(name), 1, 0, 1.0, 48000).unwrap();
            let epoch = out.queue().flush();
            s.seek(10.0, epoch, 1.0, 48000).unwrap();
            s.finish_if_past_end(&out);
            if !s.eof {
                drain(&mut s, &out);
            }
            assert!(
                out.queue().eof,
                "{name}: seek past the end must end the track"
            );
        }
    }

    #[test]
    fn he_aac_plays_at_its_full_rate() {
        // AudioSpecificConfig: SBR 44,1 kHz nad rdzeniem AAC-LC 22,05 kHz, stereo
        let asc = [0x2b, 0x92, 0x08, 0x00];
        let mut p = CodecParameters::new();
        p.for_codec(CODEC_TYPE_AAC)
            .with_sample_rate(44_100)
            .with_extra_data(Box::from(asc));
        let d = super::super::faad::open(&p).unwrap();
        assert_eq!(decoded_rate(d.as_ref(), &p), 44_100);
        // bez SBR zostaje symphonia, a czyste AAC-LC ma tę samą częstotliwość co nagłówek
        p.with_sample_rate(48_000)
            .with_extra_data(Box::from([0x11, 0x90]));
        let d = super::super::faad::open(&p).unwrap();
        assert_eq!(decoded_rate(d.as_ref(), &p), 48_000);
    }

    #[test]
    fn karaoke_mp3_opens_from_a_file_url_and_seeks() {
        let pcm: Vec<f32> = (0..44_100 * 10)
            .flat_map(|i| {
                let v = (i as f32 * 0.05).sin() * 0.3;
                [v, v]
            })
            .collect();
        let dir = std::env::temp_dir().join(format!("zk-mp3-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("x.mp3");
        crate::audio_export::mp3_from_pcm(&pcm, 44_100, &p).unwrap();
        // ta sama droga co w silniku: adres file:// bez typu MIME, rozpoznanie po zawartości
        let buf = super::super::source::open(&format!("file://{}", p.display()));
        let mut s = Session::open(buf.clone(), 1, 0, 1.0, 48000).unwrap();
        assert_eq!(s.src_sr, 44_100);
        s.seek(5.0, 0, 1.0, 48000).unwrap();
        let pts = loop {
            match s.decode_packet().unwrap() {
                Some(t) if t >= 0.0 => break t,
                Some(_) => continue,
                None => panic!("no audio after seek"),
            }
        };
        // seek ląduje przed celem o preroll dekodera, resztę do 5 s sesja odrzuca sama
        assert!(pts <= 5.0 && pts > 5.0 - PREROLL_SECS - 0.05, "pts {pts}");
        buf.cancel();
        drop(s);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_file_in_pieces_without_a_length_gets_one() {
        let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/pieces.m4a");
        let buf = super::super::source::open(&format!("file://{}", p.display()));
        let fmt = open_format(&buf).unwrap();
        let (_, track, tb, ..) = make_dec(fmt.as_ref()).unwrap();
        let d = counted(&buf, track, tb).unwrap();
        let s = Session::open(buf, 1, 0, 1.0, 48000).unwrap();
        assert!(d > 0.1 && (s.duration().unwrap() - d).abs() < 0.5, "{d}");
    }

    #[test]
    fn the_vocal_track_stays_in_step_with_the_backing_after_a_seek() {
        // podkład w lewym kanale, wokal w prawym: ten sam dźwięk musi wyjść w tej samej chwili
        let click = |i: u32| (i % 22_050 < 400).then(|| (i as f32 * 0.3).sin() * 0.5);
        let tone = |side: usize| -> Vec<f32> {
            (0..44_100 * 8)
                .flat_map(|i| {
                    let mut f = [0.0; 2];
                    f[side] = click(i).unwrap_or(0.0);
                    f
                })
                .collect()
        };
        let dir = std::env::temp_dir().join(format!("zk-voice-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let open = |name: &str, side: usize| {
            let p = dir.join(name);
            crate::audio_export::mp3_from_pcm(&tone(side), 44_100, &p).unwrap();
            super::super::source::open(&format!("file://{}", p.display()))
        };
        let (backing, vocals) = (open("x.mp3", 0), open("x.voc.mp3", 1));
        let out = DeckOut::default();
        let mut s = Session::open(backing, 1, 0, 1.0, 48000).unwrap();
        s.add_voice(vec![vocals], 0.0);
        for t in [0.0, 3.3] {
            let epoch = out.queue().flush();
            s.seek(t, epoch, 1.0, 48000).unwrap();
            while s.step(&out, &mut Vec::new()).unwrap() {}
            let q = out.queue();
            let left = |c: &Chunk| c.data.iter().step_by(2).copied().collect::<Vec<_>>();
            let right = |c: &Chunk| {
                c.voice[0]
                    .iter()
                    .skip(1)
                    .step_by(2)
                    .copied()
                    .collect::<Vec<_>>()
            };
            let a: Vec<f32> = q.chunks.iter().flat_map(left).collect();
            let b: Vec<f32> = q.chunks.iter().flat_map(right).collect();
            assert_eq!(a.len(), b.len());
            assert!(a.len() as f64 > (8.0 - t - 0.1) * 48000.0, "{}", a.len());
            let worst = a.iter().zip(&b).map(|(x, y)| (x - y).abs());
            assert!(a.iter().any(|v| *v > 0.3));
            assert!(worst.fold(0.0, f32::max) < 0.05, "tracks apart from {t}");
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_song_cut_short_ends_where_the_listener_wants() {
        let dir = std::env::temp_dir().join(format!("zk-stop-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("x.mp3");
        crate::audio_export::mp3_from_pcm(&vec![0.1; 44_100 * 2 * 6], 44_100, &p).unwrap();
        let out = DeckOut::default();
        let play = |from: f64| {
            let buf = super::super::source::open(&format!("file://{}", p.display()));
            let mut s = Session::open(buf, 1, 0, 1.0, 48000).unwrap();
            let epoch = out.queue().flush();
            s.seek(from, epoch, 1.0, 48000).unwrap();
            while s.step(&out, &mut Vec::new()).unwrap() {}
            let q = out.queue();
            assert!(q.eof);
            q.frames as f64 / 48000.0
        };
        assert!((play(0.0) - 6.0).abs() < 0.1);
        out.set_stop(Some(4.0));
        assert!((play(0.0) - 4.0).abs() < 0.1);
        assert!((play(3.0) - 1.0).abs() < 0.1);
        assert!(play(5.0) < 0.1);
        out.set_stop(None);
        assert!((play(3.0) - 3.0).abs() < 0.1);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn speed_keeps_pitch_and_time() {
        let out = DeckOut::default();
        let mut s = Session::open(fixture("tone.webm"), 1, 0, 1.5, 48000).unwrap();
        let v = drain(&mut s, &out);
        let secs = v.len() as f64 / 2.0 / 48000.0;
        assert!((secs - 2.0).abs() < 0.12, "{secs}");
        let hz = tone_hz(&v[24000..v.len() - 24000], 48000.0);
        assert!((hz - 1000.0).abs() < 15.0, "{hz}");
        let q = out.queue();
        let last = q.chunks.back().unwrap();
        let end = last.t0 + (last.data.len() / 2) as f64 * last.step;
        assert!((end - 3.0).abs() < 0.1, "{end}");
    }

    #[test]
    fn transpose_moves_pitch_not_time() {
        let out = DeckOut::default();
        let mut s = Session::open(fixture("tone.webm"), 1, 0, 1.0, 48000).unwrap();
        s.pitch = 2f64.powf(3.0 / 12.0);
        s.reset_dsp();
        let v = drain(&mut s, &out);
        let secs = v.len() as f64 / 2.0 / 48000.0;
        assert!((secs - 3.0).abs() < 0.15, "{secs}");
        let hz = tone_hz(&v[24000..v.len() - 24000], 48000.0);
        assert!((hz - 1000.0 * s.pitch).abs() < 20.0, "{hz}");
    }

    #[test]
    fn stale_epoch_chunks_are_dropped() {
        let out = DeckOut::default();
        let mut s = Session::open(fixture("tone.webm"), 1, 0, 1.0, 48000).unwrap();
        out.queue().flush();
        let mut lv = Vec::new();
        for _ in 0..20 {
            s.step(&out, &mut lv).unwrap();
        }
        assert_eq!(out.queue().frames, 0);
    }

    #[test]
    fn tail_end_skips_fade_and_silence() {
        let mut b: Vec<(f64, f64)> = (0..250).map(|i| (200.0 + i as f64 * 0.1, -14.0)).collect();
        for (k, x) in b.iter_mut().enumerate().skip(150) {
            x.1 = -14.0 - (k - 150) as f64 * 1.5;
        }
        let end = pick_end(&b, 225.0).unwrap();
        assert!((end - 217.0).abs() < 0.05, "{end}");
        let flat: Vec<(f64, f64)> = (0..250).map(|i| (200.0 + i as f64 * 0.1, -14.0)).collect();
        assert_eq!(pick_end(&flat, 225.0), None);
        let quiet: Vec<(f64, f64)> = (0..250).map(|i| (200.0 + i as f64 * 0.1, -80.0)).collect();
        assert_eq!(pick_end(&quiet, 225.0), None);
    }

    // mono 16 bit 48 kHz, czyli bez resamplera: czasy w teście to wprost próbki
    fn wav(samples: &[f32]) -> Arc<Buf> {
        let data: Vec<u8> = samples
            .iter()
            .flat_map(|s| ((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes())
            .collect();
        let mut v = Vec::new();
        v.extend_from_slice(b"RIFF");
        v.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
        v.extend_from_slice(b"WAVEfmt ");
        for x in [16u32, 1 | (1 << 16), 48000, 96000, 2 | (16 << 16)] {
            v.extend_from_slice(&x.to_le_bytes());
        }
        v.extend_from_slice(b"data");
        v.extend_from_slice(&(data.len() as u32).to_le_bytes());
        v.extend_from_slice(&data);
        Buf::from_bytes(v, "audio/wav")
    }

    fn tone(secs: f64, amp: impl Fn(f64) -> f64) -> Vec<f32> {
        (0..(secs * 48000.0) as usize)
            .map(|i| {
                let t = i as f64 / 48000.0;
                (amp(t) * (t * 440.0 * std::f64::consts::TAU).sin()) as f32
            })
            .collect()
    }

    fn hiss(secs: f64) -> Vec<f32> {
        (0..(secs * 48000.0) as usize)
            .map(|i| ((i * 7919 % 13) as f32 / 13.0 - 0.5) * 0.002)
            .collect()
    }

    #[test]
    fn crossfade_deck_starts_at_the_first_audible_sample() {
        let mut pcm = hiss(1.2);
        pcm.extend(tone(1.0, |_| 0.5));
        for lead in [true, false] {
            let out = DeckOut::default();
            let mut s = Session::open(wav(&pcm), 1, 0, 1.0, 48000).unwrap();
            s.lead = lead;
            let v = drain(&mut s, &out);
            let secs = v.len() as f64 / 2.0 / 48000.0;
            let t0 = out.queue().chunks[0].t0;
            if lead {
                assert!((t0 - 1.2).abs() < 0.002, "starts at the tone: {t0}");
                assert!((secs - 1.0).abs() < 0.002, "{secs}");
                assert!(v[0].abs() < 0.05, "no jump in: {}", v[0]);
            } else {
                assert_eq!(t0, 0.0);
                assert!((secs - 2.2).abs() < 0.002, "{secs}");
            }
        }
        let out = DeckOut::default();
        let mut s = Session::open(wav(&pcm), 1, 0, 1.0, 48000).unwrap();
        s.lead = true;
        s.seek(0.5, out.queue().flush(), 1.0, 48000).unwrap();
        drain(&mut s, &out);
        assert_eq!(out.queue().chunks[0].t0, 0.5, "seek keeps the quiet start");
    }

    #[test]
    fn quiet_tail_needs_a_long_stretch_under_minus_45_db() {
        let at = |db: &[f64]| -> Vec<(f64, f64)> {
            db.iter()
                .enumerate()
                .map(|(i, v)| (i as f64 * 0.1, *v))
                .collect()
        };
        let mut b = vec![-14.0; 50];
        b.extend([-30.0, -44.0, -46.0, -52.0]);
        b.extend(vec![-70.0; 26]);
        assert_eq!(
            quiet_end(&at(&b), 8.0).map(|e| (e * 10.0).round()),
            Some(52.0)
        );
        b.truncate(64);
        assert_eq!(quiet_end(&at(&b), 6.4), None, "1.2 s of quiet stays");
        assert_eq!(quiet_end(&at(&[-60.0; 80]), 8.0), None, "all quiet: no cut");
        let mut late = vec![-14.0; 50];
        late.extend(vec![-70.0; 30]);
        late[70] = -40.0;
        assert_eq!(
            quiet_end(&at(&late), 8.0),
            None,
            "a sound 1 s before the end keeps the tail"
        );
    }

    #[test]
    fn reverb_tail_is_found_in_decoded_audio() {
        // 30 dB na sekundę od 5 s: -45 dBFS RMS mija po około 1,05 s wybrzmienia
        let mut pcm = tone(5.0, |_| 0.3);
        pcm.extend(tone(2.0, |t| 0.3 * 10f64.powf(-1.5 * t)));
        pcm.extend(hiss(3.0));
        let trim = audible_end(wav(&pcm), 10.0, false, true)
            .unwrap()
            .0
            .unwrap();
        assert!((trim - 6.05).abs() < 0.15, "{trim}");
        let both = audible_end(wav(&pcm), 10.0, true, true).unwrap().0.unwrap();
        assert!(both <= trim && both > 5.5, "{both}");
        assert_eq!(audible_end(wav(&pcm), 10.0, false, false).unwrap().0, None);
        let mut short = tone(8.0, |_| 0.3);
        short.extend(hiss(1.0));
        assert_eq!(audible_end(wav(&short), 9.0, false, true).unwrap().0, None);
    }

    #[test]
    fn corrupt_files_fail_instead_of_panicking() {
        let read = |n: &str| {
            std::fs::read(
                std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("tests/fixtures")
                    .join(n),
            )
            .unwrap()
        };
        let mut webm = read("tone.webm");
        webm.truncate(webm.len() / 2);
        let s = Session::open(Buf::from_bytes(webm, "audio/webm"), 1, 0, 1.0, 48000);
        assert!(s.is_err());
        let mut m4a = read("tone.m4a");
        // zepsuta tablica próbek w moov: symphonia-core 0.5.5 panikuje na asercji przy następnym pakiecie
        m4a[824] = 0xF9;
        let out = DeckOut::default();
        let mut s = Session::open(Buf::from_bytes(m4a, "audio/mp4"), 1, 0, 1.0, 48000).unwrap();
        let mut lv = Vec::new();
        let err = loop {
            match s.step(&out, &mut lv) {
                Ok(true) => {}
                Ok(false) => break None,
                Err(e) => break Some(e),
            }
        };
        assert_eq!(err.as_deref(), Some("decoder panic"));
    }

    #[test]
    fn a_file_without_tags_is_measured_before_it_plays() {
        let dir = std::env::temp_dir().join(format!("zenith-loud-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("loud.wav");
        // ciche pierwsze 5 s i 35 s tonu o średniej -6 dB
        let mut pcm = Vec::new();
        for i in 0..40 * 44100 {
            let amp = if i < 5 * 44100 { 0.001 } else { 0.7079 };
            let v = (f64::from(i) * 0.06).sin() * amp * 32767.0;
            pcm.extend([v as i16; 2].iter().flat_map(|s| s.to_le_bytes()));
        }
        let mut wav = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x02\0".to_vec();
        wav[4..8].copy_from_slice(&(pcm.len() as u32 + 36).to_le_bytes());
        wav.extend(44100u32.to_le_bytes());
        wav.extend((44100u32 * 4).to_le_bytes());
        wav.extend(b"\x04\0\x10\0data");
        wav.extend((pcm.len() as u32).to_le_bytes());
        wav.extend(pcm);
        std::fs::write(&file, wav).unwrap();
        let db = sampled_loudness(&file).unwrap();
        assert!((db - 8.0).abs() < 0.3, "{db}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn alac_tells_its_depth() {
        let s = Session::open(fixture("tone_alac.m4a"), 1, 0, 1.0, 44100).unwrap();
        let f = s.describe();
        assert_eq!((f.codec, f.sr, f.bits), ("alac", 44100, 16));
    }

    #[test]
    fn loudness_levels_come_out_when_normalizing() {
        NORM_ON.store(true, Ordering::SeqCst);
        let out = DeckOut::default();
        let mut s = Session::open(fixture("tone.m4a"), 1, 0, 1.0, 48000).unwrap();
        let mut lv = Vec::new();
        while s.step(&out, &mut lv).unwrap() {}
        NORM_ON.store(false, Ordering::SeqCst);
        assert!(lv.len() >= 6, "{}", lv.len());
        assert!((lv[3] + 30.1).abs() < 0.5, "{}", lv[3]);
    }
}
