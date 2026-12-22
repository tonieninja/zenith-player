// silnik gra na atrapie wyjścia, a testy mierzą zapisane próbki; silnik i korektor są jedne na proces,
// więc każdy scenariusz idzie w osobnym procesie, uruchomionym przez test na końcu pliku
use super::*;
use std::f64::consts::TAU;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;

const SR: u32 = 48_000;

fn sleep(ms: u64) -> tokio::time::Sleep {
    tokio::time::sleep(Duration::from_millis(ms))
}

fn exclusive_run() -> bool {
    std::env::var_os("ZENITH_TEST_EXCLUSIVE").is_some()
}

fn boot() {
    exclusive::set_on(exclusive_run());
    assert!(start(false).is_some());
    run_cmd(Cmd::Volume { v: 1.0 });
}

fn tap_path(n: u32) -> PathBuf {
    let base = std::env::var("ZENITH_AUDIO_TAP").unwrap();
    match n {
        0 => base.into(),
        n => format!("{base}.{n}").into(),
    }
}

fn wav(name: &str, sr: u32, secs: f64, f: impl Fn(f64) -> f64) -> PathBuf {
    let n = (secs * f64::from(sr)) as u32;
    let mut b = b"RIFF".to_vec();
    b.extend((36 + n * 4).to_le_bytes());
    b.extend(b"WAVEfmt \x10\0\0\0\x01\0\x02\0");
    b.extend(sr.to_le_bytes());
    b.extend((sr * 4).to_le_bytes());
    b.extend(b"\x04\0\x10\0data");
    b.extend((n * 4).to_le_bytes());
    for i in 0..n {
        let v = (f(f64::from(i) / f64::from(sr)) * 32767.0).round() as i16;
        b.extend(v.to_le_bytes());
        b.extend(v.to_le_bytes());
    }
    let p = tap_path(0).with_file_name(format!("{}-{name}", std::process::id()));
    std::fs::write(&p, b).unwrap();
    p
}

fn load(p: &std::path::Path) {
    let url = format!("file://{}", p.display());
    run_cmd(Cmd::SetSrc { url });
}

/// Lewy kanał; zapis dogania dźwięk po chwili, bo idzie przez bufor pliku.
fn tap(n: u32) -> Vec<f32> {
    std::thread::sleep(Duration::from_millis(300));
    let b = std::fs::read(tap_path(n)).unwrap();
    b.as_chunks::<8>()
        .0
        .iter()
        .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect()
}

fn level_db(v: &[f32], hz: f64, sr: u32) -> f64 {
    let (mut re, mut im) = (0.0, 0.0);
    for (i, s) in v.iter().enumerate() {
        let a = TAU * hz * i as f64 / f64::from(sr);
        re += f64::from(*s) * a.cos();
        im += f64::from(*s) * a.sin();
    }
    20.0 * (2.0 * (re * re + im * im).sqrt() / v.len() as f64)
        .max(1e-9)
        .log10()
}

/// Największe załamanie fali (druga różnica) i sekunda, w której wypadło; trzask to załamanie o swoją wysokość.
fn worst_kink(v: &[f32], sr: u32) -> (f32, f64) {
    v.windows(3)
        .enumerate()
        .map(|(i, w)| ((w[2] - 2.0 * w[1] + w[0]).abs(), i as f64 / f64::from(sr)))
        .fold((0.0, 0.0), |a, b| if b.0 > a.0 { b } else { a })
}

// ton, którego wysokość mówi, która to sekunda utworu: 300 Hz na początku i 40 Hz więcej co sekundę
fn sweep(t: f64) -> f64 {
    0.4 * (TAU * (300.0 * t + 20.0 * t * t)).sin()
}

/// Dla każdych 20 ms wyjścia sekunda utworu odczytana z wysokości tonu; None to cisza.
fn song_time(v: &[f32], sr: u32) -> Vec<Option<f64>> {
    let w = sr as usize / 25;
    (0..v.len().saturating_sub(w))
        .step_by(w / 2)
        .map(|at| {
            let s = &v[at..at + w];
            if s.iter().fold(0.0f32, |a, x| a.max(x.abs())) < 0.1 {
                return None;
            }
            let up: Vec<f64> = s
                .windows(2)
                .enumerate()
                .filter(|(_, p)| p[0] < 0.0 && p[1] >= 0.0)
                .map(|(i, p)| i as f64 + f64::from(-p[0] / (p[1] - p[0])))
                .collect();
            let (a, b) = (up.first()?, up.last()?);
            let hz = (up.len() - 1) as f64 * f64::from(sr) / (b - a);
            Some((hz - 300.0) / 40.0)
        })
        .collect()
}

