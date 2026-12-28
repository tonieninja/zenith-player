//! Wspólna biblioteka połączonych komputerów: ulubione, kolekcje, tagi, oceny, historia, odcinki i własne teksty.
//! Każda pozycja ma czas zmiany i wygrywa późniejsza; treść idzie przez ntfy zaszyfrowana kluczem z kodu łączenia.

use crate::db::{now_ms, with};
use crate::library::TrackIn;
use crate::relay::{self, Room};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS sync_items(
  kind TEXT NOT NULL,
  key TEXT NOT NULL,
  h INTEGER NOT NULL,
  t INTEGER NOT NULL,
  dead INTEGER NOT NULL,
  mine INTEGER NOT NULL,
  seq INTEGER NOT NULL,
  PRIMARY KEY(kind, key)
) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS sync_seq ON sync_items(seq);
CREATE TABLE IF NOT EXISTS sync_peers(
  id TEXT PRIMARY KEY,
  run TEXT NOT NULL,
  seq INTEGER NOT NULL
);";

const PREF: &str = "zenith_sync_library";
const AAD: &str = "l";
const EPISODES: &str = "zenith_episodes";
const TICK: Duration = Duration::from_secs(60);
// publiczny ntfy.sh daje 250 wiadomości dziennie na adres, a odsłuch przybywa co kilka minut
const PLAYS_GAP: Duration = Duration::from_secs(600);
const ASK_GAP: Duration = Duration::from_secs(60);
// limit załącznika ntfy.sh to 2 MB
const MAX_FILE: usize = 1_900_000;
const MAX_JSON: u64 = 64 << 20;
const PART: usize = 4000;
const PLAYS_FROM_MS: i64 = 400 * 86_400_000;
const FUTURE_MS: i64 = 600_000;
// biblioteka sprzed łączenia: przegrywa z każdą późniejszą zmianą, a usunięć w niej nie ma
pub const BEFORE: i64 = 1;
// tyle zniknięć naraz to zwykle uszkodzony plik albo stara kopia, a nie decyzja użytkownika
const MANY_GONE: usize = 20;

/// Pozycja w drodze: rodzaj, klucz, czas zmiany, czy usunięta, treść.
pub type Item = (String, String, i64, bool, Value);

/// To, co trzyma okno, a nie baza; `None`, gdy nie dało się odczytać.
#[derive(Default)]
pub(crate) struct Outside {
    favs: Option<Vec<Value>>,
    eps: Option<serde_json::Map<String, Value>>,
}

fn outside() -> Outside {
    let favs = crate::prefs::favorites_read().ok().filter(|f| !f.damaged);
    let eps = crate::prefs::read(EPISODES).ok();
    Outside {
        favs: favs.and_then(|f| serde_json::from_str(&f.body).ok()),
        eps: eps.map(|e| {
            e.and_then(|e| serde_json::from_str(&e).ok())
                .unwrap_or_default()
        }),
    }
}

fn hash(v: &Value) -> i64 {
    use sha2::{Digest, Sha256};
    let d = Sha256::digest(v.to_string());
    i64::from_le_bytes(d[..8].try_into().unwrap_or_default())
}

// tylko to, co zmienia sens pozycji; tytuł i okładka różnią się między komputerami i wracałyby bez końca
fn mark(kind: &str, v: &Value) -> i64 {
    match kind {
        "col" => hash(&v["rule"]),
        "rate" => hash(&v["r"]),
        "ep" => hash(&json!([v[0], v[1]])),
        "lyr" => hash(v),
        _ => 0,
    }
}

struct Now {
    kind: &'static str,
    key: String,
    h: i64,
    t: Option<i64>,
}

fn current(c: &Connection, out: &Outside) -> rusqlite::Result<Vec<Now>> {
    let mut all = Vec::new();
    let mut put = |kind: &'static str, key: String, v: Value, t: Option<i64>| {
        let h = mark(kind, &v);
        all.push(Now { kind, key, h, t });
    };
    for f in out.favs.iter().flatten() {
        if let Some(id) = f["id"].as_str().filter(|id| relay::yt_id(id)) {
            put("fav", id.into(), Value::Null, None);
        }
    }
    for (id, v) in out.eps.iter().flatten().filter(|(id, _)| relay::yt_id(id)) {
        put("ep", id.clone(), v.clone(), None);
    }
    let mut q = c.prepare("SELECT id, name, rule FROM lib_collections ORDER BY id")?;
    for r in q.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))? {
        let (id, name, rule): (i64, String, Option<String>) = r?;
        // kolekcja z samych plików tego komputera byłaby na drugim pusta
        let songs = songs_of(c, id)?;
        if rule.is_some() || songs.is_empty() || songs.iter().any(|id| relay::yt_id(id)) {
            put("col", name, json!({ "rule": rule }), None);
        }
    }
    let mut q = c.prepare(
        "SELECT i.video_id || ':' || c.name FROM lib_collection_items i
           JOIN lib_collections c ON c.id = i.collection_id ORDER BY c.id, i.pos",
    )?;
    for r in q.query_map([], |r| r.get::<_, String>(0))? {
        let key = r?;
        if key.split_once(':').is_some_and(|(id, _)| relay::yt_id(id)) {
            put("item", key, Value::Null, None);
        }
    }
    let mut q = c.prepare("SELECT video_id || ':' || tag FROM lib_tags")?;
    for r in q.query_map([], |r| r.get::<_, String>(0))? {
        let key = r?;
        if key.split_once(':').is_some_and(|(id, _)| relay::yt_id(id)) {
            put("tag", key, Value::Null, None);
        }
    }
    let mut q = c.prepare("SELECT video_id, rating, at FROM ratings")?;
    for r in q.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))? {
        let (id, rating, at): (String, i64, i64) = r?;
        if relay::yt_id(&id) {
            put("rate", id, json!({ "r": rating }), Some(at));
        }
    }
    let mut q = c.prepare("SELECT id, lrc FROM own_lyrics")?;
    for r in q.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))? {
        let (id, lrc): (String, String) = r?;
        if relay::yt_id(&id) {
            put("lyr", id, lrc.into(), None);
        }
    }
    Ok(all)
}

