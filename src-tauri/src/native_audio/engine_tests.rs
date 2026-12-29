use super::*;

#[test]
fn a_seek_counts_only_what_could_have_played_since_the_last_tick() {
    assert_eq!(headless::heard_step(10.0, 10.5, 0.5), 0.5);
    assert_eq!(headless::heard_step(10.0, 230.0, 0.5), 2.0);
    assert_eq!(headless::heard_step(230.0, 5.0, 0.5), 0.0);
    assert_eq!(headless::heard_step(5.0, 65.0, 60.0), 60.0);
}

#[test]
fn browsing_a_list_with_the_mouse_asks_only_a_few_times_a_minute() {
    let (mut asked, now) = (Default::default(), Instant::now());
    let mut at = |id: usize, secs| {
        headless::may_ask(&mut asked, &id.to_string(), now + Duration::from_secs(secs))
    };
    assert!(at(0, 0));
    assert!(!at(0, 1));
    assert_eq!((1..50).filter(|i| at(*i, 2)).count(), 9);
    assert!(!at(50, 59));
    assert!(at(50, 61));
}

#[test]
fn the_next_songs_wait_only_until_this_one_is_downloaded() {
    let free = headless::link_free;
    assert!(!free(0.5, (90_000, Some(3_000_000))) && !free(3.0, (0, None)));
    assert!(free(0.5, (3_000_000, Some(3_000_000))));
    // stacja nie ma końca, a na wolnym łączu utwór pobiera się dłużej
    assert!(free(3.1, (90_000, None)) && free(3.1, (90_000, Some(3_000_000))));
}

#[test]
fn a_missing_sound_device_is_reported_once_per_absence() {
    let (mut since, t) = (None, Instant::now());
    let mut at = |secs, alone| alone_too_long(&mut since, alone, t + Duration::from_secs(secs));
    assert!(!at(0, true) && !at(1, true));
    assert!(at(2, true) && !at(60, true));
    assert!(!at(61, false) && !at(62, true));
    assert!(at(64, true));
}

#[test]
fn half_of_the_volume_slider_sounds_half_as_loud() {
    let db = |v: f64| 20.0 * volume_gain(v).log10();
    assert!((db(0.5) + 10.0).abs() < 0.1 && (db(0.2) + 23.3).abs() < 0.1);
    assert_eq!((volume_gain(1.5), volume_gain(-0.2)), (1.0, 0.0));
    // po zmianie krzywej ta sama piosenka gra tak samo głośno
    assert!((volume_gain(volume_from(0.4, 3.0)) - 0.4f64.powi(3)).abs() < 1e-9);
    assert!((volume_gain(volume_from(0.4, 1.0)) - 0.4).abs() < 1e-9);
}

fn url(name: &str) -> String {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name);
    format!("file://{}", p.display())
}

