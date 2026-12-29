mod casting;
mod clips;
mod media;
mod queue;
mod radio;
mod recover;
mod remote;
mod save;
mod spotify;

use super::*;
use std::collections::VecDeque;

pub use casting::*;
pub use media::*;
pub use queue::*;
pub use radio::*;
pub use recover::*;
pub use remote::*;
pub use save::*;

#[derive(Default)]
struct H {
    plan: Value,
    moved: bool,
    fade_started_for: Option<usize>,
    prefetched_for: Option<usize>,
    busy: bool,
    busy_gen: u64,
    tail: Option<Tail>,
    cur_t: f64,
    heard: f64,
    tick_at: Option<std::time::Instant>,
    started_ms: i64,
    queue_rev: u64,
    beats: Option<(String, Option<super::tempo::Tempo>)>,
    next_bpm: Option<(String, Option<f64>)>,
    resume: Option<f64>,
    played: Vec<String>,
    last: Option<String>,
}

struct Tail {
    key: (usize, bool, bool),
    end: Option<f64>,
    out: Option<Env>,
    into: Option<(usize, Env)>,
}

static H_: Mutex<Option<H>> = Mutex::new(None);

fn h<R>(f: impl FnOnce(&mut H) -> R) -> R {
    let mut g = H_.lock().unwrap_or_else(|p| p.into_inner());
    f(g.get_or_insert_with(H::default))
}

pub fn driving() -> bool {
    is_headless() || h(|h| h.plan["drive"].as_bool() == Some(true))
}

static MANUAL: AtomicU64 = AtomicU64::new(0);

static STARTING: Mutex<(u64, f64)> = Mutex::new((u64::MAX, 0.0));

fn starting() -> Option<f64> {
    let (manual, at) = *STARTING.lock().unwrap_or_else(|p| p.into_inner());
    (manual == MANUAL.load(Ordering::SeqCst)).then_some(at)
}

fn set_starting(at: Option<f64>) {
    let v = at.map_or((u64::MAX, 0.0), |t| (MANUAL.load(Ordering::SeqCst), t));
    *STARTING.lock().unwrap_or_else(|p| p.into_inner()) = v;
}

fn cancel_start() -> bool {
    let Some(at) = starting() else { return false };
    manual();
    h(|h| h.resume = Some(at).filter(|t| *t > 0.0));
    run_cmd(Cmd::ClearSrc);
    save_state();
    announce(false);
    true
}

fn hush() {
    run_cmd(Cmd::Pause);
    if on_air() {
        run_cmd(Cmd::ClearSrc);
    }
}

fn pause() {
    hush();
    save_state();
    announce(false);
}

fn snapshot() -> Snapshot {
    let mut s = super::snapshot();
    if let Some(t) = starting() {
        s.t = t;
        s.d = None;
        s.paused = false;
        s.ended = false;
        s.buffering = true;
        s.has_source = true;
        s.crossfading = false;
        s.src = String::new();
    }
    s
}

pub fn manual() {
    MANUAL.fetch_add(1, Ordering::SeqCst);
}

pub fn set_plan(mut plan: Value) {
    plugins::configure(&plan["plugins"]);
    h(|h| {
        if plan.is_object() && plan.get("queue").is_none() {
            for k in ["queue", "index", "offset"] {
                if let Some(v) = h.plan.get(k) {
                    plan[k] = v.clone();
                }
            }
        } else {
            h.queue_rev += 1;
        }
        h.plan = plan;
        h.fade_started_for = None;
        h.prefetched_for = None;
    });
}

pub fn began() {
    h(|h| {
        h.moved = false;
        h.fade_started_for = None;
        h.prefetched_for = None;
    });
    save_state();
    now_playing(true);
    let (resume, i) = h(|h| (h.plan["playing"].as_bool().unwrap_or(false), index(&h.plan)));
    let s = snapshot();
    let rate = with(|st| st.rate).unwrap_or(1.0).max(0.1);
    h(|h| h.started_ms = crate::db::now_ms() - (s.t / rate * 1000.0) as i64);
    let (track, from) = h(|h| (h.plan["queue"][i].clone(), h.plan["playingFromId"].clone()));
    plugins::began(&track, !s.paused, from.as_str());
    if resume && (s.ended || !s.has_source) {
        spawn_once(start_index(i, 0.0, None));
    }
    extend_radio();
}

async fn resolve(id: &str) -> Option<String> {
    engine()?;
    if crate::downloads::off_limits(id) {
        return None;
    }
    let row = h(|h| {
        let q = h.plan["queue"].as_array()?;
        q.iter().find(|t| t["id"] == id).cloned()
    });
    if let Some(t) = row.clone() {
        if t["upload"].is_string() {
            crate::player::note_upload(id);
        }
        let id = id.to_string();
        let bound = crate::rt::spawn_blocking(move || {
            let field = |k: &str| t[k].as_str().unwrap_or("");
            crate::local_files::bind(
                &id,
                field("artist"),
                field("title"),
                t["durationSec"].as_f64(),
            )
        });
        let _ = bound.await;
    }
    if let Some(t) = row.filter(|_| !own(id)) {
        if let Some(u) = crate::spotify_source::url(&t).await {
            return Some(u);
        }
    }
    #[cfg(test)]
    if id.starts_with("file://") {
        return Some(id.into());
    }
    if crate::spotify_catalog::is_id(id) {
        return None;
    }
    if !crate::media_server::lossless::known(id) {
        return resolve_usual(id).await;
    }
    if crate::media_server::lossless::file(id).is_some() {
        return match crate::media_server::lossless::url(id).await {
            Some(u) => Some(u),
            None => resolve_usual(id).await,
        };
    }
    let vid = id.to_string();
    let own = crate::rt::spawn(async move { crate::media_server::lossless::url(&vid).await });
    first_some(async { own.await.ok().flatten() }, resolve_usual(id)).await
}