/// Znacznik tej bazy i ostatnia rozesłana pozycja.
fn own(c: &Connection) -> rusqlite::Result<(String, i64)> {
    c.query_row("SELECT run, seq FROM sync_peers WHERE id=''", [], |r| {
        Ok((r.get(0)?, r.get(1)?))
    })
}

fn top(c: &Connection) -> rusqlite::Result<i64> {
    c.query_row("SELECT COALESCE(MAX(seq), 0) FROM sync_items", [], |r| {
        r.get(0)
    })
}

struct Row<'a> {
    kind: &'a str,
    key: &'a str,
    h: i64,
    t: i64,
    dead: bool,
    mine: bool,
}

fn keep(c: &Connection, r: Row, seq: &mut i64) -> rusqlite::Result<()> {
    *seq += 1;
    c.prepare_cached(
        "INSERT OR REPLACE INTO sync_items(kind,key,h,t,dead,mine,seq) VALUES(?1,?2,?3,?4,?5,?6,?7)",
    )?
    .execute(params![r.kind, r.key, r.h, r.t, r.dead, r.mine, *seq])?;
    Ok(())
}

/// Różnica między biblioteką a tym, co o niej zapisano, czyli zmiany zrobione na tym komputerze.
fn scan(c: &Connection, out: &Outside) -> rusqlite::Result<()> {
    c.execute_batch(SCHEMA)?;
    let first = own(c).optional()?.is_none();
    let now = now_ms();
    let tx = c.unchecked_transaction()?;
    let mut seq = top(&tx)?;
    if first {
        let run = crate::remote::random_hex(8).unwrap_or_default();
        tx.execute("INSERT INTO sync_peers(id,run,seq) VALUES('',?1,0)", [run])?;
    }
    let mut known: HashMap<(String, String), (i64, bool)> = tx
        .prepare("SELECT kind, key, h, dead FROM sync_items WHERE kind<>'play'")?
        .query_map([], |r| Ok(((r.get(0)?, r.get(1)?), (r.get(2)?, r.get(3)?))))?
        .collect::<rusqlite::Result<_>>()?;
    let mut seen = HashSet::new();
    let mut alive: HashMap<&str, usize> = HashMap::new();
    for n in current(&tx, out)? {
        // dwie kolekcje o tej samej nazwie są na drugim komputerze jedną
        if !seen.insert((n.kind, n.key.clone())) {
            continue;
        }
        *alive.entry(n.kind).or_default() += 1;
        if known.remove(&(n.kind.into(), n.key.clone())) == Some((n.h, false)) {
            continue;
        }
        let t = n.t.unwrap_or(if first { BEFORE } else { now });
        let row = Row {
            kind: n.kind,
            key: &n.key,
            h: n.h,
            t,
            dead: false,
            mine: true,
        };
        keep(&tx, row, &mut seq)?;
    }
    let mut gone: HashMap<String, Vec<String>> = HashMap::new();
    for ((kind, key), (_, dead)) in known {
        let unread = (kind == "fav" && out.favs.is_none()) || (kind == "ep" && out.eps.is_none());
        if !dead && !unread {
            gone.entry(kind).or_default().push(key);
        }
    }
    for (kind, keys) in gone {
        let left = alive.get(kind.as_str()).copied().unwrap_or(0);
        if keys.len() >= MANY_GONE && keys.len() > left {
            for key in keys {
                tx.execute(
                    "DELETE FROM sync_items WHERE kind=?1 AND key=?2",
                    [&kind, &key],
                )?;
            }
            continue;
        }
        for key in keys {
            let row = Row {
                kind: &kind,
                key: &key,
                h: 0,
                t: now,
                dead: true,
                mine: true,
            };
            keep(&tx, row, &mut seq)?;
        }
    }
    scan_plays(&tx, now, &mut seq)?;
    tx.commit()
}

/// Sam odsłuch: spis całej biblioteki zajmuje przy 10 tys. utworów 40 ms, a nic w niej nie przybyło.
fn new_plays(c: &Connection) -> rusqlite::Result<()> {
    let tx = c.unchecked_transaction()?;
    let mut seq = top(&tx)?;
    scan_plays(&tx, now_ms(), &mut seq)?;
    tx.commit()
}

