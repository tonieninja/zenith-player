//! Muzyka i ustawienia, które inne programy do YouTube Music trzymają na dysku tego komputera.
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags};
use serde_json::{json, Value};

use crate::takeout::{Imported, Play, SKIPPED_BEFORE};

pub struct List {
    /// Bez nazwy to utwory pobrane ręcznie.
    pub name: String,
    pub liked: bool,
    pub tracks: Vec<Value>,
}

pub struct Found {
    pub app: &'static str,
    pub lists: Vec<List>,
    pub plays: usize,
    /// Włączone tam przełączniki, które ma też Zenith (id z Ustawień).
    pub switches: Vec<&'static str>,
}

struct Dirs {
    data: PathBuf,
    config: PathBuf,
}

const LIMUSIC: &str = "limusic";
const AERI: &str = "Aeri";
// oba okna to strona YouTube Music: playlisty, polubienia i historia są tylko na koncie, na dysku same ustawienia
const PEAR: (&str, &str, [(&str, &str); 5]) = (
    "Pear Desktop",
    "YouTube Music",
    [
        ("/plugins/discord/enabled", "discord-rpc"),
        ("/plugins/sponsorblock/enabled", "sponsorblock"),
        ("/plugins/crossfade/enabled", "crossfade"),
        ("/plugins/skip-silences/enabled", "skip-silence"),
        ("/options/tray", "system-tray"),
    ],
);
const YTMD: (&str, &str, [(&str, &str); 2]) = (
    "YTMDesktop",
    "YouTube Music Desktop App",
    [
        ("/integrations/discordPresenceEnabled", "discord-rpc"),
        ("/general/hideToTrayOnClose", "system-tray"),
    ],
);

fn dirs() -> Option<Dirs> {
    Some(Dirs {
        data: dirs::data_dir()?,
        config: dirs::config_dir()?,
    })
}

/// Baza cudzego programu tylko do odczytu, także gdy ten program właśnie działa.
fn open(path: &Path) -> Option<Connection> {
    if !path.is_file() {
        return None;
    }
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let c = Connection::open_with_flags(path, flags).ok()?;
    c.busy_timeout(std::time::Duration::from_secs(2)).ok()?;
    Some(c)
}

fn read_json(path: &Path) -> Value {
    std::fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_default().trim()
}

/// „3:45” albo „1:02:03” na sekundy.
fn seconds(clock: &str) -> Option<f64> {
    clock
        .split(':')
        .try_fold(0u32, |all, part| {
            all.checked_mul(60)?.checked_add(part.parse::<u32>().ok()?)
        })
        .filter(|s| *s > 0)
        .map(f64::from)
}

fn track(
    id: &str,
    title: &str,
    artist: &str,
    album: &str,
    cover: &str,
    secs: Option<f64>,
) -> Option<Value> {
    // pliki z dysku mają tam własne id, których YouTube nie zna
    if !crate::downloads::valid_id(id) || title.is_empty() {
        return None;
    }
    Some(
        json!({ "id": id, "type": "track", "title": title, "artist": artist, "album": album,
        "cover": cover, "durationSec": secs }),
    )
}

fn limusic_db(d: &Dirs) -> Option<Connection> {
    open(&d.data.join("com.limusic.desktop").join("limusic.sqlite"))
}

fn limusic_track(song: &str) -> Option<Value> {
    let s: Value = serde_json::from_str(song).ok()?;
    let secs = seconds(text(&s["duration"]));
    let at = |k: &str| text(&s[k]);
    track(
        at("video_id"),
        at("title"),
        at("artists"),
        at("album"),
        at("thumbnail"),
        secs,
    )
}

fn limusic_lists(c: &Connection) -> rusqlite::Result<Vec<List>> {
    let mut q = c.prepare(
        "SELECT p.id, p.title, t.song_json FROM local_playlists p
         JOIN local_playlist_tracks t ON t.playlist_id = p.id ORDER BY p.id, t.id",
    )?;
    let mut lists: Vec<(i64, List)> = Vec::new();
    let mut rows = q.query([])?;
    while let Some(r) = rows.next()? {
        let id = r.get(0)?;
        if lists.last().is_none_or(|l| l.0 != id) {
            let name = r.get(1)?;
            lists.push((
                id,
                List {
                    name,
                    liked: false,
                    tracks: Vec::new(),
                },
            ));
        }
        if let (Some(t), Some(l)) = (limusic_track(&r.get::<_, String>(2)?), lists.last_mut()) {
            l.1.tracks.push(t);
        }
    }
    Ok(lists.into_iter().map(|l| l.1).collect())
}