async fn first_some<T>(
    a: impl std::future::Future<Output = Option<T>>,
    b: impl std::future::Future<Output = Option<T>>,
) -> Option<T> {
    use futures_util::future::{select, Either};
    match select(std::pin::pin!(a), std::pin::pin!(b)).await {
        Either::Left((Some(u), _)) | Either::Right((Some(u), _)) => Some(u),
        Either::Left((None, b)) => b.await,
        Either::Right((None, a)) => a.await,
    }
}

async fn resolve_usual(id: &str) -> Option<String> {
    if let Some(u) = heard(id, false).await {
        return Some(u);
    }
    let ask = crate::rt::spawn(crate::stream::get_stream_url(id.to_string(), None));
    let url = tokio::select! {
        u = ask => u.ok().and_then(Result::ok).flatten(),
        () = cut_off(), if !crate::media_server::is_server_id(id) => {
            crate::stream::note_network_failure();
            None
        }
    };
    match url {
        Some(u) => Some(u),
        None => heard(id, true).await,
    }
}

async fn cut_off() {
    tokio::time::sleep(Duration::from_secs(3)).await;
    for _ in 0..2 {
        if reachable().await {
            return std::future::pending().await;
        }
    }
}

async fn heard(id: &str, any: bool) -> Option<String> {
    crate::heard::file(id, any)?;
    crate::stream_proxy::ensure_ready().await.ok()?;
    crate::stream_proxy::offline_url(id)
}

fn mark_started(id: &str, i: usize, listened: f64) {
    let i = h(|h| place_of(&h.plan, id, i).unwrap_or_else(|| index(&h.plan)));
    if !is_headless() {
        let (track, offset) = h(|h| {
            h.plan["index"] = Value::from(i as u64);
            h.fade_started_for = None;
            h.prefetched_for = None;
            h.tail = None;
            (
                h.plan["queue"][i].clone(),
                h.plan["offset"].as_u64().unwrap_or(0),
            )
        });
        if engine().is_some() {
            let s = snapshot();
            let rate = with(|st| st.rate).unwrap_or(1.0);
            crate::host::emit(
                "zenith-headless-now",
                serde_json::json!({ "track": track, "t": s.t, "d": s.d, "playing": !s.paused, "rate": rate }),
            );
            crate::host::emit(
                "zaudio-advanced",
                serde_json::json!({ "index": offset + i as u64, "track": track }),
            );
        }
        return;
    }
    crate::diag::log(format!("[zaudio] headless: started queue index {i}"));
    set_starting(None);
    log_current(listened);
    h(|h| {
        h.plan["index"] = Value::from(i as u64);
        remember(&mut h.played, &mut h.last, track_id(&h.plan, i));
        h.moved = true;
        h.fade_started_for = None;
        h.prefetched_for = None;
        h.tail = None;
    });
    let (track, from) = h(|h| (h.plan["queue"][i].clone(), h.plan["playingFromId"].clone()));
    plugins::track_started(&track, from.as_str());
    crate::live::played(id);
    save_state();
    announce(true);
    extend_radio();
}

fn own(id: &str) -> bool {
    crate::media_server::lossless::known(id) || crate::downloads::has_file(id)
}

