#[cfg(windows)]
pub mod gpu_player;
#[cfg(any(not(windows), test))]
#[cfg_attr(windows, allow(dead_code))]
mod software_decoder;

use crate::ui::{AppWindow, Nav, Playing};
use serde_json::Value;
use slint::ComponentHandle;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};
use zenith_player_lib::native_audio as na;
use zenith_player_lib::native_audio::headless;
use zenith_player_lib::{self as zp};

const HEIGHTS: [u32; 8] = [240, 360, 480, 720, 1080, 1440, 2160, 4320];
const SOFT: u32 = 720;
pub const TOP_KEY: &str = "zenith_video_height";
pub const TOP: &str = "360";
const LOOP_S: f64 = 8.0;

pub fn loop_start(heat: &[(f64, f64)], d: f64) -> f64 {
    let from = (d * 0.1).min(12.0);
    let to = (d - 12.0 - LOOP_S).max(from);
    let best = heat.iter().filter(|(t, _)| (from..=to).contains(t)).rev().max_by(|a, b| a.1.total_cmp(&b.1));
    best.map_or(to.min(d * 0.35), |b| b.0)
}

const SWAP: &str = "zenith_video_song";

#[derive(Default)]
pub(crate) struct St {
    wanted: String,
    no_picture: String,
    swap: Option<(String, Value)>,
    asked: String,
    no_loop: String,
    shown: bool,
    pub(crate) area: [f32; 5],
    gen: u64,
    file: Option<(String, u32, PathBuf)>,
    heat: Vec<(f64, f64)>,
    height: u32,
    low: (String, u32),
}

thread_local! {
    pub(crate) static ST: Box<RefCell<St>> = Box::default();
    static MAIN: RefCell<slint::Weak<AppWindow>> = RefCell::default();
    static TRASH: RefCell<Vec<PathBuf>> = const { RefCell::new(Vec::new()) };
}

fn discard(path: PathBuf) {
    if std::fs::remove_file(&path).is_err() && path.exists() {
        TRASH.with(|t| t.borrow_mut().push(path));
    }
}

fn tr(key: &str) -> String {
    zp::i18n::current().get(key).to_string()
}

pub(crate) fn window() -> Option<AppWindow> {
    MAIN.with(|m| m.borrow().upgrade())
}

pub(crate) fn extra(height: u32) -> Option<(u32, &'static str)> {
    match height {
        2160 => Some((45, "400 MB")),
        4320 => Some((65, "2.6 GB")),
        _ => None,
    }
}

pub(crate) fn label(height: u32) -> String {
    match height {
        2160 => "4K".into(),
        4320 => "8K".into(),
        h => format!("{h}p"),
    }
}

pub(crate) fn top_height() -> u32 {
    let top = zp::prefs::value(TOP_KEY).and_then(|v| v.parse().ok()).filter(|h| HEIGHTS.contains(h)).unwrap_or(360);
    let top = top.min(zp::max_video_height());
    if cfg!(windows) { top } else { top.min(SOFT) }
}

fn below(h: u32) -> u32 {
    match h > SOFT {
        true => HEIGHTS.iter().copied().rev().find(|x| *x < h).unwrap_or(360),
        false => 360,
    }
}

fn plugin_on() -> bool {
    crate::settings::plugin_on("music-video")
}

fn loop_on() -> bool {
    !plugin_on() && crate::settings::plugin_on("animated-cover") && crate::player::now_playing::layout() != "poster"
}

pub fn video_height(px: f64) -> u32 {
    HEIGHTS.iter().copied().find(|h| *h as f64 >= px * 0.9).unwrap_or(HEIGHTS[HEIGHTS.len() - 1])
}

fn video_dir() -> PathBuf {
    zp::host::cache_dir().map_or_else(|_| std::env::temp_dir(), |d| d.join("video"))
}

fn temp_path(gen: u64) -> PathBuf {
    video_dir().join(format!("zenith-video-{}-{gen}.mp4", std::process::id()))
}

pub fn install(w: &AppWindow) {
    MAIN.with(|m| *m.borrow_mut() = w.as_weak());
    let _ = std::fs::create_dir_all(video_dir());
    if let Ok(dir) = std::fs::read_dir(video_dir()) {
        for e in dir.flatten().filter(|e| e.file_name().to_string_lossy().starts_with("zenith-video-")) {
            let _ = std::fs::remove_file(e.path());
        }
    }
    let p = w.global::<Playing>();
    p.on_video_area(|x, y, wd, h, r| {
        ST.with(|s| s.borrow_mut().area = [x, y, wd, h, r]);
        imp::place();
    });
}

pub fn place() {
    imp::place();
}

fn track() -> Value {
    headless::current_track()
}

pub fn choose(video: bool) {
    let cur = track();
    let id = cur["id"].as_str().unwrap_or("").to_string();
    if id.is_empty() {
        return;
    }
    if video {
        if ST.with(|s| plugin_on() && s.borrow().shown || s.borrow().wanted == id) {
            return;
        }
        if !plugin_on() {
            crate::settings::set_plugin_on("music-video", true);
        }
        let no_pic = ST.with(|s| {
            let mut s = s.borrow_mut();
            s.wanted = id.clone();
            s.asked.clear();
            s.no_picture == id
        });
        if no_pic {
            find_twin(cur);
        }
    } else {
        crate::settings::set_plugin_on("music-video", false);
        let back = ST.with(|s| {
            let mut s = s.borrow_mut();
            s.wanted.clear();
            s.swap.take()
        });
        let back = back.or_else(|| serde_json::from_str(&zp::prefs::value(SWAP)?).ok());
        if let Some((_, song)) = back.filter(|(v, _)| *v == id) {
            swap_version(song);
        }
    }
    sync();
}

fn swap_version(to: Value) {
    let snap = headless::shown_snapshot();
    let d = snap.d.or_else(|| track()["durationSec"].as_f64()).unwrap_or(0.0);
    let same = to["durationSec"].as_f64().is_some_and(|x| (x - d).abs() <= 3.0);
    headless::swap_current(to, if same { headless::shown_position(&snap) } else { 0.0 });
}

fn find_twin(song: Value) {
    let s = |k: &str| song[k].as_str().unwrap_or("").to_string();
    let (id, title, artist) = (s("id"), s("title"), s("artist"));
    let task = zp::rt::spawn(zp::innertube::video_twin_native(id.clone(), title, artist));
    let _ = slint::spawn_local(async move {
        let got = task.await.ok().and_then(Result::ok).flatten();
        if track()["id"].as_str() != Some(id.as_str()) || ST.with(|s| s.borrow().wanted != id) {
            return;
        }
        let Some(video) = got else {
            ST.with(|s| s.borrow_mut().wanted.clear());
            crate::notifications::toast::push(&tr("noMusicVideo"), crate::notifications::toast::Tone::Info);
            sync();
            return;
        };
        let vid = video["id"].as_str().unwrap_or("").to_string();
        ST.with(|s| {
            let mut s = s.borrow_mut();
            s.swap = Some((vid.clone(), song.clone()));
            s.wanted.clone_from(&vid);
        });
        zp::prefs::put_later(SWAP, serde_json::json!([vid, song]).to_string());
        swap_version(video);
    });
}

