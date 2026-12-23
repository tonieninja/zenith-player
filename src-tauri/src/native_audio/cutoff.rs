//! Udawany lossless: kodek stratny wycina górę pasma pionową ścianą i widać ją także w pliku FLAC zrobionym z MP3.
use crate::pcm_file::Pcm;
use realfft::RealFftPlanner;
use std::path::Path;

const N: usize = 4096;
const SPOTS: u64 = 8;
const WINDOWS: usize = 16;
// ciche fragmenty nie mają góry także w prawdziwym nagraniu
const LOUD: f32 = 0.01;
// średnia z tylu kawałków wygładza szum widma do ułamka decybela
const ENOUGH: usize = 24;
/// O tyle dB musi spaść średni poziom na 400 Hz; naturalna góra nagrania opada łagodnie.
const WALL: f64 = 20.0;

/// Pasmo w Hz, na którym widmo pliku się urywa; None, gdy sięga tak wysoko, jak pozwala jego częstotliwość.
pub fn find(path: &Path) -> Option<u32> {
    let mut p = Pcm::open(path).ok()?;
    let fft = RealFftPlanner::<f32>::new().plan_fft_forward(N);
    let shape = |i: usize| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / N as f32).cos();
    let hann: Vec<f32> = (0..N).map(shape).collect();
    let (mut sum, mut used) = (vec![0.0f64; N / 2 + 1], 0);
    let (mut buf, mut bins) = (fft.make_input_vec(), fft.make_output_vec());
    let full = if p.bits == 16 { 32_768.0 } else { 8_388_608.0 };
    for i in 1..=SPOTS {
        let mut v = Vec::new();
        let from = p.frames * i / (SPOTS + 1);
        p.read(from, (N * WINDOWS) as u64, &mut v).ok()?;
        for w in v.as_chunks::<2>().0.as_chunks::<N>().0 {
            let mut power = 0.0;
            for ((b, f), h) in buf.iter_mut().zip(w).zip(&hann) {
                let s = (f[0] as f32 + f[1] as f32) / (2.0 * full);
                power += s * s;
                *b = s * h;
            }
            if (power / N as f32).sqrt() < LOUD {
                continue;
            }
            fft.process(&mut buf, &mut bins).ok()?;
            used += 1;
            sum.iter_mut()
                .zip(&bins)
                .for_each(|(a, c)| *a += f64::from(c.norm_sqr()));
        }
    }
    if used < ENOUGH {
        return None;
    }
    let db: Vec<f64> = sum
        .iter()
        .map(|p| 10.0 * (p / used as f64).max(1e-12).log10())
        .collect();
    wall(&db, p.rate)
}

fn wall(db: &[f64], rate: u32) -> Option<u32> {
    let bin = f64::from(rate) / N as f64;
    let top = f64::from(rate) / 2.0;
    let mean = |a: f64, b: f64| {
        let v = &db[(a / bin) as usize..((b / bin) as usize).min(db.len())];
        v.iter().sum::<f64>() / v.len().max(1) as f64
    };
    // LAME 320 kb/s kończy na 20,1 kHz, a płyta CD dopiero przy 21; hi-res ma sięgać ponad to, co mieści 48 kHz
    let last = if rate > 50_000 { 24_300.0 } else { 20_400.0 };
    let drop = |f: f64| mean(f - 900.0, f - 200.0) - mean(f + 200.0, f + 900.0);
    let steps = (0..).map(|i| 11_000.0 + 50.0 * f64::from(i));
    let at = steps
        .take_while(|f| f + 900.0 <= top)
        .max_by(|a, b| drop(*a).total_cmp(&drop(*b)))
        .filter(|f| *f <= last)?;
    let low = mean(at - 900.0, at - 200.0);
    // za ścianą nie ma już nic aż do końca pasma; samo wycięcie w środku to filtr, a nie kodek
    let mut above = (0..)
        .map(|i| at + 200.0 + 300.0 * f64::from(i))
        .take_while(|f| f + 300.0 <= top);
    let empty = above.all(|f| mean(f, f + 300.0) < low - WALL * 0.75);
    (drop(at) >= WALL && empty).then_some(at as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    // średnie widmo: muzyka opada z częstotliwością, a pod nią leży szum 16 bitów
    fn music(rate: u32, wall: f64, slope: f64) -> Vec<f64> {
        let hz = |i: usize| i as f64 * f64::from(rate) / N as f64;
        let floor = |i: usize| -100.0 + (i % 7) as f64 * 0.3;
        (0..=N / 2)
            .map(|i| {
                let level =
                    -20.0 - slope * hz(i) / 1000.0 - ((hz(i) - wall).max(0.0) / 100.0) * 20.0;
                level.max(floor(i))
            })
            .collect()
    }

    #[test]
    fn only_a_sharp_edge_below_the_top_counts() {
        let near = |got: Option<u32>, want: u32| got.is_some_and(|g| g.abs_diff(want) < 300);
        assert!(near(wall(&music(44_100, 16_000.0, 2.0), 44_100), 16_000));
        assert!(near(wall(&music(44_100, 19_000.0, 2.0), 44_100), 19_000));
        assert!(near(wall(&music(96_000, 22_000.0, 2.0), 96_000), 22_000));
        assert_eq!(
            wall(&music(44_100, 20_800.0, 2.0), 44_100),
            None,
            "koniec płyty CD"
        );
        assert_eq!(
            wall(&music(44_100, 90_000.0, 5.0), 44_100),
            None,
            "góra opada łagodnie"
        );
        assert_eq!(
            wall(&music(96_000, 90_000.0, 1.5), 96_000),
            None,
            "prawdziwe hi-res"
        );
        let mut notch = music(44_100, 90_000.0, 1.0);
        notch[1450..1600].fill(-100.0);
        assert_eq!(wall(&notch, 44_100), None, "wycięcie w środku pasma");
    }

    #[test]
    fn a_wav_made_from_an_mp3_gives_itself_away() {
        let dir = std::env::temp_dir().join(format!("zenith-cutoff-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut x = 7u32;
        let noise: Vec<f32> = (0..44_100 * 2 * 12)
            .map(|_| {
                x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                x as i32 as f32 / i32::MAX as f32 * 0.25
            })
            .collect();
        let wav = |name: &str, v: &[f32]| {
            let mut b = b"RIFF".to_vec();
            b.extend((v.len() as u32 * 2 + 36).to_le_bytes());
            b.extend(b"WAVEfmt \x10\0\0\0\x01\0\x02\0");
            b.extend(44_100u32.to_le_bytes());
            b.extend(176_400u32.to_le_bytes());
            b.extend(b"\x04\0\x10\0data");
            b.extend((v.len() as u32 * 2).to_le_bytes());
            b.extend(v.iter().flat_map(|s| ((s * 32_767.0) as i16).to_le_bytes()));
            let p = dir.join(name);
            std::fs::write(&p, b).unwrap();
            p
        };
        assert_eq!(find(&wav("real.wav", &noise)), None);
        let mp3 = dir.join("a.mp3");
        crate::audio_export::mp3_from_pcm(&noise, 44_100, &mp3).unwrap();
        let mut d = crate::native_audio::FileDecoder::open(&mp3).unwrap();
        let mut back = Vec::new();
        while let Some(v) = d.next_packet().unwrap() {
            back.extend_from_slice(v);
        }
        let got = find(&wav("fake.wav", &back));
        println!("a WAV made from an MP3 ends at {got:?} Hz");
        assert!(got.is_some());
        let _ = std::fs::remove_dir_all(dir);
    }
}
