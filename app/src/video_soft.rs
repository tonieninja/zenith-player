// Teledysk poza Windows: OpenH264 dekoduje H.264 z pliku MP4, a klatka trafia do okładki jako zwykły obraz okna.
use crate::ui::Playing;
use crate::video::{bgra, frame_size, matrix, on_event, pack, play, window, Ev, Film, Next, Part, CONTAIN, LOOPS, ST};
use openh264::decoder::{DecodedYUV, Decoder, DecoderConfig, Flush};
use openh264::formats::YUVSource;
use openh264::OpenH264API;
use slint::{ComponentHandle, Rgba8Pixel, SharedPixelBuffer};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use symphonia_core::codecs::CODEC_TYPE_NULL;
use symphonia_core::formats::{FormatReader, Packet, SeekMode, SeekTo};
use symphonia_core::io::{MediaSourceStream, ReadBytes};
use symphonia_core::units::{Time, TimeBase};
use symphonia_format_isomp4::IsoMp4Reader;

struct Live {
    gen: u64,
    stop: Arc<AtomicBool>,
    // proporcje celu dla wątku dekodera, jak na Windows
    size: Arc<AtomicU64>,
}

impl Drop for Live {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

thread_local! {
    static V: RefCell<Option<Live>> = const { RefCell::new(None) };
}

/// `heat` to pętla animowanej okładki, None teledysk w rytmie dźwięku.
pub(crate) fn start(gen: u64, path: &str, heat: Option<Vec<(f64, f64)>>) {
    stop();
    LOOPS.set(heat.is_some());
    let packed = frame_size().map_or(0, |(w, h, _)| pack(w, h));
    let (stop, size) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicU64::new(packed)));
    let (s, z, path) = (stop.clone(), size.clone(), path.to_string());
    let spawned = std::thread::Builder::new().name("zenith-video".into()).spawn(move || {
        let queued = Arc::new(AtomicBool::new(false));
        // jeden bufor na wszystkie klatki: nowy za każdym razem system musiałby najpierw wyzerować
        let spare = Arc::new(Mutex::new(Vec::new()));
        let draw = |film: &H264, pic: &Yuv, part: Part| -> Result<(), String> {
            let mut px = std::mem::take(&mut *spare.lock().unwrap_or_else(|p| p.into_inner()));
            px.resize(part.2 * part.3, 0);
            if film.pixels(pic, part, &mut px)? {
                queued.store(true, Ordering::Release);
                let (done, back) = (queued.clone(), spare.clone());
                let _ = slint::invoke_from_event_loop(move || {
                    show(gen, &mut px, part.2 as i32, part.3 as i32);
                    *back.lock().unwrap_or_else(|p| p.into_inner()) = px;
                    done.store(false, Ordering::Release);
                });
            }
            Ok(())
        };
        let done = H264::open(&path).and_then(|mut film| play(&mut film, heat, &s, &z, &queued, draw));
        if let Err(e) = done {
            zenith_player_lib::diag::warn(format!("[app] video: {e}"));
            let _ = slint::invoke_from_event_loop(move || on_event(gen, Ev::Failed));
        }
    });
    if spawned.is_err() {
        return on_event(gen, Ev::Failed);
    }
    V.with(|v| *v.borrow_mut() = Some(Live { gen, stop, size }));
}

pub(crate) fn stop() {
    if V.with(|v| v.borrow_mut().take()).is_none() {
        return;
    }
    if let Some(w) = window() {
        let p = w.global::<Playing>();
        p.set_has_frame(false);
        p.set_frame(slint::Image::default());
    }
}

/// Okładka zmieniła rozmiar albo kino się włączyło: następna klatka dostaje nowe proporcje.
pub(crate) fn place() {
    let Some((w, h, _)) = frame_size() else { return };
    V.with(|v| {
        if let Some(l) = v.borrow().as_ref() {
            l.size.store(pack(w, h), Ordering::Relaxed);
        }
    });
}