async fn start_index(i: usize, fade: f64, again: Option<String>) {
    let Some(mut id) = h(|h| track_id(&h.plan, i)) else {
        return;
    };
    let headless_at_start = is_headless();
    let listened = h(|h| h.heard);
    let manual_at_start = MANUAL.load(Ordering::SeqCst);
    let overtaken = || {
        (headless_at_start && !is_headless())
            || !driving()
            || MANUAL.load(Ordering::SeqCst) != manual_at_start
    };
    if crate::spotify_source::on() && !own(&id) {
        let track = h(|h| h.plan["queue"][i].clone());
        crate::rt::spawn(async move { crate::spotify_source::url(&track).await });
    }
    let matched = clips::settle(i).await;
    if let Some(new) = matched.clone() {
        id = new;
    }
    let mut url = match again {
        Some(u) => Some(u),
        None => resolve(&id).await,
    };
    if let Some(t) = crate::live::of_video(&id).filter(|_| url.is_none() && !overtaken()) {
        h(|h| {
            spotify::swap(&mut h.plan, &id, &t);
            h.queue_rev += 1;
        });
        id = t["id"].as_str().unwrap_or("").into();
        url = resolve(&id).await;
    }
    let final_no = || {
        let kind = crate::stream::stream_last_failure(Some(id.clone()));
        matches!(kind.as_deref(), Some("network" | "blocked"))
    };
    if url.is_none() && !overtaken() && !final_no() {
        url = resolve(&id).await;
    }
    if url.is_none() && is_headless() && !overtaken() {
        let track = h(|h| h.plan["queue"][place_of(&h.plan, &id, i).unwrap_or(i)].clone());
        url = other_version(track).await;
    }
    if overtaken() {
        h(|h| h.fade_started_for = None);
        return;
    }
    let Some(i) = h(|h| place_of(&h.plan, &id, i)) else {
        h(|h| h.fade_started_for = None);
        if super::snapshot().ended {
            if let Some(n) = h(|h| next_index(&h.plan)) {
                Box::pin(start_index(n, 0.0, None)).await;
            }
        }
        return;
    };
    if url.is_none() && !is_headless() {
        let offset = h(|h| h.plan["offset"].as_u64().unwrap_or(0));
        if engine().is_some() {
            crate::host::emit(
                "zaudio-advance-failed",
                serde_json::json!({ "index": offset + i as u64, "id": id }),
            );
        }
        return;
    }
    let replaced = url.is_some();
    let from = url.clone();
    let live = crate::live::is_id(&id);
    let wanted = || starting().filter(|_| !live);
    let at = wanted().unwrap_or(0.0);
    let started = match url {
        Some(url) if fade > 0.0 && at == 0.0 => {
            match crossfade(url.clone(), fade, blend(i)).await {
                Ok(_) => true,
                Err(_) if overtaken() => {
                    h(|h| h.fade_started_for = None);
                    return;
                }
                Err(_) => {
                    run_cmd(Cmd::SetSrc { url });
                    play().await.is_ok()
                }
            }
        }
        Some(url) => {
            run_cmd(Cmd::SetSrc { url });
            if at > 0.0 {
                run_cmd(Cmd::Seek { t: at });
            }
            let played = play().await;
            let bad_copy = played.as_ref().is_err_and(|e| e == "decode error")
                && crate::heard::file(&id, true).is_some();
            if bad_copy && !overtaken() {
                crate::heard::forget(&id);
                return Box::pin(start_index(i, 0.0, None)).await;
            }
            played.is_ok()
        }
        None => {
            crate::diag::warn(format!("[zaudio] headless: no stream for {id}, skipping"));
            false
        }
    };
    if started {
        ERR_STREAK.store(0, Ordering::SeqCst);
        let gone = || starting().is_some() || !super::snapshot().has_source;
        if MANUAL.load(Ordering::SeqCst) != manual_at_start && gone() {
            return;
        }
        if let Some(t) = wanted().filter(|t| *t != at) {
            run_cmd(Cmd::Seek { t });
        }
        mark_started(&id, i, listened);
        return;
    }
    if overtaken() {
        return;
    }
    let i = h(|h| place_of(&h.plan, &id, i)).unwrap_or(i);
    if from.is_some_and(|u| crate::spotify_source::give_up(&u)) {
        return Box::pin(start_index(i, 0.0, None)).await;
    }
    let off_limits = crate::downloads::off_limits(&id);
    if is_headless() && !off_limits && !reachable().await {
        if !overtaken() && (replaced || starting().is_some() || super::snapshot().paused) {
            resume_when_online(i, None);
        }
        return;
    }
    let kind = match matched {
        _ if off_limits => Some("notsaved".into()),
        Some(_) => crate::stream::stream_last_failure(Some(id.clone())),
        None if crate::spotify_catalog::missing(&id) => Some("nomatch".into()),
        None => None,
    };
    let blocked = matches!(kind.as_deref(), Some("ratelimit" | "bot"));
    let stuck = ERR_STREAK.fetch_add(1, Ordering::SeqCst) >= 3 || blocked;
    let next = h(|h| next_after(&h.plan, i)).filter(|n| *n != i && !stuck);
    if is_headless() {
        tell_failed(&id, kind.as_deref(), next.is_none());
    }
    if h(|h| index(&h.plan)) != i {
        log_current(h(|h| h.heard));
    }
    let picked = starting().is_some();
    if picked || super::snapshot().paused || next.is_some() {
        h(|h| h.plan["index"] = Value::from(i as u64));
    }
    match next {
        Some(n) => Box::pin(start_index(n, 0.0, None)).await,
        None => {
            set_starting(None);
            if picked || super::snapshot().paused {
                run_cmd(Cmd::ClearSrc);
            }
            save_state();
            announce(!snapshot().paused);
            if let Some(left) = crate::player::pause_left().filter(|_| blocked && is_headless()) {
                retry_after(i, left + Duration::from_secs(1));
            }
        }
    }
}

fn spawn_once(f: impl std::future::Future<Output = ()> + Send + 'static) {
    if !h(|h| h.busy) {
        spawn_now(f);
    }
}

fn spawn_now(f: impl std::future::Future<Output = ()> + Send + 'static) {
    let gen = h(|h| {
        h.busy = true;
        h.busy_gen += 1;
        h.busy_gen
    });
    struct Free(u64);
    impl Drop for Free {
        fn drop(&mut self) {
            h(|h| h.busy &= h.busy_gen != self.0);
        }
    }
    crate::rt::spawn(async move {
        let _free = Free(gen);
        f.await;
    });
}

fn blend(i: usize) -> Blend {
    h(|h| {
        let auto = h.fade_started_for == Some(i);
        let tail = h.tail.as_ref().filter(|_| auto);
        let shape = match auto || skip_fade(&h.plan) >= h.plan["crossfade"].as_f64().unwrap_or(0.0)
        {
            true => Shape::named(h.plan["crossfadeShape"].as_str().unwrap_or("")),
            false => Shape::Skip,
        };
        let into = tail.and_then(|t| t.into.as_ref()).filter(|n| n.0 == i);
        Blend {
            shape,
            out: tail.and_then(|t| t.out.clone()),
            into: into.map(|n| n.1.clone()),
        }
    })
}

pub const VOLUME_STEP: &str = "zenith_volume_step_keys";

fn volume_step() -> f64 {
    let own = crate::prefs::value(VOLUME_STEP).and_then(|v| v.parse::<f64>().ok());
    own.filter(|v| (0.01..=0.2).contains(v)).unwrap_or(0.05)
}

pub fn skip_fade(p: &Value) -> f64 {
    let cf = p["crossfade"].as_f64().unwrap_or(0.0);
    p["crossfadeSkip"]
        .as_f64()
        .unwrap_or(1.2)
        .clamp(0.0, cf.max(0.0))
}

