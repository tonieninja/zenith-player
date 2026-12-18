#![cfg_attr(not(windows), allow(dead_code))]

use super::output;
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sample {
    I16,
    I24,
    I24In32,
    I32,
    F32,
}

impl Sample {
    pub fn bytes(self) -> usize {
        match self {
            Sample::I16 => 2,
            Sample::I24 => 3,
            _ => 4,
        }
    }

    pub fn bits(self) -> u32 {
        match self {
            Sample::I16 => 16,
            Sample::I24 | Sample::I24In32 => 24,
            _ => 32,
        }
    }

    fn exact_bits(self) -> u32 {
        match self {
            Sample::F32 => 24,
            s => s.bits(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OutFmt {
    pub exclusive: bool,
    pub rate: u32,
    pub sample: Sample,
}

pub fn sample_order(bits: u32) -> [Sample; 5] {
    use Sample::*;
    match bits {
        0 => [F32, I32, I24In32, I24, I16],
        1..=16 => [I16, I24, I24In32, I32, F32],
        17..=24 => [I24, I24In32, I32, F32, I16],
        _ => [I32, I24In32, I24, F32, I16],
    }
}

const RATES: [u32; 13] = [
    8000, 11025, 16000, 22050, 32000, 44100, 48000, 88200, 96000, 176400, 192000, 352800, 384000,
];

fn rate_order(want: u32) -> Vec<u32> {
    let mut v: Vec<u32> = RATES.into_iter().filter(|r| *r != want).collect();
    v.push(want);
    v.sort_by_key(|r| (r.abs_diff(want), std::cmp::Reverse(*r)));
    v
}

pub fn negotiate<T>(
    want: u32,
    bits: u32,
    mut probe: impl FnMut(u32, Sample) -> Option<T>,
) -> Option<(u32, Sample, T)> {
    rate_order(want).into_iter().find_map(|r| {
        sample_order(bits)
            .into_iter()
            .find_map(|s| Some((r, s, probe(r, s)?)))
    })
}

pub fn bit_perfect(src_sr: u32, bits: u32, ch: usize, o: OutFmt) -> bool {
    let lossless = match bits {
        0 => o.sample == Sample::F32,
        b => b <= 24 && o.sample.exact_bits() >= b,
    };
    o.exclusive && o.rate == src_sr && ch <= 2 && lossless
}

pub fn write_samples(s: Sample, src: &[f32], out: &mut [u8]) {
    for (v, o) in src.iter().zip(out.chunks_exact_mut(s.bytes())) {
        match s {
            Sample::F32 => o.copy_from_slice(&v.to_le_bytes()),
            Sample::I16 => o.copy_from_slice(&((v * 32768.0).round() as i16).to_le_bytes()),
            Sample::I24 => o.copy_from_slice(&i24(*v).to_le_bytes()[..3]),
            Sample::I24In32 => o.copy_from_slice(&(i24(*v) << 8).to_le_bytes()),
            Sample::I32 => o.copy_from_slice(&((v * 2147483648.0).round() as i32).to_le_bytes()),
        }
    }
}

fn i24(v: f32) -> i32 {
    ((v * 8388608.0).round() as i32).clamp(-8388608, 8388607)
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Note {
    pub reason: &'static str,
    pub from: u32,
    pub to: u32,
}

struct State {
    failed: Option<&'static str>,
    told: Option<&'static str>,
    note: Option<Note>,
    dev: String,
    subst: Vec<(u32, u32)>,
    out: OutFmt,
}

static ON: AtomicBool = AtomicBool::new(false);
static ST: Mutex<State> = Mutex::new(State {
    failed: None,
    told: None,
    note: None,
    dev: String::new(),
    subst: Vec::new(),
    out: OutFmt {
        exclusive: false,
        rate: 0,
        sample: Sample::F32,
    },
});

fn st() -> MutexGuard<'static, State> {
    ST.lock().unwrap_or_else(|p| p.into_inner())
}

pub fn set_on(on: bool) {
    ON.store(on, Ordering::SeqCst);
    let mut s = st();
    s.failed = None;
    s.told = None;
    s.note = None;
}

pub fn on() -> bool {
    cfg!(windows) && ON.load(Ordering::SeqCst)
}

pub fn active() -> bool {
    on() && st().failed.is_none()
}

pub fn fail(reason: &'static str) {
    crate::diag::warn(format!(
        "[zaudio] exclusive output unavailable ({reason}), using shared"
    ));
    let mut s = st();
    s.failed = Some(reason);
    if s.told != Some(reason) {
        s.told = Some(reason);
        s.note = Some(Note {
            reason,
            from: 0,
            to: 0,
        });
    }
}

pub fn retry() {
    let mut s = st();
    if matches!(s.failed, Some("busy" | "error")) {
        s.failed = None;
    }
}

pub fn take_note() -> Option<Note> {
    st().note.take()
}

fn subst(rate: u32) -> u32 {
    st().subst
        .iter()
        .find(|s| s.0 == rate)
        .map_or(rate, |s| s.1)
}

pub fn rate_for(src: u32) -> u32 {
    if active() {
        subst(src)
    } else {
        output::sample_rate()
    }
}

pub fn target(k: u64) -> u64 {
    output::key(subst(output::key_rate(k)), output::key_bits(k))
}

fn use_device(name: &str) {
    let mut s = st();
    if s.dev != name {
        s.dev = name.to_string();
        s.subst.clear();
    }
}

fn learned(from: u32, to: u32) {
    let mut s = st();
    s.subst.retain(|x| x.0 != from);
    for x in s.subst.iter_mut().filter(|x| x.1 == from) {
        x.1 = to;
    }
    s.subst.push((from, to));
    s.note = Some(Note {
        reason: "resampled",
        from,
        to,
    });
}

pub fn set_out(o: OutFmt) {
    st().out = o;
}

pub fn out() -> OutFmt {
    st().out
}

#[cfg(windows)]
pub mod device {
    use super::*;
    use crate::native_audio::output::{DeckOut, Mixer};
    use std::sync::Arc;
    use wasapi::{
        calculate_period_100ns, AudioClient, AudioRenderClient, DeviceEnumerator, Direction,
        Handle, SampleType, StreamMode, WasapiError, WaveFormat,
    };
    use windows::Win32::Media::Audio::{
        AUDCLNT_E_BUFFER_SIZE_NOT_ALIGNED, AUDCLNT_E_DEVICE_IN_USE,
        AUDCLNT_E_EXCLUSIVE_MODE_NOT_ALLOWED, AUDCLNT_E_UNSUPPORTED_FORMAT,
    };

    pub struct Stream {
        stop: Arc<AtomicBool>,
        pub broken: Arc<AtomicBool>,
        th: Option<std::thread::JoinHandle<()>>,
    }

    impl Drop for Stream {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::SeqCst);
            if let Some(t) = self.th.take() {
                let _ = t.join();
            }
        }
    }

    struct Dev {
        client: AudioClient,
        render: AudioRenderClient,
        event: Handle,
        rate: u32,
        sample: Sample,
        frames: usize,
    }

    fn wave(rate: u32, s: Sample) -> WaveFormat {
        let (store, valid, ty) = match s {
            Sample::I16 => (16, 16, SampleType::Int),
            Sample::I24 => (24, 24, SampleType::Int),
            Sample::I24In32 => (32, 24, SampleType::Int),
            Sample::I32 => (32, 32, SampleType::Int),
            Sample::F32 => (32, 32, SampleType::Float),
        };
        WaveFormat::new(store, valid, ty, rate as usize, 2, None)
    }

    fn reason(e: &WasapiError) -> &'static str {
        match e {
            WasapiError::Windows(w) => match w.code() {
                AUDCLNT_E_DEVICE_IN_USE => "busy",
                AUDCLNT_E_EXCLUSIVE_MODE_NOT_ALLOWED => "denied",
                AUDCLNT_E_UNSUPPORTED_FORMAT => "format",
                _ => "error",
            },
            WasapiError::UnsupportedFormat => "format",
            _ => "error",
        }
    }

    fn cause(e: WasapiError) -> &'static str {
        crate::diag::warn(format!("[zaudio] exclusive open: {e}"));
        reason(&e)
    }

