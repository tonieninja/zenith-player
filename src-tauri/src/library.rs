use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Mutex;

use crate::db::{artist_key, now_ms, title_key, with, with_idle, with_read};
use crate::filters::Keep;
use crate::smart::{rule_of, Rule};

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS lib_tracks(
  video_id TEXT PRIMARY KEY,
  title TEXT NOT NULL,
  artist TEXT NOT NULL,
  album TEXT,
  duration REAL,
  cover TEXT,
  added_at INTEGER NOT NULL,
  artist_key TEXT NOT NULL,
  explicit INTEGER
);
CREATE INDEX IF NOT EXISTS lib_tracks_added ON lib_tracks(added_at DESC);
CREATE TABLE IF NOT EXISTS lib_tags(
  video_id TEXT NOT NULL,
  tag TEXT NOT NULL,
  PRIMARY KEY(video_id, tag)
);
CREATE INDEX IF NOT EXISTS lib_tags_tag ON lib_tags(tag);
CREATE TABLE IF NOT EXISTS lib_collections(
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL,
  folder TEXT NOT NULL DEFAULT '',
  created_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS lib_collection_items(
  collection_id INTEGER NOT NULL,
  video_id TEXT NOT NULL,
  pos INTEGER NOT NULL,
  PRIMARY KEY(collection_id, video_id)
);
CREATE INDEX IF NOT EXISTS lib_items_video ON lib_collection_items(video_id);
-- bez niego pierwsze wiersze długiej kolekcji wymagają posortowania całej
CREATE INDEX IF NOT EXISTS lib_items_pos ON lib_collection_items(collection_id, pos);
";

pub fn migrate(c: &Connection) {
    let _ = c.execute_batch(SCHEMA);
    let _ = c.execute_batch("ALTER TABLE lib_collections ADD COLUMN rule TEXT");
    let _ = c.execute_batch("ALTER TABLE lib_tracks ADD COLUMN explicit INTEGER");
}

// „Wszystkie zapisane” to utwory z kolekcji albo z tagami; inaczej usunięty z kolekcji zostawał tam na zawsze.
// Tylko utwór, którego dotyczy zmiana: starsze wersje zostawiały inne bez kolekcji i te mają przetrwać aktualizację.
pub(crate) fn forget_unsaved(c: &Connection, id: &str) -> rusqlite::Result<usize> {
    c.execute(
        "DELETE FROM lib_tracks WHERE video_id=?1
           AND NOT EXISTS (SELECT 1 FROM lib_collection_items i WHERE i.video_id=?1)
           AND NOT EXISTS (SELECT 1 FROM lib_tags g WHERE g.video_id=?1)",
        [id],
    )
}

const SHELF: &str = "zenith.playlistFolders";

/// Kolekcje z 4.x miały foldery z samej nazwy; trafiają do folderów paska bocznego, także ze starej kopii.
pub fn adopt_folders(c: &Connection) -> rusqlite::Result<()> {
    let filed: Vec<(i64, String)> = c
        .prepare("SELECT id, trim(folder) FROM lib_collections WHERE trim(folder)<>'' ORDER BY id")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    if filed.is_empty() {
        return Ok(());
    }
    let raw: Option<String> = c
        .query_row("SELECT value FROM prefs WHERE key=?1", [SHELF], |r| {
            r.get(0)
        })
        .optional()?;
    let mut shelf = raw
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .filter(|s| s["folders"].is_array() && s["assign"].is_object())
        .unwrap_or_else(|| json!({ "folders": [], "assign": {} }));
    for (id, name) in filed {
        let (key, name) = (format!("lib:{id}"), clean(&name, 80));
        if shelf["assign"][&key].is_string() {
            continue;
        }
        let known = shelf["folders"].as_array().into_iter().flatten();
        let known = known
            .filter(|f| f["name"] == name.as_str())
            .find_map(|f| f["id"].as_str());
        let folder = known
            .map(String::from)
            .unwrap_or_else(|| format!("f4x{id}"));
        if known.is_none() {
            if let Some(all) = shelf["folders"].as_array_mut() {
                all.push(json!({ "id": folder, "name": name }));
            }
        }
        shelf["assign"][key] = folder.into();
    }
    let tx = c.unchecked_transaction()?;
    tx.execute(
        "INSERT OR REPLACE INTO prefs(key, value) VALUES(?1, ?2)",
        params![SHELF, shelf.to_string()],
    )?;
    tx.execute("UPDATE lib_collections SET folder=''", [])?;
    tx.commit()
}

#[derive(Deserialize, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct TrackIn {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    pub duration_sec: Option<f64>,
    pub cover: Option<String>,
    /// None, gdy źródło tego nie wie: plik M3U albo komputer ze starszą wersją.
    #[serde(default)]
    pub explicit: Option<bool>,
}