fn no_picture(id: &str) {
    let cur = track();
    let wanted = ST.with(|s| {
        let mut s = s.borrow_mut();
        s.no_picture = id.to_string();
        s.wanted == id
    });
    if cur["id"].as_str() != Some(id) || !wanted {
        return;
    }
    let found_before = ST.with(|s| s.borrow().swap.as_ref().is_some_and(|(v, _)| v == id));
    if found_before {
        ST.with(|s| s.borrow_mut().wanted.clear());
        crate::notifications::toast::push(&tr("noMusicVideo"), crate::notifications::toast::Tone::Info);
    } else {
        find_twin(cur);
    }
}

async fn find_loop(song: Value, height: u32, path: PathBuf) -> Result<Option<Vec<(f64, f64)>>, String> {
    let s = |k: &str| song[k].as_str().unwrap_or("").to_string();
    let mut id = s("id");
    if !zp::stream::zvideo_file(id.clone(), height, true, path.clone()).await? {
        let twin = zp::innertube::video_twin_native(id, s("title"), s("artist")).await?;
        let Some(vid) = twin.as_ref().and_then(|t| t["id"].as_str()) else { return Ok(None) };
        id = vid.to_string();
        if !zp::stream::zvideo_file(id.clone(), height, true, path).await? {
            return Ok(None);
        }
    }
    Ok(Some(zp::chapters::track_marks(id).await.map(|m| m.heat).unwrap_or_default()))
}

fn none(key: &str) {
    match key.strip_prefix('~') {
        Some(id) => ST.with(|s| s.borrow_mut().no_loop = id.to_string()),
        None => no_picture(key),
    }
}

fn set_shown(on: bool) {
    let changed = ST.with(|s| std::mem::replace(&mut s.borrow_mut().shown, on) != on);
    if changed {
        paint();
        let settle = Duration::from_millis(if on { 420 } else { 0 });
        slint::Timer::single_shot(settle, || {
            let shown = ST.with(|s| s.borrow().shown);
            if let Some(w) = window() {
                w.global::<Playing>().set_covered(shown);
            }
        });
    }
}

fn paint() {
    let Some(w) = window() else { return };
    let p = w.global::<Playing>();
    let id = track()["id"].as_str().unwrap_or("").to_string();
    let (shown, wanted) = ST.with(|s| (s.borrow().shown, s.borrow().wanted == id && !id.is_empty()));
    let on = plugin_on();
    p.set_video_shown(on && shown);
    p.set_video_mode(on && (shown || wanted));
    p.set_cover_loop(loop_on() && ST.with(|s| s.borrow().asked.starts_with('~')));
}

pub fn sync() {
    let Some(w) = window() else { return };
    TRASH.with(|t| t.borrow_mut().retain(|p| std::fs::remove_file(p).is_err() && p.exists()));
    let cur = track();
    let id = cur["id"].as_str().unwrap_or("").to_string();
    let snap = headless::shown_snapshot();
    let on_player = w.global::<Nav>().get_tab() == "player";
    let casting = zp::cast_live().is_some();
    let looping = loop_on();
    let key = if looping { format!("~{id}") } else { id.clone() };
    let want = (looping || plugin_on())
        && crate::player::now_playing::video_id(&id)
        && on_player
        && crate::engine::visible()
        && !casting;
    if !want || ST.with(|s| if looping { s.borrow().no_loop == id } else { s.borrow().no_picture == id }) {
        imp::stop();
        ST.with(|s| {
            let mut s = s.borrow_mut();
            s.asked.clear();
            s.gen += 1;
        });
        set_shown(false);
        paint();
        return;
    }
    let wanted = !looping && ST.with(|s| s.borrow().wanted == id);
    let cinema = !looping && crate::player::cinema_mode::on();
    let top = ST.with(|s| match &s.borrow().low {
        (id, h) if *id == key => top_height().min(*h),
        _ => top_height(),
    });
    let px = (w.global::<Playing>().get_video_tile_h() * w.window().scale_factor()) as f64;
    let height = if cinema { top } else { video_height(px).min(top) };
    let (same, have) = ST.with(|s| (s.borrow().asked == key, s.borrow().height));
    let other = same && (have == 0 || cinema && have < height || have > SOFT.max(height));
    if !same || other {
        if !other {
            imp::stop();
            ST.with(|s| s.borrow_mut().gen += 1);
            set_shown(false);
        }
        let worse = other && have <= SOFT && height <= SOFT;
        let stale = ST.with(|s| s.borrow_mut().file.take_if(|(f, ..)| *f != key || worse));
        if let Some((.., path)) = stale {
            discard(path);
        }
        let ready = height <= SOFT && ST.with(|s| s.borrow().file.is_some());
        if !wanted && !ready && (snap.paused || snap.t < 4.0) {
            paint();
            return;
        }
        let gen = ST.with(|s| {
            let mut s = s.borrow_mut();
            s.asked = key.clone();
            s.gen += 1;
            s.gen
        });
        if let Some((_, h, path)) = ST.with(|s| s.borrow().file.clone()).filter(|_| ready) {
            ST.with(|s| s.borrow_mut().height = h);
            imp::start(gen, &path.to_string_lossy(), looping.then(|| ST.with(|s| s.borrow().heat.clone())));
            paint();
            return;
        }
        ST.with(|s| s.borrow_mut().height = height);
        if height > SOFT {
            on_card(gen, id, height);
            paint();
            return;
        }
        let path = temp_path(gen);
        let to = path.clone();
        let task = zp::rt::spawn(async move {
            if looping {
                return find_loop(cur, height, to).await;
            }
            let got = zp::stream::zvideo_file(id, height, false, to).await?;
            Ok(got.then(Vec::new))
        });
        let _ = slint::spawn_local(async move {
            let got = task.await.map_err(|e| e.to_string()).and_then(|r| r);
            if ST.with(|s| s.borrow().gen != gen) || !matches!(got, Ok(Some(_))) {
                discard(path.clone());
            }
            if ST.with(|s| s.borrow().gen != gen) {
                return;
            }
            match got {
                Ok(Some(heat)) => {
                    imp::start(gen, &path.to_string_lossy(), looping.then(|| heat.clone()));
                    ST.with(|s| {
                        let mut s = s.borrow_mut();
                        (s.file, s.heat) = (Some((key, height, path)), heat);
                    });
                }
                Ok(None) => none(&key),
                Err(e) => {
                    zp::diag::warn(format!("[app] video: {e}"));
                    let wanted = ST.with(|s| std::mem::take(&mut s.borrow_mut().wanted));
                    if wanted == key {
                        crate::notifications::toast::push(zp::i18n::current().get("loadFailed"), crate::notifications::toast::Tone::Error);
                    }
                    paint();
                }
            }
        });
        paint();
        return;
    }
    imp::place();
    paint();
}

fn on_card(gen: u64, id: String, height: u32) {
    let task = zp::rt::spawn(zp::stream::zvideo_stream(id, height, false));
    let _ = slint::spawn_local(async move {
        let got = task.await.map_err(|e| e.to_string()).and_then(|r| r);
        if ST.with(|s| s.borrow().gen != gen) {
            return;
        }
        match got {
            Ok(Some(url)) => imp::card(gen, url),
            r => {
                if let Err(e) = r {
                    zp::diag::warn(format!("[app] video: {e}"));
                }
                settle_for(gen, SOFT);
            }
        }
    });
}

