use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, SizedSample};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::Mutex;
use std::time::Duration;

static LEVEL: AtomicU64 = AtomicU64::new(0);
// generacja << 1 | wyciszanie: callback mikrofonu tylko to zapisuje, blokadę silnika bierze wątek ściszania
static WANT: AtomicU64 = AtomicU64::new(0);
static SENS: AtomicU64 = AtomicU64::new(0);
static GEN: AtomicU64 = AtomicU64::new(0);
static METER: AtomicU64 = AtomicU64::new(0);
static DUCKING: AtomicBool = AtomicBool::new(false);
static STOP: Mutex<Option<(u64, Sender<()>)>> = Mutex::new(None);

fn load(a: &AtomicU64) -> f64 {
    f64::from_bits(a.load(Ordering::Relaxed))
}

pub fn configure(level: f64, sensitivity: f64) {
    LEVEL.store(level.clamp(0.05, 0.5).to_bits(), Ordering::Relaxed);
    SENS.store(sensitivity.clamp(0.01, 0.15).to_bits(), Ordering::Relaxed);
}

pub fn stop() {
    // nowa generacja od razu ucisza callbacki strumienia, który jeszcze się zamyka
    GEN.fetch_add(1, Ordering::SeqCst);
    if let Some((_, tx)) = STOP.lock().unwrap_or_else(|p| p.into_inner()).take() {
        let _ = tx.send(());
    }
    METER.store(0, Ordering::Relaxed);
    DUCKING.store(false, Ordering::Relaxed);
    super::set_duck(1.0, || true);
}

fn release(gen: u64) {
    let mut slot = STOP.lock().unwrap_or_else(|p| p.into_inner());
    if !slot.as_ref().is_some_and(|(g, _)| *g == gen) {
        return;
    }
    if let Some((_, tx)) = slot.take() {
        let _ = tx.send(());
    }
    drop(slot);
    METER.store(0, Ordering::Relaxed);
    DUCKING.store(false, Ordering::Relaxed);
    super::set_duck(1.0, || true);
}

// None: mikrofon się nie otworzył albo zniknął, więc miernik nie może udawać, że słucha
pub fn meter() -> Option<(f64, bool)> {
    let on = STOP.lock().unwrap_or_else(|p| p.into_inner()).is_some();
    on.then(|| (load(&METER), DUCKING.load(Ordering::Relaxed)))
}

// histereza: wyciszamy nad progiem, puszczamy poniżej 60% progu, żeby nie przełączać na granicy
pub struct Gate {
    acc: f64,
    n: usize,
    window: usize,
    ducking: bool,
    level: f64,
}

impl Gate {
    pub fn new(window: usize) -> Self {
        Self {
            acc: 0.0,
            n: 0,
            window: window.max(1),
            ducking: false,
            level: 0.0,
        }
    }

    pub fn feed(&mut self, samples: impl Iterator<Item = f32>, threshold: f64) -> Option<bool> {
        let mut flip = None;
        for s in samples {
            self.acc += f64::from(s) * f64::from(s);
            self.n += 1;
            if self.n < self.window {
                continue;
            }
            let rms = (self.acc / self.n as f64).sqrt();
            self.acc = 0.0;
            self.n = 0;
            self.level = rms;
            if !self.ducking && rms > threshold {
                self.ducking = true;
                flip = Some(true);
            } else if self.ducking && rms < threshold * 0.6 {
                self.ducking = false;
                flip = Some(false);
            }
        }
        flip
    }
}

fn build<T: SizedSample + 'static>(
    dev: &cpal::Device,
    cfg: &cpal::StreamConfig,
    gen: u64,
    to_f32: fn(T) -> f32,
) -> Result<cpal::Stream, String> {
    // okno RMS 100 ms
    let window = (cfg.sample_rate.0 as usize * cfg.channels as usize) / 10;
    let mut gate = Gate::new(window);
    dev.build_input_stream(
        cfg,
        move |data: &[T], _| {
            gate.feed(data.iter().map(|s| to_f32(*s)), load(&SENS));
            if GEN.load(Ordering::SeqCst) != gen {
                return;
            }
            METER.store(gate.level.to_bits(), Ordering::Relaxed);
            DUCKING.store(gate.ducking, Ordering::Relaxed);
            WANT.store(gen << 1 | u64::from(gate.ducking), Ordering::Release);
        },
        move |e| {
            crate::diag::warn(format!("[zaudio] mic stream error: {e}"));
            // odłączony mikrofon nie wyśle już ciszy, która zdjęłaby wyciszenie
            if matches!(e, cpal::StreamError::DeviceNotAvailable) {
                release(gen);
            }
        },
        None,
    )
    .map_err(|e| e.to_string())
}

