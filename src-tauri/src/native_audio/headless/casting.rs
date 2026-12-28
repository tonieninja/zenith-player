use super::*;

static CAST_DONE: AtomicBool = AtomicBool::new(false);
// ostatnio ogłoszone „gra”: telewizor powtarza stan, a goście pokoju mają dostać tylko zmianę
static CAST_PLAYS: AtomicBool = AtomicBool::new(false);
// wczytania w toku; do odpowiedzi telewizor zgłasza jeszcze poprzedni utwór
static CAST_LOADS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Wybory utworu dla telewizora: ostatni i ten, który już gra.
struct Picks {
    last: AtomicU64,
    playing: AtomicU64,
}

static PICKS: Picks = Picks {
    last: AtomicU64::new(0),
    playing: AtomicU64::new(0),
};

impl Picks {
    /// Wybrany utwór jeszcze nie ruszył, więc czas z telewizora należy do poprzedniego.
    fn waiting(&self) -> bool {
        self.last.load(Ordering::SeqCst) != self.playing.load(Ordering::SeqCst)
    }
    fn pick(&self) -> u64 {
        self.last.fetch_add(1, Ordering::SeqCst) + 1
    }
    fn newest(&self, n: u64) -> bool {
        self.last.load(Ordering::SeqCst) == n
    }
    fn settle(&self) {
        let last = self.last.load(Ordering::SeqCst);
        self.playing.store(last, Ordering::SeqCst);
    }
}

struct Loading;

impl Loading {
    fn new() -> Self {
        CAST_LOADS.fetch_add(1, Ordering::SeqCst);
        Loading
    }
}

impl Drop for Loading {
    fn drop(&mut self) {
        CAST_LOADS.fetch_sub(1, Ordering::SeqCst);
    }
}

#[derive(Debug, PartialEq)]
enum Tv {
    Playing,
    Stopped,
    Ended,
    Failed,
    /// Między utworami albo przed pierwszym: jeszcze nie wiadomo.
    Unknown,
}

fn tv_state(player: &str, idle: &str, loading: bool) -> Tv {
    match (player, idle) {
        ("PLAYING" | "BUFFERING", _) => Tv::Playing,
        ("PAUSED", _) => Tv::Stopped,
        ("IDLE", "FINISHED") => Tv::Ended,
        _ if loading => Tv::Unknown,
        ("IDLE", "ERROR") => Tv::Failed,
        ("IDLE", _) => Tv::Stopped,
        _ => Tv::Unknown,
    }
}

fn tell_cast(playing: bool) {
    if CAST_PLAYS.swap(playing, Ordering::SeqCst) != playing {
        announce(playing);
    }
}

/// Kolejkę na telewizorze prowadzi silnik; telewizor powtarza stan co kilka sekund, więc koniec liczy się raz.
pub fn on_cast(s: &crate::cast::Status) {
    if s.conn == "closed" {
        CAST_PLAYS.store(false, Ordering::SeqCst);
        return crate::remote::publish_changed();
    }
    let loading = CAST_LOADS.load(Ordering::SeqCst) > 0;
    let tv = tv_state(&s.player, &s.idle, loading);
    let over = matches!(tv, Tv::Ended | Tv::Failed);
    if !over {
        CAST_DONE.store(false, Ordering::SeqCst);
        if tv != Tv::Unknown {
            tell_cast(tv == Tv::Playing);
            crate::remote::publish_changed();
        }
        if tv == Tv::Playing {
            if !loading {
                ERR_STREAK.store(0, Ordering::SeqCst);
            }
            if plugins::sleep_over() {
                let _ = crate::cast::cast_cmd("pause".into(), None);
            }
        }
        // przewinięcie pilotem telewizora; bez większej różnicy nic nie wychodzi
        return crate::together::changed();
    }
    // koniec obsłużony już raz nie przeskakuje drugi raz, a przy wczytywaniu dotyczy poprzedniego utworu
    if CAST_DONE.swap(true, Ordering::SeqCst) || loading || !is_headless() {
        return;
    }
    if plugins::sleep_over() || plugins::stop_here(end_here()) {
        save_state();
        return tell_cast(false);
    }
    let i = h(|h| index(&h.plan));
    if tv == Tv::Failed {
        let busy = Loading::new();
        crate::rt::spawn(async move {
            let _busy = busy;
            cast_skip(i).await;
        });
        return;
    }
    let n = h(|h| match loop_mode(&h.plan).as_str() {
        "one" => Some(i),
        _ => next_index(&h.plan),
    });
    match n {
        Some(n) => cast_at(n),
        None => tell_cast(false),
    }
}

