// Edytor tekstu bieżącego utworu: szkic zostaje w pamięci po zamknięciu okna, więc Escape niczego nie kasuje.
use crate::toast::{self, Tone};
use crate::ui::{AppWindow, Studio, StudioRow};
use serde_json::{json, Value};
use slint::{ComponentHandle, ModelRc, Timer, TimerMode, VecModel};
use std::cell::RefCell;
use std::time::Duration;
use zenith_player_lib::lyrics::studio::{self, Row};
use zenith_player_lib::native_audio::{self as na, headless};
use zenith_player_lib as zp;

const NUDGE: f64 = 0.1;
const SLOW: f64 = 0.75;

#[derive(Default)]
struct St {
    track: Value,
    rows: Vec<Row>,
    cur: usize,
    by_word: bool,
    // tempo sprzed otwarcia edytora
    rate: Option<f64>,
}

thread_local! {
    static WINDOW: RefCell<slint::Weak<AppWindow>> = RefCell::default();
    static ST: Box<RefCell<St>> = Box::default();
    static TICK: Timer = Timer::default();
}

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

fn id_of(t: &Value) -> String {
    t["id"].as_str().unwrap_or("").to_string()
}

/// Sekunda, którą właśnie słychać; None, gdy gra już inny utwór.
fn heard() -> Option<f64> {
    let same = ST.with(|s| headless::current_track()["id"] == s.borrow().track["id"]);
    let t = headless::shown_position(&headless::shown_snapshot());
    same.then(|| (t - na::output_latency() * na::playback_rate()).max(0.0))
}

impl St {
    /// Czas dla bieżącego wiersza albo jego kolejnego słowa; po ostatnim słowie przechodzi do następnego wiersza.
    fn tap(&mut self, t: f64) {
        let Some(r) = self.rows.get_mut(self.cur) else {
            return;
        };
        if !self.by_word || r.time.is_none() || r.words.len() >= r.word_count() {
            r.words.clear();
            r.time = Some(t);
        }
        if self.by_word {
            r.words.push(t);
        }
        if !self.by_word || r.words.len() >= r.word_count() {
            self.cur = (self.cur + 1).min(self.rows.len() - 1);
        }
    }

    /// Cofa ostatnie stuknięcie: słowo, a na początku wiersza cały poprzedni wiersz.
    fn back(&mut self) {
        let part = |r: &Row| !r.words.is_empty() && r.words.len() < r.word_count();
        if self.by_word && self.rows.get(self.cur).is_some_and(part) {
            let r = &mut self.rows[self.cur];
            r.words.pop();
            if r.words.is_empty() {
                r.time = None;
            }
            return;
        }
        // ostatni wiersz nie ma następnego, więc po stuknięciu kursor stoi na nim
        let last_done = self.cur + 1 == self.rows.len() && self.rows[self.cur].time.is_some();
        if !last_done {
            self.cur = self.cur.saturating_sub(1);
        }
        if let Some(r) = self.rows.get_mut(self.cur) {
            r.time = None;
            r.words.clear();
        }
    }

    fn nudge(&mut self, by: f64) {
        if let Some(r) = self.rows.get_mut(self.cur) {
            let shift = |t: &mut f64| *t = (*t + by).max(0.0);
            r.time.iter_mut().for_each(shift);
            r.words.iter_mut().for_each(shift);
        }
    }

    /// Czasy sprzed wyczyszczenia; false, gdy w edytorze jest już inny tekst.
    fn retime(&mut self, was: &[Row]) -> bool {
        let same = self.rows.iter().map(|r| &r.text).eq(was.iter().map(|r| &r.text));
        if same {
            self.rows = was.to_vec();
            self.cur = was.iter().position(|r| r.time.is_none()).unwrap_or(0);
        }
        same
    }

    fn sung(&self, t: f64) -> Option<usize> {
        let timed = self.rows.iter().enumerate();
        let before = timed.filter(|(_, r)| r.time.is_some_and(|at| at <= t));
        before.max_by(|a, b| a.1.time.unwrap_or(0.0).total_cmp(&b.1.time.unwrap_or(0.0))).map(|(i, _)| i)
    }
}