/// Czas w sekundach; starsze wersje miały jedną tabelę bez czasu słuchania.
fn limusic_plays(c: &Connection) -> rusqlite::Result<Vec<Play>> {
    let new = "SELECT l.played_at, l.secs, s.song_json FROM listens l JOIN listen_songs s ON s.video_id = l.video_id";
    let old = "SELECT played_at, 240, song_json FROM plays";
    let mut q = c.prepare(new).or_else(|_| c.prepare(old))?;
    let rows = q.query_map([], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, f64>(1)?,
            r.get::<_, String>(2)?,
        ))
    })?;
    let rows = rows.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows
        .into_iter()
        .filter_map(|(at, heard, song)| {
            let t = limusic_track(&song)?;
            let length = t["durationSec"].as_f64();
            Some(play(
                &t,
                at.saturating_mul(1000),
                length.map_or(heard, |l| heard.min(l)),
                heard < SKIPPED_BEFORE,
            ))
        })
        .collect())
}

fn limusic_switches(c: &Connection) -> Vec<&'static str> {
    let on = |key: &str| {
        c.query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| {
            r.get::<_, String>(0)
        })
        .is_ok_and(|v| v == "true")
    };
    [
        ("discord_rpc", "discord-rpc"),
        ("close_to_tray", "system-tray"),
        ("crossfade", "crossfade"),
    ]
    .into_iter()
    .filter(|(key, _)| on(key))
    .map(|(_, id)| id)
    .collect()
}

fn aeri_dir(d: &Dirs) -> Option<PathBuf> {
    let own = d.data.join("ytm-rs");
    let windows = own.join("data");
    [windows, own].into_iter().find(|p| {
        ["history.db", "downloads.json", "offline-playlists.json"]
            .iter()
            .any(|f| p.join(f).is_file())
    })
}

fn aeri_track(t: &Value) -> Option<Value> {
    let artists: Vec<&str> = t["artists"]
        .as_array()?
        .iter()
        .map(|a| text(&a["name"]))
        .collect();
    track(
        text(&t["id"]),
        text(&t["title"]),
        &artists.join(", "),
        text(&t["album"]["name"]),
        text(&t["thumbs"][0]["url"]),
        t["duration"].as_f64(),
    )
}

/// Playlisty trzymane do słuchania bez sieci i utwory pobrane ręcznie.
fn aeri_lists(dir: &Path) -> Vec<List> {
    let saved = read_json(&dir.join("offline-playlists.json"));
    let channels = saved["channels"].as_object().into_iter().flatten();
    let mut lists: Vec<List> = channels
        .flat_map(|(_, lists)| lists.as_object().into_iter().flatten())
        .map(|(id, l)| List {
            name: text(&l["title"]).into(),
            liked: matches!(id.as_str(), "LM" | "VLLM"),
            tracks: l["tracks"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(aeri_track)
                .collect(),
        })
        .collect();
    let files = read_json(&dir.join("downloads.json"));
    // pobrane dla całej playlisty są już na jej liście
    let mine = files.as_object().into_iter().flatten();
    let mine = mine.filter(|(_, f)| f["kept_for"].as_array().is_none_or(Vec::is_empty));
    lists.push(List {
        name: String::new(),
        liked: false,
        tracks: mine
            .filter_map(|(_, f)| {
                aeri_track(if f["track"].is_null() {
                    &f["song"]
                } else {
                    &f["track"]
                })
            })
            .collect(),
    });
    lists
}

fn aeri_plays(c: &Connection) -> rusqlite::Result<Vec<Play>> {
    let mut q = c.prepare("SELECT song_id, name FROM song_artists ORDER BY song_id, pos")?;
    let mut artists: BTreeMap<String, String> = BTreeMap::new();
    let mut rows = q.query([])?;
    while let Some(r) = rows.next()? {
        let all = artists.entry(r.get(0)?).or_default();
        if !all.is_empty() {
            all.push_str(", ");
        }
        all.push_str(&r.get::<_, String>(1)?);
    }
    let mut q = c.prepare(
        "SELECT s.id, s.title, COALESCE(s.album, ''), COALESCE(p.length_ms, s.length_ms), p.started_ms, p.heard_ms, p.ended
         FROM plays p JOIN songs s ON s.id = p.song_id",
    )?;
    let mut rows = q.query([])?;
    let mut out = Vec::new();
    while let Some(r) = rows.next()? {
        let id: String = r.get(0)?;
        let (title, album): (String, String) = (r.get(1)?, r.get(2)?);
        let length = r.get::<_, Option<f64>>(3)?.map(|ms| ms / 1000.0);
        let heard = r.get::<_, f64>(5)? / 1000.0;
        let artist = artists.get(&id).map_or("", String::as_str);
        if let Some(t) = track(&id, &title, artist, &album, "", length) {
            let skipped = heard < SKIPPED_BEFORE && r.get::<_, String>(6)? == "changed";
            out.push(play(&t, r.get(4)?, heard, skipped));
        }
    }
    Ok(out)
}

fn play(t: &Value, at: i64, listened: f64, skipped: bool) -> Play {
    Play {
        id: text(&t["id"]).into(),
        title: text(&t["title"]).into(),
        artist: text(&t["artist"]).into(),
        album: Some(text(&t["album"]).to_string()).filter(|a| !a.is_empty()),
        duration: t["durationSec"].as_f64(),
        at,
        listened,
        skipped,
    }
}

fn wrapper<const N: usize>(
    d: &Dirs,
    app: (&'static str, &str, [(&str, &'static str); N]),
) -> Option<Found> {
    let path = d.config.join(app.1).join("config.json");
    if !path.is_file() {
        return None;
    }
    let config = read_json(&path);
    let on = app
        .2
        .into_iter()
        .filter(|(at, _)| config.pointer(at) == Some(&Value::Bool(true)));
    Some(Found {
        app: app.0,
        lists: Vec::new(),
        plays: 0,
        switches: on.map(|(_, id)| id).collect(),
    })
}

