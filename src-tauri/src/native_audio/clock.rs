use super::*;

pub fn ab_range(a: Option<f64>, b: Option<f64>) -> Option<(f64, f64)> {
    match (a, b) {
        (Some(a), Some(b)) if a.is_finite() && b.is_finite() && a >= 0.0 && b > a + 0.2 => {
            Some((a, b))
        }
        _ => None,
    }
}

pub fn ab_jump(ab: Option<(f64, f64)>, t: f64) -> Option<f64> {
    let (a, b) = ab?;
    (t >= b - 0.03).then_some(a)
}

pub(super) const TICK_MS: u64 = 50;
pub(super) const SLOW_TICK_MS: u64 = 250;
pub(super) const UPDATE_MS: u64 = 240;

pub(super) fn busy(st: &State) -> bool {
    st.fading || st.decks.iter().any(|d| d.want_play)
}

// 50 ms potrzebne tylko przy pętli A-B, przejściu, buforowaniu i tuż przed końcem; poza tym 4 pobudki/s
pub(super) fn needs_fast_tick(st: &State) -> bool {
    let d = &st.decks[st.active];
    let near_end = dur_of(d).is_some_and(|dur| dur - pos_of(d) < 1.5);
    st.ab.is_some()
        || st.fading
        || near_end
        || st
            .decks
            .iter()
            .any(|d| d.buffering || d.out.armed.load(Ordering::Relaxed))
}

pub(super) fn tick_loop() {
    let Some(e) = engine() else { return };
    let mut last_update = Instant::now();
    loop {
        let fast = {
            let st = e.st.lock().unwrap_or_else(|p| p.into_inner());
            if !busy(&st) {
                drop(st);
                std::thread::park_timeout(Duration::from_secs(60));
                continue;
            }
            needs_fast_tick(&st)
        };
        std::thread::sleep(Duration::from_millis(if fast {
            TICK_MS
        } else {
            SLOW_TICK_MS
        }));
        watch_decks(e);
        if let Some(note) = exclusive::take_note() {
            // okno natywne jest zawsze „headless”, bo kolejkę prowadzi silnik, a komunikat i tak ma gdzie pokazać
            if !HEADLESS.load(Ordering::SeqCst) || crate::host::main_visible() {
                crate::host::emit("zaudio-output", note);
            }
        }
        let mut st = e.st.lock().unwrap_or_else(|p| p.into_inner());
        // nowe urządzenie albo strumień wyłączny w innej częstotliwości: bez seeka dekoder grałby w złym tempie
        let rate = st.rate;
        for (i, d) in st.decks.iter_mut().enumerate() {
            if !d.src.is_empty() && !d.ended && d.ready >= 4 && decode::retarget(i) {
                let t = pos_of(d);
                do_seek(d, t, rate);
            }
        }
        let a = st.active;
        let d = &st.decks[a];
        if !d.want_play || d.ready < 4 || d.buffering {
            continue;
        }
        let mut looped = None;
        let held = st.ab_hold_until.is_some_and(|until| Instant::now() < until);
        if st.ab.is_some() && !st.fading && !held {
            if let Some(to) = ab_jump(st.ab, pos_of(d)) {
                let rate = st.rate;
                do_seek(&mut st.decks[a], to, rate);
                st.ab_hold_until = Some(Instant::now() + Duration::from_millis(400));
                looped = Some(to);
            }
        }
        if looped.is_none() && last_update.elapsed() < Duration::from_millis(UPDATE_MS) {
            continue;
        }
        last_update = Instant::now();
        let mut snap = snap_of(&st);
        drop(st);
        if let Some(to) = looped {
            snap.t = to;
        }
        emit("timeupdate", snap.clone());
        if headless::driving() {
            headless::on_tick(&snap);
        }
    }
}