fn clock(t: f64) -> String {
    let ds = (t.max(0.0) * 10.0).round() as u64;
    format!("{}:{:02}.{}", ds / 600, ds / 10 % 60, ds % 10)
}

fn row_of(r: &Row) -> StudioRow {
    let done = match (r.time, r.words.len()) {
        (None, _) => 0,
        (Some(_), 0) => r.text.len(),
        (Some(_), n) => r.text.split_inclusive(' ').take(n).map(str::len).sum(),
    };
    let (done, left) = r.text.split_at(done);
    StudioRow {
        time: r.time.map(clock).unwrap_or_default().into(),
        done: done.into(),
        left: left.into(),
        right: r.right,
    }
}

fn show(w: &AppWindow) {
    let g = w.global::<Studio>();
    ST.with(|s| {
        let s = s.borrow();
        let rows: Vec<StudioRow> = s.rows.iter().map(row_of).collect();
        g.set_rows(ModelRc::new(VecModel::from(rows)));
        g.set_cur(s.cur as i32);
        g.set_words(s.by_word);
        let missing = s.rows.iter().filter(|r| r.time.is_none()).count();
        let left = match missing {
            0 => String::new(),
            n => tr("studioLeft").replace("{n}", &n.to_string()),
        };
        g.set_left(left.into());
    });
    tick(w);
}

/// Zegar, przycisk grania i wiersz, który słychać.
fn tick(w: &AppWindow) {
    let g = w.global::<Studio>();
    let snap = headless::shown_snapshot();
    let t = heard();
    g.set_playing(!snap.paused && snap.has_source && t.is_some());
    g.set_clock(t.map_or_else(|| tr("play"), clock).into());
    let sung = t.and_then(|t| ST.with(|s| s.borrow().sung(t)));
    g.set_sung(sung.map_or(-1, |i| i as i32));
    g.set_speed(format!("{:.0}%", na::playback_rate() * 100.0).into());
}

fn watch(w: &AppWindow, on: bool) {
    TICK.with(|t| match on {
        true => {
            let weak = w.as_weak();
            t.start(TimerMode::Repeated, Duration::from_millis(100), move || {
                if let Some(w) = weak.upgrade() {
                    tick(&w);
                }
            });
        }
        false => t.stop(),
    });
}

/// Otwiera edytor z tekstem utworu: własnym, tym z widoku albo ze szkicem sprzed zamknięcia.
pub fn open(w: &AppWindow, track: Value, shown: Vec<Row>) {
    let id = id_of(&track);
    if id.is_empty() {
        return;
    }
    if ST.with(|s| id_of(&s.borrow().track) == id && !s.borrow().rows.is_empty()) {
        return start(w, None);
    }
    let weak = w.as_weak();
    zp::rt::spawn_blocking(move || {
        let mine = studio::mine(&id);
        let _ = weak.upgrade_in_event_loop(move |w| {
            let kept = mine.is_some();
            let rows = mine.map_or(shown, |t| studio::from_text(&t));
            ST.with(|s| *s.borrow_mut() = St { track, rows, ..St::default() });
            start(&w, Some(kept));
        });
    });
}

fn start(w: &AppWindow, kept: Option<bool>) {
    let g = w.global::<Studio>();
    ST.with(|s| {
        let s = s.borrow();
        let text = |k: &str| s.track[k].as_str().unwrap_or("").to_string();
        g.set_title(format!("{} • {}", text("title"), text("artist")).into());
    });
    if let Some(kept) = kept {
        g.set_kept(kept);
    }
    g.set_timing(false);
    fill_text(w);
    g.set_open(true);
}

fn fill_text(w: &AppWindow) {
    let text = ST.with(|s| s.borrow().rows.iter().map(|r| r.text.as_str()).collect::<Vec<_>>().join("\n"));
    w.global::<Studio>().set_text(text.into());
}