fn settle_for(gen: u64, height: u32) {
    let playing = imp::give_up(gen);
    ST.with(|s| {
        let mut s = s.borrow_mut();
        s.low = (s.asked.clone(), height);
        s.height = 0;
        if !playing {
            s.asked.clear();
        }
    });
    if !playing {
        set_shown(false);
    }
    paint();
}

pub(crate) fn on_event(gen: u64, ev: Ev) {
    if ST.with(|s| s.borrow().gen != gen) {
        return;
    }
    match ev {
        Ev::Playing => {
            set_shown(true);
            imp::place();
        }
        Ev::Failed => {
            let (key, height) = ST.with(|s| (s.borrow().asked.clone(), s.borrow().height));
            imp::stop();
            set_shown(false);
            if height > 360 {
                let file = ST.with(|s| {
                    let mut s = s.borrow_mut();
                    s.asked.clear();
                    s.low = (key, 360);
                    s.file.take()
                });
                if let Some((.., path)) = file {
                    discard(path);
                }
            } else {
                none(&key);
            }
            paint();
        }
        #[cfg(windows)]
        Ev::OtherCodec => {
            let (key, height) = ST.with(|s| (s.borrow().asked.clone(), s.borrow().height));
            on_card(gen, key.trim_start_matches('~').to_string(), height);
        }
        Ev::Dropped(real) => {
            let (from, to) = lighter(ST.with(|s| s.borrow().height), real);
            if from > SOFT {
                too_heavy(from, to);
            }
            settle_for(gen, to);
        }
    }
}

fn lighter(asked: u32, real: u32) -> (u32, u32) {
    if real == 0 {
        return (asked, SOFT);
    }
    let from = HEIGHTS.iter().copied().find(|h| *h >= real).unwrap_or(asked).min(asked);
    (from, if from > SOFT { below(from) } else { SOFT })
}

pub(crate) enum Ev {
    Playing,
    Failed,
    #[cfg(windows)]
    OtherCodec,
    Dropped(u32),
}

fn too_heavy(from: u32, to: u32) {
    thread_local! {
        static TOLD: RefCell<Vec<u32>> = const { RefCell::new(Vec::new()) };
    }
    if !TOLD.with_borrow(|t| t.contains(&from)) {
        TOLD.with_borrow_mut(|t| t.push(from));
        let text = tr("videoTooHeavy").replace("{from}", &label(from)).replace("{to}", &label(to));
        crate::notifications::toast::push(&text, crate::notifications::toast::Tone::Info);
    }
}

pub(crate) const TOO_SLOW: &str = "too slow";

#[derive(Clone, Copy)]
pub(crate) struct Tick {
    pub t: f64,
    pub paused: bool,
    pub rate: f64,
}

pub(crate) fn clock() -> Tick {
    let s = headless::shown_snapshot();
    Tick { t: s.t, paused: s.paused, rate: na::playback_rate().max(0.25) }
}

const LATE: f64 = 0.1;
const SEEK_GAP: f64 = 2.0;
const AHEAD: f64 = 0.5;
const STEP: f64 = 0.01;
const LEAD: f64 = 1.5;
const SKIP: f64 = 5.2 + LEAD;

pub(crate) const CONTAIN: u64 = 1 << 63;

thread_local! {
    pub(crate) static LOOPS: Cell<bool> = const { Cell::new(false) };
}

pub(crate) fn frame_size() -> Option<(i32, i32, f32)> {
    let k = window()?.window().scale_factor();
    let [_, _, wd, h, _] = ST.with(|s| s.borrow().area);
    let (pw, ph) = ((wd * k).round() as i32, (h * k).round() as i32);
    (pw > 0 && ph > 0).then_some((pw, ph, k))
}

pub(crate) fn pack(w: i32, h: i32) -> u64 {
    let fit = if crate::player::cinema_mode::on() && !LOOPS.get() { CONTAIN } else { 0 };
    fit | (w as u64) << 32 | h as u64
}

pub(crate) type Part = (usize, usize, usize, usize);

pub(crate) enum Next<P> {
    Pic(f64, P),
    Nothing,
    End,
}

pub(crate) trait Film {
    type Pic;
    const PICKY: bool = false;
    fn next(&mut self) -> Result<Next<Self::Pic>, String>;
    fn seek(&mut self, t: f64) -> Result<(), String>;
    fn secs(&mut self) -> Result<f64, String>;
    fn heavy(&self) -> bool {
        false
    }
    fn shown(&self) -> Part;
    fn pixels(&self, _pic: &Self::Pic, _part: Part, _out: &mut [u32]) -> Result<bool, String> {
        Ok(false)
    }
}

#[derive(Debug, PartialEq)]
enum Late {
    Wait,
    Skip,
    Slow,
}

#[derive(Default)]
struct Lag {
    from: Option<(f64, f64, f64)>,
    skips: u32,
    last: f64,
    heavy: bool,
}

impl Lag {
    fn late(&mut self, now: f64, t: f64, by: f64, rate: f64) -> Late {
        self.last = now;
        if self.heavy && self.skips == 0 && by > 0.5 {
            self.skips = 1;
            return Late::Skip;
        }
        let (begun, at, first) = self.from.get_or_insert((now, now, t));
        if now - *begun < 1.0 {
            (*at, *first) = (now, t);
        }
        if now - *at < 1.5 {
            return Late::Wait;
        }
        let gain = (t - *first) / (now - *at) - rate;
        if gain < 0.1 * rate {
            return if now - *at < 3.0 { Late::Wait } else { Late::Slow };
        }
        if by / gain < 3.0 {
            return Late::Wait;
        }
        self.from = None;
        self.skips += 1;
        if self.skips > 1 { Late::Slow } else { Late::Skip }
    }

    fn stalled(&mut self, now: f64) -> bool {
        (self.from, self.last) = (None, now);
        self.skips += 1;
        self.skips < 4
    }

    fn shown(&mut self, now: f64) {
        self.from = None;
        if now - self.last > 20.0 {
            self.skips = 0;
        }
    }
}

struct Cycle {
    from: f64,
    at: f64,
    seen: Instant,
    begun: bool,
}

impl Cycle {
    fn now(&mut self, paused: bool) -> f64 {
        let dt = self.seen.elapsed().as_secs_f64();
        self.seen = Instant::now();
        if self.begun && !paused {
            self.at = (self.at + dt) % LOOP_S;
        }
        self.from + self.at
    }
}