fn median(t: &[f64]) -> f64 {
    let mut t = t.to_vec();
    t.sort_by(f64::total_cmp);
    t[t.len() / 2]
}

/// O ile najwięcej utwór się cofnął i przeskoczył; mediany, bo na sklejeniu fala zmienia fazę i ton mierzy się źle.
fn steps(t: &[Option<f64>]) -> (f64, f64) {
    const N: usize = 7;
    let heard: Vec<f64> = t.iter().flatten().copied().collect();
    heard
        .windows(2 * N)
        .map(|w| median(&w[N..]) - median(&w[..N]) - N as f64 * 0.02)
        .fold((0.0, 0.0), |(b, f), d| (f64::max(b, -d), f64::max(f, d)))
}

fn first_heard(t: &[Option<f64>]) -> f64 {
    median(&t.iter().flatten().copied().take(5).collect::<Vec<_>>())
}

fn last_heard(t: &[Option<f64>]) -> f64 {
    median(
        &t.iter()
            .rev()
            .flatten()
            .copied()
            .take(5)
            .collect::<Vec<_>>(),
    )
}

fn holes(t: &[Option<f64>]) -> usize {
    let from = t.iter().position(Option::is_some).unwrap_or(0);
    let to = t.iter().rposition(Option::is_some).unwrap_or(0);
    t[from..to]
        .windows(2)
        .filter(|w| w[0].is_some() && w[1].is_none())
        .count()
}

/// Najgorsze 50 ms: ile dB poniżej tonów jest wszystko inne (alias, powtórzony albo zgubiony kawałek)
/// i o ile radianów rozjechała się faza pierwszego tonu od początku do końca.
fn leftovers(v: &[f32], tones: &[f64], sr: u32) -> (f64, f64) {
    let n = sr as usize / 20;
    let k = tones.len() * 2;
    let (mut worst, mut phases) = (f64::MIN, Vec::new());
    for at in (0..=v.len() - n).step_by(n / 2) {
        let wave = |i: usize, j: usize| {
            let a = TAU * tones[j / 2] * (at + i) as f64 / f64::from(sr);
            [a.cos(), a.sin()][j % 2]
        };
        // najmniejsze kwadraty: układ równań na wysokość każdego sinusa i cosinusa
        let mut m = vec![vec![0.0; k + 1]; k];
        for i in 0..n {
            let row: Vec<f64> = (0..k).map(|j| wave(i, j)).collect();
            for (a, line) in m.iter_mut().enumerate() {
                for b in 0..k {
                    line[b] += row[a] * row[b];
                }
                line[k] += row[a] * f64::from(v[at + i]);
            }
        }
        for a in 0..k {
            let p = m[a].clone();
            for (_, line) in m.iter_mut().enumerate().filter(|(b, _)| *b != a) {
                let f = line[a] / p[a];
                line.iter_mut().zip(&p).for_each(|(x, y)| *x -= f * y);
            }
        }
        let c: Vec<f64> = (0..k).map(|a| m[a][k] / m[a][a]).collect();
        let (mut rest, mut all) = (0.0, 0.0);
        for i in 0..n {
            let x = f64::from(v[at + i]);
            rest += (x - (0..k).map(|j| c[j] * wave(i, j)).sum::<f64>()).powi(2);
            all += x * x;
        }
        worst = worst.max(10.0 * (rest / all.max(1e-12)).max(1e-15).log10());
        phases.push(c[1].atan2(c[0]));
    }
    let drift = |p: &f64| ((p - phases[0] + TAU / 2.0).rem_euclid(TAU) - TAU / 2.0).abs();
    (worst, phases.iter().map(drift).fold(0.0, f64::max))
}

fn newest() -> u32 {
    (0..).take_while(|n| tap_path(*n).exists()).last().unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "started by the_output_is_what_it_should_be"]