/// Poprawki z pola tekstowego trafiają do wierszy dopiero przy zmianie kroku albo zapisie.
fn take_text(w: &AppWindow) {
    let g = w.global::<Studio>();
    if g.get_timing() {
        return;
    }
    let text = g.get_text();
    ST.with(|s| {
        let mut s = s.borrow_mut();
        s.rows = studio::retext(&s.rows, &text);
        s.cur = s.rows.iter().position(|r| r.time.is_none()).unwrap_or(0);
    });
}

fn close(w: &AppWindow) {
    take_text(w);
    watch(w, false);
    if let Some(rate) = ST.with(|s| s.borrow_mut().rate.take()) {
        crate::effects::set_rate(w, rate);
    }
    w.global::<Studio>().set_open(false);
}

fn command(cmd: &str, value: Option<f64>) {
    headless::api_command(&json!({ "cmd": cmd, "value": value }));
}

/// Gra od danej sekundy; gdy w tle poszedł już inny utwór, wraca do tego.
fn play_from(t: f64) {
    if heard().is_none() {
        let track = ST.with(|s| s.borrow().track.clone());
        return crate::play::tracks(&track, std::slice::from_ref(&track), None);
    }
    command("seek", Some(t.max(0.0)));
    if headless::shown_snapshot().paused {
        command("toggle", None);
    }
}

fn act(w: &AppWindow, what: &str) {
    match what {
        "close" => return close(w),
        "time" => {
            take_text(w);
            w.global::<Studio>().set_timing(true);
            watch(w, true);
        }
        "text" => {
            fill_text(w);
            w.global::<Studio>().set_timing(false);
            watch(w, false);
        }
        "tap" => {
            if let Some(t) = heard().filter(|_| !headless::shown_snapshot().paused) {
                ST.with(|s| s.borrow_mut().tap(t));
            }
        }
        "back" => ST.with(|s| s.borrow_mut().back()),
        "earlier" => ST.with(|s| s.borrow_mut().nudge(-NUDGE)),
        "later" => ST.with(|s| s.borrow_mut().nudge(NUDGE)),
        "words" => ST.with(|s| {
            let mut s = s.borrow_mut();
            s.by_word = !s.by_word;
        }),
        "side" => ST.with(|s| {
            let mut s = s.borrow_mut();
            let cur = s.cur;
            if let Some(r) = s.rows.get_mut(cur) {
                r.right = !r.right;
            }
        }),
        "clear" => clear(),
        "toggle" if heard().is_some() => command("toggle", None),
        "toggle" => play_from(0.0),
        "rewind" => play_from(heard().unwrap_or(0.0) - 3.0),
        "play-here" => {
            // bez własnego czasu gra od ostatniego wiersza, który go ma
            let t = ST.with(|s| {
                let s = s.borrow();
                s.rows[..(s.cur + 1).min(s.rows.len())].iter().rev().find_map(|r| r.time)
            });
            play_from(t.unwrap_or(0.0));
        }
        "speed" => {
            let now = na::playback_rate();
            let before = ST.with(|s| *s.borrow_mut().rate.get_or_insert(now));
            crate::effects::set_rate(w, if now > SLOW { SLOW } else { before.max(1.0) });
        }
        "save" => return save(w),
        "remove" => return remove(w),
        "import" => return import(w),
        "export" => return export(w),
        "share" => return share(w),
        _ => {}
    }
    show(w);
}

/// Czasy całej piosenki to kilka minut stukania, więc jedno kliknięcie obok musi dać się cofnąć.
fn clear() {
    let was = ST.with(|s| {
        let mut s = s.borrow_mut();
        s.cur = 0;
        let bare = |r: &Row| Row { time: None, words: Vec::new(), ..r.clone() };
        let bare = s.rows.iter().map(bare).collect();
        std::mem::replace(&mut s.rows, bare)
    });
    if was.iter().all(|r| r.time.is_none()) {
        return;
    }
    let text = tr("studioLeft").replace("{n}", &was.len().to_string());
    toast::push_action(&text, Tone::Info, 8000, &tr("undo"), move |w| {
        if ST.with(|s| s.borrow_mut().retime(&was)) {
            show(w);
        }
    });
}