fn scan_plays(c: &Connection, now: i64, seq: &mut i64) -> rusqlite::Result<()> {
    let last: i64 = c
        .query_row("SELECT seq FROM sync_peers WHERE id='plays'", [], |r| {
            r.get(0)
        })
        .optional()?
        .unwrap_or(0);
    let max: i64 = c.query_row("SELECT COALESCE(MAX(id), 0) FROM plays", [], |r| r.get(0))?;
    if max == last {
        return Ok(());
    }
    // po wyczyszczeniu historii numery idą od nowa
    let last = if max < last { 0 } else { last };
    let fresh: Vec<(i64, String)> = c
        .prepare("SELECT at, title_key FROM plays WHERE id>?1 AND at>?2 ORDER BY id")?
        .query_map([last, now - PLAYS_FROM_MS], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (at, title) in fresh {
        let key = format!("{at}:{title}");
        let had = c
            .prepare_cached("SELECT 1 FROM sync_items WHERE kind='play' AND key=?1")?
            .exists([&key])?;
        if !had {
            keep(
                c,
                Row {
                    kind: "play",
                    key: &key,
                    h: 0,
                    t: at,
                    dead: false,
                    mine: true,
                },
                seq,
            )?;
        }
    }
    c.execute(
        "INSERT OR REPLACE INTO sync_peers(id,run,seq) VALUES('plays','',?1)",
        [max],
    )?;
    Ok(())
}

fn track_of(c: &Connection, id: &str) -> rusqlite::Result<Value> {
    c.prepare_cached(
        "SELECT title, artist, album, duration, cover, added_at, explicit FROM lib_tracks WHERE video_id=?1",
    )?
    .query_row([id], |r| {
        Ok(json!({
            "id": id,
            "title": r.get::<_, String>(0)?,
            "artist": r.get::<_, String>(1)?,
            "album": r.get::<_, Option<String>>(2)?,
            "durationSec": r.get::<_, Option<f64>>(3)?,
            "cover": r.get::<_, Option<String>>(4)?,
            "at": r.get::<_, i64>(5)?,
            "explicit": r.get::<_, Option<bool>>(6)?,
        }))
    })
}

fn body(c: &Connection, out: &Outside, kind: &str, key: &str) -> rusqlite::Result<Value> {
    let id = key.split_once(':').map_or(key, |(id, _)| id);
    match kind {
        "fav" => Ok(out
            .favs
            .iter()
            .flatten()
            .find(|f| f["id"] == key)
            .cloned()
            .unwrap_or_default()),
        "ep" => Ok(out
            .eps
            .as_ref()
            .and_then(|e| e.get(key))
            .cloned()
            .unwrap_or_default()),
        "col" => c.query_row(
            "SELECT rule FROM lib_collections WHERE name=?1 ORDER BY id",
            [key],
            |r| Ok(json!({ "rule": r.get::<_, Option<String>>(0)? })),
        ),
        "item" | "tag" => track_of(c, id),
        "rate" => c.query_row(
            "SELECT rating, title, COALESCE(artist, '') FROM ratings WHERE video_id=?1",
            [key],
            |r| {
                Ok(json!({
                    "r": r.get::<_, i64>(0)?,
                    "title": r.get::<_, String>(1)?,
                    "artist": r.get::<_, String>(2)?,
                }))
            },
        ),
        "lyr" => c.query_row("SELECT lrc FROM own_lyrics WHERE id=?1", [key], |r| {
            Ok(r.get::<_, String>(0)?.into())
        }),
        _ => {
            let (at, title) = key.split_once(':').unwrap_or(("0", ""));
            let at: i64 = at.parse().unwrap_or(0);
            c.prepare_cached(
                "SELECT video_id, title, artist, album, duration, listened, source FROM plays
                  WHERE at=?1 AND title_key=?2",
            )?
            .query_row(params![at, title], |r| {
                let id: String = r.get(0)?;
                Ok(json!({
                    // plik z dysku nic nie znaczy na drugim komputerze, ale odsłuch liczy się w podsumowaniu
                    "id": if relay::yt_id(&id) { id } else { String::new() },
                    "title": r.get::<_, String>(1)?,
                    "artist": r.get::<_, String>(2)?,
                    "album": r.get::<_, Option<String>>(3)?,
                    "duration": r.get::<_, Option<f64>>(4)?,
                    "listened": r.get::<_, f64>(5)?,
                    "source": r.get::<_, String>(6)?,
                }))
            })
        }
    }
}

/// Do `limit` kolejnych zmian po `since` i numer ostatniej z nich.
fn changes(
    c: &Connection,
    out: &Outside,
    since: i64,
    limit: usize,
) -> rusqlite::Result<(Vec<Item>, i64)> {
    let rows: Vec<(String, String, i64, bool, i64)> = c
        .prepare(
            "SELECT kind, key, t, dead, seq FROM sync_items WHERE seq>?1 ORDER BY seq LIMIT ?2",
        )?
        .query_map(params![since, limit as i64], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })?
        .collect::<rusqlite::Result<_>>()?;
    let hi = rows.last().map_or(since, |r| r.4);
    let mut all = Vec::with_capacity(rows.len());
    for (kind, key, t, dead, _) in rows {
        let v = if dead {
            Some(Value::Null)
        } else {
            body(c, out, &kind, &key).optional()?
        };
        // zniknęła już po sprawdzeniu biblioteki; następne sprawdzenie powie to samo
        if let Some(v) = v {
            all.push((kind, key, t, dead, v));
        }
    }
    Ok((all, hi))
}