async fn child_every_rate_sounds_like_the_file() {
    boot();
    let low = [440.0, 3001.0, 12_007.0];
    // 30 kHz mieści się tylko w 96 kHz; przy niższym wyjściu ma zniknąć, a nie wrócić jako 14 albo 18 kHz
    let all = [440.0, 3001.0, 12_007.0, 30_000.0];
    let song = |sr: u32| {
        let tones = if sr == 96_000 { &all[..] } else { &low[..] };
        let name = format!("tones-{sr}.wav");
        wav(&name, sr, 20.0, move |t| {
            tones.iter().map(|f| 0.2 * (TAU * f * t).sin()).sum()
        })
    };
    let one: Option<u32> = std::env::var("ZENITH_TEST_RATE").map_or(None, |r| r.parse().ok());
    let rates = [44_100, 48_000, 96_000].into_iter();
    let songs: Vec<_> = rates
        .filter(|sr| one.is_none_or(|r| r == *sr))
        .map(|sr| (sr, song(sr)))
        .collect();
    let mut bad = Vec::new();
    for out in [48_000, 44_100, 96_000, 48_000] {
        output::FAKE_SR.store(out, Ordering::Relaxed);
        output::wake();
        for (sr, p) in &songs {
            load(p);
            play().await.unwrap();
            sleep(900).await;
            // zmiana częstotliwości wyjścia w połowie utworu, jak przy przełączeniu słuchawek
            let other = if out == 48_000 { 44_100 } else { 48_000 };
            for to in [other, out] {
                output::FAKE_SR.store(to, Ordering::Relaxed);
                output::wake();
                sleep(1200).await;
            }
            let v = tap(newest());
            let tones = match (*sr, out) {
                (96_000, 96_000) => &all[..],
                _ => &low[..],
            };
            let (rest, drift) = leftovers(&v[v.len() - out as usize / 2..], tones, out);
            println!("{sr} -> {out} Hz: the rest at {rest:.0} dB, phase moved by {drift:.4} rad");
            if rest > -70.0 || drift > 0.01 {
                bad.push((sr, out, rest, drift));
            }
        }
    }
    run_cmd(Cmd::Pause);
    assert!(bad.is_empty(), "{bad:?}");
}

/// Profil słuchawek w kształcie, jaki daje AutoEq: przedwzmocnienie, dwie półki i osiem filtrów.
fn headphones(preamp: f64, k: f64) -> (Vec<PeqBand>, f64) {
    let mut raw = format!("Preamp: {preamp} dB\n");
    let rows = [
        ("LSC", 105.0, 6.5, 0.7),
        ("PK", 178.0, -4.1, 0.58),
        ("PK", 42.0, 3.2, 1.9),
        ("PK", 819.0, 1.6, 1.4),
        ("PK", 1912.0, -2.8, 1.8),
        ("PK", 3420.0, 5.3, 2.2),
        ("PK", 5250.0, -6.0, 3.9),
        ("PK", 7010.0, 4.4, 2.6),
        ("PK", 9120.0, -3.5, 5.2),
        ("HSC", 10_000.0, -5.7, 0.7),
    ];
    for (i, (kind, hz, db, q)) in rows.iter().enumerate() {
        let db = db * k;
        raw += &format!("Filter {i}: ON {kind} Fc {hz} Hz Gain {db:.1} dB Q {q}\n");
    }
    let (preamp, bands) = parse_equalizer_apo(&raw).unwrap();
    assert_eq!(bands.len(), rows.len());
    (bands, preamp)
}

