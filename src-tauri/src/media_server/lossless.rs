use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::Value;

use super::{conns, find, owner, Conn, Song};
use crate::spotify_api::{bare_title, score_match, split_artists, Song as Wanted};

pub const ON: &str = "zenith_lossless_swap";
pub const SERVER_FIRST: &str = "zenith_lossless_server_first";
const MAX_DIFF: f64 = 2.0;
const SURE: f64 = 0.85;
const TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Clone)]
enum Hit {
    Nothing,
    File(PathBuf),
    Server(Box<Song>),
}

static FOUND: Mutex<Option<HashMap<String, Hit>>> = Mutex::new(None);

fn hit(id: &str) -> Option<Hit> {
    let g = FOUND.lock().unwrap_or_else(|p| p.into_inner());
    g.as_ref()?.get(id).cloned()
}

fn keep(id: &str, h: Hit) {
    let mut g = FOUND.lock().unwrap_or_else(|p| p.into_inner());
    let m = g.get_or_insert_with(HashMap::new);
    if m.len() > 500 {
        m.retain(|_, h| !matches!(h, Hit::Nothing));
    }
    m.insert(id.to_string(), h);
}

pub fn enabled() -> bool {
    crate::prefs::value(ON).as_deref() != Some("0")
}

fn retain(stays: fn(&Hit) -> bool) {
    if let Some(m) = FOUND.lock().unwrap_or_else(|p| p.into_inner()).as_mut() {
        m.retain(|_, h| stays(h));
    }
}

pub fn clear() {
    retain(|h| matches!(h, Hit::File(_)));
    REST.lock().unwrap_or_else(|p| p.into_inner()).clear();
}

pub fn files_changed() {
    retain(|h| !matches!(h, Hit::Nothing));
}

pub fn give_up(id: &str) {
    if hit(id).is_some() {
        keep(id, Hit::Nothing);
    }
}

pub(super) fn song(id: &str) -> Option<Song> {
    match hit(id)? {
        Hit::Server(s) => Some(*s),
        _ => None,
    }
}

pub fn known(id: &str) -> bool {
    let fits = match hit(id) {
        Some(Hit::File(_)) => true,
        Some(Hit::Server(s)) => owner(&s.sid).is_some_and(|(c, _)| fits(&c)),
        _ => false,
    };
    fits && enabled()
}

fn fits(c: &Conn) -> bool {
    crate::quality::lossless_fits() || super::at_home(&c.url)
}

pub fn file(id: &str) -> Option<PathBuf> {
    match hit(id)? {
        Hit::File(p) => Some(p).filter(|p| crate::local_files::there(p)),
        _ => None,
    }
}

pub async fn url(id: &str) -> Option<String> {
    let found = hit(id)?;
    crate::stream_proxy::ensure_ready().await.ok()?;
    match found {
        Hit::Nothing => None,
        Hit::Server(s) => {
            let (c, _) = owner(&s.sid)?;
            if resting(&c) || !fits(&c) {
                return None;
            }
            let alive = tokio::time::timeout(TIMEOUT, super::ping(&c)).await;
            let alive = matches!(alive, Ok(Ok(())));
            answered(&c, alive);
            crate::stream_proxy::server_url(id).filter(|_| alive)
        }
        Hit::File(p) if crate::local_files::there(&p) => crate::stream_proxy::lossless_url(id),
        Hit::File(_) => None,
    }
}

static REST: Mutex<BTreeMap<String, (u32, Instant)>> = Mutex::new(BTreeMap::new());

fn resting(c: &Conn) -> bool {
    let g = REST.lock().unwrap_or_else(|p| p.into_inner());
    g.get(&c.key()).is_some_and(|(_, t)| *t > Instant::now())
}

fn answered(c: &Conn, ok: bool) {
    let mut g = REST.lock().unwrap_or_else(|p| p.into_inner());
    if ok {
        g.remove(&c.key());
    } else {
        let n = g.get(&c.key()).map_or(1, |r| r.0 + 1);
        g.insert(c.key(), (n, Instant::now() + pause(n)));
    }
}

fn pause(fails: u32) -> Duration {
    Duration::from_secs((30u64 << fails.clamp(1, 6).saturating_sub(1)).min(600))
}

pub async fn look_up(t: &Value, secs: Option<f64>) -> bool {
    let id = t["id"].as_str().unwrap_or("").to_string();
    let foreign = crate::downloads::valid_id(&id) && !crate::local_files::is_local_id(&id);
    if !foreign || t["upload"].is_string() || !enabled() {
        return false;
    }
    match hit(&id) {
        Some(Hit::Nothing) => return false,
        Some(Hit::File(p)) if !crate::local_files::there(&p) => {}
        Some(_) => return true,
        None => {}
    }
    let field = |k: &str| t[k].as_str().unwrap_or("").trim().to_string();
    let want = Wanted {
        title: field("title"),
        artist: crate::scrobble_clean::credited_artist(&field("artist")).to_string(),
        duration_sec: secs.or(t["durationSec"].as_f64()).filter(|d| *d > 0.0),
    };
    if want.title.is_empty() || want.artist.is_empty() || want.duration_sec.is_none() {
        return false;
    }
    let server_first = crate::prefs::value(SERVER_FIRST).as_deref() == Some("1");
    let mut found = None;
    for server in [server_first, !server_first] {
        let hit = match server {
            true => on_server(&want).await,
            false => on_disk(&want).await,
        };
        match hit {
            Some(Hit::Nothing) => found = hit,
            Some(h) => {
                keep(&id, h);
                return true;
            }
            None => {}
        }
    }
    if let Some(h) = found {
        keep(&id, h);
    }
    false
}

