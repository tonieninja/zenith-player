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
    /// Tryb nocny, dźwięk mono i balans od -1 (lewy) do 1 (prawy).
    Listening {
        night: bool,
        mono: bool,
        balance: f64,
    },
    /// Wygaszanie przy pauzie w ms (0 wyłącza) i płynna zmiana głośności.
    Ramps {
        pause: u32,
        volume: bool,
    },
    Reverb {
        wet: f64,
    },
    SkipSilence {
        on: bool,
    },
    TrimTails {
        on: bool,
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
        let mut st = e.st.lock().unwrap_or_else(|p| p.into_inner());
        let a = st.active;
        let rate = st.rate;
        match cmd {
            Cmd::SetSrc { url } => {
                st.ab = None;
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
            Cmd::SkipSilence { on } => decode::SKIP_SILENCE.store(on, Ordering::SeqCst),
            Cmd::TrimTails { on } => decode::TRIM_TAILS.store(on, Ordering::SeqCst),
            Cmd::Listening {
                night,
                mono,
                balance,
            } => output::set_listening(night, mono, balance),
            Cmd::Ramps { pause, volume } => {
                st.pause_ms = pause.min(2000);
                st.smooth_volume = volume;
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
        let pause_ms = st.pause_ms;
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
                d.out.glide.store(pause_ms, Ordering::SeqCst);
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
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
}

pub async fn wait_ready(timeout_ms: u64) -> bool {
    let Some(gen) = with(|st| st.decks[st.active].gen) else {
        return false;
    };
    wait_for(gen, false, Duration::from_millis(timeout_ms))
        .await
        .is_ok()
}

pub(super) const MIN_FADE: f64 = 0.18;

/// Długość przenikania w chwili zamiany: nie dłużej, niż gra jeszcze wychodzący utwór; po ciszy krótka rampa.
pub fn fade_len(want: f64, left: Option<f64>) -> f64 {
    left.map_or(MIN_FADE, |l| want.min(l)).max(MIN_FADE)
}

pub async fn crossfade(url: String, seconds: f64) -> Result<Snapshot, String> {
    // bit-perfect nie nakłada utworów: ręczne przejście to zmiana źródła, a album zszywa gapless (poniżej 0,1 s)
    if seconds >= 0.1 && exclusive::active() {
        run_cmd(Cmd::SetSrc { url });
        return play().await;
    }
    let e = engine().ok_or("no engine")?;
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
            st.decks[to].gain = (t * std::f64::consts::FRAC_PI_2).sin();
            apply_volume(&st, to);
            if audible {
                st.decks[from].gain = g0 * (t * std::f64::consts::FRAC_PI_2).cos();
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

pub fn preroll(url: &str, lead: bool) -> bool {
    let Some(e) = engine() else { return false };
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
    st.decks[o].want_play = false;
    st.decks[o].gain = 0.0;
    apply_volume(&st, o);
    true
}
