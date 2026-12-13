//! Odcisk dźwięku w formacie Shazama: najgłośniejsze punkty widma w czasie, bez samego nagrania.
use base64::Engine;
use realfft::RealFftPlanner;

pub const RATE: u32 = 16_000;

const SIZE: usize = 2048;
const HOP: usize = 128;
const BINS: usize = SIZE / 2 + 1;
/// Szczyt ocenia się dopiero, gdy znane są ramki po obu jego stronach.
const LATE: usize = 46;
/// Najdalsza ramka, do której sięga porównanie szczytu, to 91 kroków wstecz.
const RING: usize = 96;
const QUIET: f32 = 1.0 / 64.0;
/// Dolne granice pasm w Hz i koniec ostatniego.
const BANDS: [u32; 5] = [250, 520, 1450, 3500, 5501];

struct Peak {
    frame: u32,
    level: u16,
    bin: u16,
}

/// Bufor kołowy ramek: `back(1)` to ostatnia zapisana.
struct Ring {
    rows: Vec<[f32; BINS]>,
    next: usize,
}

impl Ring {
    fn new() -> Self {
        Self {
            rows: vec![[0.0; BINS]; RING],
            next: 0,
        }
    }
    fn at(&self, back: usize) -> usize {
        (self.next + RING - back) % RING
    }
    fn back(&self, back: usize) -> &[f32; BINS] {
        &self.rows[self.at(back)]
    }
    fn push(&mut self, row: [f32; BINS]) {
        self.rows[self.next] = row;
        self.next = (self.next + 1) % RING;
    }
}

/// Rozlewa ramkę na trzy sąsiednie prążki, a potem na ramki sprzed 1, 3 i 6 kroków.
fn spread(ring: &mut Ring, row: &[f32; BINS]) {
    let mut wide = *row;
    for i in 0..BINS - 2 {
        wide[i] = row[i].max(row[i + 1]).max(row[i + 2]);
    }
    for back in [1, 3, 6] {
        let at = ring.at(back);
        for (old, w) in ring.rows[at].iter_mut().zip(&wide) {
            *old = old.max(*w);
        }
    }
    ring.push(wide);
}

fn log_level(x: f32) -> f32 {
    x.ln().max(1.0 / 64.0) * 1477.3 + 6144.0
}

fn peaks(samples: &[i16]) -> [Vec<Peak>; 4] {
    let fft = RealFftPlanner::<f32>::new().plan_fft_forward(SIZE);
    let window: Vec<f32> = (1..=SIZE)
        .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / (SIZE + 1) as f32).cos())
        .collect();
    let (mut plain, mut wide) = (Ring::new(), Ring::new());
    let mut time = vec![0.0f32; SIZE];
    let mut out = fft.make_output_vec();
    let mut found: [Vec<Peak>; 4] = Default::default();
    for (n, end) in (HOP..=samples.len()).step_by(HOP).enumerate() {
        // przed początkiem nagrania jest cisza, więc pierwsze okna są dopełnione zerami z lewej
        let from = end.saturating_sub(SIZE);
        let pad = SIZE - (end - from);
        time[..pad].fill(0.0);
        for (t, s) in time[pad..].iter_mut().zip(&samples[from..end]) {
            *t = *s as f32;
        }
        for (t, w) in time.iter_mut().zip(&window) {
            *t *= w;
        }
        if fft.process(&mut time, &mut out).is_err() {
            break;
        }
        let mut row = [0.0f32; BINS];
        for (r, c) in row.iter_mut().zip(&out) {
            *r = (c.norm_sqr() / (1u32 << 17) as f32).max(1e-10);
        }
        plain.push(row);
        spread(&mut wide, &row);
        let done = n + 1;
        if done >= LATE {
            pick(&plain, &wide, (done - LATE) as u32, &mut found);
        }
    }
    found
}

fn pick(plain: &Ring, wide: &Ring, frame: u32, found: &mut [Vec<Peak>; 4]) {
    let (now, before) = (plain.back(LATE), wide.back(LATE + 3));
    // ramki wcześniejsze i późniejsze, w których ten sam ton nie może być głośniejszy
    const AROUND: [usize; 14] = [53, 45, 91, 84, 77, 70, 63, 56, 42, 35, 28, 21, 14, 7];
    for bin in 10..1015 {
        let x = now[bin];
        if x < QUIET || x < before[bin - 1] {
            continue;
        }
        let near = [-10, -7, -4, -3, 1, 2, 5, 8]
            .iter()
            .map(|o| before[(bin as i32 + o) as usize])
            .fold(0.0, f32::max);
        if x <= near || AROUND.iter().any(|b| x <= wide.back(*b)[bin - 1]) {
            continue;
        }
        let (level, left, right) = (
            log_level(x),
            log_level(now[bin - 1]),
            log_level(now[bin + 1]),
        );
        // wierzchołek paraboli przez trzy prążki, w 1/64 prążka
        let bend = level * 2.0 - left - right;
        let exact = (bin * 64) as i32 + ((right - left) * 32.0 / bend) as i32;
        let hz = (exact as f32 * (RATE as f32 / 2.0 / 1024.0 / 64.0)) as u32;
        if let Some(band) = BANDS.windows(2).position(|b| (b[0]..b[1]).contains(&hz)) {
            found[band].push(Peak {
                frame,
                level: level as u16,
                bin: exact as u16,
            });
        }
    }
}