fn show(gen: u64, px: &mut [u32], w: i32, h: i32) {
    let packed = V.with(|v| v.borrow().as_ref().filter(|l| l.gen == gen).map(|l| l.size.load(Ordering::Relaxed)));
    let (Some(packed), Some(win)) = (packed, window()) else { return };
    let (w, h) = (w as usize, h as usize);
    if packed & CONTAIN == 0 {
        // renderer programowy nie przycina obrazu do zaokrąglenia, więc rogi gasną w samej klatce
        let [_, _, tile, _, r] = ST.with(|s| s.borrow().area);
        crate::menu::round_corners(px, w, h, r * w as f32 / tile.max(1.0));
    }
    let mut buf = SharedPixelBuffer::<Rgba8Pixel>::new(w as u32, h as u32);
    for (to, p) in buf.make_mut_slice().iter_mut().zip(px) {
        let [b, g, r, a] = p.to_le_bytes();
        *to = Rgba8Pixel::new(r, g, b, a);
    }
    let p = win.global::<Playing>();
    p.set_frame(slint::Image::from_rgba8_premultiplied(buf));
    if !p.get_has_frame() {
        p.set_has_frame(true);
        on_event(gen, Ev::Playing);
    }
}

fn say(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// Płaszczyzny Y, U i V jedna za drugą, bez dopełnienia wierszy.
struct Yuv {
    w: usize,
    h: usize,
    data: Vec<u8>,
}

impl Yuv {
    fn of(f: &DecodedYUV) -> Yuv {
        let ((w, h), (ys, us, vs)) = (f.dimensions(), f.strides());
        let mut data = Vec::with_capacity(w * h * 3 / 2);
        let mut plane = |p: &[u8], stride: usize, w: usize, h: usize| {
            p.chunks(stride.max(1)).take(h).for_each(|row| data.extend_from_slice(&row[..w.min(row.len())]));
        };
        plane(f.y(), ys, w, h);
        plane(f.u(), us, w / 2, h / 2);
        plane(f.v(), vs, w / 2, h / 2);
        Yuv { w, h, data }
    }
}

struct H264 {
    file: IsoMp4Reader,
    track: u32,
    base: TimeBase,
    secs: f64,
    // bajty długości przed każdym NAL i nagłówki SPS i PPS, które dekoder dostaje przed klatką kluczową
    len: usize,
    head: Vec<u8>,
    dec: Decoder,
    // czasy klatek oddanych dekoderowi; wychodzą z niego w kolejności pokazywania, więc biorą najstarszy
    times: VecDeque<u64>,
    keyed: bool,
    rest: VecDeque<(f64, Yuv)>,
    size: (usize, usize),
}

fn decoder() -> Result<Decoder, String> {
    let config = DecoderConfig::new().flush_after_decode(Flush::NoFlush);
    Decoder::with_api_config(OpenH264API::from_source(), config).map_err(say)
}

impl H264 {
    fn open(path: &str) -> Result<H264, String> {
        let (len, head) = setup(path)?;
        let mut src = MediaSourceStream::new(Box::new(File::open(path).map_err(say)?), Default::default());
        // czytnik zakłada, że znacznik formatu ktoś już przeczytał
        src.read_quad_bytes().map_err(say)?;
        let file = IsoMp4Reader::try_new(src, &Default::default()).map_err(say)?;
        // symphonia nie zna kodeków obrazu, więc ścieżka bez kodeka to właśnie obraz
        let t = file.tracks().iter().find(|t| t.codec_params.codec == CODEC_TYPE_NULL).ok_or("no video track")?;
        let base = t.codec_params.time_base.ok_or("no time base")?;
        let secs = t.codec_params.n_frames.map_or(0.0, |n| at(base, n));
        let (track, times, rest) = (t.id, VecDeque::new(), VecDeque::new());
        Ok(H264 { file, track, base, secs, len, head, dec: decoder()?, times, keyed: false, rest, size: (0, 0) })
    }

    fn packet(&mut self) -> Option<Packet> {
        loop {
            // urwany plik kończy się tam, gdzie się urwał
            let p = self.file.next_packet().ok()?;
            if p.track_id() == self.track {
                return Some(p);
            }
        }
    }

    fn jump(&mut self, t: f64) -> Result<(), String> {
        let to = SeekTo::Time { time: Time::from(t.max(0.0)), track_id: Some(self.track) };
        self.file.seek(SeekMode::Accurate, to).map(drop).map_err(say)
    }

    fn done(&mut self) -> f64 {
        self.times.pop_front().map_or(0.0, |t| at(self.base, t))
    }
}

fn at(base: TimeBase, ts: u64) -> f64 {
    let t = base.calc_time(ts);
    t.seconds as f64 + t.frac
}

impl Film for H264 {
    type Pic = Yuv;

    fn next(&mut self) -> Result<Next<Yuv>, String> {
        if let Some((t, y)) = self.rest.pop_front() {
            return Ok(Next::Pic(t, y));
        }
        let Some(p) = self.packet() else {
            // kilka klatek czeka w dekoderze na następne, których już nie będzie
            let left: Vec<Yuv> = self.dec.flush_remaining().map_err(say)?.iter().map(Yuv::of).collect();
            for y in left {
                let t = self.done();
                self.rest.push_back((t, y));
            }
            return Ok(self.rest.pop_front().map_or(Next::End, |(t, y)| Next::Pic(t, y)));
        };
        let (mut nals, key) = annex_b(&p.data, self.len);
        if key && !self.keyed {
            self.keyed = true;
            nals.splice(0..0, self.head.iter().copied());
        }
        if !self.keyed {
            return self.next();
        }
        self.times.push_back(p.ts);
        // uszkodzona klatka przepada, a następna kluczowa naprawia obraz
        let pic = self.dec.decode(&nals).ok().flatten().map(|f| Yuv::of(&f));
        let Some(y) = pic else { return Ok(Next::Nothing) };
        self.size = (y.w, y.h);
        Ok(Next::Pic(self.done(), y))
    }

    /// Staje na ostatniej klatce kluczowej przed `t`; plik nie mówi, gdzie ona jest, więc szuka coraz wcześniej.
    fn seek(&mut self, t: f64) -> Result<(), String> {
        for back in [6.0, 20.0, 60.0, f64::MAX] {
            let from = t - back;
            // za końcem pliku nie ma czego szukać, ale wcześniejsze miejsce jeszcze jest
            if self.jump(from).is_err() && from > 0.0 {
                continue;
            }
            let mut key = None;
            while let Some(p) = self.packet().filter(|p| at(self.base, p.ts) <= t) {
                if annex_b(&p.data, self.len).1 {
                    key = Some(p.ts);
                }
            }
            if key.is_some() || from <= 0.0 {
                self.jump(key.map_or(0.0, |k| at(self.base, k)))?;
                break;
            }
        }
        self.dec = decoder()?;
        self.times.clear();
        self.rest.clear();
        self.keyed = false;
        Ok(())
    }

    fn secs(&mut self) -> Result<f64, String> {
        // plik z fragmentów nie podaje długości ścieżki, a wtedy pętla zaczyna się od napisów
        if self.secs <= 0.0 {
            while let Some(p) = self.packet() {
                self.secs = at(self.base, p.ts);
            }
            self.jump(0.0)?;
        }
        Ok(self.secs)
    }

    fn shown(&self) -> Part {
        (0, 0, self.size.0, self.size.1)
    }

    fn pixels(&self, pic: &Yuv, (x, y, w, h): Part, out: &mut [u32]) -> Result<bool, String> {
        if x + w > pic.w || y + h > pic.h {
            return Ok(false);
        }
        // YouTube koduje wszystkie rozmiary w BT.709 z zakresem 16–235
        let m = matrix(true, false);
        let (cw, area) = (pic.w / 2, pic.w * pic.h);
        let v = area + cw * (pic.h / 2);
        for (r, row) in (y..).zip(out.chunks_exact_mut(w.max(1))) {
            for (c, to) in (x..).zip(row) {
                // nieparzysty rozmiar nie ma własnej próbki koloru w ostatniej kolumnie i wierszu
                let k = (r / 2).min((pic.h / 2).max(1) - 1) * cw + (c / 2).min(cw.max(1) - 1);
                let px = |i: usize| pic.data.get(i).copied().unwrap_or(128);
                *to = bgra(px(r * pic.w + c), px(area + k), px(v + k), &m);
            }
        }
        Ok(true)
    }
}

/// NAL-e z długością na początku jako strumień ze znacznikami; true, gdy jest wśród nich klatka kluczowa.
fn annex_b(data: &[u8], len: usize) -> (Vec<u8>, bool) {
    let (mut out, mut key, mut rest) = (Vec::with_capacity(data.len() + 16), false, data);
    while let Some((n, more)) = rest.split_at_checked(len) {
        let n = n.iter().fold(0usize, |a, b| a << 8 | *b as usize);
        let Some((nal, more)) = more.split_at_checked(n).filter(|_| n > 0) else { break };
        key |= nal[0] & 0x1f == 5;
        out.extend_from_slice(&[0, 0, 0, 1]);
        out.extend_from_slice(nal);
        rest = more;
    }
    (out, key)
}

/// `avcC` z nagłówka filmu; symphonia pomija go razem z całą ścieżką obrazu.
fn setup(path: &str) -> Result<(usize, Vec<u8>), String> {
    let mut f = File::open(path).map_err(say)?;
    loop {
        let mut head = [0u8; 8];
        f.read_exact(&mut head).map_err(|_| "no moov")?;
        let n = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as i64 - 8;
        if &head[4..] == b"moov" && (0..8 << 20).contains(&n) {
            let mut b = vec![0; n as usize];
            f.read_exact(&mut b).map_err(say)?;
            let i = b.windows(4).position(|w| w == b"avcC").ok_or("not H.264")?;
            return params(&b[i + 4..]).ok_or_else(|| "bad avcC".into());
        }
        // większy niż 4 GB albo „do końca pliku”: za takim blokiem nagłówka już nie będzie
        if n < 0 {
            return Err("no moov".into());
        }
        f.seek(SeekFrom::Current(n)).map_err(say)?;
    }
}

fn params(b: &[u8]) -> Option<(usize, Vec<u8>)> {
    let len = (*b.get(4)? & 3) as usize + 1;
    let (mut out, mut at) = (Vec::new(), 5);
    // najpierw liczba SPS w pięciu bitach, potem PPS w całym bajcie
    for mask in [0x1f, 0xff] {
        let n = *b.get(at)? & mask;
        at += 1;
        for _ in 0..n {
            let l = u16::from_be_bytes([*b.get(at)?, *b.get(at + 1)?]) as usize;
            out.extend_from_slice(&[0, 0, 0, 1]);
            out.extend_from_slice(b.get(at + 2..at + 2 + l)?);
            at += 2 + l;
        }
    }
    Some((len, out))
}

#[cfg(test)]
mod tests {
    use super::*;

    // 160×90, 25 kl./s, 3 s, klatka kluczowa co sekundę, klatki B; plansza próbna z fragmentami jak w YouTube
    const FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/bars.mp4");

    fn frame(f: &mut H264) -> Option<(f64, Yuv)> {
        loop {
            match f.next().unwrap() {
                Next::Pic(t, y) => return Some((t, y)),
                Next::Nothing => {}
                Next::End => return None,
            }
        }
    }

    #[test]
    fn every_frame_comes_out_once_and_in_the_order_it_is_shown() {
        let mut f = H264::open(FILE).unwrap();
        let mut n = 0;
        while let Some((t, y)) = frame(&mut f) {
            assert!((t - n as f64 / 25.0).abs() < 0.001, "{n}: {t}");
            assert_eq!((y.w, y.h), (160, 90));
            n += 1;
        }
        assert_eq!(n, 75);
    }

    #[test]
    fn a_fragmented_file_knows_its_length_and_still_starts_from_the_beginning() {
        let mut f = H264::open(FILE).unwrap();
        assert!((f.secs().unwrap() - 3.0).abs() < 0.1);
        assert!(frame(&mut f).unwrap().0 < 0.001);
    }

    #[test]
    fn a_seek_starts_from_the_key_frame_before_it() {
        let mut f = H264::open(FILE).unwrap();
        for (to, first) in [(2.5, 2.0), (0.4, 0.0), (1.0, 1.0), (99.0, 2.0)] {
            f.seek(to).unwrap();
            let t = frame(&mut f).unwrap().0;
            assert!((t - first).abs() < 0.001, "{to}: {t}");
        }
    }

    #[test]
    fn the_first_bar_is_white_and_the_last_blue() {
        let mut f = H264::open(FILE).unwrap();
        let (_, y) = frame(&mut f).unwrap();
        let mut px = vec![0; 160 * 90];
        assert!(f.pixels(&y, (0, 0, 160, 90), &mut px).unwrap());
        let near = |p: u32, rgb: [u32; 3]| {
            let got = [p >> 16 & 0xff, p >> 8 & 0xff, p & 0xff];
            assert!(got.iter().zip(rgb).all(|(a, b)| a.abs_diff(b) <= 12), "{got:?} {rgb:?}");
        };
        near(px[20 * 160 + 8], [191, 191, 191]);
        near(px[20 * 160 + 150], [0, 0, 191]);
        assert!(!f.pixels(&y, (100, 0, 100, 90), &mut px).unwrap());
    }

    #[test]
    fn a_broken_file_is_an_error_not_a_panic() {
        let whole = std::fs::read(FILE).unwrap();
        let path = std::env::temp_dir().join(format!("zenith-h264-{}.mp4", std::process::id()));
        for cut in [0, 7, 40, 400, 900, whole.len() / 2] {
            std::fs::write(&path, &whole[..cut]).unwrap();
            if let Ok(mut f) = H264::open(path.to_str().unwrap()) {
                while frame(&mut f).is_some() {}
            }
        }
        let _ = std::fs::remove_file(path);
    }
}
