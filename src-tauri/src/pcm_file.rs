//! Pliki, których silnik nie czyta sam (WavPack, APE, DSD), i utwory wycięte z płyty w jednym pliku.
//! Wychodzą jako zwykły WAV, dekodowany kawałkami w miarę czytania, więc silnik i przewijanie działają bez zmian.
use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use ape_decoder::ApeDecoder;
use dsd2pcm::decimator::{output_len, quantise, Decimator, DSD64_RATE, IDLE};
use dsd2pcm::io::DsdRead;
use dsd2pcm::{Cutoff, PcmRate};
use wavicle::BlockHeader;

use crate::native_audio::FileDecoder;

pub(crate) const EXTS: [&str; 4] = ["wv", "ape", "dsf", "dff"];
const HEAD: u64 = 44;

fn ext(p: &Path) -> String {
    let e = crate::cue::real(p).extension().unwrap_or_default();
    e.to_string_lossy().to_ascii_lowercase()
}

/// Czy silnik dostanie ten plik dopiero po przerobieniu na WAV.
pub fn wanted(p: &Path) -> bool {
    crate::cue::split(p).is_some() || EXTS.contains(&ext(p).as_str())
}

/// Plik na dysku, z którego gra ten utwór (z biblioteki albo jego bezstratna kopia zamiast YouTube).
pub fn of(id: &str) -> Option<PathBuf> {
    crate::local_files::bound(id).or_else(|| crate::media_server::lossless::file(id))
}

/// Nazwa bezstratnego formatu do pokazania; silnik widzi sam WAV.
pub fn name(p: &Path) -> Option<&'static str> {
    Some(match ext(p).as_str() {
        "wv" => "WavPack",
        "ape" => "APE",
        "dsf" | "dff" => "DSD",
        "flac" => "FLAC",
        "wav" => "WAV",
        _ => return None,
    })
}

type Res<T> = Result<T, String>;

fn text(e: impl std::fmt::Display) -> String {
    e.to_string()
}

struct WavPack {
    f: File,
    // (klatka, miejsce w pliku) bloków, które już widać; po nich idzie przewijanie
    marks: Vec<(u64, u64)>,
    next: u64,
    end: u64,
}

impl WavPack {
    fn head(&mut self) -> Option<BlockHeader> {
        let mut b = [0u8; 32];
        self.f.seek(SeekFrom::Start(self.next)).ok()?;
        self.f.read_exact(&mut b).ok()?;
        // za ostatnim blokiem stoją tagi
        BlockHeader::parse(&b).ok()
    }

    fn mark(&mut self, h: &BlockHeader) {
        if self.marks.last().is_none_or(|m| m.0 < h.block_index) {
            self.marks.push((h.block_index, self.next));
        }
        self.end = self.end.max(h.block_index + u64::from(h.block_samples));
    }

    fn block(&mut self) -> Res<Option<(u64, wavicle::DecodedStream)>> {
        loop {
            let Some(h) = self.head() else {
                return Ok(None);
            };
            if h.block_samples == 0 {
                self.next += h.block_len() as u64;
                continue;
            }
            self.mark(&h);
            let mut b = vec![0u8; h.block_len()];
            self.f.seek(SeekFrom::Start(self.next)).map_err(text)?;
            self.f.read_exact(&mut b).map_err(text)?;
            self.next += b.len() as u64;
            let d = wavicle::decode_stream(&b).map_err(text)?;
            return Ok(Some((h.block_index, d)));
        }
    }

    fn seek(&mut self, to: u64) {
        let i = self.marks.partition_point(|m| m.0 <= to);
        self.next = i.checked_sub(1).map_or(0, |i| self.marks[i].1);
        while let Some(h) = self.head() {
            if h.block_samples > 0 {
                self.mark(&h);
                if to < h.block_index + u64::from(h.block_samples) {
                    break;
                }
            }
            self.next += h.block_len() as u64;
        }
    }
}

type AnyDsd = Box<dyn DsdRead + Send>;

struct Dsd {
    path: PathBuf,
    r: AnyDsd,
    dec: Vec<Decimator>,
}

fn dsd(path: &Path) -> Res<AnyDsd> {
    let f = BufReader::new(File::open(path).map_err(text)?);
    Ok(match ext(path).as_str() {
        "dff" => Box::new(dsd2pcm::dff::DffReader::new(f).map_err(text)?),
        _ => Box::new(dsd2pcm::dsf::DsfReader::new(f).map_err(text)?),
    })
}