pub(crate) fn play<F: Film>(
    film: &mut F,
    heat: Option<Vec<(f64, f64)>>,
    clock: &dyn Fn() -> Tick,
    stop: &AtomicBool,
    size: &AtomicU64,
    queued: &AtomicBool,
    mut draw: impl FnMut(&F, &F::Pic, Part) -> Result<(), String>,
) -> Result<(), String> {
    let mut cycle = None;
    if let Some(heat) = heat {
        let from = loop_start(&heat, film.secs()?);
        film.seek(from)?;
        cycle = Some(Cycle { from, at: 0.0, seen: Instant::now(), begun: false });
    }
    let mut pending: Option<(f64, F::Pic)> = None;
    let mut last = 0.0;
    let mut aimed: Option<f64> = None;
    let mut held: Option<(F::Pic, Part)> = None;
    let begun = Instant::now();
    let goal = |a: f64, paused: bool| if F::PICKY && !paused { a + LEAD } else { a };
    let new_lag = |film: &F| Lag { heavy: film.heavy(), ..Lag::default() };
    let (mut lag, mut moved, mut seen) = (new_lag(film), false, None::<(f64, f64)>);
    if F::PICKY {
        let c = clock();
        film.seek(goal(c.t, c.paused))?;
        aimed = Some(goal(c.t, c.paused));
        last = c.t;
        seen = Some((begun.elapsed().as_secs_f64(), clock().t));
    }
    while !stop.load(Ordering::Relaxed) {
        let snap = clock();
        let a = cycle.as_mut().map_or(snap.t, |c| c.now(snap.paused));
        let now = begun.elapsed().as_secs_f64();
        let jumped = seen.is_none_or(|(at, was)| {
            let went = a - was;
            went < -AHEAD || went > (now - at) * snap.rate + AHEAD
        });
        seen = Some((now, a));
        if jumped {
            (lag, moved) = (new_lag(film), true);
        }
        let Some(t) = pending.as_ref().map(|p| p.0) else {
            match film.next()? {
                Next::Pic(t, pic) => {
                    last = t;
                    pending = Some((t, pic));
                    if let Some(c) = cycle.as_mut().filter(|c| !c.begun) {
                        *c = Cycle { from: last, at: 0.0, seen: Instant::now(), begun: true };
                    }
                }
                Next::End if a < last - AHEAD => {
                    film.seek(a)?;
                    aimed = Some(a);
                    last = a;
                }
                Next::End => std::thread::sleep(Duration::from_millis(100)),
                Next::Nothing => std::thread::sleep(Duration::from_millis(5)),
            }
            continue;
        };
        let behind = a - t > SEEK_GAP && aimed.is_none_or(|x| a - x > SEEK_GAP);
        let astray = if F::PICKY && aimed.is_some() { moved } else { behind || t - a > AHEAD };
        if astray {
            if F::PICKY && behind && !moved && !lag.stalled(now) {
                return Err(TOO_SLOW.into());
            }
            film.seek(goal(a, snap.paused))?;
            aimed = Some(goal(a, snap.paused));
            last = a;
            pending = None;
            moved = false;
            continue;
        }
        if t > a + STEP {
            if let Some((pic, part)) = held.as_mut().filter(|_| snap.paused && !queued.load(Ordering::Acquire)) {
                let now = fit(film.shown(), size.load(Ordering::Relaxed));
                if now != *part {
                    draw(film, pic, now)?;
                    *part = now;
                }
            }
            let wait = if snap.paused { 0.1 } else { ((t - a) / snap.rate).min(0.05) };
            std::thread::sleep(Duration::from_secs_f64(wait));
            continue;
        }
        let Some((_, pic)) = pending.take() else { continue };
        if a - t > LATE {
            if F::PICKY && !snap.paused {
                match lag.late(now, t, a - t, snap.rate) {
                    Late::Wait => {}
                    Late::Slow => return Err(TOO_SLOW.into()),
                    Late::Skip => {
                        film.seek(a + SKIP)?;
                        aimed = Some(a + SKIP);
                        moved = false;
                    }
                }
            }
            continue;
        }
        aimed = None;
        lag.shown(now);
        if queued.load(Ordering::Acquire) {
            continue;
        }
        let part = fit(film.shown(), size.load(Ordering::Relaxed));
        draw(film, &pic, part)?;
        held = Some((pic, part));
    }
    Ok(())
}

fn fit(shown: Part, packed: u64) -> Part {
    let target = match ((packed >> 32 & 0x7fff_ffff) as usize, (packed & 0xffff_ffff) as usize) {
        _ if packed & CONTAIN != 0 => None,
        (0, _) | (_, 0) => None,
        s => Some(s),
    };
    crop(shown, target)
}

pub(crate) fn matrix(hd: bool, full: bool) -> [i32; 6] {
    let (kr, kb) = if hd { (0.2126, 0.0722) } else { (0.299, 0.114) };
    let kg = 1.0 - kr - kb;
    let (ys, cs, y0) = if full { (1.0, 1.0, 0) } else { (255.0 / 219.0, 255.0 / 224.0, 16) };
    let q = |v: f64| (v * 4096.0).round() as i32;
    [
        q(ys),
        q(2.0 * (1.0 - kr) * cs),
        q(2.0 * kb * (1.0 - kb) / kg * cs),
        q(2.0 * kr * (1.0 - kr) / kg * cs),
        q(2.0 * (1.0 - kb) * cs),
        y0,
    ]
}

#[inline(always)]
pub(crate) fn bgra(y: u8, u: u8, v: u8, m: &[i32; 6]) -> u32 {
    let (y, u, v) = ((y as i32 - m[5]) * m[0], u as i32 - 128, v as i32 - 128);
    let ch = |x: i32| ((x + 2048) >> 12).clamp(0, 255) as u32;
    let (r, g, b) = (ch(y + m[1] * v), ch(y - m[2] * u - m[3] * v), ch(y + m[4] * u));
    0xff00_0000 | r << 16 | g << 8 | b
}

type Row = unsafe fn(&mut [u32], &[u8], &[u8], usize, &[i32; 6]);

#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn nv12() -> Row {
    #[cfg(target_arch = "x86_64")]
    if std::arch::is_x86_feature_detected!("avx2") {
        return row_avx2;
    }
    row
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
fn row_avx2(out: &mut [u32], luma: &[u8], chroma: &[u8], left: usize, m: &[i32; 6]) {
    row(out, luma, chroma, left, m);
}

#[inline(always)]
fn row(out: &mut [u32], luma: &[u8], chroma: &[u8], left: usize, m: &[i32; 6]) {
    let m = *m;
    let left = left.min(out.len());
    for (o, y) in out.iter_mut().zip(luma).take(left) {
        *o = bgra(*y, chroma[0], chroma[1], &m);
    }
    let (luma, chroma) = (&luma[left..], &chroma[2 * left..]);
    let (pairs, last) = out[left..].as_chunks_mut::<2>();
    let n = pairs.len();
    let (ys, uvs) = (&luma.as_chunks::<2>().0[..n], &chroma.as_chunks::<2>().0[..n]);
    for i in 0..n {
        let ([a, b], [u, v]) = (ys[i], uvs[i]);
        pairs[i] = [bgra(a, u, v, &m), bgra(b, u, v, &m)];
    }
    if let [o] = last {
        *o = bgra(luma[2 * n], chroma[2 * n], chroma[2 * n + 1], &m);
    }
}

pub(crate) fn crop(
    (sx, sy, vw, vh): Part,
    target: Option<(usize, usize)>,
) -> Part {
    let Some((w, h)) = target else { return (sx, sy, vw, vh) };
    let (cw, ch) = if vw * h > vh * w { ((vh * w / h).max(1), vh) } else { (vw, (vw * h / w).max(1)) };
    (sx + (vw - cw) / 2, sy + (vh - ch) / 2, cw, ch)
}