/// Plik z tekstem upuszczony na okno: do otwartego edytora albo od razu do grającego utworu.
pub fn dropped(path: std::path::PathBuf) {
    let weak = WINDOW.with(|w| w.borrow().clone());
    let Some(w) = weak.upgrade() else { return };
    if w.global::<Studio>().get_open() {
        zp::rt::spawn_blocking(move || fill_from(&weak, &path));
        return;
    }
    let track = headless::current_track();
    if !track.is_object() {
        return toast::push(&tr("dropNothing"), Tone::Error);
    }
    zp::rt::spawn_blocking(move || {
        let id = id_of(&track);
        let before = studio::mine(&id).unwrap_or_default();
        let saved = studio::from_file(&path).ok_or("studioBadFile").and_then(|rows| {
            studio::keep(&id, &rows).map_err(|e| {
                zp::diag::warn(format!("[app] own lyrics: {e}"));
                "studioFailed"
            })
        });
        let _ = weak.upgrade_in_event_loop(move |w| {
            if let Err(why) = saved {
                return toast::push(&tr(why), Tone::Error);
            }
            crate::lyricsview::rewritten(&w, &track);
            let undo = move |w: &AppWindow| restore(w, track.clone(), before.clone());
            toast::push_action(&tr("studioSaved"), Tone::Success, 6000, &tr("undo"), undo);
        });
    });
}

fn keep(w: &AppWindow, rows: Vec<Row>, done: &'static str) {
    let (track, id) = ST.with(|s| (s.borrow().track.clone(), id_of(&s.borrow().track)));
    let weak = w.as_weak();
    zp::rt::spawn_blocking(move || {
        let gone = studio::mine(&id).filter(|_| rows.is_empty());
        let r = studio::keep(&id, &rows);
        let _ = weak.upgrade_in_event_loop(move |w| match r {
            Ok(()) => {
                ST.with(|s| s.borrow_mut().track = Value::Null);
                close(&w);
                crate::lyricsview::rewritten(&w, &track);
                let Some(text) = gone else { return toast::push(&tr(done), Tone::Success) };
                let undo = move |w: &AppWindow| restore(w, track.clone(), text.clone());
                toast::push_action(&tr(done), Tone::Success, 6000, &tr("undo"), undo);
            }
            Err(e) => {
                zp::diag::warn(format!("[app] own lyrics: {e}"));
                toast::push(&tr("studioFailed"), Tone::Error);
            }
        });
    });
}

fn restore(w: &AppWindow, track: Value, text: String) {
    let weak = w.as_weak();
    zp::rt::spawn_blocking(move || {
        let r = studio::keep(&id_of(&track), &studio::from_text(&text));
        let _ = weak.upgrade_in_event_loop(move |w| match r {
            Ok(()) => crate::lyricsview::rewritten(&w, &track),
            Err(e) => {
                zp::diag::warn(format!("[app] own lyrics: {e}"));
                toast::push(&tr("studioFailed"), Tone::Error);
            }
        });
    });
}

fn save(w: &AppWindow) {
    take_text(w);
    keep(w, ST.with(|s| s.borrow().rows.clone()), "studioSaved");
}

fn remove(w: &AppWindow) {
    keep(w, Vec::new(), "studioRemoved");
}

fn import(w: &AppWindow) {
    let weak = w.as_weak();
    zp::rt::spawn_blocking(move || {
        let Some(path) = zp::pick_file_blocking("LRC, TTML, TXT", &["lrc", "ttml", "xml", "txt"]) else {
            return;
        };
        fill_from(&weak, &path);
    });
}

fn fill_from(weak: &slint::Weak<AppWindow>, path: &std::path::Path) {
    let rows = studio::from_file(path);
    let _ = weak.upgrade_in_event_loop(move |w| match rows {
        Some(rows) => {
            ST.with(|s| s.borrow_mut().rows = rows);
            fill_text(&w);
        }
        None => toast::push(&tr("studioBadFile"), Tone::Error),
    });
}