async fn listen_ahead(url: String, next: usize) {
    let env = intro(url).await;
    h(|h| {
        if let Some(t) = &mut h.tail {
            t.into = env.map(|e| (next, e));
        }
    });
}

fn preroll_or_retry(url: &str, lead: bool, next: usize) {
    if !preroll(url, lead) {
        h(|h| {
            if h.prefetched_for == Some(next) {
                h.prefetched_for = None;
            }
        });
    }
}

fn warm_saved() {
    let Some(id) = h(|h| track_id(&h.plan, index(&h.plan))) else {
        return;
    };
    warm(vec![id]);
}

static WARM: Mutex<(u64, usize)> = Mutex::new((u64::MAX, 0));

async fn prepare(id: &str) -> Option<()> {
    let url = resolve(id).await?;
    let up = crate::stream_proxy::current_upstream(id);
    let file =
        |up: &crate::stream_proxy::Upstream| !crate::sabr::is(&up.url) && !crate::hls::is(&up.url);
    if let Some(up) = up.filter(file).filter(|_| url.contains("/zenith/")) {
        crate::player::fetch_head(&up.url, &up.user_agent).await;
    }
    Some(())
}

pub fn warm(ids: Vec<String>) {
    crate::rt::spawn(async move {
        if !crate::quality::may_guess().await {
            return;
        }
        for id in ids {
            if starting().is_some() || prepare(&id).await.is_none() {
                return;
            }
        }
    });
}

pub fn press(id: String) {
    if crate::innertube::is_page_id(&id) {
        crate::rt::spawn(async move { crate::innertube::near_page(&id, true) });
        return;
    }
    if starting().is_some() {
        return;
    }
    super::output::soon();
    crate::rt::spawn(async move { prepare(&id).await });
}

pub fn near(id: String) {
    static ASKED: [Mutex<VecDeque<(String, Instant)>>; 2] =
        [const { Mutex::new(VecDeque::new()) }; 2];
    let page = crate::innertube::is_page_id(&id);
    let mut asked = ASKED[usize::from(page)]
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    if starting().is_some() || !may_ask(&mut asked, &id, Instant::now()) {
        return;
    }
    match page {
        true => drop(crate::rt::spawn(async move {
            crate::innertube::near_page(&id, false)
        })),
        false => warm(vec![id]),
    }
}

const GUESSES: usize = 10;

pub(super) fn may_ask(asked: &mut VecDeque<(String, Instant)>, id: &str, now: Instant) -> bool {
    asked.retain(|(_, at)| now.duration_since(*at) < Duration::from_secs(60));
    if asked.len() >= GUESSES || asked.iter().any(|(was, _)| was == id) {
        return false;
    }
    asked.push_back((id.to_string(), now));
    true
}

fn drop_explicit() {
    static ASKED: Mutex<Vec<String>> = Mutex::new(Vec::new());
    if !is_headless() || !crate::filters::hide_explicit() {
        return;
    }
    let ids = |tracks: &[Value]| -> Vec<String> {
        let id = |t: &Value| t["id"].as_str().map(str::to_string);
        tracks.iter().filter_map(id).collect()
    };
    let mut tracks = upcoming(25).1;
    {
        let mut asked = ASKED.lock().unwrap_or_else(|p| p.into_inner());
        tracks.retain(|t| {
            t["explicit"] != true
                && t["id"]
                    .as_str()
                    .is_some_and(|id| !asked.iter().any(|a| a == id))
        });
        asked.extend(ids(&tracks));
        let extra = asked.len().saturating_sub(500);
        asked.drain(..extra);
    }
    if tracks.is_empty() {
        return;
    }
    crate::rt::spawn(async move {
        let asked_now = ids(&tracks);
        let (bad, complete) = crate::innertube::explicit_native(tracks).await;
        if !complete {
            let mut asked = ASKED.lock().unwrap_or_else(|p| p.into_inner());
            asked.retain(|a| !asked_now.contains(a));
        }
        if !bad.is_empty() && h(|h| remove_ahead(&mut h.plan, &mut h.queue_rev, &bad)) {
            save_state();
        }
    });
}

fn loaded(st: &mut State) -> (u64, Option<u64>) {
    let buf = st.decks[st.active].buf.as_ref();
    buf.map(|b| b.progress()).unwrap_or_default()
}

pub(super) fn link_free(t: f64, (have, total): (u64, Option<u64>)) -> bool {
    t > 3.0 || total.is_some_and(|total| have >= total)
}

fn warm_next() {
    let place = || h(|h| (h.queue_rev, index(&h.plan)));
    let here = place();
    let was = std::mem::replace(&mut *WARM.lock().unwrap_or_else(|p| p.into_inner()), here);
    if was == here || spotify::settle_ahead(here.1) {
        return;
    }
    drop_explicit();
    let depth = crate::prefs::value("zenith_preload_depth").and_then(|v| v.parse().ok());
    let tracks = h(|h| ahead(&h.plan, depth.unwrap_or(2).clamp(1, 3)));
    crate::rt::spawn(async move {
        if !crate::quality::may_guess().await {
            return;
        }
        for t in tracks {
            if place() != here || starting().is_some() {
                return;
            }
            crate::media_server::lossless::look_up(&t, None).await;
            let id = t["id"].as_str().unwrap_or("");
            if place() != here || starting().is_some() || prepare(id).await.is_none() {
                return;
            }
        }
    });
}