impl Dsd {
    fn open(path: &Path) -> Res<Self> {
        let r = dsd(path)?;
        let i = r.info();
        // filtry są policzone dla DSD64, a dla jego wielokrotności cała skala przesuwa się razem z częstotliwością
        let times = i.sample_rate / DSD64_RATE;
        if i.sample_rate % DSD64_RATE != 0 || ![1, 2, 4].contains(&times) {
            return Err(format!("DSD at {} Hz", i.sample_rate));
        }
        if i.channels > 2 {
            return Err("DSD with more than two channels".into());
        }
        let cutoff = if times == 1 {
            Cutoff::Standard
        } else {
            Cutoff::Low
        };
        let dec = (0..i.channels)
            .map(|_| Decimator::new(PcmRate::Hz88200, cutoff).map_err(text))
            .collect::<Res<_>>()?;
        Ok(Dsd {
            path: path.into(),
            r,
            dec,
        })
    }

    /// Ustawia się tak, żeby filtr zdążył się rozbiec przed `to`; oddaje klatkę, od której pójdzie dźwięk.
    fn seek(&mut self, to: u64) -> Res<u64> {
        *self = Dsd::open(&self.path)?;
        let start = to.saturating_sub(4096) / 1024 * 1024;
        // klatka wyniku to 32 próbki po bicie, a blok DSF ma 4096 bajtów na kanał
        let mut left = start as usize * 4;
        let mut skip = vec![Vec::new(); self.dec.len()];
        while left > 0 {
            skip.iter_mut().for_each(Vec::clear);
            match self
                .r
                .read_bytes(left.min(1 << 20), &mut skip)
                .map_err(text)?
            {
                0 => break,
                n => left = left.saturating_sub(n),
            }
        }
        Ok(start)
    }
}

enum Src {
    Engine(Box<FileDecoder>),
    WavPack(WavPack),
    Ape(Box<ApeDecoder<BufReader<File>>>, u32),
    Dsd(Dsd),
}

/// Dźwięk stereo z pliku albo z wycinka płyty, czytany od dowolnej klatki.
pub struct Pcm {
    src: Src,
    pub rate: u32,
    /// 16 albo 24.
    pub bits: u16,
    /// Długość utworu w klatkach.
    pub frames: u64,
    from: u64,
    at: u64,
    buf: Vec<i32>,
}

type Opened = (Src, u32, u16, u64);

fn wavpack(file: &Path) -> Res<Opened> {
    let mut w = WavPack {
        f: File::open(file).map_err(text)?,
        marks: Vec::new(),
        next: 0,
        end: 0,
    };
    let known = w.head().and_then(|h| h.total_samples);
    let (_, d) = w.block()?.ok_or("no WavPack block")?;
    let bits = if d.bits_per_sample <= 16 { 16 } else { 24 };
    let frames = known.unwrap_or_else(|| {
        w.seek(u64::MAX);
        w.end
    });
    w.next = 0;
    Ok((Src::WavPack(w), d.sample_rate, bits, frames))
}

fn ape(file: &Path) -> Res<Opened> {
    let f = BufReader::new(File::open(file).map_err(text)?);
    let d = ApeDecoder::new(f).map_err(text)?;
    let i = d.info();
    let (ch, bits) = (i.channels, i.bits_per_sample);
    if i.is_floating_point || ch > 2 || bits < 16 {
        return Err(format!("APE with {ch} channels, {bits} bits"));
    }
    let (rate, frames) = (i.sample_rate, i.total_samples);
    let bits = if bits == 16 { 16 } else { 24 };
    Ok((Src::Ape(Box::new(d), 0), rate, bits, frames))
}

fn open_dsd(file: &Path) -> Res<Opened> {
    let d = Dsd::open(file)?;
    let i = d.r.info();
    let frames = output_len(i.samples, PcmRate::Hz88200);
    Ok((Src::Dsd(d), i.sample_rate / 32, 24, frames))
}

fn engine(file: &Path) -> Res<Opened> {
    let d = FileDecoder::stream(file)?;
    let bits = if d.bits() == 16 { 16 } else { 24 };
    let (rate, frames) = (d.sample_rate(), d.frames().ok_or("unknown length")?);
    Ok((Src::Engine(Box::new(d)), rate, bits, frames))
}

