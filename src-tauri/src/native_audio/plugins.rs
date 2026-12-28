// Wtyczki, które bez okna robi Rust: scrobbling, webhook, SponsorBlock i wyłącznik czasowy.
// Konfiguracja przychodzi z ustawień, a stan wraca przy starcie z pliku.

use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Instant;

use super::Snapshot;

pub enum Act {
    Seek(f64),
    Pause,
    Next,
}

#[derive(Default)]
struct Listen {
    id: String,
    title: String,
    artist: String,
    album: String,
    cover: String,
    duration: f64,
    start_ms: u64,
    listened: f64,
    since: Option<Instant>,
    done: bool,
    // pominięcia ocenia silnik (filters.rs)
    filtered: bool,
}

#[derive(Debug, Default, PartialEq)]
pub struct Seg {
    start: f64,
    end: f64,
    video: f64,
    kind: &'static str,
}

#[derive(Default)]
struct St {
    cfg: Value,
    cur: Option<Listen>,
    failed: Vec<Value>,
    // None: zapytanie w drodze albo nieudane, ponowienie po minucie
    segs: HashMap<String, Option<Vec<Seg>>>,
    seg_retry: HashMap<String, Instant>,
    kept: Vec<(f64, f64)>,
    last_jump: f64,
    sleep_ends: u64,
    // "track", "album" albo "queue": stop na końcu utworu zamiast odliczania minut
    stop_after: Option<String>,
    active: bool,
    skipped_for: String,
    // kolejka z samymi zablokowanymi nie może przewijać się bez końca
    skips: u32,
}

static ST: Mutex<Option<St>> = Mutex::new(None);