fn upgrade_current(s: &Snapshot) {
    static ASKED: Mutex<Option<(String, u64, u8)>> = Mutex::new(None);
    let t = current_track();
    let Some(id) = t["id"].as_str().map(String::from) else {
        return;
    };
    let manual = MANUAL.load(Ordering::SeqCst);
    if !s.src.contains("/zenith/") && !s.src.contains("/offline/") {
        return;
    }
    {
        let mut a = ASKED.lock().unwrap_or_else(|p| p.into_inner());
        let tries = a
            .as_ref()
            .filter(|a| a.0 == id && a.1 == manual)
            .map_or(0, |a| a.2);
        if tries >= 3 {
            return;
        }
        *a = Some((id.clone(), manual, 200 + tries));
    }
    if super::playing_format().is_some_and(|f| f.2 > 0) {
        return;
    }
    let d = s.d;
    crate::rt::spawn(async move {
        if !crate::media_server::lossless::look_up(&t, d).await {
            return;
        }
        let Some(url) = crate::media_server::lossless::url(&id).await else {
            return;
        };
        if MANUAL.load(Ordering::SeqCst) != manual || current_track()["id"] != id.as_str() {
            return;
        }
        match take_over(&url).await {
            Ok(()) => crate::diag::log(format!("[zaudio] {id} goes on from a lossless copy")),
            Err(e) => {
                crate::diag::debug(format!("[zaudio] lossless copy of {id} waits: {e}"));
                tokio::time::sleep(Duration::from_secs(10)).await;
                let mut a = ASKED.lock().unwrap_or_else(|p| p.into_inner());
                if let Some(a) = a.as_mut().filter(|a| a.0 == id && a.1 == manual) {
                    a.2 = a.2.saturating_sub(199);
                }
            }
        }
    });
}

pub fn on_tick(s: &Snapshot) {
    if starting().is_some() {
        return;
    }
    h(|h| {
        let wall = h.tick_at.map_or(0.0, |at| at.elapsed().as_secs_f64());
        if !s.paused {
            h.heard += heard_step(h.cur_t, s.t, wall);
        }
        h.cur_t = s.t;
        h.tick_at = Some(std::time::Instant::now());
    });
    if is_headless() && !s.paused {
        save_place(s.t);
    }
    if is_headless() {
        now_playing(false);
        super::decks::set_sleepy(plugins::sleep_fade());
        match plugins::tick(s) {
            Some(plugins::Act::Seek(t)) => return seek_to(t),
            Some(plugins::Act::Next) => return action("next"),
            Some(plugins::Act::Pause) => {
                pause();
                crate::rt::spawn(async {
                    tokio::time::sleep(Duration::from_millis(300)).await;
                    super::decks::set_sleepy(plugins::sleep_fade());
                });
                return;
            }
            None => {}
        }
    }
    if is_headless() && s.t > 3.0 {
        upgrade_current(s);
    }
    if s.paused || with(|st| st.ab.is_some()).unwrap_or(false) {
        return;
    }
    if is_headless() && link_free(s.t, with(loaded).unwrap_or_default()) {
        warm_next();
    }
    if plugins::sleep_holds(end_here()) {
        return;
    }
    let Some(d) = s.d else { return };
    let (cf, gapless, loop_one, cur, next, fade_for, pre_for, seen) = h(|h| {
        (
            h.plan["crossfade"].as_f64().unwrap_or(0.0),
            h.plan["gapless"].as_bool().unwrap_or(false),
            loop_mode(&h.plan) == "one",
            index(&h.plan),
            next_index(&h.plan),
            h.fade_started_for,
            h.prefetched_for,
            h.tail.as_ref().map(|t| t.key),
        )
    });
    let Some(next) = (if loop_one { Some(cur) } else { next }) else {
        if d - s.t < 40.0 {
            late_radio();
        }
        return;
    };
    let gapless = gapless && (cf <= 0.0 || h(|h| stitched(&h.plan, cur, next)));
    let fading = cf > 0.0 && !gapless;
    let trim = decode::TRIM_TAILS.load(Ordering::Relaxed);
    if loop_one && !fading && !gapless && !trim {
        return;
    }
    let rate = with(|st| st.rate).unwrap_or(1.0).max(0.1);
    let key = (cur, fading, trim);
    let next_d = h(|h| h.plan["queue"][next]["durationSec"].as_f64());
    let cap = fade_cap(cf, d / rate, next_d.map(|n| n / rate));
    let end = h(|h| {
        let t = h.tail.as_ref().filter(|t| t.key == key)?;
        let last = t.end.filter(|e| *e > 0.0).map_or(d, |e| e.min(d));
        let Some(out) = t.out.as_ref().filter(|_| fading) else {
            return Some(last);
        };
        let into = t.into.as_ref().filter(|n| n.0 == next).map(|n| &n.1);
        let secs = cap * rate;
        let e = blend::end(out, into, last, d, secs);
        let passed = s.t > e - secs + rate && fade_for != Some(next);
        Some(if passed { last } else { e })
    })
    .unwrap_or(d);
    let remaining = (end - s.t) / rate;
    let left = with(|st| st.decks[st.active].out.left()).flatten();
    let remaining = left.map_or(remaining, |l| l.min(remaining));
    if (fading || trim) && d - s.t < cf + 35.0 && seen != Some(key) {
        let new = Tail {
            key,
            end: None,
            out: None,
            into: None,
        };
        h(|h| h.tail = Some(new));
        let src = s.src.clone();
        crate::rt::spawn(async move {
            let (end, out) = tail_end(src, d, fading, trim).await;
            h(|h| {
                if let Some(t) = h.tail.as_mut().filter(|t| t.key == key) {
                    (t.end, t.out) = (end, out);
                }
            });
        });
    }
    let again = Some(s.src.clone()).filter(|u| loop_one && !u.is_empty());
    let lead = if fading { cf + 30.0 } else { 12.0 };
    let busy = with(|st| st.fading).unwrap_or(false);
    if remaining < lead && pre_for != Some(next) && !busy {
        h(|h| h.prefetched_for = Some(next));
        if let Some(u) = &again {
            preroll_or_retry(u, fading, next);
            if fading {
                crate::rt::spawn(listen_ahead(u.clone(), next));
            }
        } else if let Some(id) = h(|h| track_id(&h.plan, next)).filter(|id| !crate::live::is_id(id))
        {
            crate::rt::spawn(async move {
                let id = clips::settle(next).await.unwrap_or(id);
                let url = match resolve(&id).await {
                    None if is_headless() => {
                        other_version(h(|h| h.plan["queue"][next].clone())).await
                    }
                    u => u,
                };
                if let Some(u) = url {
                    preroll_or_retry(&u, fading, next);
                    if fading {
                        listen_ahead(u, next).await;
                    }
                }
            });
        }
    }
    let automix = fading && h(|h| h.plan["automix"].as_bool().unwrap_or(false));
    let cap = if automix && d - s.t < cf + 25.0 {
        automix_cap(cap, rate, end, d, &s.src, next)
    } else {
        cap
    };
    let fade = if trim && !fading && end < d {
        (remaining <= 0.0).then_some(0.0)
    } else {
        auto_fade(cap, gapless, remaining)
    };
    if let Some(fade) = fade {
        if !s.crossfading && fade_for != Some(next) {
            h(|h| h.fade_started_for = Some(next));
            spawn_once(start_index(next, fade, again));
        }
    } else if automix
        && !s.crossfading
        && fade_for != Some(next)
        && remaining > cap
        && remaining - cap < 0.3
    {
        let (wait, t0) = (remaining - cap, s.t);
        h(|h| h.fade_started_for = Some(next));
        spawn_once(async move {
            tokio::time::sleep(Duration::from_secs_f64(wait)).await;
            let now = snapshot();
            if now.paused || (now.t - t0 - wait * rate).abs() > 0.3 {
                h(|h| h.fade_started_for = None);
                return;
            }
            start_index(next, cap, again).await
        });
    }
}