impl Pcm {
    pub fn open(path: &Path) -> Res<Pcm> {
        let file = crate::cue::real(path);
        let (src, rate, bits, whole) = match ext(file).as_str() {
            "wv" => wavpack(file)?,
            "ape" => ape(file)?,
            "dsf" | "dff" => open_dsd(file)?,
            _ => engine(file)?,
        };
        let cut = crate::cue::split(path).map(|s| s.1);
        let frame = |t: u64| (t * u64::from(rate) / 75).min(whole);
        let from = cut.map_or(0, |c| frame(c.from));
        let to = cut.and_then(|c| c.to).map_or(whole, frame);
        if rate == 0 || to <= from {
            return Err("no sound".into());
        }
        Ok(Pcm {
            src,
            rate,
            bits,
            frames: to - from,
            from,
            at: 0,
            buf: Vec::new(),
        })
    }

    pub fn secs(&self) -> f64 {
        self.frames as f64 / f64::from(self.rate)
    }

    /// Następny kawałek do `buf`; fałsz na końcu pliku.
    fn more(&mut self) -> Res<bool> {
        self.at += self.buf.len() as u64 / 2;
        self.buf.clear();
        let max: f32 = if self.bits == 16 {
            32_768.0
        } else {
            8_388_608.0
        };
        let whole = |v: f32| (v * max).round().clamp(-max, max - 1.0) as i32;
        match &mut self.src {
            Src::Engine(d) => match d.next_at()? {
                Some((pts, v)) => {
                    if !v.is_empty() {
                        self.at = (pts * f64::from(self.rate)).round() as u64;
                    }
                    self.buf.extend(v.iter().map(|s| whole(*s)));
                }
                None => return Ok(false),
            },
            Src::WavPack(w) => {
                let Some((at, d)) = w.block()? else {
                    return Ok(false);
                };
                self.at = at;
                let one = |v: i32| match d.bits_per_sample {
                    _ if d.is_float => whole(f32::from_bits(v as u32)),
                    32 => v >> 8,
                    _ => v,
                };
                spread(
                    &mut self.buf,
                    d.samples.into_iter().map(one),
                    d.channels == 1,
                );
            }
            Src::Ape(d, next) => {
                if *next >= d.total_frames() {
                    return Ok(false);
                }
                let (per, bits) = (d.info().blocks_per_frame, d.info().bits_per_sample);
                let mono = d.info().channels == 1;
                self.at = u64::from(*next) * u64::from(per);
                let raw = d.decode_frame(*next).map_err(text)?;
                *next += 1;
                let bytes = usize::from(bits / 8);
                // liczba stoi w górnych bajtach, więc przesunięcie w dół samo odtwarza znak
                let one = |c: &[u8]| {
                    let mut w = [0u8; 4];
                    w[4 - bytes..].copy_from_slice(c);
                    i32::from_le_bytes(w) >> if bits == 16 { 16 } else { 8 }
                };
                spread(&mut self.buf, raw.chunks_exact(bytes).map(one), mono);
            }
            Src::Dsd(d) => {
                let mut raw = vec![Vec::new(); d.dec.len()];
                if d.r.read_bytes(1 << 16, &mut raw).map_err(text)? == 0 {
                    // filtr oddaje ostatnie próbki dopiero po ciszy za końcem
                    raw.iter_mut().for_each(|c| c.resize(1 << 12, IDLE));
                }
                let mut ch = Vec::new();
                for (dec, raw) in d.dec.iter_mut().zip(&raw) {
                    let (mut v, mut q) = (Vec::new(), Vec::new());
                    dec.push(raw, &mut v);
                    quantise(&v, 1.0, &mut q);
                    ch.push(q);
                }
                let (l, r) = (&ch[0], &ch[ch.len() - 1]);
                self.buf.extend(l.iter().zip(r).flat_map(|(l, r)| [*l, *r]));
            }
        }
        Ok(true)
    }