fn profile(db: f64) -> Vec<PeqBand> {
    let raw = format!("Preamp: 0 dB\nFilter 1: ON PK Fc 1000 Hz Gain {db} dB Q 1.00");
    parse_equalizer_apo(&raw).unwrap().1
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "started by the_output_is_what_it_should_be"]
async fn child_equalizer_changes_the_spectrum() {
    boot();
    let tones = [60.0, 1000.0, 6300.0];
    let song = wav("tones.wav", 44_100, 30.0, |t| {
        tones.iter().map(|f| 0.05 * (TAU * f * t).sin()).sum()
    });
    load(&song);
    play().await.unwrap();
    sleep(1500).await;
    let sr = output::sample_rate();
    assert_eq!(sr, if exclusive::on() { 44_100 } else { SR });
    let len = || std::fs::metadata(tap_path(0)).unwrap().len() as usize / 8;
    let mut seen = Vec::new();
    let mut step = async |name: &str| {
        sleep(500).await;
        let from = len();
        sleep(1300).await;
        let v = tap(0);
        let part = &v[from..from + sr as usize];
        let db = tones.map(|f| level_db(part, f, sr));
        println!(
            "{name}: 60 Hz {:.1}, 1 kHz {:.1}, 6.3 kHz {:.1} dB",
            db[0], db[1], db[2]
        );
        seen.push(db);
        part.to_vec()
    };
    let flat = step("flat").await;
    let mut bands = vec![0.0; 15];
    bands[12] = 9.0;
    run_cmd(Cmd::Eq { bands, bass: 0.0 });
    step("6.3 kHz +9 dB").await;
    run_cmd(Cmd::Eq {
        bands: vec![0.0; 15],
        bass: 9.0,
    });
    step("bass +9 dB").await;
    run_cmd(Cmd::Eq {
        bands: vec![0.0; 15],
        bass: 0.0,
    });
    zaudio_set_peq(profile(-10.0), 0.0);
    step("headphone profile 1 kHz -10 dB").await;
    zaudio_set_peq(Vec::new(), 0.0);
    let back = step("flat again").await;
    let d = |i: usize, f: usize| seen[i][f] - seen[0][f];
    assert!(d(1, 2) > 4.0 && d(1, 2) - d(1, 1) > 6.0, "{seen:?}");
    assert!(d(2, 0) > 4.0 && d(2, 0) - d(2, 1) > 6.0, "{seen:?}");
    assert!(
        (d(3, 1) + 10.0).abs() < 0.3 && d(3, 0).abs() < 0.5,
        "{seen:?}"
    );
    assert!((0..3).all(|f| d(4, f).abs() < 0.05), "{seen:?}");
    if exclusive::on() {
        // bez korektora próbki są tymi samymi liczbami, które leżą w pliku
        let whole = |v: &[f32]| v.iter().all(|s| (s * 32768.0).fract() == 0.0);
        assert!(whole(&flat) && whole(&back));
    }
    run_cmd(Cmd::Pause);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "started by the_output_is_what_it_should_be"]
async fn child_no_switch_clicks() {
    boot();
    let song = wav("low.wav", SR, 60.0, |t| 0.4 * (TAU * 220.0 * t).sin());
    load(&song);
    play().await.unwrap();
    sleep(1000).await;
    let mut boost = vec![0.0; 15];
    (boost[0], boost[4], boost[5]) = (6.0, 9.0, 9.0);
    let flat = vec![0.0; 15];
    let eq = |b: &Vec<f64>, bass| {
        run_cmd(Cmd::Eq {
            bands: b.clone(),
            bass,
        })
    };
    let hear = |night, mono, balance| {
        run_cmd(Cmd::Listening {
            night,
            mono,
            balance,
        })
    };
    for _ in 0..3 {
        eq(&boost, 9.0);
        sleep(333).await;
        eq(&flat, 0.0);
        sleep(217).await;
        zaudio_set_peq(profile(9.0), -3.0);
        // druga zmiana w trakcie przejścia, jak przy szybkim klikaniu profili
        sleep(8).await;
        zaudio_set_peq(profile(-12.0), 0.0);
        sleep(243).await;
        zaudio_set_peq(Vec::new(), 0.0);
        sleep(206).await;
        // prawdziwe profile słuchawek jeden po drugim, przy grającym korektorze
        eq(&boost, 6.0);
        for (preamp, k) in [(-6.8, 1.0), (-2.0, -0.6), (-9.5, 1.5)] {
            let (bands, preamp) = headphones(preamp, k);
            zaudio_set_peq(bands, preamp);
            sleep(181).await;
        }
        eq(&flat, 0.0);
        zaudio_set_peq(Vec::new(), 0.0);
        sleep(203).await;
        run_cmd(Cmd::Crossfeed { on: true });
        sleep(251).await;
        run_cmd(Cmd::Crossfeed { on: false });
        sleep(209).await;
        hear(true, false, 0.0);
        sleep(231).await;
        hear(false, true, 0.5);
        sleep(247).await;
        hear(false, false, 0.0);
        sleep(253).await;
        run_cmd(Cmd::Reverb { wet: 0.3 });
        sleep(207).await;
        run_cmd(Cmd::Reverb { wet: 0.0 });
        sleep(211).await;
    }
    run_cmd(Cmd::Pause);
    sleep(400).await;
    play().await.unwrap();
    sleep(500).await;
    run_cmd(Cmd::Pause);
    let (kink, at) = worst_kink(&tap(0), SR);
    println!("switching effects: worst kink {kink:.4} at {at:.2} s");
    assert!(kink < 0.01, "a click of {kink} at {at:.2} s");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "started by the_output_is_what_it_should_be"]