fn automix_cap(cap: f64, rate: f64, end: f64, d: f64, src: &str, next: usize) -> f64 {
    let (beats, next_bpm, entry) = h(|h| {
        (
            h.beats.clone(),
            h.next_bpm.clone(),
            h.plan["queue"][next].clone(),
        )
    });
    if beats.as_ref().map(|b| b.0.as_str()) != Some(src) {
        let src = src.to_string();
        h(|h| h.beats = Some((src.clone(), None)));
        crate::rt::spawn(async move {
            let from = (d - 30.0).max(0.0);
            let t = with_buf(src.clone(), move |buf| {
                decode::tempo(buf, from, 30.0).ok().flatten()
            })
            .await;
            h(|h| {
                if h.beats.as_ref().is_some_and(|b| b.0 == src) {
                    h.beats = Some((src, t));
                }
            });
        });
        return cap;
    }
    let id = entry["id"].as_str().unwrap_or("").to_string();
    if !id.is_empty() && next_bpm.as_ref().map(|n| &n.0) != Some(&id) {
        h(|h| h.next_bpm = Some((id.clone(), None)));
        let dur = entry["durationSec"].as_f64().unwrap_or(0.0);
        let id = id.clone();
        crate::rt::spawn(async move {
            let bpm = super::feel(&id, dur, true, None, false)
                .await
                .ok()
                .and_then(|f| f.bpm);
            h(|h| {
                if h.next_bpm.as_ref().is_some_and(|n| n.0 == id) {
                    h.next_bpm = Some((id, bpm));
                }
            });
        });
    }
    let Some(cur) = beats.and_then(|b| b.1) else {
        return cap;
    };
    let next_bpm = next_bpm.filter(|n| n.0 == id).and_then(|n| n.1);
    super::tempo::automix_fade(cap * rate, end, cur, next_bpm).map_or(cap, |f| f / rate)
}

pub fn fade_cap(cf: f64, cur: f64, next: Option<f64>) -> f64 {
    let c = cf.min(cur / 4.0);
    next.filter(|n| *n > 0.0).map_or(c, |n| c.min(n / 4.0))
}

pub fn auto_fade(cf: f64, gapless: bool, remaining: f64) -> Option<f64> {
    if remaining.is_nan() || remaining <= 0.0 {
        return None;
    }
    if gapless {
        return (remaining <= 0.6 && remaining > 0.03).then_some(0.08);
    }
    (cf > 0.0 && remaining <= cf && remaining > 0.35).then_some(remaining.max(1.0))
}

fn log_current(listened: f64) {
    if let Some(play) = take_play(listened) {
        crate::rt::spawn_blocking(move || {
            if crate::db::log_play(&play).is_ok() {
                crate::host::emit(
                    "zenith-play",
                    serde_json::json!({ "id": play.video_id, "title": play.title }),
                );
            }
        });
    }
}

fn take_play(listened: f64) -> Option<crate::db::PlayIn> {
    let track = h(|h| h.plan["queue"][index(&h.plan)].clone());
    let s = |k: &str| track[k].as_str().unwrap_or("").to_string();
    let silent = |id: &str| crate::spotify_catalog::is_id(id) && !crate::spotify_source::has(id);
    let foreign = |id: &str| silent(id) || crate::live::is_id(id);
    let keep = plugins::keeps_history() && !foreign(&s("id"));
    let play = keep.then(|| crate::db::PlayIn {
        video_id: s("id"),
        title: s("title"),
        artist: s("artist"),
        album: track["album"].as_str().map(String::from),
        duration: track["durationSec"].as_f64(),
        listened,
        at: Some(h(|h| h.started_ms)).filter(|&t| t > 0),
    });
    h(|h| {
        h.cur_t = 0.0;
        h.heard = 0.0;
        h.tick_at = None;
        h.started_ms = crate::db::now_ms();
    });
    play
}