fn clean(s: &str, max: usize) -> String {
    s.trim().chars().take(max).collect()
}

pub(crate) fn save_track(c: &Connection, t: &TrackIn) -> rusqlite::Result<()> {
    if t.id.is_empty() || t.id.len() > 64 {
        return Err(rusqlite::Error::InvalidQuery);
    }
    c.execute(
        "INSERT INTO lib_tracks(video_id,title,artist,album,duration,cover,added_at,artist_key,explicit)
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)
         ON CONFLICT(video_id) DO UPDATE SET title=excluded.title, artist=excluded.artist,
           artist_key=excluded.artist_key, album=COALESCE(excluded.album, album), duration=COALESCE(excluded.duration, duration),
           cover=COALESCE(excluded.cover, cover), explicit=COALESCE(excluded.explicit, explicit)",
        params![
            t.id,
            clean(&t.title, 300),
            clean(&t.artist, 300),
            t.album,
            t.duration_sec,
            t.cover,
            now_ms(),
            artist_key(&t.artist),
            t.explicit
        ],
    )?;
    Ok(())
}

/// Kolekcje, oceny i historia trzymają własną kopię tagów pliku, więc jego edycja musi trafić też do nich.
pub(crate) fn retag(
    c: &Connection,
    id: &str,
    title: &str,
    artist: &str,
    album: Option<&str>,
) -> rusqlite::Result<()> {
    let (title, artist, key) = (clean(title, 300), clean(artist, 300), artist_key(artist));
    c.execute(
        "UPDATE lib_tracks SET title=?2, artist=?3, album=?4, artist_key=?5 WHERE video_id=?1",
        params![id, title, artist, album, key],
    )?;
    c.execute(
        "UPDATE ratings SET title=?2, artist=?3, artist_key=?4 WHERE video_id=?1",
        params![id, title, artist, key],
    )?;
    c.execute(
        "UPDATE plays SET title=?2, artist=?3, album=?4, artist_key=?5, title_key=?6 WHERE video_id=?1",
        params![id, title, artist, album, key, title_key(&title)],
    )?;
    Ok(())
}

#[derive(Serialize)]
pub struct Collection {
    id: i64,
    name: String,
    /// Etykieta sprzed wspólnych folderów; okno przenosi ją do swoich i pierwszy zapis ją czyści.
    folder: String,
    count: i64,
    /// Reguła inteligentnej playlisty; zwykła kolekcja jej nie ma.
    rule: Option<Rule>,
}

/// Ile utworów każdej listy zostaje po filtrach; `sql` daje klucz listy, id, wykonawcę i explicit.
fn kept_counts(
    c: &Connection,
    sql: &str,
    keeps: impl Fn(&str, &str, bool, &str) -> bool,
) -> rusqlite::Result<HashMap<String, i64>> {
    let mut out = HashMap::new();
    let mut q = c.prepare(sql)?;
    let mut rows = q.query([])?;
    while let Some(r) = rows.next()? {
        let (list, id, artist): (String, String, String) = (r.get(0)?, r.get(1)?, r.get(2)?);
        let explicit = r.get::<_, Option<bool>>(3)?.unwrap_or_default();
        if keeps(&id, &artist, explicit, &list) {
            *out.entry(list).or_default() += 1;
        }
    }
    Ok(out)
}

const IN_COLLECTIONS: &str = "SELECT 'lib:' || i.collection_id, t.video_id, t.artist, t.explicit
     FROM lib_collection_items i JOIN lib_tracks t ON t.video_id=i.video_id";