fn found(d: &Dirs) -> Vec<Found> {
    let limusic = limusic_db(d).map(|c| Found {
        app: LIMUSIC,
        lists: limusic_lists(&c).unwrap_or_default(),
        plays: limusic_plays(&c).map_or(0, |p| p.len()),
        switches: limusic_switches(&c),
    });
    let aeri = aeri_dir(d).map(|dir| Found {
        app: AERI,
        lists: aeri_lists(&dir),
        plays: open(&dir.join("history.db"))
            .and_then(|c| aeri_plays(&c).ok())
            .map_or(0, |p| p.len()),
        switches: Vec::new(),
    });
    let mut all: Vec<Found> = [limusic, aeri, wrapper(d, PEAR), wrapper(d, YTMD)]
        .into_iter()
        .flatten()
        .collect();
    for f in &mut all {
        f.lists.retain(|l| !l.tracks.is_empty());
    }
    all
}

/// Programy znalezione na tym komputerze i to, co da się z nich przenieść.
pub fn other_apps() -> Vec<Found> {
    dirs().map(|d| found(&d)).unwrap_or_default()
}

fn plays(d: &Dirs, app: &str) -> Option<Vec<Play>> {
    let mut list = match app {
        LIMUSIC => limusic_plays(&limusic_db(d)?).ok()?,
        AERI => aeri_plays(&open(&aeri_dir(d)?.join("history.db"))?).ok()?,
        _ => return None,
    };
    list.sort_by_key(|p| p.at);
    Some(list)
}