pub(super) fn heard_step(prev: f64, t: f64, wall_secs: f64) -> f64 {
    (t - prev).min(wall_secs * 2.0 + 1.0).max(0.0)
}

pub fn on_ended() {
    if starting().is_some() {
        return;
    }
    ERR_STREAK.store(0, Ordering::SeqCst);
    if is_headless() {
        log_current(h(|h| h.heard));
    }
    let (loop_one, next) = h(|h| (loop_mode(&h.plan) == "one", next_index(&h.plan)));
    if plugins::stop_here(end_here()) {
        save_state();
        announce(false);
        return;
    }
    if loop_one {
        run_cmd(Cmd::Seek { t: 0.0 });
        crate::rt::spawn(async {
            let _ = play().await;
            now_playing(true);
        });
        return;
    }
    match next {
        Some(n) => spawn_once(start_index(n, 0.0, None)),
        None => {
            save_state();
            announce(false);
            if is_headless() {
                extend_radio();
            }
        }
    }
}

pub fn action(action: &str) {
    if cast_action(action) {
        return;
    }
    match action {
        "toggle-play" if cancel_start() => {}
        "toggle-play" => {
            crate::mark("toggle-play");
            if snapshot().paused {
                if !snapshot().has_source {
                    if h(|h| queue_len(&h.plan)) == 0 {
                        return;
                    }
                    super::output::soon();
                    let (i, at) = h(|h| (index(&h.plan), h.resume.take()));
                    manual();
                    let manual = MANUAL.load(Ordering::SeqCst);
                    set_starting(Some(at.unwrap_or(0.0)));
                    spawn_now(async move {
                        let resumed = match at {
                            Some(t) => resume_at(i, t, manual, false).await,
                            None => false,
                        };
                        let mine = || MANUAL.load(Ordering::SeqCst) == manual;
                        if !resumed && mine() {
                            if at.is_some() && !reachable().await {
                                if mine() {
                                    h(|h| h.resume = at);
                                    resume_when_online(i, at);
                                }
                                return;
                            }
                            start_index(i, 0.0, None).await;
                        }
                        started(manual);
                        save_state();
                        announce(!snapshot().paused);
                    });
                } else {
                    crate::rt::spawn(async {
                        match play().await {
                            Err(e) if e.starts_with("AbortError") => return,
                            Err(_) => {
                                let (i, t) = h(|h| (index(&h.plan), h.cur_t));
                                return spawn_once(recover(i, t, true));
                            }
                            Ok(_) => {}
                        }
                        save_state();
                        announce(true);
                    });
                }
            } else {
                pause();
            }
        }
        "next" => {
            if let Some(n) = h(|h| next_index(&h.plan)) {
                play_at(n);
            } else if is_headless() {
                radio::next_from_radio();
            }
        }
        "prev" => {
            if shown_position(&snapshot()) > 3.0 && !on_air() {
                seek_to(0.0);
            } else if let Some(p) = h(|h| go_back(&mut h.played, &h.plan)) {
                h(|h| h.last = None);
                play_at(p);
            }
        }
        "seek-forward" => {
            let s = snapshot();
            let to = shown_position(&s) + 10.0;
            seek_to(s.d.map_or(to, |d| to.min(d)));
        }
        "seek-back" => seek_to((shown_position(&snapshot()) - 10.0).max(0.0)),
        "volume-up" | "volume-down" => {
            let way = if action == "volume-up" { 1.0 } else { -1.0 };
            set_volume(with(|st| st.master).unwrap_or(0.8) + way * volume_step());
        }
        "mute" => {
            let (m, v) = with(|st| (st.muted, st.master)).unwrap_or((false, 0.8));
            if v <= 0.0 {
                let last = LOUD.lock().unwrap_or_else(|p| p.into_inner()).0;
                set_volume(last);
            } else {
                run_cmd(Cmd::Muted { m: !m });
                now_playing(true);
            }
        }
        _ => {
            if let Some(t) = action
                .strip_prefix("seek:")
                .and_then(|v| v.parse::<f64>().ok())
            {
                if t.is_finite() && t >= 0.0 {
                    seek_to(t);
                }
            } else if let Some(v) = action
                .strip_prefix("volume:")
                .and_then(|v| v.parse::<f64>().ok())
            {
                set_volume(v);
            } else if let Some(m) = action.strip_prefix("loop:") {
                h(|h| {
                    if let Some(o) = h.plan.as_object_mut() {
                        o.insert("loopMode".into(), m.into());
                    }
                });
                save_state();
                media_meta(!shown_snapshot().paused);
            } else {
                crate::host::deliver("zenith-tray-action", action, true);
            }
        }
    }
    crate::remote::publish_changed();
}

static LOUD: Mutex<(f64, Option<(f64, Instant)>)> = Mutex::new((0.5, None));

fn loudness(v: f64) {
    let mut s = LOUD.lock().unwrap_or_else(|p| p.into_inner());
    match s.1.replace((v, Instant::now())) {
        Some((was, at)) if was > 0.0 && at.elapsed() >= Duration::from_secs(1) => s.0 = was,
        None => {
            let saved = crate::prefs::value("zenith_volume").and_then(|v| v.parse().ok());
            s.0 = saved.filter(|v| *v > 0.0).unwrap_or(s.0);
        }
        _ => {}
    }
}