fn export(w: &AppWindow) {
    let weak = w.as_weak();
    let (name, text) = ST.with(|s| {
        let s = s.borrow();
        let text = |k: &str| s.track[k].as_str().unwrap_or("").to_string();
        (format!("{} - {}", text("artist"), text("title")), studio::to_text(&s.rows))
    });
    zp::rt::spawn_blocking(move || {
        let done = zp::save_text_as("lrc", &name, &text);
        let _ = weak.upgrade_in_event_loop(move |_| match done {
            Ok(Some(path)) => toast::push(&path, Tone::Success),
            Ok(None) => {}
            Err(e) => {
                zp::diag::warn(format!("[app] lrc export: {e}"));
                toast::push(&tr("studioFailed"), Tone::Error);
            }
        });
    });
}

fn share(w: &AppWindow) {
    let ask = crate::library::Ask {
        title: tr("studioShare"),
        text: tr("studioShareAsk"),
        ok: tr("studioShareOk"),
        ..Default::default()
    };
    crate::library::ask(w, ask, |w, which| {
        if which != 1 {
            return;
        }
        let (track, rows) = ST.with(|s| (s.borrow().track.clone(), s.borrow().rows.clone()));
        w.global::<Studio>().set_busy(true);
        let weak = w.as_weak();
        zp::rt::spawn(async move {
            let r = studio::publish(&track, &rows).await;
            let _ = weak.upgrade_in_event_loop(move |w| {
                w.global::<Studio>().set_busy(false);
                match r {
                    Ok(()) => toast::push(&tr("studioShared"), Tone::Success),
                    Err(e) => {
                        zp::diag::warn(format!("[app] lrclib: {e}"));
                        toast::push(&tr("studioFailed"), Tone::Error);
                    }
                }
            });
        });
    });
}

pub fn install(w: &AppWindow) {
    WINDOW.with(|c| *c.borrow_mut() = w.as_weak());
    let g = w.global::<Studio>();
    let weak = w.as_weak();
    g.on_act(move |what| {
        if let Some(w) = weak.upgrade() {
            act(&w, &what);
        }
    });
    let weak = w.as_weak();
    g.on_choose(move |i| {
        let Some(w) = weak.upgrade() else { return };
        ST.with(|s| {
            let mut s = s.borrow_mut();
            s.cur = (i.max(0) as usize).min(s.rows.len().saturating_sub(1));
        });
        w.global::<Studio>().set_cur(ST.with(|s| s.borrow().cur) as i32);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn st(by_word: bool) -> St {
        St {
            rows: studio::from_text("Raz dwa\nTrzy\nCztery pięć"),
            by_word,
            ..St::default()
        }
    }

    #[test]
    fn taps_time_the_lines_one_after_another() {
        let mut s = st(false);
        for t in [1.0, 2.0, 3.0] {
            s.tap(t);
        }
        let times: Vec<_> = s.rows.iter().map(|r| r.time).collect();
        assert_eq!(times, [Some(1.0), Some(2.0), Some(3.0)]);
        assert_eq!((s.cur, s.sung(2.5), s.sung(0.5)), (2, Some(1), None));
        s.back();
        assert_eq!((s.cur, s.rows[2].time), (2, None));
        s.back();
        assert_eq!((s.cur, s.rows[1].time), (1, None));
    }

    #[test]
    fn cleared_times_come_back_only_to_the_same_words() {
        let mut s = st(false);
        s.tap(1.0);
        let was = s.rows.clone();
        s.rows[0].time = None;
        assert!(s.retime(&was) && s.rows[0].time == Some(1.0) && s.cur == 1);
        s.rows[0].text = "Inny".into();
        assert!(!s.retime(&was));
    }

    #[test]
    fn taps_time_every_word() {
        let mut s = st(true);
        for t in [1.0, 1.5, 2.0, 3.0] {
            s.tap(t);
        }
        assert_eq!(s.rows[0].words, [1.0, 1.5]);
        assert_eq!((s.rows[1].words.as_slice(), s.cur), (&[2.0][..], 2));
        let r = row_of(&s.rows[2]);
        assert_eq!((r.done.as_str(), r.left.as_str()), ("Cztery ", "pięć"));
        s.back();
        assert_eq!(s.rows[2].time, None);
        s.nudge(1.0);
        assert_eq!(s.rows[2].time, None);
    }
}