#[cfg(windows)]
mod imp {
    use super::{clock, frame_size, matrix, nv12, on_event, pack, play, window, Ev, Film, Next, Part, CONTAIN, LOOPS, ST};
    use crate::graphics::layers::motion::{Ease, Step};
    use crate::graphics::layers::windows::{Compositor, Node};
    use slint::ComponentHandle;
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
    use std::sync::{Arc, Mutex};
    use windows::core::{w, Interface, Result, GUID, HSTRING};
    use windows::Win32::Foundation::{COLORREF, HWND, POINT, SIZE};
    use windows::Win32::Graphics::Gdi::{
        CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO,
        BITMAPINFOHEADER, BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ,
    };
    use windows::Win32::Media::MediaFoundation::*;
    use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
    use windows::Win32::System::LibraryLoader::LoadLibraryW;
    use windows::Win32::System::Variant::{VARIANT, VT_I4, VT_I8};
    use windows::Win32::UI::WindowsAndMessaging::{UpdateLayeredWindow, ULW_ALPHA};
    struct Live {
        gen: u64,
        stop: Arc<AtomicBool>,
        size: Arc<AtomicU64>,
        comp: Rc<Compositor>,
        node: Option<Node>,
        to: Arc<Mutex<Option<isize>>>,
        last: Option<Node>,
        frame: (i32, i32),
        on: bool,
        placed: Option<([f32; 6], bool)>,
    }