fn set_volume(v: f64) {
    if !v.is_finite() {
        return;
    }
    loudness(v);
    run_cmd(Cmd::Volume {
        v: v.clamp(0.0, 1.0),
    });
    if v > 0.0 && snapshot().muted {
        run_cmd(Cmd::Muted { m: false });
    }
    media_meta(!snapshot().paused);
    now_playing(true);
}

pub fn play_queue(queue: Vec<Value>, i: usize, from: Option<&str>) {
    log_current(h(|h| h.heard));
    let (queue, i) = around(queue, i);
    h(|h| {
        h.plan["queue"] = Value::from(slim_all(queue));
        h.plan["index"] = Value::from(i as u64);
        h.plan["offset"] = Value::from(0);
        h.plan["shuffle"] = Value::from(false);
        h.plan["playingFrom"] = from.map_or(Value::Null, Value::from);
        h.queue_rev += 1;
        h.fade_started_for = None;
        h.prefetched_for = None;
    });
    play_at(i);
}

pub fn swap_current(track: Value, at: f64) {
    let (i, rev) = h(|h| (index(&h.plan), h.queue_rev));
    let edit = QueueEdit {
        base: rev,
        full: false,
        start: i,
        delete: 1,
        insert: vec![track],
        index: Some(i),
    };
    if edit_queue(edit).is_err() {
        return;
    }
    let playing = !snapshot().paused;
    manual();
    if !playing {
        h(|h| h.resume = Some(at).filter(|t| *t > 0.0));
        run_cmd(Cmd::ClearSrc);
        save_state();
        announce(false);
        return;
    }
    let manual_at = MANUAL.load(Ordering::SeqCst);
    spawn_now(async move {
        if !resume_at(i, at.max(0.0), manual_at, false).await {
            start_index(i, 0.0, None).await;
        }
        save_state();
        announce(!snapshot().paused);
    });
}

pub fn switch_dub(dub: &str) {
    let (i, id) = h(|h| (index(&h.plan), track_id(&h.plan, index(&h.plan))));
    let Some(id) = id else {
        return;
    };
    let was = crate::dubs::chosen(&id);
    crate::dubs::choose(&id, dub);
    manual();
    let manual = MANUAL.load(Ordering::SeqCst);
    spawn_now(async move {
        crate::heard::forget(&id);
        let url = crate::stream::get_stream_url(id.clone(), Some(true)).await;
        let Some(url) = url.ok().flatten() else {
            crate::dubs::choose(&id, was.as_deref().unwrap_or(""));
            let kind = crate::stream::stream_last_failure(Some(id.clone()));
            return tell_failed(&id, kind.as_deref(), true);
        };
        if !still_on(i, manual) {
            return;
        }
        let s = snapshot();
        let ab = with(|st| st.ab).flatten();
        run_cmd(Cmd::ClearSrc);
        run_cmd(Cmd::SetSrc { url });
        if let Some((a, b)) = ab {
            run_cmd(Cmd::Loop {
                a: Some(a),
                b: Some(b),
            });
        }
        run_cmd(Cmd::Seek {
            t: shown_position(&s),
        });
        if !s.paused {
            let _ = play().await;
        }
        save_state();
        announce(!snapshot().paused);
    });
}

pub fn reopen() {
    let s = snapshot();
    if !s.has_source || s.src.is_empty() {
        return;
    }
    run_cmd(Cmd::SetSrc { url: s.src });
    run_cmd(Cmd::Seek { t: s.t });
    if !s.paused {
        crate::rt::spawn(async {
            let _ = play().await;
        });
    }
}

pub fn jump(i: usize) {
    play_at(i);
}

pub fn load_paused(i: usize) {
    manual();
    run_cmd(Cmd::ClearSrc);
    let (id, manual) = h(|h| {
        h.resume = None;
        (track_id(&h.plan, i), MANUAL.load(Ordering::SeqCst))
    });
    let Some(id) = id.filter(|id| crate::cast::live().is_none() && !crate::live::is_id(id)) else {
        return;
    };
    crate::rt::spawn(async move {
        let id = spotify::settle(i).await.unwrap_or(id);
        if let Some(url) = resolve(&id)
            .await
            .filter(|_| still_on(i, manual) && !snapshot().has_source)
        {
            run_cmd(Cmd::SetSrc { url });
            let (track, from) =
                h(|h| (h.plan["queue"][i].clone(), h.plan["playingFromId"].clone()));
            plugins::began(&track, false, from.as_str());
        }
    });
}

pub fn log_removed() {
    log_current(h(|h| h.heard));
}

fn play_at(i: usize) {
    crate::mark("play");
    let again = starting().is_some();
    manual();
    if crate::cast::live().is_some() {
        cast_at(i);
        return;
    }
    super::output::soon();
    let old = super::snapshot();
    let fade = if old.has_source && !old.paused {
        h(|h| skip_fade(&h.plan))
    } else {
        0.0
    };
    log_current(h(|h| h.heard));
    h(|h| {
        h.plan["index"] = Value::from(i as u64);
        h.resume = None;
        h.fade_started_for = None;
        h.prefetched_for = None;
        h.tail = None;
    });
    set_starting(Some(0.0));
    if fade <= 0.0 {
        run_cmd(Cmd::ClearSrc);
    }
    crate::host::emit("zenith-track", Value::Null);
    let manual = MANUAL.load(Ordering::SeqCst);
    spawn_now(async move {
        if again {
            tokio::time::sleep(Duration::from_millis(150)).await;
        }
        if MANUAL.load(Ordering::SeqCst) == manual {
            start_index(i, fade, None).await;
            started(manual);
        }
    });
}

fn started(manual: u64) {
    if MANUAL.load(Ordering::SeqCst) == manual {
        set_starting(None);
        crate::host::emit("zenith-track", Value::Null);
    }
}