async fn child_moves_keep_the_song_in_one_piece() {
    boot();
    let song = wav("sweep.wav", SR, 40.0, sweep);
    load(&song);
    play().await.unwrap();
    sleep(1500).await;
    let check = |what: &str, v: &[f32], sr: u32| {
        let (kink, at) = worst_kink(v, sr);
        println!("{what}: worst kink {kink:.4} at {at:.2} s");
        // sam ton rośnie z czasem i przy 20 s ma już 0,010; przy zajętym procesorze test dogrywa dalej
        assert!(kink < 0.012, "{what}: a click of {kink} at {at:.2} s");
    };
    // tempo: utwór biegnie dalej z tego samego miejsca, bez powtórzeń i dziur
    for r in [1.25, 0.8, 1.0] {
        run_cmd(Cmd::Rate { r });
        sleep(900).await;
    }
    let v = tap(0);
    let t = song_time(&v, SR);
    let (back, ahead) = steps(&t);
    println!(
        "speed: {} holes, back {back:.3} s, ahead {ahead:.3} s",
        holes(&t)
    );
    // samo inne tempo przesuwa mediany o 0,04 s
    assert!(back < 0.09 && ahead < 0.1, "back {back}, ahead {ahead}");
    check("speed", &v, SR);

    for to in [18.0, 5.0, 12.0] {
        run_cmd(Cmd::Seek { t: to });
        sleep(700).await;
    }
    let all = tap(0);
    check("seeking", &all[v.len()..], SR);
    let last = last_heard(&song_time(&all, SR));
    assert!(
        (last - 12.7).abs() < 0.6,
        "after the seek the song is at {last}"
    );

    // częstotliwość wyjścia zmieniona w systemie: dźwięk wraca tam, gdzie był
    output::FAKE_SR.store(44_100, Ordering::Relaxed);
    output::wake();
    sleep(1500).await;
    let before = tap(0);
    let after = tap(1);
    let was = last_heard(&song_time(&before, SR));
    let t = song_time(&after, 44_100);
    let now = first_heard(&t);
    let silent = t.iter().take_while(|x| x.is_none()).count() as f64 * 0.02;
    println!("new output rate: {was:.2} s -> {now:.2} s after {silent:.2} s of silence");
    // same mediany końca i początku dzieli do 0,1 s, a okno pomiaru to 0,02 s
    assert!((now - was).abs() < 0.14, "{was} -> {now}");
    assert!(silent < 0.7 && steps(&t).0 < 0.06);
    check("new output rate", &after[4410..], 44_100);

    // inny utwór w połowie grania
    let other = wav("other.wav", SR, 20.0, |t| 0.4 * (TAU * 330.0 * t).sin());
    load(&other);
    play().await.unwrap();
    sleep(1200).await;
    run_cmd(Cmd::Pause);
    let v = tap(1);
    check("next song", &v[after.len()..], 44_100);
}