    impl Drop for Live {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Relaxed);
            *self.to.lock().unwrap_or_else(|p| p.into_inner()) = None;
            (self.node, self.last) = (None, None);
            let _ = self.comp.commit();
        }
    }

    thread_local! {
        static V: RefCell<Option<Live>> = const { RefCell::new(None) };
        static NEXT: RefCell<Option<Live>> = const { RefCell::new(None) };
    }

    fn compositor() -> Option<Rc<Compositor>> {
        let comp = window().and_then(|w| crate::window::native_frame::hwnd_of(&w)).map(crate::graphics::layers::windows::shared)?;
        comp.inspect_err(|e| zenith_player_lib::diag::warn(format!("[app] video: {e}"))).ok()
    }

    pub fn card(gen: u64, url: String) {
        let Some(comp) = compositor() else { return };
        let made = comp.surface().and_then(|(s, n)| n.set_opacity(0.0).map(|()| (s, n)));
        let (surface, node) = match made {
            Ok(m) => m,
            Err(e) => {
                zenith_player_lib::diag::warn(format!("[app] video: {e}"));
                return on_event(gen, Ev::Dropped(0));
            }
        };
        let stop = Arc::new(AtomicBool::new(false));
        let (s, real) = (stop.clone(), Arc::new(AtomicU32::new(0)));
        let spawned = std::thread::Builder::new().name("zenith-video".into()).spawn(move || {
            let shown = move |w, h| {
                let _ = slint::invoke_from_event_loop(move || swap_in(gen, w, h));
            };
            if let Err(e) = crate::video::gpu_player::watch(&url, surface.raw(), &s, &real, shown) {
                zenith_player_lib::diag::warn(format!("[app] video: {e}"));
                let other = e.starts_with(crate::video::gpu_player::NO_DECODER);
                let ev = if other { Ev::OtherCodec } else { Ev::Dropped(real.load(Ordering::Relaxed)) };
                let _ = slint::invoke_from_event_loop(move || on_event(gen, ev));
            }
        });
        if spawned.is_err() {
            return on_event(gen, Ev::Dropped(0));
        }
        let live = Live {
            gen,
            stop,
            size: Default::default(),
            comp,
            node: Some(node),
            to: Default::default(),
            last: None,
            frame: (0, 0),
            on: false,
            placed: None,
        };
        NEXT.with(|n| *n.borrow_mut() = Some(live));
    }

    fn swap_in(gen: u64, w: i32, h: i32) {
        let Some(mut l) = NEXT.with(|n| n.borrow_mut().take_if(|l| l.gen == gen)) else { return };
        LOOPS.set(false);
        l.frame = (w, h);
        V.with(|v| {
            let mut v = v.borrow_mut();
            l.last = v.take().and_then(|mut old| old.node.take());
            *v = Some(l);
        });
        appeared(gen);
        place();
    }

    pub fn give_up(gen: u64) -> bool {
        drop(NEXT.with(|n| n.borrow_mut().take()));
        if V.with(|v| v.borrow().as_ref().is_some_and(|l| l.gen == gen)) {
            stop();
        }
        V.with(|v| v.borrow().is_some())
    }

    pub fn start(gen: u64, path: &str, heat: Option<Vec<(f64, f64)>>) {
        drop(NEXT.with(|n| n.borrow_mut().take()));
        let last = V.with(|v| v.borrow_mut().take()).and_then(|mut l| l.node.take());
        let Some(comp) = compositor() else { return };
        LOOPS.set(heat.is_some());
        let packed = frame_size().map_or(0, |(w, h, _)| pack(w, h));
        let (stop, size) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicU64::new(packed)));
        let to = Arc::new(Mutex::new(None));
        let (s, z, t, path) = (stop.clone(), size.clone(), to.clone(), path.to_string());
        let spawned = std::thread::Builder::new()
            .name("zenith-video".into())
            .spawn(move || decode(gen, &path, heat, &s, &z, &t));
        if spawned.is_err() {
            return on_event(gen, Ev::Failed);
        }
        V.with(|v| *v.borrow_mut() = Some(Live { gen, stop, size, comp, node: None, to, last, frame: (0, 0), on: false, placed: None }));
    }

    fn at(step: &'static str) -> impl Fn(windows::core::Error) -> String {
        move |e| format!("{step}: {e}")
    }

    struct Canvas {
        dc: HDC,
        bmp: HBITMAP,
        old: HGDIOBJ,
        bits: *mut u32,
        size: (i32, i32),
    }

    impl Canvas {
        fn new((w, h): (i32, i32)) -> Result<Canvas> {
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            // SAFETY: bmi i bits żyją przez wywołania
            unsafe {
                let dc = CreateCompatibleDC(None);
                let bmp = CreateDIBSection(Some(dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0).inspect_err(|_| {
                    let _ = DeleteDC(dc);
                })?;
                Ok(Canvas { dc, bmp, old: SelectObject(dc, bmp.into()), bits: bits.cast(), size: (w, h) })
            }
        }

        fn pixels(&mut self) -> &mut [u32] {
            // SAFETY: bufor DIB ma w·h pikseli 32-bitowych i żyje razem z bitmapą
            unsafe { std::slice::from_raw_parts_mut(self.bits, (self.size.0 * self.size.1) as usize) }
        }

        fn show(&self, to: HWND) -> Result<()> {
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
                BlendFlags: 0,
            };
            let (at, size) = (POINT::default(), SIZE { cx: self.size.0, cy: self.size.1 });
            // SAFETY: DC z `new` żyje razem z `self`, a okno nie znika, póki `Live::to` jest zajęte
            unsafe { UpdateLayeredWindow(to, None, None, Some(&size), Some(self.dc), Some(&at), COLORREF(0), Some(&blend), ULW_ALPHA) }
        }
    }

    impl Drop for Canvas {
        fn drop(&mut self) {
            // SAFETY: uchwyty z `new`, zwalniane raz
            unsafe {
                SelectObject(self.dc, self.old);
                let _ = DeleteObject(self.bmp.into());
                let _ = DeleteDC(self.dc);
            }
        }
    }

    fn paint(
        canvas: &mut Option<Canvas>,
        to: &Mutex<Option<isize>>,
        part: Part,
        fill: impl FnOnce(&mut [u32]) -> std::result::Result<bool, String>,
        by_window: impl FnOnce(Vec<u32>, i32, i32),
    ) -> std::result::Result<(), String> {
        let size = (part.2 as i32, part.3 as i32);
        let same = canvas.as_ref().is_some_and(|c| c.size == size);
        if !same {
            *canvas = None;
        }
        let c = match canvas {
            Some(c) => c,
            None => canvas.insert(Canvas::new(size).map_err(at("bitmap"))?),
        };
        if !fill(c.pixels())? {
            return Ok(());
        }
        let to = to.lock().unwrap_or_else(|p| p.into_inner());
        match to.filter(|_| same) {
            Some(hwnd) => {
                let _ = c.show(HWND(hwnd as *mut _));
            }
            None => by_window(c.pixels().to_vec(), size.0, size.1),
        }
        Ok(())
    }

    pub fn stop() {
        let old = [&V, &NEXT].map(|l| l.with(|v| v.borrow_mut().take()));
        drop(old);
    }

    fn show(gen: u64, px: &[u32], w: i32, h: i32) {
        let first = V.with(|v| {
            let mut v = v.borrow_mut();
            let Some(l) = v.as_mut().filter(|l| l.gen == gen) else { return false };
            l.frame = (w, h);
            if let Some(node) = l.node.as_ref() {
                let _ = node.update(px, w, h);
                return false;
            }
            let owner = window().and_then(|win| crate::window::native_frame::hwnd_of(&win));
            match owner.map(|o| l.comp.layer(o, None, px, w, h)) {
                Some(Ok(n)) => {
                    *l.to.lock().unwrap_or_else(|p| p.into_inner()) = n.hwnd().map(|h| h.0 as isize);
                    l.node = Some(n);
                }
                Some(Err(e)) => zenith_player_lib::diag::warn(format!("[app] video: {e}")),
                None => {}
            }
            l.node.is_some()
        });
        if first {
            appeared(gen);
        }
        place();
    }

    fn appeared(gen: u64) {
        slint::Timer::single_shot(std::time::Duration::from_millis(450), move || {
            V.with(|v| {
                if let Some(l) = v.borrow_mut().as_mut().filter(|l| l.gen == gen && l.last.is_some()) {
                    l.last = None;
                    let _ = l.comp.commit();
                }
            });
        });
        on_event(gen, Ev::Playing);
    }

    pub fn place() {
        let (Some((pw, ph, k)), Some(w)) = (frame_size(), window()) else { return };
        let [x, y, _, _, r] = ST.with(|s| s.borrow().area);
        let left = crate::graphics::layers::flip_x(w.window(), x * k, pw as f32);
        let shown = ST.with(|s| s.borrow().shown);
        V.with(|v| {
            let mut v = v.borrow_mut();
            let Some(l) = v.as_mut() else { return };
            let packed = pack(pw, ph);
            l.size.store(packed, Ordering::Relaxed);
            let (fw, fh) = (l.frame.0 as f32, l.frame.1 as f32);
            let Some(node) = l.node.as_mut().filter(|_| fw > 0.0 && fh > 0.0) else { return };
            let (pw, ph) = (pw as f32, ph as f32);
            let whole = packed & CONTAIN != 0;
            let s = if whole { (pw / fw).min(ph / fh) } else { (pw / fw).max(ph / fh) };
            let (cw, ch) = if whole { (fw, fh) } else { (fw.min(pw / s), fh.min(ph / s)) };
            let to = Some(([left + (pw - fw * s) / 2.0, y * k + (ph - fh * s) / 2.0, fw, fh, s, r * k / s], shown));
            if std::mem::replace(&mut l.placed, to) == to {
                return;
            }
            let _ = l.comp.scale_fixed(node, s);
            let _ = node.place(left + (pw - fw * s) / 2.0, y * k + (ph - fh * s) / 2.0);
            let _ = l.comp.clip_part(node, [(fw - cw) / 2.0, (fh - ch) / 2.0, cw, ch], r * k / s);
            let fade = Step { at: 0.0, secs: 0.4, from: 0.0, to: 1.0, ease: Ease::Css(0.25, 0.1, 0.25, 1.0) };
            let _ = match shown {
                true if l.on => Ok(()),
                true => l.comp.motion(&[fade]).and_then(|a| node.fade(&a)),
                false => node.set_opacity(0.0),
            };
            l.on = shown;
            let _ = l.comp.commit();
        });
    }

    fn decode(
        gen: u64,
        path: &str,
        heat: Option<Vec<(f64, f64)>>,
        stop: &AtomicBool,
        size: &AtomicU64,
        to: &Mutex<Option<isize>>,
    ) {
        // SAFETY: COM i Media Foundation tylko na tym wątku
        unsafe {
            let com = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
            let media = LoadLibraryW(w!("mfplat.dll")).is_ok();
            let result = match com && media && MFStartup(MF_VERSION, MFSTARTUP_LITE).is_ok() {
                true => {
                    let r = run(gen, path, heat, stop, size, to);
                    let _ = MFShutdown();
                    r
                }
                false => Err(windows::core::Error::from_thread().to_string()),
            };
            if com {
                CoUninitialize();
            }
            if let Err(e) = result {
                if !stop.load(Ordering::Relaxed) {
                    zenith_player_lib::diag::warn(format!("[app] video: {e}"));
                    let _ = slint::invoke_from_event_loop(move || on_event(gen, Ev::Failed));
                }
            }
        }
    }

    unsafe fn seek(reader: &IMFSourceReader, t: f64) -> Result<()> {
        let mut pv = PROPVARIANT::default();
        // SAFETY: VT_I8 w unii PROPVARIANT to pole hVal
        unsafe {
            (*pv.Anonymous.Anonymous).vt = VT_I8;
            (*pv.Anonymous.Anonymous).Anonymous.hVal = (t.max(0.0) * 1e7) as i64;
            reader.SetCurrentPosition(&GUID::zeroed(), &pv)
        }
    }

    unsafe fn one_thread(reader: &IMFSourceReader, stream: u32) {
        let Ok(ex) = reader.cast::<IMFSourceReaderEx>() else { return };
        for i in 0..4 {
            let (mut cat, mut mft) = (GUID::zeroed(), None);
            // SAFETY: wskaźniki na lokalne zmienne żyją do końca wywołania
            if unsafe { ex.GetTransformForStream(stream, i, Some(&mut cat), &mut mft) }.is_err() {
                return;
            }
            let Some(mft) = mft.filter(|_| cat == MFT_CATEGORY_VIDEO_DECODER) else { continue };
            let Ok(api) = mft.cast::<ICodecAPI>() else { return };
            let mut v = VARIANT::default();
            // SAFETY: VT_I4 w unii VARIANT to pole lVal
            unsafe {
                (*v.Anonymous.Anonymous).vt = VT_I4;
                (*v.Anonymous.Anonymous).Anonymous.lVal = 1;
                if let Err(e) = api.SetValue(&CODECAPI_AVDecNumWorkerThreads, &v) {
                    zenith_player_lib::diag::warn(format!("[Zenith] video decoder threads: {e}"));
                }
            }
            return;
        }
    }

    unsafe fn run(
        gen: u64,
        path: &str,
        heat: Option<Vec<(f64, f64)>>,
        stop: &AtomicBool,
        size: &AtomicU64,
        to: &Mutex<Option<isize>>,
    ) -> std::result::Result<(), String> {
        // SAFETY: jak w `film`
        unsafe {
            match film(gen, path, heat.clone(), stop, size, to) {
                Err(e) if e.contains(NO_MEMORY) => {
                    zenith_player_lib::diag::warn(format!("[app] video: {e}, once more without the memory limit"));
                    let _roomy = crate::engine::Roomy::new();
                    film(gen, path, heat, stop, size, to)
                }
                done => done,
            }
        }
    }

    const NO_MEMORY: &str = "0x8007000E";

    unsafe fn film(
        gen: u64,
        path: &str,
        heat: Option<Vec<(f64, f64)>>,
        stop: &AtomicBool,
        size: &AtomicU64,
        to: &Mutex<Option<isize>>,
    ) -> std::result::Result<(), String> {
        // SAFETY: czytnik żyje do końca tej funkcji, na wątku, który włączył MF
        let mut film = unsafe { Mf::open(path) }.map_err(at("open"))?;
        let queued = Arc::new(AtomicBool::new(false));
        let mut canvas = None;
        play(&mut film, heat, &clock, stop, size, &queued, |film: &Mf, pic: &IMFSample, part| {
            paint(&mut canvas, to, part, |px| film.pixels(pic, part, px), |px, w, h| {
                queued.store(true, Ordering::Release);
                let done = queued.clone();
                let _ = slint::invoke_from_event_loop(move || {
                    show(gen, &px, w, h);
                    done.store(false, Ordering::Release);
                });
            })
        })
    }

    pub(crate) struct Mf {
        reader: IMFSourceReader,
        pub(crate) fmt: Format,
    }

    const VS: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;

    impl Mf {
        unsafe fn open(path: &str) -> Result<Mf> {
            // SAFETY: wywołania na wątku, który włączył MF
            unsafe {
                let film = Self::of(MFCreateSourceReaderFromURL(&HSTRING::from(path), None)?, &[MFVideoFormat_NV12])?;
                one_thread(&film.reader, VS);
                Ok(film)
            }
        }

        pub(crate) unsafe fn of(reader: IMFSourceReader, formats: &[GUID]) -> Result<Mf> {
            // SAFETY: jak w `open`
            unsafe {
                reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
                reader.SetStreamSelection(VS, true)?;
                let set = |kind: &GUID| {
                    let mt = MFCreateMediaType()?;
                    mt.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
                    mt.SetGUID(&MF_MT_SUBTYPE, kind)?;
                    reader.SetCurrentMediaType(VS, None, &mt)
                };
                let mut done = Err(MF_E_TOPO_CODEC_NOT_FOUND.into());
                for f in formats {
                    done = done.or_else(|_: windows::core::Error| set(f));
                }
                done?;
                let fmt = format(&reader)?;
                Ok(Mf { reader, fmt })
            }
        }

        unsafe fn read(&mut self) -> Result<Next<IMFSample>> {
            let (mut flags, mut ts, mut sample) = (0u32, 0i64, None);
            // SAFETY: wskaźniki na lokalne zmienne żyją do końca wywołania
            unsafe {
                self.reader.ReadSample(VS, 0, None, Some(&mut flags), Some(&mut ts), Some(&mut sample))?;
                if flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32 != 0 {
                    self.fmt = format(&self.reader)?;
                }
            }
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                return Ok(Next::End);
            }
            Ok(sample.map_or(Next::Nothing, |s| Next::Pic(ts as f64 / 1e7, s)))
        }
    }

    impl Film for Mf {
        type Pic = IMFSample;
        fn next(&mut self) -> std::result::Result<Next<IMFSample>, String> {
            // SAFETY: jak w `open`
            unsafe { self.read() }.map_err(at("read"))
        }
        fn seek(&mut self, t: f64) -> std::result::Result<(), String> {
            let end = self.secs().map_or(f64::MAX, |s| s - 0.1);
            // SAFETY: jak w `open`
            unsafe { seek(&self.reader, t.min(end)) }.map_err(at("seek"))
        }
        fn secs(&mut self) -> std::result::Result<f64, String> {
            // SAFETY: jak w `open`
            let d = unsafe {
                self.reader.GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION)
            };
            let d = d.and_then(|d| u64::try_from(&d)).map_err(|e| e.to_string())?;
            Ok(d as f64 / 1e7)
        }
        fn shown(&self) -> Part {
            self.fmt.shown
        }
        fn pixels(&self, pic: &IMFSample, part: Part, out: &mut [u32]) -> std::result::Result<bool, String> {
            // SAFETY: próbka i czytnik są z tego wątku
            unsafe { frame(pic, &self.fmt, part, out) }.map_err(at("frame"))
        }
    }

    unsafe fn format(reader: &IMFSourceReader) -> Result<Format> {
        // SAFETY: jak w `open`
        unsafe {
            let cur = reader.GetCurrentMediaType(VS)?;
            let fs = cur.GetUINT64(&MF_MT_FRAME_SIZE)?;
            let (vw, vh) = ((fs >> 32) as usize, (fs & 0xffff_ffff) as usize);
            let mut area = [0u8; size_of::<MFVideoArea>()];
            let shown = cur
                .GetBlob(&MF_MT_MINIMUM_DISPLAY_APERTURE, &mut area, None)
                .ok()
                .map(|_| std::ptr::read_unaligned(area.as_ptr().cast::<MFVideoArea>()))
                .map(|a| (a.OffsetX.value.max(0) as usize, a.OffsetY.value.max(0) as usize, a.Area.cx as usize, a.Area.cy as usize))
                .filter(|(x, y, w, h)| {
                    *w > 0 && *h > 0 && x.checked_add(*w).is_some_and(|e| e <= vw) && y.checked_add(*h).is_some_and(|e| e <= vh)
                })
                .unwrap_or((0, 0, vw, vh));
            let stride = cur.GetUINT32(&MF_MT_DEFAULT_STRIDE).map_or(vw as i32, |s| s as i32);
            let hd = cur.GetUINT32(&MF_MT_YUV_MATRIX).map_or(vh >= 720, |m| m == MFVideoTransferMatrix_BT709.0 as u32);
            let full = cur.GetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE).is_ok_and(|r| r == MFNominalRange_0_255.0 as u32);
            let transfer = cur.GetUINT32(&MF_MT_TRANSFER_FUNCTION).unwrap_or(0);
            let fps = cur.GetUINT64(&MF_MT_FRAME_RATE).map_or(0.0, |r| (r >> 32) as f64 / (r & 0xffff_ffff).max(1) as f64);
            let load = (vw * vh) as f64 * fps;
            Ok(Format { vh, stride, shown, matrix: matrix(hd, full), hd, transfer, load })
        }
    }

    pub(crate) struct Format {
        vh: usize,
        stride: i32,
        matrix: [i32; 6],
        pub(crate) shown: Part,
        pub(crate) hd: bool,
        pub(crate) transfer: u32,
        pub(crate) load: f64,
    }

    unsafe fn frame(sample: &IMFSample, f: &Format, (cx, cy, cw, ch): Part, out: &mut [u32]) -> Result<bool> {
        // SAFETY: bufor zablokowany na czas czytania
        unsafe {
            let buf = match sample.GetBufferCount()? {
                1 => sample.GetBufferByIndex(0)?,
                _ => sample.ConvertToContiguousBuffer()?,
            };
            let (mut scan0, mut pitch, mut len) = (std::ptr::null_mut::<u8>(), 0i32, None);
            let two = buf.cast::<IMF2DBuffer>().ok();
            match &two {
                Some(b) => b.Lock2D(&mut scan0, &mut pitch)?,
                None => {
                    let mut n = 0u32;
                    buf.Lock(&mut scan0, None, Some(&mut n))?;
                    pitch = f.stride.abs();
                    len = Some(n as usize);
                }
            }
            let fits = pitch > 0
                && cx + cw <= pitch as usize
                && cy + ch <= f.vh
                && len.is_none_or(|n| n >= pitch as usize * f.vh * 3 / 2);
            let pitch = pitch as usize;
            let row = nv12();
            let (left, pair) = (cx % 2, cx - cx % 2);
            for (i, to) in out.chunks_exact_mut(cw.max(1)).take(if fits { ch } else { 0 }).enumerate() {
                let y = cy + i;
                let luma = std::slice::from_raw_parts(scan0.add(y * pitch + cx), cw);
                let chroma = std::slice::from_raw_parts(scan0.add(pitch * (f.vh + y / 2) + pair), pitch - pair);
                row(to, luma, chroma, left, &f.matrix);
            }
            match &two {
                Some(b) => b.Unlock2D()?,
                None => buf.Unlock()?,
            }
            Ok(fits)
        }
    }

}