fn wins(c: &Connection, i: &Item) -> rusqlite::Result<bool> {
    let old: Option<(i64, bool, i64)> = c
        .prepare_cached("SELECT t, dead, h FROM sync_items WHERE kind=?1 AND key=?2")?
        .query_row([&i.0, &i.1], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .optional()?;
    // przy tym samym czasie obie strony wybierają to samo: raczej zostawić niż usunąć, potem większy skrót
    Ok(old.is_none_or(|(t, dead, h)| (i.2, !i.3, mark(&i.0, &i.4)) > (t, !dead, h)))
}

fn sane(i: &Item, now: i64) -> bool {
    let id = i.1.split_once(':').map_or(i.1.as_str(), |(id, _)| id);
    i.1.len() <= 400
        && i.2 <= now + FUTURE_MS
        && match i.0.as_str() {
            "fav" => relay::yt_id(id) && (i.3 || i.4["id"] == id),
            "ep" => {
                relay::yt_id(id)
                    && (i.3 || i.4[0].is_f64() && i.4[1].is_f64() && i.4[2].is_string())
            }
            "item" | "tag" => relay::yt_id(id) && (i.3 || i.4["id"] == id),
            "rate" | "lyr" => relay::yt_id(id),
            "col" => !i.1.trim().is_empty(),
            "play" => {
                id.parse::<i64>()
                    .is_ok_and(|at| at > 0 && at <= now + FUTURE_MS)
                    && !i.3
            }
            _ => false,
        }
}

fn collection(c: &Connection, name: &str) -> rusqlite::Result<i64> {
    let had = c
        .prepare_cached("SELECT id FROM lib_collections WHERE name=?1 ORDER BY id")?
        .query_row([name], |r| r.get(0))
        .optional()?;
    if let Some(id) = had {
        return Ok(id);
    }
    c.execute(
        "INSERT INTO lib_collections(name, created_at) VALUES(?1, ?2)",
        params![name, now_ms()],
    )?;
    Ok(c.last_insert_rowid())
}

fn save_track(c: &Connection, v: &Value) -> rusqlite::Result<()> {
    let t: TrackIn =
        serde_json::from_value(v.clone()).map_err(|_| rusqlite::Error::InvalidQuery)?;
    crate::library::save_track(c, &t)?;
    c.execute(
        "UPDATE lib_tracks SET added_at=MIN(added_at, ?2) WHERE video_id=?1",
        params![
            t.id,
            v["at"].as_i64().filter(|a| *a > 0).unwrap_or(i64::MAX)
        ],
    )?;
    Ok(())
}

fn songs_of(c: &Connection, collection: i64) -> rusqlite::Result<Vec<String>> {
    c.prepare_cached("SELECT video_id FROM lib_collection_items WHERE collection_id=?1")?
        .query_map([collection], |r| r.get(0))?
        .collect()
}

fn apply_one(c: &Connection, (kind, key, t, dead, v): &Item) -> rusqlite::Result<()> {
    let (id, rest) = key.split_once(':').unwrap_or((key, ""));
    let s = |k: &str| {
        v[k].as_str()
            .unwrap_or("")
            .chars()
            .take(300)
            .collect::<String>()
    };
    match (kind.as_str(), *dead) {
        ("col", true) => {
            let ids: Vec<i64> = c
                .prepare("SELECT id FROM lib_collections WHERE name=?1")?
                .query_map([key], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            for id in ids {
                let (sent, mine): (Vec<_>, Vec<_>) = songs_of(c, id)?
                    .into_iter()
                    .partition(|id| relay::yt_id(id));
                if mine.is_empty() {
                    crate::library::drop_collection(c, id)?;
                    continue;
                }
                // plików z dysku drugi komputer nie widział, więc jego usunięcie ich nie dotyczy
                for song in sent {
                    c.execute(
                        "DELETE FROM lib_collection_items WHERE collection_id=?1 AND video_id=?2",
                        params![id, song],
                    )?;
                    crate::library::forget_unsaved(c, &song)?;
                }
            }
        }
        ("col", false) => {
            c.execute(
                "UPDATE lib_collections SET rule=?2 WHERE id=?1",
                params![collection(c, key)?, v["rule"].as_str()],
            )?;
        }
        ("item", true) => {
            c.execute(
                "DELETE FROM lib_collection_items WHERE video_id=?1
                   AND collection_id IN (SELECT id FROM lib_collections WHERE name=?2)",
                [id, rest],
            )?;
            crate::library::forget_unsaved(c, id)?;
        }
        ("item", false) => {
            save_track(c, v)?;
            c.execute(
                "INSERT OR IGNORE INTO lib_collection_items(collection_id, video_id, pos)
                   SELECT ?1, ?2, COALESCE(MAX(pos), -1) + 1 FROM lib_collection_items WHERE collection_id=?1",
                params![collection(c, rest)?, id],
            )?;
        }
        ("tag", true) => {
            c.execute(
                "DELETE FROM lib_tags WHERE video_id=?1 AND tag=?2",
                [id, rest],
            )?;
            crate::library::forget_unsaved(c, id)?;
        }
        ("tag", false) => {
            save_track(c, v)?;
            c.execute(
                "INSERT OR IGNORE INTO lib_tags(video_id, tag) VALUES(?1, ?2)",
                [id, rest],
            )?;
        }
        ("rate", true) => {
            c.execute("DELETE FROM ratings WHERE video_id=?1", [key])?;
        }
        ("rate", false) => {
            let artist = s("artist");
            c.execute(
                "INSERT OR REPLACE INTO ratings(video_id,rating,title,artist_key,artist,at) VALUES(?1,?2,?3,?4,?5,?6)",
                params![
                    key,
                    v["r"].as_i64().unwrap_or(0).signum(),
                    s("title"),
                    crate::db::artist_key(&artist),
                    artist,
                    t
                ],
            )?;
        }
        ("lyr", true) => {
            c.execute("DELETE FROM own_lyrics WHERE id=?1", [key])?;
        }
        ("lyr", false) => {
            c.execute(
                "INSERT OR REPLACE INTO own_lyrics(id, lrc) VALUES(?1, ?2)",
                params![key, v.as_str().unwrap_or("")],
            )?;
        }
        ("play", _) => {
            let (title, artist) = (s("title"), s("artist"));
            let (listened, duration) = (
                v["listened"].as_f64().unwrap_or(0.0),
                v["duration"].as_f64(),
            );
            let source = Some(s("source"))
                .filter(|s| !s.is_empty())
                .unwrap_or("zenith".into());
            c.prepare_cached(
                "INSERT OR IGNORE INTO plays(video_id,title,artist,album,duration,listened,at,source,skipped,artist_key,title_key)
                   SELECT ?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11
                    WHERE NOT EXISTS (SELECT 1 FROM plays WHERE at=?7 AND title_key=?11)",
            )?
            .execute(params![
                Some(s("id")).filter(|id| relay::yt_id(id)).unwrap_or_default(),
                title,
                artist,
                v["album"].as_str(),
                duration,
                listened,
                id.parse::<i64>().unwrap_or(0),
                source,
                crate::db::was_skipped(listened, duration),
                crate::db::artist_key(&artist),
                rest
            ])?;
        }
        _ => {}
    }
    Ok(())
}

/// Wprowadza cudze zmiany nowsze od naszych; oddaje te, które musi wprowadzić okno.
fn apply(c: &Connection, items: &[Item], now: i64) -> rusqlite::Result<Vec<Item>> {
    let tx = c.unchecked_transaction()?;
    let mut seq = top(&tx)?;
    let mut window = Vec::new();
    for i in items.iter().filter(|i| sane(i, now)) {
        if !wins(&tx, i)? {
            continue;
        }
        if i.0 == "fav" || i.0 == "ep" {
            window.push(i.clone());
            continue;
        }
        apply_one(&tx, i)?;
        let row = Row {
            kind: &i.0,
            key: &i.1,
            h: mark(&i.0, &i.4),
            t: i.2,
            dead: i.3,
            mine: false,
        };
        keep(&tx, row, &mut seq)?;
    }
    tx.commit()?;
    Ok(window)
}

/// Okno zapisało u siebie ulubione albo odcinki, które przyszły z drugiego komputera.
pub fn recorded(items: Vec<Item>) {
    let _g = gate();
    let done = with(|c| {
        let tx = c.unchecked_transaction()?;
        let mut seq = top(&tx)?;
        for i in &items {
            let row = Row {
                kind: &i.0,
                key: &i.1,
                h: mark(&i.0, &i.4),
                t: i.2,
                dead: i.3,
                mine: false,
            };
            keep(&tx, row, &mut seq)?;
        }
        tx.commit()
    });
    if let Err(e) = done {
        crate::diag::warn(format!("[sync] not recorded: {e}"));
    }
}

static GATE: Mutex<()> = Mutex::new(());
static NOTE: Mutex<Note> = Mutex::new(Note { at: 0, error: None });

#[derive(Clone)]
struct Note {
    at: i64,
    error: Option<String>,
}

fn gate() -> std::sync::MutexGuard<'static, ()> {
    GATE.lock().unwrap_or_else(|e| e.into_inner())
}

fn note(done: Result<(), String>) {
    let mut n = NOTE.lock().unwrap_or_else(|e| e.into_inner());
    match done {
        Ok(()) => {
            *n = Note {
                at: now_ms(),
                error: None,
            }
        }
        Err(e) => {
            crate::diag::warn(format!("[sync] {e}"));
            n.error = Some(e);
        }
    }
    drop(n);
    crate::host::emit("zenith-relay", json!({ "kind": "peers", "device": "" }));
}

/// Kiedy ostatnio udało się wymienić bibliotekę (ms, 0 = jeszcze nie) i ostatni błąd.
pub fn state() -> (i64, Option<String>) {
    let n = NOTE.lock().unwrap_or_else(|e| e.into_inner()).clone();
    (n.at, n.error)
}

pub fn on() -> bool {
    crate::prefs::value(PREF).as_deref() == Some("1")
}

pub fn set(on: bool) {
    crate::prefs::put(PREF, if on { "1" } else { "0" });
    relay::changed();
}

fn pack(v: &[Item]) -> Option<Vec<u8>> {
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    serde_json::to_writer(&mut gz, v).ok()?;
    gz.finish().ok()
}

fn unpack(raw: &[u8]) -> Option<Vec<Item>> {
    let gz = flate2::read::GzDecoder::new(raw).take(MAX_JSON);
    serde_json::from_reader(std::io::BufReader::new(gz)).ok()
}

/// Kolejna paczka po `since`: skompresowana treść, jej koniec i koniec całego spisu.
fn next_part(since: i64) -> Option<(Vec<u8>, i64, i64, String)> {
    let out = outside();
    let mut limit = PART;
    loop {
        let (items, hi, top, run) = with(|c| {
            let (items, hi) = changes(c, &out, since, limit)?;
            Ok((items, hi, top(c)?, own(c)?.0))
        })
        .ok()?;
        let raw = pack(&items)?;
        if raw.len() <= MAX_FILE || limit == 1 {
            return (hi > since).then_some((raw, hi, top, run));
        }
        limit = (items.len() / 2).max(1);
    }
}

async fn send(link: &relay::Link, since: i64) -> Result<i64, String> {
    let mut at = since;
    loop {
        let part = crate::rt::spawn_blocking(move || next_part(at));
        let Some((raw, hi, top, run)) = part.await.ok().flatten() else {
            return Ok(at);
        };
        let head = json!({ "from": link.me, "run": run, "lo": at, "hi": hi, "top": top });
        let mut whole = head.clone();
        whole["z"] = relay::b64(&raw).into();
        let short = relay::seal(&link.room, AAD, &whole).filter(|m| m.len() <= relay::MAX_MSG);
        let (msg, file) = match short {
            Some(m) => (m, None),
            None => (
                relay::seal(&link.room, AAD, &head).ok_or("no randomness")?,
                Some(relay::seal_bytes(&link.room, AAD, raw).ok_or("no randomness")?),
            ),
        };
        relay::publish_kept(link, msg, file).await?;
        at = hi;
        if hi >= top {
            return Ok(at);
        }
        // ntfy.sh odnawia jedno żądanie na 5 s
        tokio::time::sleep(Duration::from_secs(5)).await;
    }
}

/// Rozsyła własne zmiany; same odsłuchy czekają, żeby nie zużyć dziennego limitu serwera.
/// Oddaje liczbę swoich zapisów, bo wzięte za zmianę w bibliotece kazałyby spisać ją od nowa.
async fn tell(link: &relay::Link, last: &mut Option<Instant>) -> i64 {
    let waiting = with(|c| {
        let sent = own(c)?.1;
        let mut q =
            c.prepare("SELECT DISTINCT kind='play' FROM sync_items WHERE seq>?1 AND mine=1")?;
        let kinds = q
            .query_map([sent], |r| r.get(0))?
            .collect::<rusqlite::Result<Vec<bool>>>()?;
        Ok((sent, kinds))
    });
    let Ok((sent, kinds)) = waiting else { return 0 };
    let rested = last.is_none_or(|l| l.elapsed() >= PLAYS_GAP);
    if kinds.is_empty() || (kinds == [true] && !rested) {
        return 0;
    }
    *last = Some(Instant::now());
    let done = send(link, sent).await;
    let wrote = match done {
        Ok(hi) => {
            with(|c| c.execute("UPDATE sync_peers SET seq=?1 WHERE id=''", [hi])).unwrap_or(0)
        }
        Err(_) => 0,
    };
    note(done.map(|_| ()));
    wrote as i64
}

/// Prosi pozostałe komputery o to, czego tu jeszcze nie ma.
async fn ask(link: &relay::Link) {
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    {
        let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
        if last.is_some_and(|l| l.elapsed() < ASK_GAP) {
            return;
        }
        *last = Some(Instant::now());
    }
    let have = with(|c| {
        let (run, _) = own(c)?;
        let mut q =
            c.prepare("SELECT id, run, seq FROM sync_peers WHERE id<>'' AND id<>'plays'")?;
        let mut peers = serde_json::Map::new();
        for r in q.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))? {
            let (id, run, seq): (String, String, i64) = r?;
            peers.insert(id, json!([run, seq]));
        }
        Ok(json!({ "from": link.me, "run": run, "top": top(c)?, "ask": peers }))
    });
    let msg = have.ok().and_then(|v| relay::seal(&link.room, AAD, &v));
    if let Some(msg) = msg {
        if let Err(e) = relay::publish_kept(link, msg, None).await {
            note(Err(e));
        }
    }
}