    fn init(name: &str, want: u64) -> Result<Dev, &'static str> {
        use_device(name);
        let dev = DeviceEnumerator::new()
            .and_then(|en| {
                en.get_device_collection(Direction::Render)?
                    .get_device_with_name(name)
            })
            .map_err(cause)?;
        let mut client = dev.get_iaudioclient().map_err(cause)?;
        let src = output::key_rate(want);
        let (rate, sample, fmt) = negotiate(src, output::key_bits(want), |r, s| {
            client.is_supported_exclusive_with_quirks(&wave(r, s)).ok()
        })
        .ok_or("format")?;
        if rate != src {
            learned(src, rate);
        }
        let (def, _) = client.get_device_period().map_err(cause)?;
        let period = client
            .calculate_aligned_period_near(def, Some(128), &fmt)
            .map_err(cause)?;
        let mode = StreamMode::EventsExclusive { period_hns: period };
        if let Err(e) = client.initialize_client(&fmt, Direction::Render, mode, None) {
            if !matches!(&e, WasapiError::Windows(w) if w.code() == AUDCLNT_E_BUFFER_SIZE_NOT_ALIGNED)
            {
                return Err(cause(e));
            }
            let frames = client.get_buffer_size().map_err(cause)?;
            client = dev.get_iaudioclient().map_err(cause)?;
            let period_hns = calculate_period_100ns(frames as i64, rate as i64);
            client
                .initialize_client(
                    &fmt,
                    Direction::Render,
                    StreamMode::EventsExclusive { period_hns },
                    None,
                )
                .map_err(cause)?;
        }
        let event = client.set_get_eventhandle().map_err(cause)?;
        let render = client.get_audiorenderclient().map_err(cause)?;
        let frames = client.get_buffer_size().map_err(cause)? as usize;
        Ok(Dev {
            client,
            render,
            event,
            rate,
            sample,
            frames,
        })
    }

    fn run(d: Dev, mut mixer: Mixer, stop: &AtomicBool) -> Result<(), WasapiError> {
        use windows_sys::Win32::System::Threading::{
            GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL,
        };
        // SAFETY: pseudo-uchwyt bieżącego wątku, którego się nie zamyka
        unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL) };
        let frame = d.sample.bytes() * 2;
        let mut mix = vec![0f32; d.frames * 2];
        let mut buf = vec![0u8; d.frames * frame];
        output::LATENCY_US.store(
            (d.frames as u64 * 1_000_000 / d.rate.max(1) as u64) as u32,
            Ordering::Relaxed,
        );
        let mut fill = |n: usize| {
            let n = n.min(d.frames);
            mixer.render(&mut mix[..n * 2]);
            write_samples(d.sample, &mix[..n * 2], &mut buf[..n * frame]);
            d.render.write_to_device(&buf[..n * frame], None)
        };
        fill(d.client.get_available_space_in_frames()? as usize)?;
        d.client.start_stream()?;
        while !stop.load(Ordering::SeqCst) {
            d.event.wait_for_event(1000)?;
            fill(d.client.get_available_space_in_frames()? as usize)?;
        }
        d.client.stop_stream()
    }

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
                let com = wasapi::initialize_mta().is_ok();
                match init(&name, want) {
                    Err(e) => {
                        let _ = tx.send(Err(e));
                    }
                    Ok(d) => {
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
                    }
                }
                if com {
                    // SAFETY: Dev zginął w run albo nie powstał, więc wątek nie trzyma już obiektów COM
                    unsafe { wasapi::deinitialize() };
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_rate_wins_then_the_nearest_one() {
        let only = |rates: &'static [u32], kinds: &'static [Sample]| {
            move |r: u32, s: Sample| (rates.contains(&r) && kinds.contains(&s)).then_some(())
        };
        let all = &[
            Sample::I16,
            Sample::I24,
            Sample::I24In32,
            Sample::I32,
            Sample::F32,
        ];
        let pick = |want, bits, p| negotiate(want, bits, p).map(|(r, s, _)| (r, s));
        assert_eq!(
            pick(44100, 16, only(&[44100, 48000], all)),
            Some((44100, Sample::I16))
        );
        assert_eq!(
            pick(44100, 24, only(&[48000, 96000], all)),
            Some((48000, Sample::I24))
        );
        assert_eq!(
            pick(88200, 24, only(&[48000, 96000], &[Sample::I24In32])),
            Some((96000, Sample::I24In32))
        );
        assert_eq!(
            pick(48000, 0, only(&[48000], &[Sample::I16, Sample::I32])),
            Some((48000, Sample::I32)),
            "float source takes the widest integer when the device has no float"
        );
        assert_eq!(
            pick(32000, 16, only(&[32000], all)),
            Some((32000, Sample::I16))
        );
        assert_eq!(pick(44100, 16, only(&[], all)), None);
    }

    #[test]
    fn a_tie_goes_to_the_higher_rate() {
        assert_eq!(rate_order(46050)[..3], [46050, 48000, 44100]);
    }

    #[test]
    fn bit_perfect_needs_exclusive_same_rate_and_a_lossless_format() {
        let o = |exclusive, rate, sample| OutFmt {
            exclusive,
            rate,
            sample,
        };
        assert!(bit_perfect(44100, 16, 2, o(true, 44100, Sample::I16)));
        assert!(bit_perfect(44100, 16, 1, o(true, 44100, Sample::I24In32)));
        assert!(bit_perfect(96000, 24, 2, o(true, 96000, Sample::F32)));
        assert!(bit_perfect(48000, 0, 2, o(true, 48000, Sample::F32)));
        assert!(
            !bit_perfect(44100, 16, 2, o(false, 44100, Sample::I16)),
            "shared"
        );
        assert!(
            !bit_perfect(44100, 16, 2, o(true, 48000, Sample::I16)),
            "resampled"
        );
        assert!(
            !bit_perfect(96000, 24, 2, o(true, 96000, Sample::I16)),
            "truncated"
        );
        assert!(
            !bit_perfect(48000, 0, 2, o(true, 48000, Sample::I32)),
            "float to int"
        );
        assert!(
            !bit_perfect(48000, 32, 2, o(true, 48000, Sample::I32)),
            "f32 mixer"
        );
        assert!(
            !bit_perfect(48000, 16, 6, o(true, 48000, Sample::I16)),
            "downmix"
        );
    }

    fn bytes_of(s: Sample, ints: &[i32], scale: f32) -> Vec<u8> {
        let f: Vec<f32> = ints.iter().map(|i| *i as f32 / scale).collect();
        let mut out = vec![0u8; f.len() * s.bytes()];
        write_samples(s, &f, &mut out);
        out
    }

    #[test]
    fn integer_samples_come_back_bit_for_bit() {
        let s16 = [i16::MIN as i32, -12345, -1, 0, 1, 12345, i16::MAX as i32];
        let got = bytes_of(Sample::I16, &s16, 32768.0);
        let want: Vec<u8> = s16.iter().flat_map(|v| (*v as i16).to_le_bytes()).collect();
        assert_eq!(got, want);

        let s24 = [-8388608, -4321987, -1, 0, 1, 4321987, 8388607];
        let got = bytes_of(Sample::I24, &s24, 8388608.0);
        let want: Vec<u8> = s24
            .iter()
            .flat_map(|v| v.to_le_bytes()[..3].to_vec())
            .collect();
        assert_eq!(got, want);
        let got = bytes_of(Sample::I24In32, &s24, 8388608.0);
        let want: Vec<u8> = s24.iter().flat_map(|v| (v << 8).to_le_bytes()).collect();
        assert_eq!(got, want);

        let got = bytes_of(Sample::I32, &s16, 32768.0);
        let want: Vec<u8> = s16.iter().flat_map(|v| (v << 16).to_le_bytes()).collect();
        assert_eq!(got, want);
    }

    #[test]
    fn floats_pass_untouched_and_overs_saturate_ints() {
        let f = [0.123_456_79f32, -1.5, 1.5];
        let mut out = vec![0u8; 12];
        write_samples(Sample::F32, &f, &mut out);
        let back: Vec<f32> = out
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .collect();
        assert_eq!(back, f);
        let mut out = vec![0u8; 6];
        write_samples(Sample::I16, &f, &mut out);
        assert_eq!(&out[2..], [0x00, 0x80, 0xff, 0x7f]);
    }

    #[test]
    fn learned_substitutes_follow_each_other() {
        use_device("test dac");
        learned(44100, 48000);
        learned(48000, 96000);
        assert_eq!(subst(44100), 96000);
        assert_eq!(subst(48000), 96000);
        assert_eq!(subst(96000), 96000);
        use_device("other dac");
        assert_eq!(subst(44100), 44100, "another device starts clean");
    }
}