/// Utwór nie zagrał na telewizorze: gra następny, a bez sieci i po trzech porażkach z rzędu kolejka staje.
async fn cast_skip(i: usize) {
    let stuck = !reachable().await || ERR_STREAK.fetch_add(1, Ordering::SeqCst) >= 3;
    match h(|h| next_index(&h.plan)).filter(|n| *n != i && !stuck) {
        Some(n) => cast_at(n),
        None => {
            save_state();
            tell_cast(false);
        }
    }
}

fn tell_not_cast(e: &str) {
    crate::diag::warn(format!("[zaudio] cast load failed: {e}"));
    // nowszy wybór zastąpił ten utwór, więc nie ma o czym mówić
    if e != "superseded" {
        crate::host::emit_to("main", "zenith-cast-failed", e);
    }
}

pub(super) fn cast_at(i: usize) {
    if !engine().is_some_and(|e| e.live) {
        return;
    }
    // kolejka od razu wskazuje wybrany utwór, więc drugie szybkie „następny” liczy się już od niego
    let heard = crate::cast::live().filter(|_| !PICKS.waiting());
    let mine = PICKS.pick();
    log_current(heard.map_or(0.0, |c| c.time));
    h(|h| h.plan["index"] = Value::from(i as u64));
    let busy = Loading::new();
    crate::rt::spawn(async move {
        // do końca zadania, bo stary błąd z telewizora przeskoczyłby kolejkę drugi raz
        let _busy = busy;
        spotify::settle(i).await;
        let track = h(|h| h.plan["queue"][i].clone());
        let done = crate::cast::load_track_at(&track, 0.0, true).await;
        if !PICKS.newest(mine) {
            return;
        }
        let Err(e) = done else {
            PICKS.settle();
            return mark_started(track["id"].as_str().unwrap_or(""), i, 0.0);
        };
        let gone = e == "superseded" || crate::cast::live().is_none();
        tell_not_cast(&e);
        if is_headless() && !gone {
            cast_skip(i).await;
        }
    });
}

/// Okno zaczęło castować: lokalny silnik staje, a telewizor gra ten sam utwór od `t`.
/// Pozycję podaje okno, bo przy zmianie urządzenia gra poprzedni telewizor, a lokalny silnik stoi od dawna.
pub fn cast_here(t: f64, autoplay: bool) {
    let track = h(|h| h.plan["queue"][index(&h.plan)].clone());
    hush();
    if !track.is_object() {
        return;
    }
    PICKS.settle();
    let busy = Loading::new();
    crate::rt::spawn(async move {
        let _busy = busy;
        if let Err(e) = crate::cast::load_track_at(&track, t, autoplay).await {
            tell_not_cast(&e);
        }
    });
}

/// Jak w YouTube Music: po rozłączeniu utwór czeka na komputerze w tym samym miejscu, spauzowany.
pub fn cast_ended(t: f64) {
    manual();
    // w decku siedzi utwór sprzed przesyłania, a kolejka poszła dalej na telewizorze
    run_cmd(Cmd::ClearSrc);
    let other = PICKS.waiting();
    PICKS.settle();
    h(|h| h.resume = Some(t).filter(|t| t.is_finite() && *t > 0.0 && !other));
    save_state();
    announce(false);
}