/// Historia słuchania z innego programu; drugi import tego samego nic nie dodaje.
pub fn other_app_plays(app: &str) -> Result<Imported, String> {
    let list = dirs().and_then(|d| plays(&d, app)).ok_or("not_found")?;
    crate::takeout::save_plays(&list, &app.to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Home(PathBuf);

    impl Drop for Home {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn home(name: &str) -> (Home, Dirs) {
        let dir = std::env::temp_dir().join(format!("zenith-apps-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let d = Dirs {
            data: dir.clone(),
            config: dir.clone(),
        };
        (Home(dir), d)
    }

    fn put(d: &Dirs, path: &str, body: &str) {
        let path = d.data.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, body).unwrap();
    }

    #[test]
    fn nothing_installed_finds_nothing() {
        let (_home, d) = home("none");
        assert!(found(&d).is_empty());
    }

    #[test]
    fn limusic_gives_playlists_plays_and_switches() {
        let (_home, d) = home("limusic");
        put(&d, "com.limusic.desktop/x", "");
        let c = Connection::open(d.data.join("com.limusic.desktop/limusic.sqlite")).unwrap();
        let song = |id: &str, title: &str| {
            format!(
                r#"{{"video_id":"{id}","title":"{title}","artists":"Ann","album":"Rec","duration":"3:20"}}"#
            )
        };
        c.execute_batch(
            "CREATE TABLE settings(key TEXT, value TEXT);
             INSERT INTO settings VALUES('discord_rpc','true'),('close_to_tray','false');
             CREATE TABLE local_playlists(id INTEGER PRIMARY KEY, title TEXT);
             INSERT INTO local_playlists VALUES(1,'Run'),(2,'Files');
             CREATE TABLE local_playlist_tracks(id INTEGER PRIMARY KEY, playlist_id, video_id, song_json TEXT);
             CREATE TABLE listens(id INTEGER PRIMARY KEY, video_id TEXT, played_at INTEGER, secs INTEGER);
             INSERT INTO listens VALUES(1,'aaaaaaaaaaa',1700000000,900),(2,'aaaaaaaaaaa',1700001000,5),(3,'gone',1,1);
             CREATE TABLE listen_songs(video_id TEXT PRIMARY KEY, song_json TEXT);",
        )
        .unwrap();
        for (list, id, title) in [
            (1, "bbbbbbbbbbb", "Two"),
            (1, "aaaaaaaaaaa", "One"),
            (2, "local:C:/x.mp3", "File"),
        ] {
            c.execute("INSERT INTO local_playlist_tracks(playlist_id,video_id,song_json) VALUES(?1,?2,?3)",
                rusqlite::params![list, id, song(id, title)]).unwrap();
        }
        c.execute(
            "INSERT INTO listen_songs VALUES('aaaaaaaaaaa', ?1)",
            [song("aaaaaaaaaaa", "One")],
        )
        .unwrap();
        let all = found(&d);
        assert_eq!((all.len(), all[0].app, all[0].plays), (1, LIMUSIC, 2));
        assert_eq!(all[0].switches, ["discord-rpc"]);
        assert_eq!(all[0].lists.len(), 1);
        let run = &all[0].lists[0];
        assert_eq!(
            (run.name.as_str(), &run.tracks[0]["title"]),
            ("Run", &json!("Two"))
        );
        assert_eq!(run.tracks[1]["durationSec"], 200.0);
        let p = plays(&d, LIMUSIC).unwrap();
        // zapętlony utwór nie liczy się dłużej, niż trwa
        assert_eq!(
            (p[0].at, p[0].listened, p[0].skipped),
            (1_700_000_000_000, 200.0, false)
        );
        assert!(p[1].skipped && p[1].album.as_deref() == Some("Rec"));
    }

    #[test]
    fn aeri_gives_offline_playlists_downloads_and_plays() {
        let (_home, d) = home("aeri");
        let song = |id: &str| {
            json!({ "id": id, "title": id, "artists": [{ "name": "Ann", "id": null }, { "name": "Bob" }],
                "album": { "name": "Rec" }, "duration": 61, "thumbs": [] })
        };
        let lists = json!({ "login": "x", "channels": { "": {
            "LM": { "title": "Liked", "tracks": [song("aaaaaaaaaaa")] },
            "PL1": { "title": "Run", "tracks": [song("bbbbbbbbbbb")] } } } });
        put(&d, "ytm-rs/data/offline-playlists.json", &lists.to_string());
        let files = json!({
            "ccccccccccc": { "path": "x", "duration_ms": 1, "track": song("ccccccccccc") },
            "bbbbbbbbbbb": { "path": "x", "duration_ms": 1, "track": song("bbbbbbbbbbb"), "kept_for": ["PL1"] } });
        put(&d, "ytm-rs/data/downloads.json", &files.to_string());
        let c = Connection::open(d.data.join("ytm-rs/data/history.db")).unwrap();
        c.execute_batch(
            "CREATE TABLE songs(id TEXT PRIMARY KEY, title TEXT, album TEXT, length_ms INTEGER);
             INSERT INTO songs VALUES('aaaaaaaaaaa','One',NULL,200000);
             CREATE TABLE song_artists(song_id TEXT, pos INTEGER, name TEXT);
             INSERT INTO song_artists VALUES('aaaaaaaaaaa',1,'Bob'),('aaaaaaaaaaa',0,'Ann');
             CREATE TABLE plays(song_id TEXT, started_ms INTEGER, heard_ms INTEGER, length_ms INTEGER, ended TEXT);
             INSERT INTO plays VALUES('aaaaaaaaaaa',5000,9000,NULL,'changed'),('aaaaaaaaaaa',1000,150000,NULL,'done');",
        )
        .unwrap();
        let all = found(&d);
        let names: Vec<_> = all[0]
            .lists
            .iter()
            .map(|l| (l.name.as_str(), l.liked, l.tracks.len()))
            .collect();
        assert_eq!(
            names,
            [("Liked", true, 1), ("Run", false, 1), ("", false, 1)]
        );
        assert_eq!(all[0].lists[0].tracks[0]["artist"], "Ann, Bob");
        assert_eq!(all[0].plays, 2);
        let p = plays(&d, AERI).unwrap();
        assert_eq!(
            (p[0].at, p[0].listened, p[0].artist.as_str()),
            (1000, 150.0, "Ann, Bob")
        );
        assert!(p[1].skipped && !p[0].skipped);
    }

    #[test]
    fn wrappers_only_have_settings() {
        let (_home, d) = home("web");
        put(
            &d,
            "YouTube Music/config.json",
            r#"{"options":{"tray":true},"plugins":{"discord":{"enabled":false},"sponsorblock":{"enabled":true}}}"#,
        );
        put(&d, "YouTube Music Desktop App/config.json", "{broken");
        let all = found(&d);
        assert_eq!(all[0].switches, ["sponsorblock", "system-tray"]);
        assert_eq!(
            (all[1].app, all[1].switches.len(), all[1].lists.len()),
            ("YTMDesktop", 0, 0)
        );
    }
}