#[cfg(windows)]
pub(crate) use imp::{Format, Mf};

#[cfg(not(windows))]
use crate::video::software_decoder as imp;

#[cfg(test)]
mod tests {
    #[test]
    fn a_loop_starts_at_the_most_replayed_moment_away_from_the_credits() {
        use super::loop_start;
        assert_eq!(loop_start(&[(2.0, 1.0), (60.0, 0.9), (90.0, 0.9), (195.0, 1.0)], 200.0), 60.0);
        assert_eq!(loop_start(&[], 200.0), 70.0);
        assert_eq!(loop_start(&[(5.0, 1.0)], 200.0), 70.0);
        assert_eq!(loop_start(&[], 15.0), 1.5);
    }

    #[test]
    fn video_quality_follows_the_tile() {
        assert_eq!(super::video_height(226.0), 240);
        assert_eq!(super::video_height(337.0), 360);
        assert_eq!(super::video_height(700.0), 720);
        assert_eq!(super::video_height(5000.0), 4320);
        assert_eq!([4320, 1440, 1080, 720, 480].map(super::below), [2160, 1080, 720, 360, 360]);
    }

    #[test]
    fn a_film_that_failed_on_the_card_comes_back_one_real_step_lower() {
        use super::lighter;
        assert_eq!(lighter(4320, 4320), (4320, 2160));
        assert_eq!(lighter(2160, 1080), (1080, 720), "the film has no 4K, so 1440p would be the same file");
        assert_eq!(lighter(2160, 1608), (2160, 1440), "a wide picture is lower than its name");
        assert_eq!(lighter(2160, 720), (720, 720));
        assert_eq!(lighter(2160, 0), (2160, 720), "nothing opened, so no step on the card will");
    }