async fn on_disk(want: &Wanted) -> Option<Hit> {
    let w = want.clone();
    let file = crate::rt::spawn_blocking(move || crate::local_files::lossless_copy(&w));
    file.await.ok().flatten().map(Hit::File)
}

async fn on_server(want: &Wanted) -> Option<Hit> {
    let all = conns();
    let got = futures_util::future::join_all(all.iter().map(|c| on_one(c, want))).await;
    let silent = got.is_empty() || got.iter().any(Option::is_none);
    match got
        .into_iter()
        .flatten()
        .flatten()
        .max_by_key(|s| (s.bits, s.rate))
    {
        Some(s) => Some(Hit::Server(Box::new(s))),
        None => (!silent).then_some(Hit::Nothing),
    }
}

async fn on_one(c: &Conn, want: &Wanted) -> Option<Option<Song>> {
    if resting(c) || !fits(c) {
        return None;
    }
    match tokio::time::timeout(TIMEOUT, ask(c, want)).await {
        Ok(Ok(found)) => {
            answered(c, true);
            Some(found)
        }
        failed => {
            answered(c, false);
            let why = match failed {
                Ok(Err(e)) => e,
                _ => "timeout".into(),
            };
            crate::diag::warn(format!("[server] no answer about a lossless copy: {why}"));
            None
        }
    }
}

pub(super) async fn ask(c: &Conn, want: &Wanted) -> Result<Option<Song>, String> {
    let title = bare_title(&want.title);
    let artist = split_artists(&want.artist);
    let artist = artist.first().map_or("", String::as_str);
    for q in [title.clone(), format!("{title} {artist}")] {
        let (songs, _) = find(c, &q, 50, TIMEOUT.as_secs()).await?;
        let few = songs.len() < 50;
        if let Some(s) = pick(want, songs) {
            return Ok(Some(s));
        }
        if few {
            break;
        }
    }
    Ok(None)
}

pub(super) fn pick(want: &Wanted, songs: Vec<Song>) -> Option<Song> {
    songs
        .into_iter()
        .filter(|s| s.lossless() && same(want, &s.title, &s.artist, s.secs))
        .max_by_key(|s| (s.bits, s.rate))
}

pub(crate) fn same(want: &Wanted, title: &str, artist: &str, secs: f64) -> bool {
    let near = want
        .duration_sec
        .is_some_and(|d| (d - secs).abs() <= MAX_DIFF);
    let variant = crate::db::is_variant(title) == crate::db::is_variant(&want.title);
    near && variant && score_match(want, title, &split_artists(artist), secs * 1000.0) >= SURE
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_server_that_died_gives_no_address() {
        let id = "dQw4w9WgXcQ";
        super::super::set_conns(vec![std::sync::Arc::new(Conn {
            kind: super::super::Kind::Subsonic,
            url: "http://127.0.0.1:9".into(),
            user: "a".into(),
            salt: "b".into(),
            token: "c".into(),
            user_id: String::new(),
            name: String::new(),
            extra: false,
        })]);
        keep(id, Hit::Server(Box::default()));
        assert!(known(id));
        assert_eq!(url(id).await, None);
        keep(id, Hit::Server(Box::default()));
        give_up(id);
        assert!(!known(id));
        super::super::set_conns(Vec::new());
    }

    #[tokio::test]
    async fn a_file_from_disk_has_its_own_address_and_plays_from_it() {
        let id = "fIlEcOpY_0Q";
        let p = std::env::temp_dir().join(format!("zenith-lossless-{}.flac", std::process::id()));
        std::fs::write(&p, b"fLaC and the rest").unwrap();
        keep(id, Hit::File(p.clone()));
        let u = url(id).await.unwrap();
        files_changed();
        clear();
        assert_ne!(Some(&u), crate::stream_proxy::offline_url(id).as_ref());
        let body = reqwest::get(&u).await.unwrap().bytes().await.unwrap();
        assert_eq!(&body[..], b"fLaC and the rest");
        std::fs::remove_file(&p).unwrap();
        assert_eq!(url(id).await, None);
    }

    #[test]
    fn a_dead_server_is_asked_less_and_less_often() {
        let secs = |n| pause(n).as_secs();
        assert_eq!([secs(1), secs(2), secs(3), secs(50)], [30, 60, 120, 600]);
    }

    #[test]
    fn only_the_same_recording_in_a_lossless_file_counts() {
        let want = Wanted {
            title: "Halo".into(),
            artist: "Beyoncé".into(),
            duration_sec: Some(261.0),
        };
        let s = |artist: &str, title: &str, secs: f64, suffix: &str, bits: u32| Song {
            sid: format!("{artist}{title}{secs}{suffix}{bits}"),
            title: title.into(),
            artist: artist.into(),
            secs,
            suffix: suffix.into(),
            bits,
            ..Song::default()
        };
        let good = s("Beyonce", "Halo", 262.4, "flac", 16);
        for bad in [
            s("Beyoncé", "Halo", 261.0, "mp3", 0),
            s("Beyoncé", "Halo", 265.0, "flac", 24),
            s("Beyoncé", "Halo (Live)", 261.0, "flac", 24),
            s("Ane Brun", "Halo", 261.0, "flac", 24),
        ] {
            assert_eq!(pick(&want, vec![bad.clone()]), None, "{bad:?}");
            assert_eq!(pick(&want, vec![bad, good.clone()]), Some(good.clone()));
        }
        let hi = s("Beyoncé", "Halo", 261.0, "flac", 24);
        assert_eq!(pick(&want, vec![good, hi.clone()]), Some(hi));
    }
}