    fn seek(&mut self, to: u64) -> Res<()> {
        self.buf.clear();
        self.at = to;
        match &mut self.src {
            Src::Engine(d) => d.seek(to as f64 / f64::from(self.rate))?,
            Src::WavPack(w) => w.seek(to),
            Src::Ape(d, next) => *next = (to / u64::from(d.info().blocks_per_frame.max(1))) as u32,
            Src::Dsd(d) => self.at = d.seek(to)?,
        }
        Ok(())
    }

    /// Dokłada do `out` dokładnie `n` klatek od `from`; za końcem uszkodzonego pliku jest cisza.
    pub fn read(&mut self, from: u64, n: u64, out: &mut Vec<i32>) -> Res<()> {
        let want = out.len() + n as usize * 2;
        let (mut pos, end) = (from + self.from, from + self.from + n);
        let mut sought = false;
        while pos < end {
            let have = self.at + self.buf.len() as u64 / 2;
            if (self.at..have).contains(&pos) {
                let a = (pos - self.at) as usize * 2;
                let b = a + (end.min(have) - pos) as usize * 2;
                out.extend_from_slice(&self.buf[a..b]);
                pos = end.min(have);
            } else if pos >= have && (sought || pos - have < u64::from(self.rate)) {
                if !self.more()? {
                    break;
                }
            } else if sought {
                // dekoder stanął za szukanym miejscem
                let gap = self.at.min(end) - pos;
                out.resize(out.len() + gap as usize * 2, 0);
                pos += gap;
            } else {
                self.seek(pos)?;
                sought = true;
            }
        }
        out.resize(want, 0);
        Ok(())
    }

    fn frame_bytes(&self) -> u64 {
        u64::from(self.bits / 8) * 2
    }

    // rozmiar w nagłówku WAV ma 32 bity
    fn wav_len(&self) -> u64 {
        let most = (u64::from(u32::MAX) - HEAD) / self.frame_bytes();
        HEAD + self.frames.min(most) * self.frame_bytes()
    }

    fn head(&self) -> Vec<u8> {
        let data = (self.wav_len() - HEAD) as u32;
        let block = self.frame_bytes() as u16;
        let mut b = b"RIFF".to_vec();
        b.extend((data + 36).to_le_bytes());
        b.extend(b"WAVEfmt \x10\0\0\0\x01\0\x02\0");
        b.extend(self.rate.to_le_bytes());
        b.extend((self.rate * u32::from(block)).to_le_bytes());
        b.extend(block.to_le_bytes());
        b.extend(self.bits.to_le_bytes());
        b.extend(b"data");
        b.extend(data.to_le_bytes());
        b
    }

    /// Bajty `start..end` pliku WAV z tym utworem.
    fn wav(&mut self, start: u64, end: u64) -> Res<Vec<u8>> {
        let mut out = Vec::with_capacity((end - start) as usize + 16);
        if start < HEAD {
            out.extend(&self.head()[start as usize..end.min(HEAD) as usize]);
        }
        let (a, b) = (start.max(HEAD) - HEAD, end.max(HEAD) - HEAD);
        if a >= b {
            return Ok(out);
        }
        let size = self.frame_bytes();
        let (first, last) = (a / size, b.div_ceil(size));
        let mut v = Vec::with_capacity((last - first) as usize * 2);
        self.read(first, last - first, &mut v)?;
        let head = out.len();
        let bytes = usize::from(self.bits / 8);
        for s in v {
            out.extend_from_slice(&s.to_le_bytes()[..bytes]);
        }
        out.drain(head..head + (a - first * size) as usize);
        out.truncate(head + (b - a) as usize);
        Ok(out)
    }
}

fn spread(out: &mut Vec<i32>, v: impl Iterator<Item = i32>, mono: bool) {
    match mono {
        true => out.extend(v.flat_map(|s| [s, s])),
        false => out.extend(v),
    }
}

/// Długość utworu w sekundach; None, gdy pliku nie da się zagrać.
pub fn secs(path: &Path) -> Option<f64> {
    guard(|| Pcm::open(path)).map(|p| p.secs())
}

// biblioteka może spanikować na uszkodzonym pliku, a skan rusza sam przy każdym starcie
fn guard<T>(f: impl FnOnce() -> Res<T>) -> Option<T> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f))
        .unwrap_or_else(|_| Err("decoder panic".into()))
        .inspect_err(|e| crate::diag::warn(format!("[files] cannot decode: {e}")))
        .ok()
}