/// Zapis binarny w `data:` URI, tak jak go wysyła aplikacja Shazama.
pub fn uri(samples: &[i16]) -> String {
    let mut body = Vec::new();
    for (band, list) in peaks(samples)
        .iter()
        .enumerate()
        .filter(|(_, l)| !l.is_empty())
    {
        let mut data = Vec::new();
        let mut last = 0;
        for p in list {
            if p.frame - last >= 255 {
                data.push(255);
                data.extend(p.frame.to_le_bytes());
                last = p.frame;
            }
            data.push((p.frame - last) as u8);
            data.extend(p.level.to_le_bytes());
            data.extend(p.bin.to_le_bytes());
            last = p.frame;
        }
        body.extend((0x6003_0040 + band as u32).to_le_bytes());
        body.extend((data.len() as u32).to_le_bytes());
        data.resize(data.len().next_multiple_of(4), 0);
        body.extend(data);
    }
    let size = body.len() as u32 + 8;
    let mut out: Vec<u8> = Vec::with_capacity(body.len() + 56);
    let length = samples.len() as u32 + (RATE as f32 * 0.24) as u32;
    let head = [
        0xcafe_2580,
        0,
        size,
        0x9411_9c00,
        0,
        0,
        0,
        3 << 27,
        0,
        0,
        length,
        0x007c_0000,
        0x4000_0000,
        size,
    ];
    for word in head {
        out.extend(u32::to_le_bytes(word));
    }
    out.extend(body);
    let mut crc = flate2::Crc::new();
    crc.update(&out[8..]);
    out[4..8].copy_from_slice(&crc.sum().to_le_bytes());
    let text = base64::engine::general_purpose::STANDARD.encode(out);
    format!("data:audio/vnd.shazam.sig;base64,{text}")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Krótkie dźwięki 1000 i 3000 Hz w podanych sekundach, reszta to cisza.
    fn beeps(at: &[f32], secs: f32) -> Vec<i16> {
        let mut pcm = vec![0i16; (secs * RATE as f32) as usize];
        for start in at {
            let from = (start * RATE as f32) as usize;
            for (i, s) in pcm[from..from + 3200].iter_mut().enumerate() {
                let t = std::f32::consts::TAU * i as f32 / RATE as f32;
                let fade = (std::f32::consts::PI * i as f32 / 3200.0).sin();
                *s = (((t * 1000.0).sin() + (t * 3000.0).sin()) * fade * 8000.0) as i16;
            }
        }
        pcm
    }

    #[test]
    fn a_beep_is_a_peak_at_its_pitch_and_time() {
        let found = peaks(&beeps(&[1.0, 4.0], 6.0));
        // 1/64 prążka to 125/1024 Hz
        for (band, bin) in [(1, 8192), (2, 24576)] {
            let hit = |p: &&Peak| p.bin.abs_diff(bin) <= 2;
            let frames: Vec<u32> = found[band].iter().filter(hit).map(|p| p.frame).collect();
            let gap = frames.last().unwrap() - frames[0];
            assert!(gap.abs_diff(3 * RATE / HOP as u32) <= 1, "{frames:?}");
        }
    }

    #[test]
    fn the_message_has_its_size_checksum_and_a_mark_after_a_long_gap() {
        let text = uri(&beeps(&[1.0, 4.0], 6.0));
        let data = text
            .strip_prefix("data:audio/vnd.shazam.sig;base64,")
            .unwrap();
        let raw = base64::engine::general_purpose::STANDARD
            .decode(data)
            .unwrap();
        let word = |at: usize| u32::from_le_bytes(raw[at..at + 4].try_into().unwrap());
        assert_eq!(
            (word(0), word(12), word(28)),
            (0xcafe_2580, 0x9411_9c00, 3 << 27)
        );
        assert_eq!((word(8) as usize, word(52)), (raw.len() - 48, word(8)));
        assert_eq!(word(40), 6 * RATE + 3840);
        let mut crc = flate2::Crc::new();
        crc.update(&raw[8..]);
        assert_eq!(word(4), crc.sum());
        // trzy sekundy to 375 ramek, a krok zapisany w jednym bajcie kończy się na 254
        let first = &raw[64..64 + word(60) as usize];
        assert!(first.chunks(5).any(|p| p[0] == 255));
    }
}