const IN_TAGS: &str = "SELECT 'tag:' || g.tag, t.video_id, t.artist, t.explicit
     FROM lib_tags g JOIN lib_tracks t ON t.video_id=g.video_id";

/// Kolekcje, w których są już wszystkie podane utwory.
pub fn lib_collections_with(ids: &[String]) -> Result<Vec<i64>, String> {
    with_idle(|c| collections_with(c, ids))
}

fn collections_with(c: &Connection, ids: &[String]) -> rusqlite::Result<Vec<i64>> {
    let mut q = c.prepare(
        "SELECT collection_id FROM lib_collection_items
         WHERE video_id IN (SELECT value FROM json_each(?1)) GROUP BY collection_id
         HAVING COUNT(*)=(SELECT COUNT(DISTINCT value) FROM json_each(?1))",
    )?;
    let rows = q.query_map([json!(ids).to_string()], |r| r.get(0))?;
    rows.collect()
}

// kolekcje w czasie na „Cofnij”: na liście już ich nie ma, a z bazy znikną po nim
static GOING: Mutex<Vec<i64>> = Mutex::new(Vec::new());

/// Chowa kolekcję przed usunięciem albo oddaje ją na listę; `false` należy się też po usunięciu, bo id wraca do obiegu.
pub fn lib_collection_hide(id: i64, on: bool) {
    let mut all = GOING.lock().unwrap_or_else(|e| e.into_inner());
    all.retain(|x| *x != id);
    if on {
        all.push(id);
    }
}

pub fn lib_collections() -> Result<Vec<Collection>, String> {
    let mut all = every_collection()?;
    let going = GOING.lock().unwrap_or_else(|e| e.into_inner());
    all.retain(|c| !going.contains(&c.id));
    Ok(all)
}

fn every_collection() -> Result<Vec<Collection>, String> {
    // filtry czytają ustawienia z tej samej bazy, więc zanim zostanie zajęta
    let keep = Keep::now();
    // panel boczny czeka na to przy starcie, gdy to drugie połączenie liczy statystyki
    with_idle(|c| {
        let kept = keep
            .any()
            .then(|| {
                kept_counts(c, IN_COLLECTIONS, |id, a, e, l| {
                    keep.keeps(id, a, e, Some(l))
                })
            })
            .transpose()?;
        let mut q = c.prepare(
            "SELECT c.id, c.name, c.folder, (SELECT COUNT(*) FROM lib_collection_items i WHERE i.collection_id=c.id), c.rule
             FROM lib_collections c ORDER BY c.name COLLATE NOCASE",
        )?;
        let rows = q.query_map([], |r| {
            let id: i64 = r.get(0)?;
            Ok(Collection {
                id,
                name: r.get(1)?,
                folder: r.get(2)?,
                count: match &kept {
                    Some(kept) => kept.get(&format!("lib:{id}")).copied().unwrap_or(0),
                    None => r.get(3)?,
                },
                rule: r
                    .get::<_, Option<String>>(4)?
                    .and_then(|j| serde_json::from_str(&j).ok()),
            })
        })?;
        Ok(rows.flatten().collect())
    })
}

/// SQLite zna strefę, więc bez biblioteki stref czasowych. Osobna baza, bo pyta wątek okna, a wspólna bywa zajęta.
fn clock<R>(
    sql: &str,
    args: impl rusqlite::Params,
    f: impl FnOnce(&rusqlite::Row) -> rusqlite::Result<R>,
) -> Result<R, String> {
    Connection::open_in_memory()
        .and_then(|c| c.query_row(sql, args, f))
        .map_err(|e| e.to_string())
}