/// Blok ID3 z DSF z paroma pustymi ramkami MP3 za nim: tak podany czyta go zwykły czytnik tagów.
pub fn dsf_tags(path: &Path) -> Option<Vec<u8>> {
    if ext(path) != "dsf" {
        return None;
    }
    let mut b = guard(|| dsd(path))?.metadata()?.to_vec();
    for _ in 0..4 {
        b.extend(b"\xff\xfb\x90\0");
        b.resize(b.len() + 413, 0);
    }
    Some(b)
}

// silnik czyta utwór po kolei kawałkami; ponowne otwieranie i przewijanie przy każdym dekodowałoby to samo dwa razy
static OPEN: Mutex<Vec<(PathBuf, Pcm)>> = Mutex::new(Vec::new());

/// Kawałek utworu jako WAV, w tej samej postaci co `downloads::slice_of`.
pub fn slice(path: &Path, range: Option<&str>) -> Option<crate::downloads::Slice> {
    let kept = {
        let mut o = OPEN.lock().unwrap_or_else(|p| p.into_inner());
        let i = o.iter().position(|x| x.0 == path);
        i.map(|i| o.swap_remove(i).1)
    };
    guard(move || {
        let mut p = match kept {
            Some(p) => p,
            None => Pcm::open(path)?,
        };
        let len = p.wav_len();
        let (status, start, end) = crate::downloads::window(range, len);
        let body = p.wav(start, end + 1)?;
        if end + 1 < len {
            let mut o = OPEN.lock().unwrap_or_else(|p| p.into_inner());
            // grany i następny; reszta to porzucone utwory z otwartym plikiem
            o.insert(0, (path.to_path_buf(), p));
            o.truncate(2);
        }
        Ok((status, body, start, end, len, "audio/wav"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use dsd2pcm::io::DsdWrite;

    struct Dir(PathBuf);
    impl Dir {
        fn new(name: &str) -> Dir {
            let d = std::env::temp_dir().join(format!("zenith-{name}-{}", std::process::id()));
            std::fs::create_dir_all(&d).unwrap();
            Dir(d)
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    // szum ze stałym ziarnem: każda klatka jest inna, więc przesunięcie o jedną widać od razu
    fn noise(n: usize, bits: u32) -> Vec<i32> {
        let mut x = 0x1234_5678u32;
        let mut next = || {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (x as i32) >> (32 - bits)
        };
        (0..n * 2).map(|_| next()).collect()
    }

    fn slices(p: &Path, step: u64) -> Vec<u8> {
        let mut all = Vec::new();
        loop {
            let from = all.len() as u64;
            let range = format!("bytes={from}-{}", from + step - 1);
            let (_, b, start, end, len, mime) = slice(p, Some(&range)).unwrap();
            assert_eq!((start, mime), (from, "audio/wav"));
            assert_eq!(b.len() as u64, end + 1 - start);
            all.extend(b);
            if end + 1 == len {
                return all;
            }
        }
    }

    fn samples(wav: &[u8], bytes: usize) -> Vec<i32> {
        let up = |c: &[u8]| {
            let mut w = [0u8; 4];
            w[4 - bytes..].copy_from_slice(c);
            i32::from_le_bytes(w) >> (32 - bytes * 8)
        };
        wav[44..].chunks_exact(bytes).map(up).collect()
    }

    fn write_wv(dir: &Dir, name: &str, v: &[i32], bits: u32) -> PathBuf {
        let how = wavicle::EncodeParams {
            channels: 2,
            sample_rate: 44_100,
            bits_per_sample: bits,
        };
        let p = dir.0.join(name);
        std::fs::write(&p, wavicle::encode_int(how, v).unwrap()).unwrap();
        p
    }

    #[test]
    fn wavpack_comes_out_as_the_same_samples_in_any_slices() {
        let dir = Dir::new("wv");
        for bits in [16, 24] {
            let v = noise(120_000, bits);
            let p = write_wv(&dir, &format!("{bits}.wv"), &v, bits);
            let bytes = bits as usize / 8;
            for step in [100_003, 8 << 20] {
                assert!(
                    samples(&slices(&p, step), bytes) == v,
                    "{bits} bits by {step}"
                );
            }
            // skok w tył i w przód, jak przy przewijaniu przed końcem pobierania
            let mut pcm = Pcm::open(&p).unwrap();
            assert_eq!((pcm.rate, pcm.frames), (44_100, 120_000));
            for from in [110_000, 5, 70_001] {
                let mut out = Vec::new();
                pcm.read(from, 3000, &mut out).unwrap();
                assert!(out == v[from as usize * 2..][..6000], "from {from}");
            }
        }
    }

    #[test]
    fn songs_of_one_file_meet_without_a_gap_or_a_repeat() {
        let dir = Dir::new("cuts");
        let v = noise(44_100 * 3, 16);
        let wv = write_wv(&dir, "a.wv", &v, 16);
        // ten sam materiał przez dekodery silnika
        let wav = dir.0.join("a.wav");
        std::fs::write(&wav, slices(&wv, 8 << 20)).unwrap();
        for file in [&wv, &wav] {
            let mut all = Vec::new();
            for cut in ["cue=01.0-70", "cue=02.70-151", "cue=03.151-"] {
                let song = file.join(cut);
                let got = samples(&slices(&song, 50_000), 2);
                let secs = secs(&song).unwrap();
                assert!((secs - got.len() as f64 / 88_200.0).abs() < 1e-6);
                all.extend(got);
            }
            assert!(all == v, "{}", file.display());
        }
    }

    #[test]
    fn ape_comes_out_like_the_library_decodes_it() {
        let dir = Dir::new("ape");
        let p = dir.0.join("a.ape");
        let raw = match std::env::var("ZENITH_TEST_APE") {
            Ok(p) => std::fs::read(p).unwrap(),
            Err(_) => include_bytes!("../tests/fixtures/short.ape").to_vec(),
        };
        std::fs::write(&p, &raw).unwrap();
        let mut d = ApeDecoder::new(std::io::Cursor::new(raw)).unwrap();
        let want = d.decode_all().unwrap();
        assert!(slices(&p, 100_000)[44..] == want);
    }

    #[test]
    fn dsd_keeps_its_tone_length_and_tags() {
        let dir = Dir::new("dsd");
        let p = dir.0.join("a.dsf");
        // 1 kHz na −6 dB zapisany modulatorem pierwszego rzędu
        let n = DSD64_RATE as usize;
        let (mut sum, mut bits) = (0.0f64, vec![0u8; n / 8]);
        for i in 0..n {
            let want = 0.5 * (std::f64::consts::TAU * 1000.0 * i as f64 / n as f64).sin();
            let one = sum >= 0.0;
            sum += want - if one { 1.0 } else { -1.0 };
            bits[i / 8] |= u8::from(one) << (7 - i % 8);
        }
        let mut id3 = b"ID3\x03\0\0\0\0\0\x0fTIT2\0\0\0\x05\0\0\0Bach".to_vec();
        id3.resize(25, 0);
        let mut w =
            dsd2pcm::dsf::DsfWriter::new(File::create(&p).unwrap(), 2, DSD64_RATE, None).unwrap();
        w.set_metadata(Some(id3));
        w.write_bytes(&[bits.clone(), bits]).unwrap();
        w.finish(n as u64).unwrap();
        drop(w);
        let mut pcm = Pcm::open(&p).unwrap();
        assert_eq!((pcm.rate, pcm.bits, pcm.frames), (88_200, 24, 88_200));
        let whole = samples(&slices(&p, 8 << 20), 3);
        let level = |v: &[i32]| {
            let (mut re, mut im) = (0.0, 0.0);
            for (i, s) in v.iter().step_by(2).enumerate() {
                let a = std::f64::consts::TAU * 1000.0 * i as f64 / 88_200.0;
                re += f64::from(*s) * a.cos();
                im += f64::from(*s) * a.sin();
            }
            2.0 * (re * re + im * im).sqrt() / (v.len() as f64 / 2.0) / 8_388_608.0
        };
        let got = level(&whole[17_640..17_640 + 88_200]);
        assert!((got - 0.5).abs() < 0.01, "{got}");
        // po skoku w środek te same liczby co przy graniu od początku
        let mut out = Vec::new();
        pcm.read(50_000, 2000, &mut out).unwrap();
        assert!(out == whole[100_000..104_000]);
        let tags = crate::local_files::read_tags(&p, &dir.0);
        assert_eq!(tags.title.as_deref(), Some("Bach"));
        assert_eq!(tags.duration, Some(1.0));
    }
}