    #[test]
    fn a_slow_card_waits_skips_once_and_then_gives_the_film_up() {
        use super::{Lag, Late};
        let run = |lag: &mut Lag, begin: f64, speed: f64| {
            (0..400).map(|i| i as f64 / 50.0).find_map(|now| {
                let (t, a) = (now * speed, 5.0 + now);
                (a - t > 0.1).then(|| lag.late(begin + now, t, a - t, 1.0)).filter(|l| *l != Late::Wait)
            })
        };
        assert_eq!(run(&mut Lag::default(), 0.0, 5.0), None, "a fast one catches up on its own");
        assert_eq!(run(&mut Lag::default(), 0.0, 2.9), None);
        assert_eq!(run(&mut Lag::default(), 0.0, 0.5), Some(Late::Slow));
        assert_eq!(run(&mut Lag::default(), 0.0, 1.0), Some(Late::Slow));
        let mut lag = Lag::default();
        assert_eq!(run(&mut lag, 0.0, 1.25), Some(Late::Skip));
        assert_eq!(run(&mut lag, 10.0, 1.25), Some(Late::Slow));
        lag.shown(60.0);
        assert_eq!(run(&mut lag, 60.0, 1.25), Some(Late::Skip));
        let mut lag = Lag::default();
        assert_eq!([1.0, 5.0, 9.0, 13.0].map(|t| lag.stalled(t)), [true, true, true, false]);
        let mut lag = Lag { heavy: true, ..Lag::default() };
        assert_eq!([(0.0, 0.3), (1.0, 0.9)].map(|(t, by)| lag.late(t, t, by, 1.0)), [Late::Wait, Late::Skip]);
        assert_eq!(run(&mut lag, 10.0, 0.8), Some(Late::Slow), "the second time it is the card");
        let mut lag = Lag::default();
        assert!((0..400).map(|i| i as f64 / 50.0).all(|now| {
            let (t, a) = ((now - 0.9).max(0.0) * 3.0, 5.0 + now);
            a - t <= 0.1 || lag.late(now, t, a - t, 1.0) == Late::Wait
        }));
    }

    #[test]
    fn frames_are_cropped_like_object_fit_cover() {
        use super::crop;
        assert_eq!(crop((0, 0, 4, 2), Some((1, 1))), (1, 0, 2, 2));
        assert_eq!(crop((0, 0, 4, 2), Some((2, 1))), (0, 0, 4, 2));
        assert_eq!(crop((0, 0, 4, 2), None), (0, 0, 4, 2));
        assert_eq!(crop((2, 4, 640, 360), Some((1, 1))), (142, 4, 360, 360));
        assert_eq!(crop((0, 0, 640, 360), Some((4, 3))), (80, 0, 480, 360));
        let square = 90_u64 << 32 | 90;
        assert_eq!(super::fit((0, 0, 640, 360), square), (140, 0, 360, 360));
        assert_eq!(super::fit((0, 0, 640, 360), square | super::CONTAIN), (0, 0, 640, 360));
    }

    #[test]
    fn nv12_turns_into_the_same_colors_as_media_foundation() {
        use super::{bgra, matrix};
        let (sd, hd) = (matrix(false, false), matrix(true, false));
        assert_eq!(bgra(235, 128, 128, &hd), 0xffff_ffff);
        assert_eq!(bgra(16, 128, 128, &sd), 0xff00_0000);
        let near = |p: u32, rgb: [u32; 3]| [p >> 16 & 0xff, p >> 8 & 0xff, p & 0xff].iter().zip(rgb).all(|(a, b)| a.abs_diff(b) <= 3);
        assert!(near(bgra(63, 102, 240, &hd), [255, 0, 0]));
        assert!(near(bgra(81, 90, 240, &sd), [255, 0, 0]));
        assert_eq!(bgra(255, 128, 128, &matrix(true, true)), 0xffff_ffff);
    }

    #[test]
    fn a_row_is_the_same_whichever_way_it_is_counted() {
        use super::{bgra, matrix, nv12, row};
        let m = matrix(false, false);
        let luma: Vec<u8> = (0..99u32).map(|i| (i * 37) as u8).collect();
        let chroma: Vec<u8> = (0..102u32).map(|i| (i * 91 + 5) as u8).collect();
        for (from, len) in [(0, 98), (1, 98), (0, 97), (1, 1), (5, 40)] {
            let want: Vec<_> = (from..from + len).map(|x| bgra(luma[x], chroma[x & !1], chroma[x & !1 | 1], &m)).collect();
            for f in [row as super::Row, nv12()] {
                let mut got = vec![0; len];
                // SAFETY: `nv12` sprawdza, czy procesor zna AVX2
                unsafe { f(&mut got, &luma[from..], &chroma[from & !1..], from % 2, &m) };
                assert_eq!(got, want);
            }
        }
    }
}