/// Dzisiejsza data w strefie systemu (rok, miesiąc, dzień).
pub fn today_local() -> Result<(i32, u32, u32), String> {
    let sql = "SELECT CAST(strftime('%Y','now','localtime') AS INTEGER),
                      CAST(strftime('%m','now','localtime') AS INTEGER),
                      CAST(strftime('%d','now','localtime') AS INTEGER)";
    clock(sql, [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
}

/// Przesunięcie strefy systemu w sekundach (czas lokalny minus UTC).
pub fn local_offset() -> Result<i64, String> {
    let sql = "SELECT CAST(strftime('%s','now','localtime') AS INTEGER) - CAST(strftime('%s','now') AS INTEGER)";
    clock(sql, [], |r| r.get(0))
}

/// Początek dnia czasu lokalnego w milisekundach; SQLite zna czas letni z tamtej daty.
pub fn local_midnight(y: i32, m: u32, d: u32) -> Result<i64, String> {
    let sql = "SELECT CAST(strftime('%s', ?1, 'utc') AS INTEGER) * 1000";
    let day = format!("{y:04}-{m:02}-{d:02}");
    clock(sql, [day], |r| r.get(0))
}

pub fn lib_collection_save(
    id: Option<i64>,
    name: String,
    rule: Option<Rule>,
) -> Result<i64, String> {
    let rule = rule.and_then(|r| serde_json::to_string(&r).ok());
    let name = clean(&name, 120);
    if name.is_empty() {
        return Err("empty name".into());
    }
    with(|c| match id {
        Some(id) => {
            c.execute(
                "UPDATE lib_collections SET name=?1, folder='', rule=?3 WHERE id=?2",
                params![name, id, rule],
            )?;
            Ok(id)
        }
        None => {
            c.execute(
                "INSERT INTO lib_collections(name,created_at,rule) VALUES(?1,?2,?3)",
                params![name, now_ms(), rule],
            )?;
            Ok(c.last_insert_rowid())
        }
    })
}

pub fn lib_collection_delete(id: i64) -> Result<(), String> {
    with(|c| {
        let tx = c.unchecked_transaction()?;
        drop_collection(&tx, id)?;
        tx.commit()
    })
}

pub(crate) fn drop_collection(c: &Connection, id: i64) -> rusqlite::Result<()> {
    let ids: Vec<String> = c
        .prepare("DELETE FROM lib_collection_items WHERE collection_id=?1 RETURNING video_id")?
        .query_map([id], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    c.execute("DELETE FROM lib_collections WHERE id=?1", params![id])?;
    for id in ids {
        forget_unsaved(c, &id)?;
    }
    Ok(())
}

pub fn lib_collection_add(id: i64, track: TrackIn) -> Result<(), String> {
    with(|c| {
        save_track(c, &track)?;
        let pos: i64 = c.query_row(
            "SELECT COALESCE(MAX(pos), -1) + 1 FROM lib_collection_items WHERE collection_id=?1",
            params![id],
            |r| r.get(0),
        )?;
        c.execute(
            "INSERT OR IGNORE INTO lib_collection_items(collection_id,video_id,pos) VALUES(?1,?2,?3)",
            params![id, track.id, pos],
        )?;
        Ok(())
    })
}

/// Miejsce zdjętego utworu, żeby „Cofnij” oddało go tam, gdzie był.
pub fn lib_collection_remove(id: i64, video_id: String) -> Result<Option<i64>, String> {
    with(|c| {
        let pos = c
            .query_row(
                "DELETE FROM lib_collection_items WHERE collection_id=?1 AND video_id=?2 RETURNING pos",
                params![id, video_id],
                |r| r.get(0),
            )
            .optional()?;
        forget_unsaved(c, &video_id)?;
        Ok(pos)
    })
}

pub fn lib_collection_restore(id: i64, track: TrackIn, pos: i64) -> Result<(), String> {
    with(|c| {
        save_track(c, &track)?;
        c.execute(
            "INSERT OR IGNORE INTO lib_collection_items(collection_id,video_id,pos) VALUES(?1,?2,?3)",
            params![id, track.id, pos],
        )?;
        Ok(())
    })
}

/// Stawia utwór przed innym z tej kolekcji, a bez niego na końcu.
pub fn lib_collection_move(id: i64, video_id: &str, before: Option<&str>) -> Result<(), String> {
    with(|c| {
        let tx = c.unchecked_transaction()?;
        put_before(&tx, id, video_id, before)?;
        tx.commit()
    })
}

fn put_before(
    c: &Connection,
    id: i64,
    video_id: &str,
    before: Option<&str>,
) -> rusqlite::Result<()> {
    let to: i64 = c.query_row(
        "SELECT COALESCE(
           (SELECT pos FROM lib_collection_items WHERE collection_id=?1 AND video_id=?2),
           (SELECT MAX(pos) + 1 FROM lib_collection_items WHERE collection_id=?1), 0)",
        params![id, before],
        |r| r.get(0),
    )?;
    c.execute(
        "UPDATE lib_collection_items SET pos=pos+1 WHERE collection_id=?1 AND pos>=?2",
        params![id, to],
    )?;
    c.execute(
        "UPDATE lib_collection_items SET pos=?3 WHERE collection_id=?1 AND video_id=?2",
        params![id, video_id, to],
    )?;
    Ok(())
}

#[derive(Serialize)]
pub struct TagCount {
    tag: String,
    count: i64,
}

pub fn lib_tags() -> Result<Vec<TagCount>, String> {
    let keep = Keep::now();
    with_idle(|c| {
        let kept = keep
            .any()
            .then(|| kept_counts(c, IN_TAGS, |id, a, e, l| keep.keeps(id, a, e, Some(l))))
            .transpose()?;
        let mut q = c.prepare(
            "SELECT tag, COUNT(*) FROM lib_tags GROUP BY tag ORDER BY COUNT(*) DESC, tag COLLATE NOCASE",
        )?;
        let rows = q.query_map([], |r| {
            let tag: String = r.get(0)?;
            Ok(TagCount {
                count: match &kept {
                    Some(kept) => kept.get(&format!("tag:{tag}")).copied().unwrap_or(0),
                    None => r.get(1)?,
                },
                tag,
            })
        })?;
        Ok(rows.flatten().collect())
    })
}

pub fn lib_track_tags(video_id: String) -> Result<Vec<String>, String> {
    with_read(|c| {
        let mut q = c.prepare("SELECT tag FROM lib_tags WHERE video_id=?1 ORDER BY tag")?;
        let rows = q.query_map(params![video_id], |r| r.get(0))?;
        Ok(rows.flatten().collect())
    })
}

pub fn lib_set_tags(track: TrackIn, tags: Vec<String>) -> Result<(), String> {
    with(|c| {
        let tx = c.unchecked_transaction()?;
        save_track(&tx, &track)?;
        tx.execute("DELETE FROM lib_tags WHERE video_id=?1", params![track.id])?;
        for t in tags
            .iter()
            .map(|t| clean(&t.to_lowercase(), 40))
            .filter(|t| !t.is_empty())
            .take(30)
        {
            tx.execute(
                "INSERT OR IGNORE INTO lib_tags(video_id,tag) VALUES(?1,?2)",
                params![track.id, t],
            )?;
        }
        forget_unsaved(&tx, &track.id)?;
        tx.commit()
    })
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Query {
    pub collection: Option<i64>,
    pub tag: Option<String>,
    pub limit: Option<u32>,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct LibTrack {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    pub duration_sec: Option<f64>,
    pub cover: Option<String>,
    pub added_at: i64,
    pub plays: i64,
    pub last_played: Option<i64>,
    pub tags: Vec<String>,
    pub explicit: bool,
}

impl LibTrack {
    /// Siedem pierwszych kolumn: id, tytuł, wykonawca, album, długość, okładka i data dodania.
    pub fn head(r: &rusqlite::Row) -> rusqlite::Result<Self> {
        Ok(Self {
            id: r.get(0)?,
            title: r.get(1)?,
            artist: r.get(2)?,
            album: r.get(3)?,
            duration_sec: r.get(4)?,
            cover: r.get(5)?,
            added_at: r.get(6)?,
            plays: 0,
            last_played: None,
            tags: Vec::new(),
            explicit: false,
        })
    }
}

pub fn query(c: &Connection, q: &Query) -> rusqlite::Result<Vec<LibTrack>> {
    if let Some(rule) = q.collection.map_or(Ok(None), |id| rule_of(c, id))? {
        let mut rows = crate::smart::pick(c, &rule, now_ms())?.0;
        let mut q = c.prepare("SELECT video_id FROM lib_tracks WHERE explicit=1")?;
        let marked: std::collections::HashSet<String> =
            q.query_map([], |r| r.get(0))?.flatten().collect();
        rows.iter_mut()
            .for_each(|t| t.explicit = marked.contains(&t.id));
        return Ok(rows);
    }
    // kolejność w kolekcji to pozycja dodania; poza kolekcją najnowsze na górze
    let (join, order) = if q.collection.is_some() {
        (
            "JOIN lib_collection_items i ON i.video_id=t.video_id AND i.collection_id=:col",
            "i.pos",
        )
    } else {
        ("", "t.added_at DESC")
    };
    let sql = format!(
        "SELECT t.video_id, t.title, t.artist, t.album, t.duration, t.cover, t.added_at,
           (SELECT COUNT(*) FROM plays p WHERE p.video_id=t.video_id AND p.skipped=0) plays,
           (SELECT MAX(at) FROM plays p WHERE p.video_id=t.video_id) last_played,
           (SELECT group_concat(tag, char(31)) FROM lib_tags g WHERE g.video_id=t.video_id) tags,
           t.explicit
         FROM lib_tracks t {join}
         WHERE (:tag IS NULL OR EXISTS (SELECT 1 FROM lib_tags g WHERE g.video_id=t.video_id AND g.tag=:tag))
         ORDER BY {order}, t.rowid LIMIT :limit"
    );
    let mut st = c.prepare(&sql)?;
    // -1 to w SQLite brak limitu
    let limit = q.limit.map_or(-1, i64::from);
    let mut named: Vec<(&str, &dyn rusqlite::ToSql)> = vec![(":tag", &q.tag), (":limit", &limit)];
    if q.collection.is_some() {
        named.push((":col", &q.collection));
    }
    let rows = st.query_map(named.as_slice(), |r| {
        Ok(LibTrack {
            plays: r.get(7)?,
            last_played: r.get(8)?,
            tags: r
                .get::<_, Option<String>>(9)?
                .map(|s| s.split('\u{1f}').map(String::from).collect())
                .unwrap_or_default(),
            explicit: r.get::<_, Option<bool>>(10)?.unwrap_or_default(),
            ..LibTrack::head(r)?
        })
    })?;
    Ok(rows.flatten().collect())
}

pub fn lib_query(query: Query) -> Result<Vec<LibTrack>, String> {
    let (mut rows, smart) = with_read(|c| {
        let rule = query.collection.map_or(Ok(None), |id| rule_of(c, id))?;
        Ok((self::query(c, &query)?, rule.is_some()))
    })?;
    // reguła bierze utwory z historii, a plik z dysku mógł od tamtej pory zniknąć
    rows.retain(|t| {
        !smart
            || !crate::local_files::is_local_id(&t.id)
            || crate::media_server::is_server_id(&t.id)
            || crate::local_files::path_of(&t.id).is_some()
    });
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(id: &str, title: &str, artist: &str) -> TrackIn {
        TrackIn {
            id: id.into(),
            title: title.into(),
            artist: artist.into(),
            album: None,
            duration_sec: Some(200.0),
            cover: None,
            explicit: None,
        }
    }

    #[test]
    fn an_explicit_mark_survives_a_save_that_does_not_know_it() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(crate::db::SCHEMA).unwrap();
        migrate(&c);
        let marked = TrackIn {
            explicit: Some(true),
            ..t("a", "One", "Artist")
        };
        save_track(&c, &marked).unwrap();
        save_track(&c, &t("a", "One", "Artist")).unwrap();
        save_track(&c, &t("b", "Two", "Artist")).unwrap();
        let q = Query {
            collection: None,
            tag: None,
            limit: None,
        };
        let mut rows = query(&c, &q).unwrap();
        rows.sort_by(|a, b| a.id.cmp(&b.id));
        assert_eq!(
            rows.iter().map(|t| t.explicit).collect::<Vec<_>>(),
            [true, false]
        );
    }

    #[test]
    fn counts_skip_hidden_songs_and_a_collection_knows_its_songs() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(crate::db::SCHEMA).unwrap();
        migrate(&c);
        for id in ["a", "b"] {
            save_track(&c, &t(id, "One", "Artist")).unwrap();
        }
        c.execute_batch(
            "INSERT INTO lib_collections(id,name,created_at) VALUES(1,'Mix',0),(2,'Gym',0);
             INSERT INTO lib_collection_items(collection_id,video_id,pos) VALUES(1,'a',0),(1,'b',1),(2,'a',0);",
        )
        .unwrap();
        // „a” ukryty tylko w pierwszej kolekcji
        let keeps = |id: &str, _: &str, _: bool, list: &str| (id, list) != ("a", "lib:1");
        let got = kept_counts(&c, IN_COLLECTIONS, keeps).unwrap();
        assert_eq!((got["lib:1"], got["lib:2"]), (1, 1));
        let with = |ids: &[&str]| {
            let ids: Vec<String> = ids.iter().map(|x| x.to_string()).collect();
            collections_with(&c, &ids).unwrap()
        };
        assert_eq!(with(&["a"]), [1, 2]);
        assert_eq!(with(&["a", "b", "a"]), [1]);
        assert!(with(&["c"]).is_empty() && with(&[]).is_empty());
    }

    #[test]
    fn a_song_moves_inside_its_own_collection_only() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(crate::db::SCHEMA).unwrap();
        migrate(&c);
        // dziura po zdjętym utworze i ta sama piosenka w drugiej kolekcji
        c.execute_batch(
            "INSERT INTO lib_collection_items(collection_id,video_id,pos)
             VALUES(1,'a',0),(1,'b',1),(1,'c',4),(2,'a',0),(2,'c',1);",
        )
        .unwrap();
        let order = |id: i64| -> String {
            c.prepare(
                "SELECT video_id FROM lib_collection_items WHERE collection_id=?1 ORDER BY pos",
            )
            .unwrap()
            .query_map([id], |r| r.get::<_, String>(0))
            .unwrap()
            .flatten()
            .collect()
        };
        for (song, before, want) in [
            ("c", Some("a"), "cab"),
            ("c", Some("b"), "acb"),
            ("a", None, "cba"),
            ("a", Some("b"), "cab"),
        ] {
            put_before(&c, 1, song, before).unwrap();
            assert_eq!(order(1), want, "{song} przed {before:?}");
        }
        assert_eq!(order(2), "ac");
    }

    #[test]
    fn edited_file_tags_reach_every_saved_copy() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(crate::db::SCHEMA).unwrap();
        migrate(&c);
        for id in ["local", "other"] {
            save_track(&c, &t(id, "Old", "Before")).unwrap();
            c.execute(
                "INSERT INTO plays(video_id,title,artist,at,artist_key,title_key) VALUES(?1,'Old','Before',1,'before','old')",
                [id],
            )
            .unwrap();
            c.execute(
                "INSERT INTO ratings VALUES(?1,1,'Old','before','Before',1)",
                [id],
            )
            .unwrap();
        }
        retag(&c, "local", "New (Live)", "After, Guest", Some("Album")).unwrap();
        for table in ["lib_tracks", "plays", "ratings"] {
            let row = |id: &str| -> (String, String, String) {
                c.query_row(
                    &format!("SELECT title, artist, artist_key FROM {table} WHERE video_id=?1"),
                    [id],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .unwrap()
            };
            let new = ("New (Live)".into(), "After, Guest".into(), "after".into());
            assert_eq!(row("local"), new, "{table}");
            assert_eq!(row("other").0, "Old", "{table}");
        }
        let key: String = c
            .query_row(
                "SELECT title_key FROM plays WHERE video_id='local'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(key, title_key("New (Live)"));
    }

    #[test]
    fn a_track_leaves_all_saved_with_its_last_collection_and_tag() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(crate::db::SCHEMA).unwrap();
        migrate(&c);
        for id in ["kept", "tagged", "gone"] {
            save_track(&c, &t(id, "Song", "Band")).unwrap();
        }
        c.execute_batch(
            "INSERT INTO lib_collection_items VALUES(1,'kept',0),(1,'gone',1);
             INSERT INTO lib_tags VALUES('tagged','gym');
             DELETE FROM lib_collection_items WHERE video_id='gone';",
        )
        .unwrap();
        let gone = |id| forget_unsaved(&c, id).unwrap();
        assert_eq!((gone("gone"), gone("kept"), gone("tagged")), (1, 0, 0));
        let all = query(&c, &Query::default()).unwrap();
        let mut ids: Vec<_> = all.iter().map(|t| t.id.as_str()).collect();
        ids.sort();
        assert_eq!(ids, ["kept", "tagged"]);
    }

    #[test]
    fn old_collection_folders_join_the_sidebar_ones() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(crate::db::SCHEMA).unwrap();
        migrate(&c);
        c.execute_batch(
            r#"INSERT INTO prefs VALUES('zenith.playlistFolders',
                 '{"folders":[{"id":"f1","name":"Rock"}],"assign":{"VL1":"f1"}}');
               INSERT INTO lib_collections(id,name,folder,created_at)
                 VALUES(1,'Gym','Rock',0),(2,'Run','New ',0),(3,'Walk','New',0),(4,'Free','',0);"#,
        )
        .unwrap();
        adopt_folders(&c).unwrap();
        let shelf = || -> Value {
            let s: String = c
                .query_row("SELECT value FROM prefs", [], |r| r.get(0))
                .unwrap();
            serde_json::from_str(&s).unwrap()
        };
        let s = shelf();
        assert_eq!(s["folders"].as_array().unwrap().len(), 2);
        assert_eq!(
            s["assign"],
            json!({ "VL1": "f1", "lib:1": "f1", "lib:2": "f4x2", "lib:3": "f4x2" })
        );
        adopt_folders(&c).unwrap();
        assert_eq!(shelf(), s);
    }

    #[test]
    fn the_first_page_is_the_start_of_the_whole_library() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(crate::db::SCHEMA).unwrap();
        migrate(&c);
        let tx = c.unchecked_transaction().unwrap();
        for i in 0..600 {
            save_track(&tx, &t(&format!("v{i:09}x"), "Song", "Band")).unwrap();
        }
        tx.commit().unwrap();
        // ten sam czas dodania: bez stałej kolejności wiersze skakałyby po doczytaniu reszty
        let ids = |limit| {
            let q = Query {
                limit,
                ..Query::default()
            };
            let rows = query(&c, &q).unwrap();
            rows.into_iter().map(|t| t.id).collect::<Vec<_>>()
        };
        let all = ids(None);
        assert_eq!(all.len(), 600);
        assert_eq!(ids(Some(200)), all[..200]);
    }

    #[test]
    fn tags_and_collections_pick_their_songs() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(crate::db::SCHEMA).unwrap();
        migrate(&c);
        save_track(&c, &t("b", "Beta", "Zed")).unwrap();
        save_track(&c, &t("a", "Alpha", "Yan")).unwrap();
        c.execute(
            "INSERT INTO lib_tags VALUES('a','chill'),('b','gym'),('b','chill')",
            [],
        )
        .unwrap();
        c.execute(
            "INSERT INTO plays(video_id,title,artist,listened,at,artist_key,title_key) VALUES('b','Beta','Zed',100,9,'zed','beta'),('b','Beta','Zed',100,10,'zed','beta')",
            [],
        )
        .unwrap();
        c.execute(
            "INSERT INTO lib_collections(id,name,created_at) VALUES(1,'Mix',0)",
            [],
        )
        .unwrap();
        c.execute(
            "INSERT INTO lib_collection_items VALUES(1,'b',0),(1,'a',1)",
            [],
        )
        .unwrap();
        let ids = |q: Query| {
            query(&c, &q)
                .unwrap()
                .into_iter()
                .map(|x| x.id)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            ids(Query {
                tag: Some("gym".into()),
                ..Default::default()
            }),
            ["b"]
        );
        assert_eq!(
            ids(Query {
                collection: Some(1),
                ..Default::default()
            }),
            ["b", "a"]
        );
        let all = query(&c, &Query::default()).unwrap();
        let b = all.iter().find(|x| x.id == "b").unwrap();
        assert_eq!(b.plays, 2);
        assert_eq!(b.last_played, Some(10));
        assert_eq!(b.tags.len(), 2);
    }
}