#[derive(Deserialize)]
struct Delta {
    from: String,
    run: String,
    #[serde(default)]
    lo: i64,
    #[serde(default)]
    hi: i64,
    top: i64,
    z: Option<String>,
    ask: Option<HashMap<String, (String, i64)>>,
}

/// Wiadomość z grupy; `file` to adres załącznika, gdy treść nie zmieściła się w samej wiadomości.
pub(crate) async fn on_message(link: relay::Link, msg: &str, file: Option<String>) {
    let Some(v) = relay::open_raw(&link.room, AAD, msg) else {
        return;
    };
    // powtórzona przez serwer prośba kazałaby wysyłać całą bibliotekę bez końca; stare zmiany są nieszkodliwe
    if v["ask"].is_object() && !relay::fresh_once(&v) {
        return;
    }
    let Ok(d) = serde_json::from_value::<Delta>(v) else {
        return;
    };
    if !on() || d.from == link.me || !relay::valid_peer_id(&d.from) {
        return;
    }
    if let Some(ask_of) = &d.ask {
        let ours = with(|c| Ok((own(c)?.0, top(c)?)));
        let Ok((run, top)) = ours else { return };
        let since = ask_of
            .get(&link.me)
            .filter(|(r, _)| *r == run)
            .map_or(0, |p| p.1);
        // baza przywrócona z kopii ma mniejsze numery niż te, które drugi komputer już widział
        let since = if since > top { 0 } else { since };
        if since < top {
            note(send(&link, since).await.map(|_| ()));
        }
        let behind = with(|c| cursor(c, &d)).is_ok_and(|at| at < d.top);
        if behind {
            ask(&link).await;
        }
        return;
    }
    let raw = match (&d.z, file) {
        (Some(z), _) => relay::unb64(z),
        (None, Some(url)) => match relay::fetch_file(&link, &url).await {
            Ok(b) => relay::open_bytes(&link.room, AAD, &b),
            Err(e) => return note(Err(e)),
        },
        _ => None,
    };
    let Some(items) = raw.and_then(|r| unpack(&r)) else {
        return;
    };
    let done = crate::rt::spawn_blocking(move || take(&d, &items)).await;
    match done {
        Ok(Ok(gap)) => {
            note(Ok(()));
            if gap {
                ask(&link).await;
            }
        }
        Ok(Err(e)) => note(Err(e)),
        Err(_) => {}
    }
}