// serwer daje początek pliku, milknie na `stall` i dopiero oddaje resztę
fn stalling(body: Vec<u8>, burst: usize, stall: Duration) -> String {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let body = Arc::new(body);
    std::thread::spawn(move || {
        for mut c in l.incoming().flatten() {
            let body = body.clone();
            std::thread::spawn(move || {
                let mut from = 0;
                let mut r = BufReader::new(c.try_clone().unwrap());
                let mut line = String::new();
                while r.read_line(&mut line).unwrap_or(0) > 2 {
                    let low = line.to_ascii_lowercase();
                    if let Some(v) = low.strip_prefix("range: bytes=") {
                        from = v.trim().trim_end_matches('-').parse().unwrap_or(0);
                    }
                    line.clear();
                }
                let n = body.len();
                let head = format!(
                    "HTTP/1.1 206 Partial Content\r\nContent-Type: audio/wav\r\nContent-Length: {}\r\nContent-Range: bytes {from}-{}/{n}\r\n\r\n",
                    n - from,
                    n - 1
                );
                let _ = c.write_all(head.as_bytes());
                let cut = burst.clamp(from, n);
                let _ = c.write_all(&body[from..cut]);
                std::thread::sleep(stall);
                let _ = c.write_all(&body[cut..]);
            });
        }
    });
    format!("http://127.0.0.1:{port}/song.wav")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "started by the_output_is_what_it_should_be"]
async fn child_a_starved_song_goes_on_where_it_stopped() {
    boot();
    let body = std::fs::read(wav("stall.wav", SR, 20.0, sweep)).unwrap();
    // 3 s dźwięku od razu, reszta po 5 s
    let url = stalling(body, SR as usize * 4 * 3, Duration::from_secs(5));
    run_cmd(Cmd::SetSrc { url });
    play().await.unwrap();
    sleep(8000).await;
    run_cmd(Cmd::Pause);
    let v = tap(0);
    let t = song_time(&v, SR);
    let (back, ahead) = steps(&t);
    let (kink, at) = worst_kink(&v, SR);
    println!(
        "starved: {} holes, back {back:.3} s, ahead {ahead:.3} s, worst kink {kink:.4} at {at:.2} s",
        holes(&t)
    );
    assert_eq!(holes(&t), 1);
    assert!(back < 0.06 && ahead < 0.1 && kink < 0.02);
}

/// Każdy scenariusz w swoim procesie, bo silnik i ustawienia dźwięku są wspólne dla całego.
#[test]
fn the_output_is_what_it_should_be() {
    let dir = std::env::temp_dir().join(format!("zenith-tap-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let cases = [
        ("child_equalizer_changes_the_spectrum", false, ""),
        ("child_equalizer_changes_the_spectrum", true, ""),
        ("child_no_switch_clicks", false, ""),
        ("child_no_switch_clicks", true, ""),
        ("child_moves_keep_the_song_in_one_piece", false, ""),
        ("child_a_starved_song_goes_on_where_it_stopped", false, ""),
        ("child_a_starved_song_goes_on_where_it_stopped", true, ""),
        ("child_every_rate_sounds_like_the_file", false, "44100"),
        ("child_every_rate_sounds_like_the_file", false, "48000"),
        ("child_every_rate_sounds_like_the_file", false, "96000"),
    ];
    let start = |i: usize, (name, excl, rate): (&str, bool, &str)| {
        let mut c = std::process::Command::new(std::env::current_exe().unwrap());
        c.args(["--ignored", "--nocapture", name])
            .env("ZENITH_AUDIO_SINK", "fake")
            .env("ZENITH_AUDIO_TAP", dir.join(format!("{i}.f32")))
            .env("ZENITH_TEST_RATE", rate)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        if excl {
            c.env("ZENITH_TEST_EXCLUSIVE", "1");
        }
        c.spawn().unwrap()
    };
    let finish = |run: std::process::Child, (name, excl, rate): (&str, bool, &str)| {
        let out = run.wait_with_output().unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        println!("--- {name} {rate} exclusive={excl}\n{text}");
        let err = String::from_utf8_lossy(&out.stderr);
        (!text.contains("1 passed"))
            .then(|| format!("{name} {rate} exclusive={excl}\n{text}{err}\n"))
    };
    let runs = cases
        .into_iter()
        .enumerate()
        .map(|(i, case)| (i, case, start(i, case)))
        .collect::<Vec<_>>();
    let failed = runs
        .into_iter()
        .filter_map(|(i, case, run)| finish(run, case).map(|_| (i, case)))
        .collect::<Vec<_>>();
    // w tłoku z resztą testów silnik wstaje z opóźnieniem, więc o błędzie decyduje powtórka bez tłoku
    let bad = failed
        .into_iter()
        .filter_map(|(i, case)| finish(start(100 + i, case), case))
        .collect::<String>();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(bad.is_empty(), "{bad}");
}