/// Stan do pokazania: przy castowaniu pozycja, długość i odtwarzanie z telewizora, lokalny silnik stoi.
pub fn shown_snapshot() -> Snapshot {
    let mut s = snapshot();
    if let Some(c) = crate::cast::live() {
        s.t = c.time;
        if c.duration > 0.0 {
            s.d = Some(c.duration);
        }
        s.paused = !matches!(c.player.as_str(), "PLAYING" | "BUFFERING");
        s.buffering = c.player == "BUFFERING" || c.conn != "connected";
        s.has_source = true;
    }
    s
}

/// Co zrobić z „graj/pauza”, gdy gra telewizor: po końcu utworu albo błędzie nie ma już sesji do wznowienia.
pub fn cast_toggle(player: &str) -> &'static str {
    match player {
        "PLAYING" | "BUFFERING" => "pause",
        "PAUSED" => "play",
        _ => "load",
    }
}

// telewizor gra zamiast komputera, więc pauza, przewijanie i głośność idą do niego; lokalny silnik stoi
pub(super) fn cast_action(action: &str) -> bool {
    let Some(c) = crate::cast::live() else {
        return false;
    };
    let cmd = |op: &str, v: f64| {
        let _ = crate::cast::cast_cmd(op.into(), Some(v));
    };
    let seek = |t: f64| {
        cmd(
            "seek",
            if c.duration > 0.0 {
                t.min(c.duration)
            } else {
                t
            },
        )
    };
    let again = || cast_at(h(|h| index(&h.plan)));
    match action {
        "toggle-play" => match cast_toggle(&c.player) {
            "load" => again(),
            op => cmd(op, 0.0),
        },
        "prev" if c.time > 3.0 && cast_toggle(&c.player) == "load" => again(),
        "prev" if c.time > 3.0 => seek(0.0),
        "seek-forward" => seek(c.time + 10.0),
        "seek-back" => seek((c.time - 10.0).max(0.0)),
        "volume-up" => cmd("volume", (c.volume + volume_step()).min(1.0)),
        "volume-down" => cmd("volume", (c.volume - volume_step()).max(0.0)),
        "mute" => cmd("mute", if c.muted { 0.0 } else { 1.0 }),
        _ => {
            let num = |p: &str| action.strip_prefix(p).and_then(|v| v.parse::<f64>().ok());
            if let Some(t) = num("seek:").filter(|t| t.is_finite() && *t >= 0.0) {
                seek(t);
            } else if let Some(v) = num("volume:") {
                cmd("volume", v.clamp(0.0, 1.0));
            } else {
                return false;
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_newest_pick_for_the_tv_counts() {
        let p = Picks {
            last: AtomicU64::new(0),
            playing: AtomicU64::new(0),
        };
        let (first, second) = (p.pick(), p.pick());
        assert!(!p.newest(first) && p.newest(second) && p.waiting());
        p.settle();
        assert!(!p.waiting());
    }

    #[test]
    fn a_song_being_loaded_on_the_tv_is_neither_a_pause_nor_a_failure() {
        assert_eq!(tv_state("BUFFERING", "", true), Tv::Playing);
        assert_eq!(tv_state("PAUSED", "", false), Tv::Stopped);
        assert_eq!(tv_state("IDLE", "INTERRUPTED", true), Tv::Unknown);
        assert_eq!(tv_state("IDLE", "ERROR", true), Tv::Unknown);
        assert_eq!(tv_state("IDLE", "ERROR", false), Tv::Failed);
        assert_eq!(tv_state("IDLE", "CANCELLED", false), Tv::Stopped);
        assert_eq!(tv_state("IDLE", "FINISHED", true), Tv::Ended);
        assert_eq!(tv_state("", "", false), Tv::Unknown);
    }
}