fn cursor(c: &Connection, d: &Delta) -> rusqlite::Result<i64> {
    let at: Option<i64> = c
        .query_row(
            "SELECT seq FROM sync_peers WHERE id=?1 AND run=?2",
            [&d.from, &d.run],
            |r| r.get(0),
        )
        .optional()?;
    Ok(at.filter(|at| *at <= d.top).unwrap_or(0))
}

/// Oddaje, czy między tą paczką a poprzednią czegoś brakuje.
fn take(d: &Delta, items: &[Item]) -> Result<bool, String> {
    let _g = gate();
    let out = outside();
    // najpierw własne zmiany, bo inaczej świeżo dodany utwór przegrałby ze starszym usunięciem
    with(|c| scan(c, &out))?;
    let mut window = Vec::new();
    // po kawałku, żeby okno nie czekało na bazę przez całą pierwszą wymianę
    for part in items.chunks(500) {
        window.extend(with(|c| apply(c, part, now_ms()))?);
    }
    let gap = with(|c| {
        let at = cursor(c, d)?;
        if d.lo <= at {
            c.execute(
                "INSERT OR REPLACE INTO sync_peers(id,run,seq) VALUES(?1,?2,?3)",
                params![d.from, d.run, at.max(d.hi)],
            )?;
        }
        Ok(d.lo > at)
    })?;
    crate::host::emit("zenith-library", json!(window));
    Ok(gap)
}

