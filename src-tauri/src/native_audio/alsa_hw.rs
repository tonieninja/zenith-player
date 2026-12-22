//! Bit-perfect na Linuksie: karta otwarta prosto przez `hw:`, z pominięciem miksera PipeWire albo Pulse.
use super::*;
use crate::native_audio::output::{DeckOut, Mixer};
use crate::native_audio::sinks;
use alsa::pcm::{Access, Format, HwParams, PCM};
use alsa::{Direction, ValueOr};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub struct Stream {
    stop: Arc<AtomicBool>,
    pub broken: Arc<AtomicBool>,
    th: Option<std::thread::JoinHandle<()>>,
}

impl Drop for Stream {
    // karta przyjmie nowy strumień dopiero wtedy, gdy stary ją odda
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(t) = self.th.take() {
            let _ = t.join();
        }
    }
}

struct Dev {
    pcm: PCM,
    rate: u32,
    sample: Sample,
    period: usize,
    // po `pcm`, bo serwer dźwięku dostaje kartę z powrotem dopiero po jej zamknięciu
    _held: Option<sinks::Held>,
}

fn format(s: Sample) -> Option<Format> {
    match s {
        Sample::I16 => Some(Format::S16LE),
        Sample::I24 => Some(Format::S243LE),
        // S24_LE trzyma 24 bity w młodszych bajtach, odwrotnie niż `write_samples`; takie karty biorą też S32_LE
        Sample::I24In32 => None,
        Sample::I32 => Some(Format::S32LE),
        Sample::F32 => Some(Format::FloatLE),
    }
}

fn cause(e: alsa::Error) -> &'static str {
    crate::diag::warn(format!("[zaudio] exclusive open: {e}"));
    match e.errno() {
        libc::EBUSY => "busy",
        _ => "error",
    }
}

/// Serwer dźwięku oddaje kartę chwilę po odpowiedzi na `suspend-sink`.
fn open_pcm(hw: &str) -> Result<PCM, alsa::Error> {
    let start = Instant::now();
    loop {
        // bez trybu nieblokującego zajęta karta zatrzymałaby wątek na zawsze zamiast zwrócić EBUSY
        match PCM::new(hw, Direction::Playback, true) {
            Err(e) if e.errno() == libc::EBUSY && start.elapsed() < Duration::from_secs(1) => {
                std::thread::sleep(Duration::from_millis(50));
            }
            r => return r,
        }
    }
}

fn init(name: &str, want: u64) -> Result<Dev, &'static str> {
    use_device(name);
    let (hw, sink) = sinks::hw(name).ok_or("error")?;
    let held = sink.map(sinks::Held::take);
    let pcm = open_pcm(&hw).map_err(cause)?;
    let src = output::key_rate(want);
    let (rate, sample, period) = {
        let any = HwParams::any(&pcm).map_err(cause)?;
        any.set_access(Access::RWInterleaved).map_err(cause)?;
        any.set_rate_resample(false).map_err(cause)?;
        any.set_channels(2).map_err(|_| "format")?;
        let (rate, sample, p) = negotiate(src, output::key_bits(want), |r, s| {
            let p = any.clone();
            p.set_format(format(s)?).ok()?;
            p.set_rate(r, ValueOr::Nearest).ok()?;
            Some(p)
        })
        .ok_or("format")?;
        p.set_period_time_near(20_000, ValueOr::Nearest)
            .map_err(cause)?;
        p.set_buffer_time_near(80_000, ValueOr::Nearest)
            .map_err(cause)?;
        pcm.hw_params(&p).map_err(cause)?;
        let period = p.get_period_size().map_err(cause)?;
        let buffer = p.get_buffer_size().map_err(cause)?;
        let sw = pcm.sw_params_current().map_err(cause)?;
        // start dopiero z pełnym zapasem, inaczej karta zaczyna od przerwy po pierwszym okresie
        sw.set_start_threshold(buffer - period).map_err(cause)?;
        sw.set_avail_min(period).map_err(cause)?;
        pcm.sw_params(&sw).map_err(cause)?;
        output::LATENCY_US.store(
            (buffer as u64 * 1_000_000 / u64::from(rate.max(1))) as u32,
            Ordering::Relaxed,
        );
        (rate, sample, period.max(1) as usize)
    };
    if rate != src {
        learned(src, rate);
    }
    Ok(Dev {
        pcm,
        rate,
        sample,
        period,
        _held: held,
    })
}

fn run(d: Dev, mut mixer: Mixer, stop: &AtomicBool) -> Result<(), alsa::Error> {
    let frame = d.sample.bytes() * 2;
    let mut mix = vec![0f32; d.period * 2];
    let mut buf = vec![0u8; d.period * frame];
    let io = d.pcm.io_bytes();
    while !stop.load(Ordering::SeqCst) {
        let free = match d.pcm.wait(Some(1000)).and_then(|_| d.pcm.avail_update()) {
            Ok(n) => (n.max(0) as usize).min(d.period),
            // pusty bufor albo wybudzenie komputera: karta rusza od nowa, a odłączona zwraca błąd
            Err(e) => {
                d.pcm.try_recover(e, true)?;
                continue;
            }
        };
        if free == 0 {
            continue;
        }
        mixer.render(&mut mix[..free * 2]);
        write_samples(d.sample, &mix[..free * 2], &mut buf[..free * frame]);
        let mut at = 0;
        while at < free {
            match io.writei(&buf[at * frame..free * frame]) {
                Ok(n) => at += n,
                Err(e) => d.pcm.try_recover(e, true)?,
            }
        }
    }
    d.pcm.drop()
}

/// Otwiera `name` na wyłączność dla decku z kluczem `want`; zwraca strumień i to, co naprawdę gra.
pub fn open(
    decks: [Arc<DeckOut>; 2],
    name: String,
    want: u64,
) -> Result<(Stream, OutFmt), &'static str> {
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    let stop = Arc::new(AtomicBool::new(false));
    let broken = Arc::new(AtomicBool::new(false));
    let (s, b) = (stop.clone(), broken.clone());
    let th = std::thread::Builder::new()
        .name("zaudio-excl".into())
        .spawn(move || {
            let d = match init(&name, want) {
                Ok(d) => d,
                Err(e) => {
                    let _ = tx.send(Err(e));
                    return;
                }
            };
            let o = OutFmt {
                exclusive: true,
                rate: d.rate,
                sample: d.sample,
            };
            let _ = tx.send(Ok(o));
            let key = output::key(d.rate, output::key_bits(want));
            if let Err(e) = run(d, Mixer::new(decks, o.rate).exclusive(key), &s) {
                crate::diag::warn(format!("[zaudio] exclusive output stopped: {e}"));
                b.store(true, Ordering::SeqCst);
            }
        })
        .map_err(|_| "error")?;
    let o = rx.recv().unwrap_or(Err("error"))?;
    Ok((
        Stream {
            stop,
            broken,
            th: Some(th),
        },
        o,
    ))
}