fn st<R>(f: impl FnOnce(&mut St) -> R) -> R {
    let mut g = ST.lock().unwrap_or_else(|p| p.into_inner());
    f(g.get_or_insert_with(St::default))
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

// prywatna sesja trwa do zamknięcia aplikacji, więc nie trafia do pliku stanu
static PRIVATE: AtomicBool = AtomicBool::new(false);

pub fn is_private() -> bool {
    PRIVATE.load(Ordering::SeqCst)
}

pub fn set_private(on: bool) {
    PRIVATE.store(on, Ordering::SeqCst);
}

/// W prywatnej sesji milknie wszystko, co wynosi odsłuchy poza aplikację.
fn silenced(k: &str, private: bool) -> bool {
    private && matches!(k, "lastfm" | "listenbrainz" | "ytmHistory" | "webhook")
}

fn on(cfg: &Value, k: &str) -> bool {
    cfg[k].as_bool().unwrap_or(false) && !silenced(k, is_private())
}

/// Historia na tym komputerze: wyłącza ją przełącznik w ustawieniach albo prywatna sesja.
pub fn keeps_history() -> bool {
    !is_private() && st(|s| s.cfg["history"].as_bool().unwrap_or(true))
}

pub fn scrobble_threshold(d: f64) -> f64 {
    (d / 2.0).min(240.0)
}

pub fn configure(plugins: &Value) {
    st(|s| apply_cfg(s, plugins));
}

/// Przełączniki z ustawień; wyłącznik czasowy i licznik odsłuchu żyją tylko w tej kopii, więc zostają.
pub fn settings(plugins: &Value) {
    st(|s| keep_own(s, plugins));
}

fn keep_own(s: &mut St, plugins: &Value) {
    let mut cfg = plugins.clone();
    for k in ["sleep", "handoff"] {
        cfg[k] = s.cfg[k].take();
    }
    s.cfg = cfg;
}

fn apply_cfg(s: &mut St, plugins: &Value) {
    // tylko zmiana od okna przestawia licznik; ten sam plan po jego zużyciu nie może uzbroić go drugi raz
    if plugins["sleep"] != s.cfg["sleep"] {
        set_sleep(s, &plugins["sleep"]);
    }
    s.cfg = plugins.clone();
}

fn set_sleep(s: &mut St, v: &Value) {
    let kind = v["kind"].as_str().unwrap_or("");
    s.sleep_ends = match kind {
        "time" => v["endsAt"].as_f64().map_or(0, |t| t.max(0.0) as u64),
        _ => 0,
    };
    s.stop_after = matches!(kind, "track" | "album" | "queue").then(|| kind.to_string());
}

/// Co kończy się razem z bieżącym utworem; koniec kolejki to też koniec albumu.
#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
pub enum End {
    Track,
    Album,
    Queue,
}

fn holds(s: &St, end: End) -> bool {
    match s.stop_after.as_deref() {
        Some("track") => true,
        Some("album") => end >= End::Album,
        Some("queue") => end == End::Queue,
        _ => false,
    }
}

/// Zatrzymanie po utworze, albumie albo kolejce: crossfade, gapless ani radio nie mogą zacząć następnego.
pub fn sleep_holds(end: End) -> bool {
    st(|s| holds(s, end))
}

/// Koniec utworu: true, gdy tu trzeba stanąć; wybór jest jednorazowy, więc wtedy znika.
pub fn stop_here(end: End) -> bool {
    st(|s| {
        let stop = holds(s, end);
        if stop {
            s.stop_after = None;
        }
        stop
    })
}

/// Wyłącznik czasowy; `Value::Null` go zdejmuje.
pub fn set_sleep_native(v: Value) {
    st(|s| {
        set_sleep(s, &v);
        s.cfg["sleep"] = v;
    });
    crate::remote::publish_changed();
}

/// Minął termin wyłącznika; prawda pada raz.
fn sleep_due(s: &mut St) -> bool {
    let due = s.sleep_ends > 0 && now_ms() >= s.sleep_ends;
    if due {
        s.sleep_ends = 0;
    }
    due
}

/// Ostatnie pół minuty wyłącznika gra coraz ciszej, bo nagła cisza potrafi obudzić.
pub fn sleep_fade() -> f64 {
    st(|s| fade_left(s.sleep_ends, now_ms()))
}

fn fade_left(ends: u64, now: u64) -> f64 {
    match ends {
        0 => 1.0,
        _ => (ends.saturating_sub(now) as f64 / 30_000.0).min(1.0),
    }
}

/// Zegar silnika stoi, gdy gra telewizor, więc o termin pyta wtedy jego stan.
pub fn sleep_over() -> bool {
    st(sleep_due)
}

// termin minął na pauzie, więc „graj” zaczyna bez wyłącznika; między dwoma utworami dalej obowiązuje
fn drop_missed_sleep(s: &mut St) {
    if s.cur.as_ref().is_none_or(|c| c.since.is_none()) {
        sleep_due(s);
    }
}

/// Dla zasobnika: tryb „po utworze”, „po albumie”, „po kolejce” albo sekundy do końca odliczania.
pub fn sleep_now() -> (Option<String>, u64) {
    let (after, ends) = st(|s| (s.stop_after.clone(), s.sleep_ends));
    (after, ends.saturating_sub(now_ms()).div_ceil(1000))
}

fn listen_of(track: &Value, playing: bool, from: Option<&str>) -> Listen {
    let s = |k: &str| track[k].as_str().unwrap_or("").to_string();
    Listen {
        id: s("id"),
        title: s("title"),
        artist: crate::scrobble_clean::credited_artist(&s("artist")).to_string(),
        album: s("album"),
        cover: [s("coverLarge"), s("cover")]
            .into_iter()
            .find(|c| !c.is_empty())
            .unwrap_or_default(),
        duration: track["durationSec"].as_f64().unwrap_or(0.0),
        start_ms: now_ms(),
        since: playing.then(Instant::now),
        filtered: super::is_headless() && crate::filters::skips(track, from),
        ..Default::default()
    }
}

fn tally(s: &mut St) {
    if let Some(c) = s.cur.as_mut() {
        if let Some(t) = c.since {
            c.listened += t.elapsed().as_secs_f64();
            c.since = Some(Instant::now());
        }
    }
}

fn scrobble_json(c: &Listen) -> Value {
    json!({
        "artist": c.artist,
        "track": c.title,
        "album": c.album,
        "duration": c.duration.round() as u64,
        "timestamp": c.start_ms / 1000,
        "video_id": c.id,
    })
}

async fn send(job: &Value) -> bool {
    let body = job["s"].clone();
    if job["service"] == "lastfm" {
        match serde_json::from_value(body) {
            Ok(t) => crate::lastfm::lastfm_scrobble(t).await.is_ok(),
            Err(_) => false,
        }
    } else {
        match serde_json::from_value(body) {
            Ok(t) => crate::listenbrainz::listenbrainz_submit(t).await.is_ok(),
            Err(_) => false,
        }
    }
}

/// Odsłuchy z czasu bez sieci, po jednym; wpis schodzi z listy dopiero wysłany, a odrzucony czeka na jej końcu.
async fn send_missed() {
    let left = st(|s| s.failed.len());
    for _ in 0..left {
        let Some(job) = st(|s| s.failed.first().cloned()) else {
            return;
        };
        let sent = send(&job).await;
        st(|s| {
            if s.failed.first() == Some(&job) {
                s.failed.remove(0);
                if !sent {
                    s.failed.push(job);
                }
            }
        });
        if !sent {
            return;
        }
    }
}

fn maybe_scrobble(s: &mut St) {
    let Some(c) = s.cur.as_mut() else { return };
    // odsłuch bez wykonawcy lub tytułu serwisy odrzucają na stałe
    if c.done
        || c.duration <= 30.0
        || c.listened < scrobble_threshold(c.duration)
        || c.artist.trim().is_empty()
        || c.title.trim().is_empty()
    {
        return;
    }
    c.done = true;
    let body = scrobble_json(c);
    let lastfm = on(&s.cfg, "lastfm");
    let lb = on(&s.cfg, "listenbrainz");
    let ytm = on(&s.cfg, "ytmHistory").then(|| c.id.clone());
    if !super::engine().is_some_and(|e| e.live) {
        return;
    }
    // nieudany ping nie wraca później jako odtworzenie o innej porze
    if !is_private() {
        crate::media_server::report(&c.id, true, c.start_ms);
    }
    if let Some(id) = ytm {
        crate::rt::spawn(async move {
            let _ = crate::ytm_api::report_play(&id).await;
        });
    }
    crate::rt::spawn(async move {
        let mut failed = Vec::new();
        for (on, service) in [(lastfm, "lastfm"), (lb, "listenbrainz")] {
            let job = json!({ "service": service, "s": body });
            if on && !send(&job).await {
                failed.push(job);
            }
        }
        // przy starym oknie kolejkę nieudanych opróżnia ono
        if failed.is_empty() {
            if (lastfm || lb) && super::is_headless() {
                send_missed().await;
            }
        } else {
            st(|s| {
                s.failed.extend(failed);
                let over = s
                    .failed
                    .len()
                    .saturating_sub(crate::other_players::KEEP_FAILED);
                s.failed.drain(..over);
            });
        }
    });
}

fn announce_track(cfg: &Value, c: &Listen) {
    if !super::engine().is_some_and(|e| e.live) {
        return;
    }
    let lastfm = on(cfg, "lastfm");
    let lb = on(cfg, "listenbrainz");
    let hook = cfg["webhook"]
        .as_str()
        .filter(|_| !silenced("webhook", is_private()))
        .map(String::from);
    if !is_private() {
        crate::media_server::report(&c.id, false, c.start_ms);
    }
    // opis stacji radiowej to nie wykonawca
    if c.artist.is_empty() || c.title.is_empty() || crate::live::is_id(&c.id) {
        return;
    }
    let np = json!({
        "artist": c.artist,
        "track": c.title,
        "album": c.album,
        "duration": (c.duration > 0.0).then(|| c.duration.round() as u64),
        "video_id": c.id,
    });
    let hook_body = json!({
        "event": "track_change",
        "title": c.title,
        "artist": c.artist,
        "id": c.id,
        "position": 0,
        "duration": c.duration,
        "isPlaying": true,
        "coverUrl": c.cover,
        "timestamp": now_ms(),
    })
    .to_string();
    crate::rt::spawn(async move {
        if lastfm {
            if let Ok(t) = serde_json::from_value(np.clone()) {
                let _ = crate::lastfm::lastfm_now_playing(t).await;
            }
        }
        if lb {
            if let Ok(t) = serde_json::from_value(np) {
                let _ = crate::listenbrainz::listenbrainz_now_playing(t).await;
            }
        }
        if let Some(url) = hook {
            match crate::send_webhook(&url, hook_body).await {
                Ok(200..=299) => {}
                Ok(code) => crate::diag::warn(format!("[webhook] answered HTTP {code}")),
                Err(e) => crate::diag::warn(format!("[webhook] not sent: {e}")),
            }
        }
    });
}

/// Okno właśnie zniknęło: bieżący utwór gra dalej, więc licznik odsłuchu przejmujemy od JS.
pub fn began(track: &Value, playing: bool, from: Option<&str>) {
    st(|s| {
        let mut c = listen_of(track, playing, from);
        let h = &s.cfg["handoff"];
        if h["id"].as_str() == Some(c.id.as_str()) {
            c.listened = h["listened"].as_f64().unwrap_or(0.0);
            c.done = h["done"].as_bool().unwrap_or(false);
            c.start_ms = h["start"].as_u64().unwrap_or(c.start_ms);
            if let Some(d) = h["duration"].as_f64().filter(|d| *d > 0.0) {
                c.duration = d;
            }
        }
        s.cur = Some(c);
        s.active = true;
        s.kept.clear();
        s.last_jump = f64::NAN;
    });
}

pub fn track_started(track: &Value, from: Option<&str>) {
    st(|s| {
        drop_missed_sleep(s);
        tally(s);
        maybe_scrobble(s);
        let c = listen_of(track, true, from);
        if super::is_headless() {
            crate::filters::ai_tick();
        }
        announce_track(&s.cfg, &c);
        s.cur = Some(c);
        s.kept.clear();
        s.last_jump = f64::NAN;
    });
}

pub fn play_state(playing: bool) {
    st(|s| {
        tally(s);
        maybe_scrobble(s);
        if playing {
            drop_missed_sleep(s);
        }
        if let Some(c) = s.cur.as_mut() {
            c.since = if playing {
                c.since.or_else(|| Some(Instant::now()))
            } else {
                None
            };
        }
    });
}

/// Sekundy do końca wyłącznika czasowego dla telefonu z pilotem; 0, gdy nie odlicza.
pub fn sleep_left() -> u64 {
    sleep_now().1
}

/// Mini odtwarzacz przewinął w środek fragmentu: użytkownik chce go usłyszeć.
pub fn on_seek(t: f64) {
    st(|s| {
        if t == s.last_jump {
            return;
        }
        let Some(id) = s.cur.as_ref().map(|c| c.id.clone()) else {
            return;
        };
        if let Some(Some(segs)) = s.segs.get(&id) {
            let hit: Vec<(f64, f64)> = segs
                .iter()
                .filter(|g| t >= g.start && t < g.end)
                .map(|g| (g.start, g.end))
                .collect();
            s.kept.extend(hit);
        }
    });
}

pub fn tick(snap: &Snapshot) -> Option<Act> {
    st(|s| {
        tally(s);
        let d = snap.d.unwrap_or(0.0);
        if let Some(c) = s.cur.as_mut() {
            if d > 0.0 {
                c.duration = d;
            }
            // pętla jednego utworu: powrót na start po przesłuchaniu to nowe odtworzenie
            let since_start = now_ms().saturating_sub(c.start_ms) as f64 / 1000.0;
            if c.done && snap.t < 3.0 && d > 0.0 && since_start >= d - 5.0 {
                use std::mem::take;
                *c = Listen {
                    id: take(&mut c.id),
                    title: take(&mut c.title),
                    artist: take(&mut c.artist),
                    album: take(&mut c.album),
                    cover: take(&mut c.cover),
                    duration: c.duration,
                    start_ms: now_ms(),
                    since: c.since,
                    filtered: c.filtered,
                    ..Default::default()
                };
            }
        }
        maybe_scrobble(s);
        if let Some(a) = skip_blocked(s) {
            return Some(a);
        }
        if sleep_due(s) && !snap.paused {
            return Some(Act::Pause);
        }
        if !on(&s.cfg, "sponsorblock") || snap.paused {
            return None;
        }
        sponsor_jump(s, snap.t, d)
    })
}

// JS liczy listę z kolejki: wykonawcy zablokowani ręcznie i artyści z listy muzyki AI
fn skip_blocked(s: &mut St) -> Option<Act> {
    let id = s.cur.as_ref()?.id.clone();
    if id.is_empty() || s.skipped_for == id {
        return None;
    }
    let listed = s.cur.as_ref().is_some_and(|c| c.filtered)
        || s.cfg["skip"]
            .as_array()
            .is_some_and(|a| a.iter().any(|v| v.as_str() == Some(id.as_str())));
    if !listed {
        s.skips = 0;
        return None;
    }
    s.skipped_for = id;
    s.skips += 1;
    // pauza zamiast grania tego, co miało nie grać
    Some(if s.skips <= 10 { Act::Next } else { Act::Pause })
}

fn sponsor_jump(s: &mut St, t: f64, d: f64) -> Option<Act> {
    let id = s.cur.as_ref()?.id.clone();
    let valid = id.len() == 11
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if !valid || crate::local_files::is_local_id(&id) || d <= 0.0 || !t.is_finite() {
        return None;
    }
    match s.segs.get(&id) {
        Some(Some(segs)) => {
            for g in segs {
                // fragment z innej wersji filmu przeskoczyłby nie to miejsce
                if g.video > 0.0 && (g.video - d).abs() > 3.0 {
                    continue;
                }
                if !skips(&s.cfg, g.kind)
                    || g.end - g.start >= 0.9 * d
                    || s.kept.contains(&(g.start, g.end))
                {
                    continue;
                }
                let to = if g.end >= d - 1.0 { d - 0.25 } else { g.end };
                // fragment bywa dłuższy od samego dźwięku, a skok w to samo miejsce wracałby bez końca
                if t >= g.start && t < to.min(g.end - 0.3) {
                    s.last_jump = to;
                    return Some(Act::Seek(to));
                }
            }
            None
        }
        Some(None) => {
            if s.seg_retry
                .get(&id)
                .is_some_and(|at| at.elapsed().as_secs() >= 60)
            {
                s.segs.remove(&id);
            }
            None
        }
        None => {
            if s.segs.len() > 300 {
                s.segs.clear();
                s.seg_retry.clear();
            }
            s.segs.insert(id.clone(), None);
            s.seg_retry.insert(id.clone(), Instant::now());
            crate::rt::spawn(load_segments(id));
            None
        }
    }
}

/// Rodzaje fragmentów i czy skakać bez pytania; o wszystkie pyta raz, żeby zmiana w ustawieniach działała od razu.
pub const SEGMENTS: [(&str, bool); 7] = [
    ("music_offtopic", true),
    ("sponsor", true),
    ("selfpromo", true),
    ("interaction", true),
    ("intro", false),
    ("outro", false),
    ("preview", false),
];

/// Wybór z ustawień; plan bez niego (stary zapis) skacze tak jak dotąd.
fn skips(cfg: &Value, kind: &str) -> bool {
    match cfg["segments"].as_array() {
        Some(a) => a.iter().any(|k| k == kind),
        None => SEGMENTS.iter().any(|s| s.0 == kind && s.1),
    }
}

pub fn parse_segments(v: &Value, id: &str) -> Vec<Seg> {
    let Some(video) = v
        .as_array()
        .and_then(|a| a.iter().find(|x| x["videoID"].as_str() == Some(id)))
    else {
        return Vec::new();
    };
    let mut out: Vec<Seg> = video["segments"]
        .as_array()
        .map(|a| a.as_slice())
        .unwrap_or(&[])
        .iter()
        .filter(|g| g["actionType"].as_str().is_none_or(|a| a == "skip"))
        .filter_map(|g| {
            let kind = SEGMENTS.iter().find(|s| g["category"] == s.0)?.0;
            let start = g["segment"][0].as_f64()?;
            let end = g["segment"][1].as_f64()?;
            let video = g["videoDuration"].as_f64().unwrap_or(0.0);
            (end - start > 0.5).then_some(Seg {
                start,
                end,
                video,
                kind,
            })
        })
        .collect();
    out.sort_by(|a, b| a.start.total_cmp(&b.start));
    out
}

async fn load_segments(id: String) {
    use sha2::Digest;
    let hash = sha2::Sha256::digest(id.as_bytes());
    let prefix: String = hash.iter().take(2).map(|b| format!("{b:02x}")).collect();
    let all = serde_json::json!(SEGMENTS.map(|s| s.0)).to_string();
    let url = format!(
        "https://sponsor.ajay.app/api/skipSegments/{prefix}?categories={}&actionType=skip",
        url::form_urlencoded::byte_serialize(all.as_bytes()).collect::<String>()
    );
    let Some(c) = crate::player::client("", 8, true) else {
        return;
    };
    let res = match c.get(url).send().await {
        Ok(r) => r,
        Err(_) => return,
    };
    let segs = match res.status().as_u16() {
        404 => Vec::new(),
        200 => {
            let body = crate::rules::body(res, 4 << 20).await.ok();
            let Some(v) = body.and_then(|b| serde_json::from_slice(&b).ok()) else {
                return;
            };
            parse_segments(&v, &id)
        }
        _ => return,
    };
    st(|s| {
        s.segs.insert(id, Some(segs));
    });
}

/// Po starcie liczniki z pliku stanu wracają do silnika.
pub fn restore(ext: &Value) {
    st(|s| restore_into(s, ext));
}

fn restore_into(s: &mut St, ext: &Value) {
    s.cfg["handoff"] = ext["handoff"].clone();
    let over = ext["sleep"]["endsAt"]
        .as_f64()
        .is_some_and(|t| t <= now_ms() as f64);
    if s.cfg["sleep"].is_null() && !over {
        set_sleep(s, &ext["sleep"]);
        s.cfg["sleep"] = ext["sleep"].clone();
    }
    if let Some(f) = ext["failed"].as_array() {
        s.failed.extend(f.iter().cloned());
    }
}

/// Odsłuchy, których 4.x nie zdążyło wysłać; pójdą po pierwszym udanym jak te z tej wersji.
pub(crate) fn missed_listens(service: &str, list: Vec<Value>) {
    st(|s| {
        let jobs = list
            .into_iter()
            .map(|t| json!({ "service": service, "s": t }));
        s.failed.extend(jobs);
    });
}

/// To samo do pliku stanu, gdy aplikacja kończy się bez okna; nic nie zeruje.
pub fn persist() -> Value {
    st(|s| state_json(s))
}

fn state_json(s: &St) -> Value {
    json!({
        "handoff": s.cur.as_ref().map(|c| json!({
            "id": c.id,
            "listened": c.listened,
            "done": c.done,
            "start": c.start_ms,
            "duration": c.duration,
        })),
        "failed": s.failed,
        "sleep": match s.stop_after.as_deref() {
            Some(k) => json!({ "kind": k }),
            None if s.sleep_ends > 0 => json!({ "kind": "time", "endsAt": s.sleep_ends }),
            None => Value::Null,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_private_session_silences_only_what_reports_listens() {
        for k in ["lastfm", "listenbrainz", "ytmHistory", "webhook"] {
            assert!(silenced(k, true) && !silenced(k, false), "{k}");
        }
        assert!(!silenced("sponsorblock", true));
    }

    #[test]
    fn the_sleep_timer_gets_quieter_only_in_its_last_half_minute() {
        let left = |ms: u64| fade_left(100_000, 100_000 - ms);
        assert_eq!(
            [left(90_000), left(30_000), left(15_000), left(0)],
            [1.0, 1.0, 0.5, 0.0]
        );
        assert_eq!((fade_left(100_000, 200_000), fade_left(0, 5)), (0.0, 1.0));
    }

    #[test]
    fn saved_counters_come_back_in_the_shape_they_were_saved() {
        let s = St {
            cur: Some(Listen {
                id: "a".into(),
                listened: 42.0,
                start_ms: 5,
                duration: 200.0,
                ..Default::default()
            }),
            failed: vec![json!({ "id": "x" })],
            stop_after: Some("track".into()),
            ..Default::default()
        };
        let ext = state_json(&s);
        let mut back = St::default();
        restore_into(&mut back, &ext);
        assert_eq!(back.cfg["handoff"], ext["handoff"]);
        assert_eq!(back.failed, s.failed);
        assert!(holds(&back, End::Track));
    }

    #[test]
    fn a_switch_reaches_the_engine_without_dropping_the_sleep_timer() {
        let mut s = St::default();
        keep_own(&mut s, &json!({ "history": true }));
        s.cfg["sleep"] = json!({ "kind": "track" });
        keep_own(&mut s, &json!({ "history": false, "lastfm": true }));
        assert!(!on(&s.cfg, "history") && on(&s.cfg, "lastfm"));
        assert_eq!(s.cfg["sleep"]["kind"], "track");
    }

    #[test]
    fn a_timer_that_ran_out_while_closed_does_not_come_back() {
        let mut s = St::default();
        restore_into(
            &mut s,
            &json!({ "sleep": { "kind": "time", "endsAt": 5_000 } }),
        );
        assert_eq!(s.sleep_ends, 0);
        let later = now_ms() + 60_000;
        restore_into(
            &mut s,
            &json!({ "sleep": { "kind": "time", "endsAt": later } }),
        );
        assert_eq!(s.sleep_ends, later);
    }

    #[test]
    fn a_timer_that_ran_out_between_songs_still_stops_the_music() {
        let mut s = St::default();
        let song = json!({ "id": "a", "title": "t", "artist": "w" });
        set_sleep(&mut s, &json!({ "kind": "time", "endsAt": 5_000.0 }));
        s.cur = Some(listen_of(&song, true, None));
        drop_missed_sleep(&mut s);
        assert!(sleep_due(&mut s) && !sleep_due(&mut s));
        // na pauzie termin przepada, żeby „graj” nie stanęło od razu
        set_sleep(&mut s, &json!({ "kind": "time", "endsAt": 5_000.0 }));
        s.cur = Some(listen_of(&song, false, None));
        drop_missed_sleep(&mut s);
        assert!(!sleep_due(&mut s));
    }

    #[test]
    fn sleep_is_one_shot_and_a_resent_plan_does_not_rearm_it() {
        let mut s = St::default();
        let track = json!({ "sleep": { "kind": "track" } });
        apply_cfg(&mut s, &track);
        assert!(holds(&s, End::Track));
        s.stop_after = None;
        apply_cfg(&mut s, &track);
        assert!(!holds(&s, End::Queue));

        set_sleep(&mut s, &json!({ "kind": "queue" }));
        assert!(!holds(&s, End::Album) && holds(&s, End::Queue));
        set_sleep(&mut s, &json!({ "kind": "album" }));
        assert!(!holds(&s, End::Track) && holds(&s, End::Album) && holds(&s, End::Queue));
        set_sleep(&mut s, &json!({ "kind": "time", "endsAt": 5_000.0 }));
        assert_eq!((s.sleep_ends, s.stop_after.is_none()), (5_000, true));
        assert_eq!(state_json(&s)["sleep"]["endsAt"], 5_000);
        set_sleep(&mut s, &Value::Null);
        assert_eq!((s.sleep_ends, state_json(&s)["sleep"].is_null()), (0, true));
    }

    #[test]
    fn threshold_is_half_capped_at_four_minutes() {
        assert_eq!(scrobble_threshold(200.0), 100.0);
        assert_eq!(scrobble_threshold(1200.0), 240.0);
    }

    #[test]
    fn listen_without_artist_is_never_scrobbled() {
        let mut s = St {
            cur: Some(Listen {
                title: "Song".into(),
                artist: " ".into(),
                duration: 200.0,
                listened: 150.0,
                ..Default::default()
            }),
            ..Default::default()
        };
        maybe_scrobble(&mut s);
        assert!(!s.cur.as_ref().unwrap().done);
    }

    #[test]
    fn segments_keep_known_kinds_and_the_first_plan_skips_as_before() {
        let v = json!([
            { "videoID": "other", "segments": [{ "segment": [1.0, 9.0], "category": "sponsor" }] },
            { "videoID": "abcdefghijk", "segments": [
                { "segment": [30.0, 40.0], "category": "music_offtopic", "actionType": "skip", "videoDuration": 200.0 },
                { "segment": [0.0, 5.0], "category": "intro" },
                { "segment": [40.0, 50.0], "category": "filler" },
                { "segment": [10.0, 10.2], "category": "sponsor" },
                { "segment": [2.0, 8.0], "category": "sponsor", "actionType": "mute" },
                { "segment": [5.0, 8.0], "category": "selfpromo" }
            ]}
        ]);
        let got = parse_segments(&v, "abcdefghijk");
        let kinds: Vec<_> = got.iter().map(|g| (g.start, g.end, g.kind)).collect();
        let want = [
            (0.0, 5.0, "intro"),
            (5.0, 8.0, "selfpromo"),
            (30.0, 40.0, "music_offtopic"),
        ];
        assert_eq!(kinds, want);
        assert_eq!(got[2].video, 200.0);
        assert!(skips(&json!({}), "selfpromo") && !skips(&json!({}), "intro"));
        assert!(skips(&json!({ "segments": ["intro"] }), "intro"));
    }

    #[test]
    fn blocked_track_is_skipped_once_and_streak_is_capped() {
        let mut s = St {
            cfg: json!({ "skip": ["a"] }),
            ..Default::default()
        };
        for i in 0..12 {
            s.cur = Some(Listen {
                id: "a".into(),
                ..Default::default()
            });
            s.skipped_for.clear();
            let paused = matches!(skip_blocked(&mut s), Some(Act::Pause));
            assert_eq!(paused, i >= 10);
            assert!(skip_blocked(&mut s).is_none());
        }
        s.cur = Some(Listen {
            id: "b".into(),
            ..Default::default()
        });
        assert!(skip_blocked(&mut s).is_none());
        assert_eq!(s.skips, 0);
    }

    #[test]
    fn sponsor_jump_skips_and_respects_kept() {
        let mut s = St {
            cfg: json!({ "sponsorblock": true }),
            cur: Some(Listen {
                id: "abcdefghijk".into(),
                ..Default::default()
            }),
            ..Default::default()
        };
        s.segs.insert(
            "abcdefghijk".into(),
            Some(vec![
                Seg {
                    start: 30.0,
                    end: 40.0,
                    video: 200.0,
                    kind: "sponsor",
                },
                Seg {
                    start: 190.0,
                    end: 200.0,
                    video: 0.0,
                    kind: "music_offtopic",
                },
            ]),
        );
        assert!(matches!(sponsor_jump(&mut s, 35.0, 200.0), Some(Act::Seek(t)) if t == 40.0));
        assert!(matches!(sponsor_jump(&mut s, 195.0, 200.0), Some(Act::Seek(t)) if t == 199.75));
        assert!(sponsor_jump(&mut s, 35.0, 260.0).is_none());
        assert!(matches!(sponsor_jump(&mut s, 195.0, 198.5), Some(Act::Seek(t)) if t == 198.25));
        assert!(sponsor_jump(&mut s, 198.25, 198.5).is_none());
        s.cfg["segments"] = json!(["music_offtopic"]);
        assert!(
            sponsor_jump(&mut s, 35.0, 200.0).is_none(),
            "sponsor is not chosen"
        );
        assert!(sponsor_jump(&mut s, 195.0, 200.0).is_some());
        s.cfg["segments"] = json!(["sponsor"]);
        assert!(sponsor_jump(&mut s, 35.0, 200.0).is_some());
        s.kept.push((30.0, 40.0));
        assert!(sponsor_jump(&mut s, 35.0, 200.0).is_none());
    }
}