fn written() -> i64 {
    let db = with(|c| c.query_row("SELECT total_changes()", [], |r| r.get::<_, i64>(0)));
    db.unwrap_or(0) - crate::db::played() + crate::prefs::favorites_rev()
}

fn link() -> Option<relay::Link> {
    relay::group_link().filter(|_| on())
}

pub(crate) async fn run(mut changed: tokio::sync::watch::Receiver<u64>) {
    let mut linked = Room::default();
    let (mut writes, mut heard) = (-1, 0);
    let mut told = None;
    loop {
        changed.mark_unchanged();
        let Some(link) = link() else {
            linked = Room::default();
            if changed.changed().await.is_err() {
                return;
            }
            continue;
        };
        let fresh = linked != link.room;
        // licznik zapisów jest za darmo, a spis całej biblioteki już nie
        let (before, plays) = (written(), crate::db::played());
        let whole = fresh || before != writes;
        if whole || plays != heard {
            let done = crate::rt::spawn_blocking(move || {
                let _g = gate();
                let out = whole.then(outside);
                with(|c| {
                    let was = c.total_changes();
                    out.map_or_else(|| new_plays(c), |o| scan(c, &o))?;
                    Ok((c.total_changes() - was) as i64)
                })
            });
            // stan sprzed spisu i tylko jego zapisy: cudza zmiana z tej chwili każe spisać jeszcze raz
            writes = match done.await {
                Ok(Ok(n)) => before + n,
                Ok(Err(e)) => {
                    note(Err(e));
                    written()
                }
                Err(_) => written(),
            };
            heard = plays;
        }
        if fresh {
            linked = link.room.clone();
            relay::catch_up(&link).await;
            ask(&link).await;
        }
        writes += tell(&link, &mut told).await;
        tokio::select! {
            r = changed.changed() => if r.is_err() { return },
            _ = tokio::time::sleep(TICK) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn computer() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(crate::db::SCHEMA).unwrap();
        crate::library::migrate(&c);
        c
    }

    fn song(n: usize) -> String {
        format!("AAAAAAAAA{n:01}A")
    }

    fn add(c: &Connection, name: &str, n: usize) {
        let v = json!({ "id": song(n), "title": format!("T{n}"), "artist": "A", "at": 5 });
        let key = format!("{}:{name}", song(n));
        apply_one(c, &("item".into(), key, 0, false, v)).unwrap();
    }

    fn list(c: &Connection, name: &str) -> Vec<String> {
        let id = collection(c, name).unwrap();
        c.prepare("SELECT video_id FROM lib_collection_items WHERE collection_id=?1 ORDER BY pos")
            .unwrap()
            .query_map([id], |r| r.get(0))
            .unwrap()
            .flatten()
            .collect()
    }

    /// Wszystko od `a` do `b` i z powrotem; oddaje liczbę zmian, które `b` uznał potem za własne.
    fn swap(a: &Connection, b: &Connection) -> usize {
        let out = Outside::default();
        for (from, to) in [(a, b), (b, a)] {
            scan(from, &out).unwrap();
            scan(to, &out).unwrap();
            let (items, _) = changes(from, &out, 0, 9999).unwrap();
            let items = unpack(&pack(&items).unwrap()).unwrap();
            apply(to, &items, now_ms()).unwrap();
        }
        let was = top(b).unwrap();
        scan(b, &out).unwrap();
        (top(b).unwrap() - was) as usize
    }

    #[test]
    fn two_libraries_become_one_and_stay_quiet() {
        let (a, b) = (computer(), computer());
        add(&a, "Rock", 1);
        add(&a, "Rock", 2);
        add(&b, "Rock", 3);
        add(&b, "Jazz", 1);
        a.execute("INSERT INTO own_lyrics VALUES(?1, 'moje')", [song(1)])
            .unwrap();
        b.execute(
            "INSERT INTO ratings VALUES(?1, -1, 'T', 'a', 'A', 7)",
            [song(2)],
        )
        .unwrap();
        b.execute(
            "INSERT INTO plays(title,artist,at,artist_key,title_key,listened) VALUES('T','A',?1,'a','t',60)",
            [now_ms()],
        )
        .unwrap();
        assert_eq!(swap(&a, &b), 0);
        assert_eq!(list(&a, "Rock"), [song(1), song(2), song(3)]);
        assert_eq!(list(&b, "Rock"), [song(3), song(1), song(2)]);
        assert_eq!(list(&a, "Jazz"), [song(1)]);
        let n = |c: &Connection, t: &str| -> i64 {
            c.query_row(&format!("SELECT COUNT(*) FROM {t}"), [], |r| r.get(0))
                .unwrap()
        };
        for t in ["own_lyrics", "ratings", "plays"] {
            assert_eq!((n(&a, t), n(&b, t)), (1, 1), "{t}");
        }
        assert_eq!(swap(&a, &b), 0);
        assert_eq!(n(&a, "plays"), 1);
        b.execute(
            "INSERT INTO plays(title,artist,at,artist_key,title_key,listened) VALUES('U','A',?1,'a','u',60)",
            [now_ms()],
        )
        .unwrap();
        new_plays(&b).unwrap();
        assert_eq!(n(&b, "sync_items WHERE kind='play'"), 2);
    }

    #[test]
    fn removals_travel_and_the_later_change_wins() {
        let (a, b) = (computer(), computer());
        add(&a, "Rock", 1);
        add(&a, "Rock", 2);
        swap(&a, &b);
        a.execute(
            "DELETE FROM lib_collection_items WHERE video_id=?1",
            [song(1)],
        )
        .unwrap();
        swap(&a, &b);
        assert_eq!(list(&b, "Rock"), [song(2)]);
        // dodany z powrotem na drugim komputerze wraca na oba
        std::thread::sleep(Duration::from_millis(3));
        add(&b, "Rock", 1);
        swap(&a, &b);
        assert_eq!(list(&a, "Rock"), [song(2), song(1)]);
    }

    #[test]
    fn files_of_this_computer_outlive_a_collection_removed_on_another() {
        let (a, b) = (computer(), computer());
        add(&a, "Rock", 1);
        swap(&a, &b);
        let rock = collection(&b, "Rock").unwrap();
        b.execute(
            "INSERT INTO lib_tracks(video_id, title, artist, added_at, artist_key)
               VALUES('file:C:/x.flac', 'X', 'Y', 1, 'y')",
            [],
        )
        .unwrap();
        b.execute(
            "INSERT INTO lib_collection_items(collection_id, video_id, pos) VALUES(?1, 'file:C:/x.flac', 9)",
            [rock],
        )
        .unwrap();
        crate::library::drop_collection(&a, collection(&a, "Rock").unwrap()).unwrap();
        assert_eq!(swap(&a, &b), 0);
        assert_eq!(list(&b, "Rock"), ["file:C:/x.flac"]);
        let left: i64 = a
            .query_row("SELECT COUNT(*) FROM lib_collections", [], |r| r.get(0))
            .unwrap();
        assert_eq!(left, 0);
    }

    #[test]
    fn a_library_that_suddenly_vanished_is_not_removed_elsewhere() {
        let (a, b) = (computer(), computer());
        let out = |n: usize| Outside {
            favs: Some(
                (0..n)
                    .map(|i| json!({ "id": format!("AAAAAAAAA{i:02}") }))
                    .collect(),
            ),
            eps: None,
        };
        scan(&a, &out(40)).unwrap();
        assert_eq!(top(&a).unwrap(), 40);
        scan(&a, &out(0)).unwrap();
        assert!(changes(&a, &out(0), 0, 99).unwrap().0.is_empty());
        // pojedyncze zniknięcie jest usunięciem, a nieczytelna lista niczym
        scan(&b, &out(40)).unwrap();
        scan(&b, &out(39)).unwrap();
        assert_eq!(changes(&b, &out(39), 40, 99).unwrap().0.len(), 1);
        scan(&b, &Outside::default()).unwrap();
        assert_eq!(top(&b).unwrap(), 41);
    }

    #[test]
    fn strangers_items_are_checked_before_they_reach_the_database() {
        let now = now_ms();
        let item = |kind: &str, key: &str, t: i64, v: Value| -> Item {
            (kind.into(), key.into(), t, false, v)
        };
        let id = song(1);
        assert!(sane(&item("fav", &id, now, json!({ "id": id })), now));
        assert!(!sane(&item("fav", &id, now, json!({ "id": song(2) })), now));
        assert!(!sane(
            &item("fav", "../../x", now, json!({ "id": "../../x" })),
            now
        ));
        assert!(!sane(
            &item("fav", &id, now + 86_400_000, json!({ "id": id })),
            now
        ));
        assert!(!sane(&item("prefs", &id, now, Value::Null), now));
        assert!(!sane(&item("play", "x:t", now, Value::Null), now));
    }
}