async fn until(secs: f64, f: impl Fn(&Snapshot) -> bool) -> Snapshot {
    let start = Instant::now();
    loop {
        let s = snapshot();
        if f(&s) || start.elapsed().as_secs_f64() > secs {
            return s;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

fn gains() -> (f64, f64) {
    with(|st| (st.decks[0].gain, st.decks[1].gain)).unwrap()
}

#[test]
fn a_song_keeps_its_own_start_end_and_volume() {
    let tweak = |from, to, db| SongTweak { from, to, db }.checked();
    assert_eq!(tweak(-3.0, Some(0.5), 40.0), tweak(0.0, None, 12.0));
    assert_eq!(
        tweak(f64::NAN, Some(f64::INFINITY), f64::NAN),
        SongTweak::default()
    );
    let (tx, rx) = std::sync::mpsc::channel();
    let mut d = Deck::new(tx, Arc::new(DeckOut::default()));
    d.tweak = tweak(12.0, Some(90.0), -6.0);
    d.out.set_stop(d.tweak.to);
    (d.src, d.dur, d.ready) = ("https://x/a".into(), Some(200.0), 4);
    assert_eq!(dur_of(&d), Some(90.0));
    assert!((d.tweak.gain() - 0.501).abs() < 1e-3);
    let mut sent = |t: f64| {
        do_seek(&mut d, t, 1.0);
        match rx.try_recv().unwrap() {
            DecCmd::Seek { t, .. } => t,
            _ => unreachable!(),
        }
    };
    // powrót na początek zaczyna od wybranego miejsca, a każde inne miejsce zostaje dostępne
    assert_eq!([sent(0.0), sent(5.0), sent(40.0)], [12.0, 5.0, 40.0]);
}

#[test]
fn only_the_untouched_original_is_shared_with_the_waveform_and_replays() {
    let (tx, _rx) = std::sync::mpsc::channel();
    let mut d = Deck::new(tx, Arc::new(DeckOut::default()));
    d.src = "https://x/a".into();
    assert!(d.holds("https://x/a") && !d.holds("https://x/b"));
    d.alt = true;
    assert!(
        !d.holds("https://x/a"),
        "the karaoke version is not the original"
    );
    d.alt = false;
    d.errored = true;
    assert!(!d.holds("https://x/a"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn plays_seeks_loops_and_crossfades_end_to_end() {
    std::env::set_var("ZENITH_AUDIO_SINK", "fake");
    assert!(start(false).is_some());

    run_cmd(Cmd::SetSrc {
        url: url("tone.webm"),
    });
    until(5.0, |s| s.d.is_some()).await;
    let s = play().await.unwrap();
    assert!(!s.paused);
    assert!((s.d.unwrap() - 3.0).abs() < 0.1, "{:?}", s.d);
    tokio::time::sleep(Duration::from_millis(600)).await;
    let t = snapshot().t;
    assert!(t > 0.35 && t < 0.9, "position moves in real time: {t}");
    let n = nerd(&s.src).expect("stats for the playing deck");
    assert_eq!((n.codec, n.sample_rate), (Some("opus"), Some(48000)));
    assert!(n.channels.is_some() && n.bitrate_kbps.is_some_and(|k| k > 0));
    assert_eq!(n.downloaded_pct, Some(100.0));
    assert!(nerd("").is_none());

    output::NO_DEVICE.store(true, Ordering::SeqCst);
    let s = until(1.0, |s| s.buffering).await;
    assert!(s.buffering, "no output device shows waiting");
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert!(snapshot().buffering, "waiting holds instead of flapping");
    output::NO_DEVICE.store(false, Ordering::SeqCst);
    let s = until(1.0, |s| !s.buffering).await;
    assert!(!s.buffering && !s.paused, "device back resumes");
    assert_eq!(
        nerd(&s.src).map(|n| n.underruns),
        Some(0),
        "no device is not an underrun"
    );
    run_cmd(Cmd::Seek { t: 0.4 });

    // tak pauzuje uśpienie systemu i zniknięte wyjście
    headless::pause_local();
    assert!(snapshot().paused, "sleep pauses the engine");
    let a = snapshot().t;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!((snapshot().t - a).abs() < 0.02, "paused position holds");
    play().await.unwrap();

    run_cmd(Cmd::Loop {
        a: Some(1.0),
        b: Some(1.6),
    });
    let mut wraps = 0;
    let mut last = snapshot().t;
    let start_t = Instant::now();
    while wraps < 2 && start_t.elapsed() < Duration::from_secs(5) {
        tokio::time::sleep(Duration::from_millis(30)).await;
        let t = snapshot().t;
        if t + 0.3 < last {
            wraps += 1;
            assert!((0.95..1.3).contains(&t), "wrapped to {t}");
        }
        last = t;
    }
    assert_eq!(wraps, 2, "A-B loop wraps twice");
    // karaoke i zerwana sieć otwierają ten sam utwór ponownie
    run_cmd(Cmd::SetSrc {
        url: url("tone.webm"),
    });
    assert!(with(|st| st.ab.is_some()).unwrap(), "reopening keeps A-B");
    play().await.unwrap();
    run_cmd(Cmd::Loop { a: None, b: None });

    run_cmd(Cmd::Rate { r: 2.0 });
    // przy zajętym procesorze nowe tempo rusza później, a liczy się tylko szybkość
    let (a, asked) = (snapshot().t, Instant::now());
    while snapshot().t < a + 0.05 && asked.elapsed() < Duration::from_secs(3) {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let (a, began) = (snapshot().t, Instant::now());
    tokio::time::sleep(Duration::from_millis(400)).await;
    let speed = (snapshot().t - a) / began.elapsed().as_secs_f64();
    assert!(speed > 1.4 && speed < 2.5, "double speed was {speed}");
    run_cmd(Cmd::Rate { r: 1.0 });

    run_cmd(Cmd::Eq {
        bands: vec![6.0; 15],
        bass: 6.0,
    });
    run_cmd(Cmd::Eq {
        bands: vec![0.0; 15],
        bass: 0.0,
    });

    run_cmd(Cmd::Seek { t: 2.7 });
    let s = until(3.0, |s| s.ended).await;
    assert!(s.ended && s.paused, "track ends after seek near the end");
    assert!(s.t > 2.8, "{}", s.t);
    // nowe tempo albo tonacja po końcu nie może skasować końca, bo play zacząłby od ostatniej sekundy
    run_cmd(Cmd::Rate { r: 1.25 });
    run_cmd(Cmd::Pitch { semitones: 2.0 });
    assert!(snapshot().ended, "a finished track stays finished");
    run_cmd(Cmd::Rate { r: 1.0 });
    run_cmd(Cmd::Pitch { semitones: 0.0 });

    play().await.unwrap();
    let t = until(1.0, |s| s.t > 0.2).await.t;
    assert!(t < 1.0, "play after end restarts: {t}");

    assert!(preroll(&url("tone.m4a"), true));
    // pauza przed końcem utworu nie może zgubić wczytanego następnego
    run_cmd(Cmd::Pause);
    assert!(with(|st| st.decks[1 - st.active].src.ends_with("tone.m4a")).unwrap());
    play().await.unwrap();
    crossfade(url("tone.m4a"), 0.6, Default::default())
        .await
        .unwrap();
    let s = snapshot();
    assert!(s.crossfading && s.src.ends_with("tone.m4a"));
    // na wolnym komputerze drugi utwór rusza później niż zegar testu
    let mid = |(a, b): (f64, f64)| a > 0.05 && a < 0.99 && b > 0.05 && b < 0.99;
    let s = until(2.0, |s| mid(gains()) || !s.crossfading).await;
    assert!(s.crossfading, "no middle of the fade: {:?}", gains());
    let s = until(2.0, |s| !s.crossfading).await;
    assert!(!s.crossfading && !s.paused);
    let (g0, g1) = gains();
    assert!((g0 - 1.0).abs() < 1e-9 || (g1 - 1.0).abs() < 1e-9);
    assert!(with(|st| st.decks[1 - st.active].src.is_empty()).unwrap());

    crossfade(url("tone.webm"), 0.3, Default::default())
        .await
        .unwrap();
    let s = until(2.0, |s| !s.crossfading).await;
    assert!(s.src.ends_with("tone.webm") && !s.paused);

    // powtórka w siebie: drugi deck czyta ten sam plik, a przenikanie mieści się w 0,4 s, które zostały
    let me = url("tone.webm");
    run_cmd(Cmd::Seek { t: 2.6 });
    assert!(preroll(&me, true));
    let t0 = Instant::now();
    crossfade(me.clone(), 4.0, Default::default())
        .await
        .unwrap();
    let s = until(3.0, |s| !s.crossfading).await;
    let took = t0.elapsed();
    assert!(took < Duration::from_millis(1500), "fade took {took:?}");
    assert!(s.src == me && !s.paused && s.t < 1.5, "repeat at {}", s.t);
    assert!(with(|st| st.decks[1 - st.active].src.is_empty()).unwrap());

    // album bez przerw: głośność zmieniona po uzbrojeniu następnego decku gra już w nim
    run_cmd(Cmd::Seek { t: 2.2 });
    let next = tokio::spawn(crossfade(url("tone.m4a"), 0.0, Default::default()));
    tokio::time::sleep(Duration::from_millis(300)).await;
    run_cmd(Cmd::Volume { v: 0.5 });
    next.await.unwrap().unwrap();
    let g = with(|st| st.decks[st.active].out.gain()).unwrap();
    assert!(snapshot().src.ends_with("tone.m4a"));
    assert!(
        (g - volume_gain(0.5) as f32).abs() < 1e-6,
        "gapless deck gain {g}"
    );

    headless::action("mute");
    assert_eq!(headless::remote_state()["muted"], true);
    headless::action("volume:NaN");
    headless::action("volume:0.8");
    let s = headless::remote_state();
    assert!(
        s["muted"] == false && s["volume"] == 0.8,
        "slider unmutes: {s}"
    );
    headless::action("volume:0");
    headless::action("mute");
    assert!(
        headless::remote_state()["volume"].as_f64() > Some(0.0),
        "the speaker button gives the sound back"
    );
    headless::action("volume:0.8");

    // tempo ustawione, zanim plik się wczytał, obowiązuje od pierwszej próbki
    run_cmd(Cmd::SetSrc {
        url: url("tone.webm"),
    });
    run_cmd(Cmd::Rate { r: 2.0 });
    until(5.0, |s| s.d.is_some()).await;
    play().await.unwrap();
    // na zajętej maszynie pierwsza próbka gra z opóźnieniem, więc czas liczy się od niej
    let a = until(2.0, |s| s.t > 0.05).await.t;
    let from = Instant::now();
    tokio::time::sleep(Duration::from_millis(400)).await;
    let speed = (snapshot().t - a) / from.elapsed().as_secs_f64();
    assert!(
        speed > 1.4 && speed < 2.5,
        "speed set while loading: {speed}"
    );
    run_cmd(Cmd::Rate { r: 1.0 });

    run_cmd(Cmd::SetSrc {
        url: "file:///nope/missing.webm".into(),
    });
    let r = play().await;
    assert!(r.is_err(), "missing file reports an error");

    run_cmd(Cmd::AbortAll);
    let s = snapshot();
    assert!(!s.has_source && s.paused);

    // tryb w tle: kolejka idzie sama, a następny, poprzedni i koniec kolejki działają jak w oknie
    let track = |n: &str| serde_json::json!({ "id": url(n) });
    headless::set_plan(serde_json::json!({
        "queue": [track("tone.webm"), track("tone.m4a"), track("tone.opus")],
        "index": 0,
    }));
    set_headless(true);
    let on = |name: &'static str| move |s: &Snapshot| s.src.ends_with(name) && !s.paused;
    headless::action("toggle-play");
    let s = until(5.0, on("tone.webm")).await;
    assert!(on("tone.webm")(&s), "play from the tray: {}", s.src);
    headless::action("next");
    let s = until(5.0, on("tone.m4a")).await;
    assert!(on("tone.m4a")(&s), "next: {}", s.src);
    run_cmd(Cmd::Seek { t: 2.6 });
    let s = until(5.0, on("tone.opus")).await;
    assert!(
        on("tone.opus")(&s),
        "the end of a song starts the next: {}",
        s.src
    );
    // indeks zapisuje się zaraz po starcie dźwięku
    until(1.0, |_| headless::plan_value("index") == 2).await;
    assert_eq!(headless::plan_value("index"), 2);
    headless::action("prev");
    // kolejka wskazuje wybrany utwór od razu, zanim silnik dostanie jego strumień
    assert_eq!(headless::plan_value("index"), 1);
    assert!(headless::shown_snapshot().buffering);
    let s = until(5.0, on("tone.m4a")).await;
    assert!(on("tone.m4a")(&s), "prev: {}", s.src);
    // szybkie kliknięcia: liczy się ostatnie, a nie pierwsze
    headless::action("prev");
    headless::action("next");
    headless::action("next");
    assert_eq!(headless::plan_value("index"), 2);
    let s = until(5.0, on("tone.opus")).await;
    assert!(on("tone.opus")(&s), "the last click wins: {}", s.src);
    // pauza przed pierwszym dźwiękiem zostawia wybrany utwór w ciszy, a play go zaczyna
    headless::action("prev");
    headless::action("toggle-play");
    assert!(headless::shown_snapshot().paused);
    until(0.6, |_| false).await;
    assert!(snapshot().paused && headless::plan_value("index") == 1);
    headless::action("toggle-play");
    let s = until(5.0, on("tone.m4a")).await;
    assert!(
        on("tone.m4a")(&s),
        "play after a cancelled start: {}",
        s.src
    );
    headless::action("next");
    until(5.0, on("tone.opus")).await;
    run_cmd(Cmd::Seek { t: 2.6 });
    let s = until(5.0, |s| s.ended).await;
    assert!(
        s.ended && s.paused && s.src.ends_with("tone.opus"),
        "queue end stops"
    );
    assert_eq!(headless::plan_value("index"), 2);

    // źródło Spotify gra i przewija tym samym silnikiem, a zepsuty plik oddaje start zwykłemu strumieniowi
    use crate::spotify_source as spotify;
    let one = spotify::tests::ONE.lock().await;
    let ogg = include_bytes!("../../tests/fixtures/tone.ogg");
    let served = source::tests::slow_server(spotify::tests::sealed(ogg));
    spotify::tests::signed_in(move |id| match id {
        "good" => Ok(spotify::tests::file_of(&served)),
        _ => Ok(spotify::tests::file_of("nope://a")),
    })
    .await;
    let track = |n: &str, id: &str| serde_json::json!({ "id": url(n), "spotify": format!("spotify:track:{id}") });
    run_cmd(Cmd::AbortAll);
    headless::set_plan(serde_json::json!({
        "queue": [track("tone.webm", "good"), track("tone.m4a", "bad")],
        "index": 0,
    }));
    headless::action("toggle-play");
    let good = |s: &Snapshot| s.src.starts_with("spotify://good/") && !s.paused;
    let s = until(5.0, |s| good(s) && s.t > 0.1).await;
    assert!(good(&s), "plays from Spotify: {}", s.src);
    assert_eq!(nerd(&s.src).and_then(|n| n.codec), Some("vorbis"));
    run_cmd(Cmd::Seek { t: 1.5 });
    let s = until(3.0, |s| s.t > 1.6).await;
    assert!(good(&s) && s.t > 1.6 && s.t < 3.0, "seek: {}", s.t);
    // następny wczytuje się z wyprzedzeniem, ale nie rusza, więc gra zwykły adres
    let usual = |s: &Snapshot| s.src == url("tone.m4a") && !s.paused;
    let s = until(8.0, usual).await;
    assert!(usual(&s), "falls back: {}", s.src);
    until(1.0, |_| headless::plan_value("index") == 1).await;
    assert_eq!(headless::plan_value("index"), 1);
    spotify::sign_out();
    drop(one);
    set_headless(false);
    run_cmd(Cmd::AbortAll);

    // wersja bezstratna przejmuje grający utwór w tej samej sekundzie, a przewinięcie jej nie gubi
    let dir = std::env::temp_dir().join(format!("zenith-takeover-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let long = |name: &str| {
        let p = dir.join(name);
        std::fs::write(&p, minute_wav()).unwrap();
        format!("file://{}", p.display())
    };
    let (lossy, better) = (long("a.wav"), long("b.wav"));
    // na pauzie zamiana jest cicha i zostaje w tym samym miejscu
    run_cmd(Cmd::SetSrc { url: lossy.clone() });
    until(5.0, |s| s.d.is_some()).await;
    run_cmd(Cmd::Seek { t: 4.0 });
    take_over(&better).await.unwrap();
    let s = snapshot();
    assert!(s.src == better && s.paused, "{}", s.src);
    assert!((s.t - 4.0).abs() < 0.1, "a paused song moved to {}", s.t);
    run_cmd(Cmd::SetSrc { url: lossy });
    play().await.unwrap();
    let swap = tokio::spawn({
        let better = better.clone();
        async move { take_over(&better).await }
    });
    tokio::time::sleep(Duration::from_millis(500)).await;
    run_cmd(Cmd::Seek { t: 6.0 });
    // zegar rusza razem z dźwiękiem, bo po przewinięciu wolny komputer napełnia kolejkę dłużej
    let (t0, wall) = (until(5.0, |s| s.t > 6.0).await.t, Instant::now());
    assert!(t0 > 6.0 && t0 < 8.0, "after the seek: {t0}");
    swap.await.unwrap().unwrap();
    let s = snapshot();
    assert!(s.src == better && !s.paused && !s.crossfading, "{}", s.src);
    let drift = s.t - t0 - wall.elapsed().as_secs_f64();
    assert!(drift.abs() < 0.3, "position moved by {drift}");
    assert_eq!(playing_format().map(|f| f.2), Some(16));
    assert!(with(|st| st.decks[1 - st.active].src.is_empty()).unwrap());
    run_cmd(Cmd::AbortAll);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 60 s cichego tonu, 8 kHz mono 16 bitów.
fn minute_wav() -> Vec<u8> {
    let data: Vec<u8> = (0..480_000u32)
        .flat_map(|i| (((i as f32 * 0.3).sin() * 3000.0) as i16).to_le_bytes())
        .collect();
    let mut out = b"RIFF".to_vec();
    out.extend((36 + data.len() as u32).to_le_bytes());
    out.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    out.extend(8000u32.to_le_bytes());
    out.extend(16_000u32.to_le_bytes());
    out.extend(b"\x02\0\x10\0data");
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(data);
    out
}