fn open(gen: u64) -> Result<cpal::Stream, String> {
    let dev = cpal::default_host()
        .default_input_device()
        .ok_or("no microphone")?;
    let sup = dev.default_input_config().map_err(|e| e.to_string())?;
    let cfg: cpal::StreamConfig = sup.config();
    let stream = match sup.sample_format() {
        SampleFormat::F32 => build::<f32>(&dev, &cfg, gen, |s| s),
        SampleFormat::I16 => build::<i16>(&dev, &cfg, gen, |s| f32::from(s) / 32768.0),
        SampleFormat::U16 => build::<u16>(&dev, &cfg, gen, |s| (f32::from(s) - 32768.0) / 32768.0),
        SampleFormat::I32 => build::<i32>(&dev, &cfg, gen, |s| s as f32 / 2_147_483_648.0),
        f => Err(format!("unsupported mic format {f:?}")),
    }?;
    stream.play().map_err(|e| e.to_string())?;
    Ok(stream)
}

pub fn start() -> Result<(), String> {
    launch(open)
}

fn launch<S: 'static>(
    open: impl FnOnce(u64) -> Result<S, String> + Send + 'static,
) -> Result<(), String> {
    let mut slot = STOP.lock().unwrap_or_else(|p| p.into_inner());
    if slot.is_some() {
        return Ok(());
    }
    let gen = GEN.fetch_add(1, Ordering::SeqCst) + 1;
    let (stop_tx, stop_rx) = mpsc::channel::<()>();
    let (ready_tx, ready_rx) = mpsc::channel::<Result<(), String>>();
    // cpal::Stream nie jest Send, więc żyje na własnym wątku do sygnału stop
    std::thread::Builder::new()
        .name("zaudio-duck".into())
        .spawn(move || {
            let stream = match open(gen) {
                Ok(s) => s,
                Err(e) => {
                    crate::diag::warn(format!("[zaudio] duck on voice: {e}"));
                    let mut slot = STOP.lock().unwrap_or_else(|p| p.into_inner());
                    if slot.as_ref().is_some_and(|(g, _)| *g == gen) {
                        slot.take();
                    }
                    drop(slot);
                    let _ = ready_tx.send(Err(e));
                    return;
                }
            };
            let _ = ready_tx.send(Ok(()));
            let mut applied = 1.0;
            while let Err(RecvTimeoutError::Timeout) =
                stop_rx.recv_timeout(Duration::from_millis(30))
            {
                let f = if WANT.load(Ordering::Acquire) == gen << 1 | 1 {
                    load(&LEVEL)
                } else {
                    1.0
                };
                if f != applied {
                    applied = f;
                    super::set_duck(f, || GEN.load(Ordering::SeqCst) == gen);
                }
            }
            drop(stream);
        })
        .map_err(|e| e.to_string())?;
    *slot = Some((gen, stop_tx));
    drop(slot);
    // komenda jest async, więc czekanie nie wstrzymuje okna; mikrofon, który nie ruszył, zgłaszamy od razu
    match ready_rx.recv_timeout(Duration::from_secs(5)) {
        Ok(r) => r,
        Err(RecvTimeoutError::Timeout) => Ok(()),
        Err(RecvTimeoutError::Disconnected) => Err("microphone thread ended".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::Gate;

    // oba testy ruszają wspólny slot mikrofonu
    static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn a_lost_mic_frees_the_slot_and_stops_ducking() {
        use super::{release, DUCKING, STOP};
        use std::sync::atomic::Ordering;
        let _g = SERIAL.lock().unwrap_or_else(|p| p.into_inner());
        let (tx, rx) = std::sync::mpsc::channel();
        *STOP.lock().unwrap() = Some((7, tx));
        DUCKING.store(true, Ordering::Relaxed);
        release(6);
        assert!(
            STOP.lock().unwrap().is_some(),
            "an older stream must not free a newer one"
        );
        release(7);
        assert!(STOP.lock().unwrap().is_none());
        assert!(rx.try_recv().is_ok());
        assert!(!DUCKING.load(Ordering::Relaxed));
    }

    #[test]
    fn a_mic_that_will_not_open_is_reported_instead_of_pretending_to_listen() {
        use super::{launch, meter, stop};
        let _g = SERIAL.lock().unwrap_or_else(|p| p.into_inner());
        let no_mic = launch(|_| Err::<(), _>("no microphone".to_string()));
        assert_eq!(no_mic, Err("no microphone".to_string()));
        assert!(meter().is_none(), "a failed mic frees the slot");
        assert_eq!(launch(|_| Ok(())), Ok(()));
        assert!(meter().is_some());
        stop();
        assert!(meter().is_none());
    }

    #[test]
    fn ducks_on_loud_window_and_releases_with_hysteresis() {
        let mut g = Gate::new(4);
        assert_eq!(g.feed([0.001f32; 4].into_iter(), 0.04), None);
        assert_eq!(g.feed([0.2f32; 4].into_iter(), 0.04), Some(true));
        // 0.03 jest pod progiem, ale nad 60% progu, więc wciąż wyciszamy
        assert_eq!(g.feed([0.03f32; 4].into_iter(), 0.04), None);
        assert_eq!(g.feed([0.01f32; 4].into_iter(), 0.04), Some(false));
    }

    #[test]
    fn waits_for_a_full_window() {
        let mut g = Gate::new(8);
        assert_eq!(g.feed([0.5f32; 7].into_iter(), 0.04), None);
        assert_eq!(g.feed([0.5f32; 1].into_iter(), 0.04), Some(true));
    }
}
