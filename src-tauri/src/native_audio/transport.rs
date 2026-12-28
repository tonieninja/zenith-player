use super::*;

pub(super) fn cancel_fade(st: &mut State) {
    st.fade_token += 1;
    st.fading = false;
    let a = st.active;
    st.decks[a].gain = 1.0;
    apply_volume(st, a);
}

// wczytany zawczasu, jeszcze nie grany następny utwór; deck po przejściu ma pozycję przy końcu i się nie liczy
pub(super) fn fresh_preroll(d: &Deck) -> bool {
    !d.src.is_empty() && !d.errored && !d.want_play && d.buf.is_some() && pos_of(d) < 0.5
}

// wczytany albo uzbrojony następny utwór zostaje na wznowienie: drugiego prerolla przed końcem już nie będzie
pub(super) fn park_other(st: &mut State, tail: bool) {
    let o = 1 - st.active;
    let d = &st.decks[o];
    let started = d.out.playing.load(Ordering::SeqCst) || d.ended;
    if tail || started || d.errored || d.src.is_empty() {
        silence_other(st);
        return;
    }
    let d = &mut st.decks[o];
    d.want_play = false;
    set_playing(d, false);
    d.gain = 0.0;
    apply_volume(st, o);
}

pub(super) fn silence_other(st: &mut State) {
    let o = 1 - st.active;
    // next w trakcie przejścia ucinał wychodzący utwór bez wyciszenia (trzask)
    stop_deck(&mut st.decks[o]);
    st.decks[o].gain = 0.0;
    apply_volume(st, o);
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum Cmd {
    SetSrc {
        url: String,
    },
    ClearSrc,
    Pause,
    Seek {
        t: f64,
    },
    Volume {
        v: f64,
    },
    Muted {
        m: bool,
    },
    Rate {
        r: f64,
    },
    Pitch {
        semitones: f64,
    },
    Eq {
        bands: Vec<f64>,
        #[serde(default)]
        bass: f64,
    },
    Norm {
        on: bool,
        #[serde(default)]
        level: dsp::NormLevel,
    },
    /// Tryb nocny (siła 1–3, zero wyłącza), dźwięk mono i balans od -1 (lewy) do 1 (prawy).
    Listening {
        night: u8,
        mono: bool,
        balance: f64,
    },
    /// Drugi kanał ciszej w każdym uchu, na słuchawki; siła 1–3, zero wyłącza.
    Crossfeed {
        strength: u8,
    },
    /// Wygaszanie przy pauzie, wejście po niej i zmiana głośności w ms; zero wyłącza.
    Ramps {
        pause: u32,
        resume: u32,
        volume: u32,
    },
    Reverb {
        wet: f64,
    },
    /// Numer z `scene.rs`; 0 wyłącza.
    Scene {
        kind: u8,
    },
    /// Cisza dłuższa niż `keep` sekund znika; `peak` to próg w dB szczytu.
    SkipSilence {
        on: bool,
        keep: f64,
        peak: f64,
    },
    TrimTails {
        on: bool,
        #[serde(default = "decode::tail_db")]
        db: f64,
    },
    AbortAll,
    ReleaseInactive,
    Load,
    Loop {
        a: Option<f64>,
        b: Option<f64>,
    },
}

pub fn run_cmd(cmd: Cmd) -> Snapshot {
    let Some(e) = engine() else {
        return Snapshot::default();
    };
    let mut events: Vec<&'static str> = Vec::new();
    {
        let level = match &cmd {
            Cmd::SetSrc { url } => album_level(url),
            _ => None,
        };
        let mut st = e.st.lock().unwrap_or_else(|p| p.into_inner());
        let a = st.active;
        let rate = st.rate;
        match cmd {
            Cmd::SetSrc { url } => {
                // ten sam utwór otwarty ponownie (karaoke, zerwana sieć) zachowuje pętlę, którą okno wciąż pokazuje
                if st.decks[a].src != url {
                    st.ab = None;
                }
                cancel_fade(&mut st);
                if st.decks[1 - a].src == url && fresh_preroll(&st.decks[1 - a]) {
                    // bez nowego połączenia i buforowania: przerwa między utworami to jeden takt miksera
                    clear_deck(&mut st.decks[a]);
                    st.decks[a].gain = 0.0;
                    apply_volume(&st, a);
                    st.active = 1 - a;
                    st.decks[1 - a].gain = 1.0;
                    apply_volume(&st, 1 - a);
                    // nieaktywny deck nie zgłaszał gotowości, a UI czeka na nią po zmianie źródła
                    if st.decks[1 - a].ready >= 4 {
                        events.extend(["loadedmetadata", "durationchange", "canplay"]);
                    }
                } else {
                    silence_other(&mut st);
                    let buf = open_src(&st, &url);
                    load_deck(&mut st.decks[a], &url, buf, rate, false);
                    keep_level(&mut st.decks[a], level);
                    apply_volume(&st, a);
                }
            }
            Cmd::ClearSrc => {
                st.ab = None;
                cancel_fade(&mut st);
                silence_other(&mut st);
                clear_deck(&mut st.decks[a]);
            }
            Cmd::Pause => {
                let tail = st.fading;
                cancel_fade(&mut st);
                park_other(&mut st, tail);
                let pause_ms = st.pause_ms;
                let d = &mut st.decks[a];
                if d.want_play {
                    // przejście czekające na adres następnego utworu nie może po pauzie zagrać samo
                    headless::manual();
                    d.last_t = pos_of(d);
                    d.want_play = false;
                    // po wznowieniu wciąż pusty bufor zgłosi waiting od nowa
                    d.buffering = false;
                    d.out.starved.store(false, Ordering::SeqCst);
                    d.out.glide.store(pause_ms, Ordering::SeqCst);
                    set_playing(d, false);
                    events.push("pause");
                }
            }
            Cmd::Seek { t } => {
                do_seek(&mut st.decks[a], t, rate);
                events.push("timeupdate");
            }
            Cmd::Volume { v } => {
                st.master = v.clamp(0.0, 1.0);
                // uzbrojony deck albumu bez przerw wchodzi sam w mikserze, więc musi już znać nową głośność
                glide_volume(&st);
                if !st.fading {
                    apply_volume(&st, 0);
                    apply_volume(&st, 1);
                }
            }
            Cmd::Muted { m } => {
                st.muted = m;
                glide_volume(&st);
                apply_volume(&st, 0);
                apply_volume(&st, 1);
            }
            Cmd::Rate { r } => {
                let r = r.clamp(0.25, 4.0);
                let changed = (r - st.rate).abs() > 1e-6;
                st.rate = r;
                if changed {
                    retune(&mut st.decks, r);
                }
            }
            Cmd::Pitch { semitones } => {
                let cents = (semitones.clamp(-12.0, 12.0) * 100.0).round() as i32;
                if decode::PITCH_CENTS.swap(cents, Ordering::SeqCst) != cents {
                    let r = st.rate;
                    retune(&mut st.decks, r);
                }
            }
            Cmd::Eq { bands, bass } => output::set_eq(&bands, bass),
            Cmd::Reverb { wet } => output::set_reverb(wet),
            Cmd::Scene { kind } => output::set_scene(kind),
            Cmd::SkipSilence { on, keep, peak } => decode::skip_silence(on, keep, peak),
            Cmd::TrimTails { on, db } => decode::trim_tails(on, db),
            Cmd::Listening {
                night,
                mono,
                balance,
            } => output::set_listening(night, mono, balance),
            Cmd::Crossfeed { strength } => output::set_feed(strength),
            Cmd::Ramps {
                pause,
                resume,
                volume,
            } => {
                st.pause_ms = pause.min(3000);
                st.resume_ms = resume.min(3000);
                st.volume_ms = volume.min(3000);
            }
            Cmd::Norm { on, level } => {
                let changed = !st.norm_on || norm_level() != level;
                st.norm_on = on;
                decode::NORM_ON.store(on, Ordering::SeqCst);
                *NORM_LEVEL.lock().unwrap_or_else(|p| p.into_inner()) = level;
                for i in 0..2 {
                    let d = &mut st.decks[i];
                    if !on {
                        d.norm = 1.0;
                    } else if changed {
                        let known = known_loudness(&d.src).map(|db| level.youtube_pregain(db));
                        let measured = level.measured(d.loud_sum, d.loud_n);
                        let from_db = |db: f64| 10f64.powf(db / 20.0);
                        d.norm = known.or(measured.map(from_db)).unwrap_or(1.0);
                    }
                    if !st.fading {
                        apply_volume(&st, i);
                    }
                }
            }
            Cmd::AbortAll => {
                st.ab = None;
                cancel_fade(&mut st);
                clear_deck(&mut st.decks[a]);
                // przejście bez crossfade zaczyna od AbortAll, a zaraz potem SetSrc może wziąć ten deck
                if !fresh_preroll(&st.decks[1 - a]) {
                    clear_deck(&mut st.decks[1 - a]);
                    st.decks[1 - a].gain = 1.0;
                }
                apply_volume(&st, a);
            }
            Cmd::ReleaseInactive => {
                if !st.fading {
                    silence_other(&mut st);
                }
            }
            Cmd::Loop { a: from, b: to } => {
                st.ab = ab_range(from, to);
                st.ab_hold_until = None;
            }
            Cmd::Load => {
                let d = &st.decks[a];
                // ponowny load po timeoucie play() zostawia to, co już się pobrało; zepsute pobieranie idzie od nowa
                let alive = !d.errored && d.buf.as_ref().is_some_and(|b| b.healthy());
                if !d.src.is_empty() && !alive {
                    let url = d.src.clone();
                    let wp = d.want_play;
                    let src = open_src(&st, &url);
                    let d = &mut st.decks[a];
                    load_deck(d, &url, src, rate, false);
                    d.want_play = wp;
                }
            }
        }
    }
    let snap = snapshot();
    for k in events {
        emit(k, snap.clone());
    }
    snap
}

pub async fn play() -> Result<Snapshot, String> {
    let e = engine().ok_or("no engine")?;
    let gen = {
        let mut st = e.st.lock().unwrap_or_else(|p| p.into_inner());
        let a = st.active;
        let rate = st.rate;
        apply_volume(&st, a);
        let resume_ms = st.resume_ms;
        let d = &mut st.decks[a];
        if d.src.is_empty() {
            return Err("NotSupportedError: no source".into());
        }
        // zepsuty dekoder nigdy nie da „ready”; włączone wyjście wisiałoby w „waiting” do końca świata
        if d.errored {
            return Err("decode error".into());
        }
        if d.ended {
            d.ended = false;
            d.pending_seek = None;
            d.ready = 4;
            do_seek(d, 0.0, rate);
        }
        let was = d.want_play;
        d.want_play = true;
        if d.ready >= 4 && !d.buffering {
            if !was && d.out.resumed() {
                d.out.glide.store(resume_ms, Ordering::SeqCst);
            }
            set_playing(d, true);
        }
        kick();
        let g = d.gen;
        drop(st);
        if !was {
            emit("play", snapshot());
        }
        g
    };
    wait_for(gen, true, Duration::from_secs(14)).await?;
    Ok(snapshot())
}

pub(super) async fn wait_for(gen: u64, playing: bool, timeout: Duration) -> Result<(), String> {
    let e = engine().ok_or("no engine")?;
    let start = Instant::now();
    loop {
        {
            let st = e.st.lock().unwrap_or_else(|p| p.into_inner());
            let Some(d) = st.decks.iter().find(|d| d.gen == gen) else {
                return Err("AbortError: superseded".into());
            };
            if d.errored {
                return Err("decode error".into());
            }
            if d.ready >= 4 {
                if !playing {
                    return Ok(());
                }
                if !d.want_play {
                    return Err("AbortError: paused".into());
                }
                if d.out.playing.load(Ordering::SeqCst) || d.buffering {
                    return Ok(());
                }
            }
        }
        if start.elapsed() > timeout {
            return Err("timeout".into());
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

pub(super) const MIN_FADE: f64 = 0.18;

/// Długość przenikania w chwili zamiany: nie dłużej, niż gra jeszcze wychodzący utwór; po ciszy krótka rampa.
pub fn fade_len(want: f64, left: Option<f64>) -> f64 {
    left.map_or(MIN_FADE, |l| want.min(l)).max(MIN_FADE)
}

/// Karta w trybie wyłącznym gra jeden format naraz, więc utwór w innym się nie nałoży: nowy wchodzi, gdy stary zgaśnie.
/// `whole`: przejście samoczynne zaczyna się wcześniej, więc wychodzący gra do końca, a gaśnie dopiero na `secs` przed nim.
async fn hand_over(url: String, secs: f64, whole: bool, token: u64) -> Result<Snapshot, String> {
    let e = engine().ok_or("no engine")?;
    let mut start = Instant::now();
    loop {
        {
            let mut st = e.st.lock().unwrap_or_else(|p| p.into_inner());
            if st.fade_token != token {
                return Err("superseded".into());
            }
            let a = st.active;
            let left = dur_of(&st.decks[a]).map_or(f64::INFINITY, |d| {
                (d - pos_of(&st.decks[a])) / st.rate.max(0.1)
            });
            if whole && left.is_finite() && left > secs {
                start = Instant::now();
            }
            let t = start.elapsed().as_secs_f64() / secs;
            // skończony utwór sam uruchomiłby następny drugi raz
            if t >= 1.0 || left < 0.15 || !st.decks[a].want_play {
                break;
            }
            st.decks[a].gain = (t * std::f64::consts::FRAC_PI_2).cos();
            apply_volume(&st, a);
        }
        tokio::time::sleep(Duration::from_millis(16)).await;
    }
    run_cmd(Cmd::SetSrc { url });
    play().await
}

pub async fn crossfade(url: String, seconds: f64, blend: Blend) -> Result<Snapshot, String> {
    let e = engine().ok_or("no engine")?;
    let level = album_level(&url);
    let (token, gen, from_audible) = {
        let mut st = e.st.lock().unwrap_or_else(|p| p.into_inner());
        st.ab = None;
        st.fade_token += 1;
        st.fading = false;
        let token = st.fade_token;
        let a = st.active;
        let o = 1 - a;
        let rate = st.rate;
        // grający deck to ogon poprzedniego przejścia, a nie przygotowany początek utworu
        let prerolled = st.decks[o].src == url
            && !st.decks[o].errored
            && st.decks[o].ready >= 1
            && !st.decks[o].want_play;
        if !prerolled {
            silence_other(&mut st);
        }
        let from_audible = st.decks[a].want_play && !st.decks[a].src.is_empty();
        if !prerolled {
            let buf = open_src(&st, &url);
            load_deck(&mut st.decks[o], &url, buf, rate, seconds >= 0.1);
            keep_level(&mut st.decks[o], level);
        }
        st.decks[o].gain = 0.0;
        apply_volume(&st, o);
        (token, st.decks[o].gen, from_audible)
    };
    let tok_ok = |e: &Engine| e.st.lock().unwrap_or_else(|p| p.into_inner()).fade_token == token;
    let fail = |e: &Engine, msg: String| {
        let mut st = e.st.lock().unwrap_or_else(|p| p.into_inner());
        if st.fade_token == token {
            silence_other(&mut st);
        }
        msg
    };
    if let Err(m) = wait_for(gen, false, Duration::from_secs(14)).await {
        return Err(fail(e, if tok_ok(e) { m } else { "superseded".into() }));
    }
    if !tok_ok(e) {
        return Err("superseded".into());
    }
    let clash = seconds >= 0.1 && exclusive::active() && {
        let st = e.st.lock().unwrap_or_else(|p| p.into_inner());
        let key = |i: usize| exclusive::target(st.decks[i].out.key());
        key(0) != key(1)
    };
    if clash {
        let skip = blend.shape == Shape::Skip || !from_audible;
        let secs = if skip {
            0.001
        } else {
            (seconds / 2.0).min(3.0)
        };
        let whole = !skip && {
            let st = e.st.lock().unwrap_or_else(|p| p.into_inner());
            let d = &st.decks[st.active];
            // kliknięcie w środku utworu ma działać od razu, także z pełnym przejściem
            dur_of(d).is_some_and(|l| (l - pos_of(d)) / st.rate.max(0.1) <= seconds + 0.5)
        };
        return hand_over(url, secs, whole, token).await;
    }
    // krótkie przejście albumu: zamiast nakładać utwory, następny wchodzi dokładnie po ostatniej próbce
    let gapless = seconds < 0.1 && from_audible;
    {
        let mut st = e.st.lock().unwrap_or_else(|p| p.into_inner());
        if st.fade_token != token {
            return Err("superseded".into());
        }
        let o = 1 - st.active;
        st.decks[o].want_play = true;
        if gapless {
            st.decks[o].gain = 1.0;
            apply_volume(&st, o);
            st.decks[o].out.armed.store(true, Ordering::SeqCst);
            output::wake();
        } else {
            set_playing(&st.decks[o], true);
        }
    }
    if let Err(m) = wait_for(gen, true, Duration::from_secs(14)).await {
        return Err(fail(e, m));
    }
    if !tok_ok(e) {
        return Err("superseded".into());
    }
    let (dur, audible, g0) = {
        let mut st = e.st.lock().unwrap_or_else(|p| p.into_inner());
        // token sprawdzany pod tą samą blokadą co zamiana, inaczej pauza mogłaby wskoczyć pomiędzy
        if st.fade_token != token {
            return Err("superseded".into());
        }
        let from = st.active;
        st.active = 1 - from;
        let f = &st.decks[from];
        // adres i bufor następnego utworu mogły przyjść późno: stary zdążył dojść do końca albo prawie
        let audible = f.want_play && !f.src.is_empty();
        let left = dur_of(f).map_or(f64::INFINITY, |d| (d - pos_of(f)) / st.rate.max(0.1));
        // przejście przerwane w połowie zaczyna wyciszanie od bieżącej głośności, bez skoku do pełnej
        let g0 = f.gain;
        if gapless {
            clear_deck(&mut st.decks[from]);
            // mikser włączył deck sam, a dekoder budzi dopiero set_playing
            set_playing(&st.decks[1 - from], true);
        } else {
            st.fading = true;
        }
        (fade_len(seconds, audible.then_some(left)), audible, g0)
    };
    kick();
    emit("durationchange", snapshot());
    if gapless {
        return Ok(snapshot());
    }
    std::thread::spawn(move || {
        let mut last = Instant::now();
        let mut ran = 0.0f64;
        let mut was = (1.0, 0.0);
        loop {
            let mut st = e.st.lock().unwrap_or_else(|p| p.into_inner());
            // ten, kto przerwał przejście, sam sprząta decki; czyszczenie tutaj zabijało świeżo ładowany utwór
            if st.fade_token != token {
                return;
            }
            let to = st.active;
            let from = 1 - to;
            let now = Instant::now();
            // nowy utwór czeka na dane z sieci: zegar stoi, inaczej stary wygasa w ciszę zamiast w muzykę
            let stalled = st.decks[to].out.starved.load(Ordering::Relaxed)
                && !st.decks[to].errored
                && st.decks[from].want_play;
            if !stalled {
                ran += (now - last).as_secs_f64();
            }
            last = now;
            let t = (ran / dur).min(1.0);
            let own = |env: &Option<Env>, d: &Deck| env.as_ref().map_or(1.0, |e| e.at(pos_of(d)));
            let (x, y) = (
                own(&blend.out, &st.decks[from]),
                own(&blend.into, &st.decks[to]),
            );
            was = blend::gains(blend.shape, t, x, y, was);
            st.decks[to].gain = was.1.sqrt();
            apply_volume(&st, to);
            if audible {
                st.decks[from].gain = g0 * was.0.sqrt();
                apply_volume(&st, from);
            }
            if t >= 1.0 {
                st.fading = false;
                clear_deck(&mut st.decks[from]);
                st.decks[to].gain = 1.0;
                apply_volume(&st, to);
                return;
            }
            drop(st);
            std::thread::sleep(Duration::from_millis(16));
        }
    });
    Ok(snapshot())
}

/// To samo nagranie z `url` (wersja bezstratna) przejmuje bieżący utwór w tej samej sekundzie, bez ciszy, także na pauzie.
/// W bit-perfect karta przełącza się na format nowej wersji, jak przy zmianie utworu.
pub async fn take_over(url: &str) -> Result<(), String> {
    // tyle sekund z góry stoi nowa wersja; dekoder ma zdążyć napełnić kolejkę, zanim stara tam dojdzie
    const AHEAD: f64 = 3.0;
    let e = engine().ok_or("no engine")?;
    let lock = || e.st.lock().unwrap_or_else(|p| p.into_inner());
    let (was, gen, a) = {
        let mut st = lock();
        let a = st.active;
        let d = &st.decks[a];
        let left = dur_of(d).map_or(0.0, |n| n - pos_of(d));
        // drugi deck przy końcu utworu należy już do następnego
        if st.fading || d.alt || left < 45.0 {
            return Err("not now".into());
        }
        if fresh_preroll(&st.decks[1 - a]) {
            return Err("next song loaded".into());
        }
        let (was, rate) = (d.gen, st.rate);
        silence_other(&mut st);
        let src = open_src(&st, url);
        if src.alt {
            return Err("karaoke".into());
        }
        load_deck(&mut st.decks[1 - a], url, src, rate, false);
        // głośność zostaje ta, do której doszedł grający; pomiar od nowa byłby słyszalnym skokiem
        let old = &st.decks[a];
        let level = (old.norm, old.loud_sum, old.loud_n);
        let new = &mut st.decks[1 - a];
        keep_level(new, Some(level));
        new.gain = 0.0;
        apply_volume(&st, 1 - a);
        (was, st.decks[1 - a].gen, a)
    };
    let drop_new = |why: &str| {
        let mut st = lock();
        if st.active == a && st.decks[1 - a].gen == gen {
            silence_other(&mut st);
        }
        Err(why.to_string())
    };
    if let Err(m) = wait_for(gen, false, Duration::from_secs(20)).await {
        return drop_new(&m);
    }
    let started = Instant::now();
    let mut target = -1.0;
    loop {
        {
            let mut st = lock();
            let old = &st.decks[a];
            let same = st.active == a && !st.fading && old.gen == was;
            let on = old.want_play;
            if !same || st.decks[1 - a].gen != gen || st.decks[1 - a].errored {
                drop(st);
                return drop_new("superseded");
            }
            let now = pos_of(old);
            let rate = st.rate;
            let full = {
                let q = st.decks[1 - a].out.queue();
                q.frames as f64 >= 0.5 * output::sample_rate() as f64
            };
            let wait = if on {
                AHEAD + started.elapsed().as_secs_f64()
            } else {
                0.0
            };
            // pierwsze ustawienie, przewinięcie albo nowa wersja nie zdążyła; każda próba daje jej więcej czasu
            let off = if on {
                now > target + 0.2 || now < target - wait - 1.0
            } else {
                (now - target).abs() > 0.02
            };
            if off {
                target = now + wait;
                do_seek(&mut st.decks[1 - a], target, rate);
            } else if now >= target - 0.02 && full {
                let new = &mut st.decks[1 - a];
                // stara zagrała już kawałek za `target`; bez tego utwór cofa się o jeden bufor karty
                let late = (now - target) / rate * output::sample_rate() as f64;
                new.out.queue().skip(late.max(0.0) as usize);
                new.want_play = on;
                new.gain = 1.0;
                set_playing(new, on);
                st.active = 1 - a;
                apply_volume(&st, 1 - a);
                // mikser sam wygasza urwaną kolejkę starego decku, więc przejście nie trzaska
                stop_deck(&mut st.decks[a]);
                break;
            }
        }
        if started.elapsed() > Duration::from_secs(40) {
            return drop_new("timeout");
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    kick();
    emit("durationchange", snapshot());
    Ok(())
}

pub fn preroll(url: &str, lead: bool) -> bool {
    let Some(e) = engine() else { return false };
    let level = album_level(url);
    let mut st = e.st.lock().unwrap_or_else(|p| p.into_inner());
    if st.fading || url.is_empty() {
        return false;
    }
    let o = 1 - st.active;
    if st.decks[o].src == url && !st.decks[o].errored {
        return true;
    }
    let rate = st.rate;
    let buf = open_src(&st, url);
    load_deck(&mut st.decks[o], url, buf, rate, lead);
    keep_level(&mut st.decks[o], level);
    st.decks[o].want_play = false;
    st.decks[o].gain = 0.0;
    apply_volume(&st, o);
    true
}
