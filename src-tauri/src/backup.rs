use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::params;
use rusqlite::types::Value as Sql;
use serde_json::{json, Value};

const FORMAT: &str = "zenith-backup";
// podnosić, gdy starszy Zenith źle odczytałby nową kopię; nowe kolumny i tabele tego nie wymagają
const VERSION: i64 = 1;
/// „0” wyłącza codzienne kopie.
pub const AUTO: &str = "zenith_auto_backup";
const KEPT: usize = 7;
const TABLES: [&str; 7] = [
    "plays",
    "ratings",
    "lib_tracks",
    "lib_tags",
    "lib_collections",
    "lib_collection_items",
    "own_lyrics",
];
const MAX_BYTES: usize = 200_000_000;
const SECRET: [&str; 10] = [
    "token",
    "secret",
    "session",
    "password",
    "apikey",
    "api_key",
    "cookie",
    "webhook_url",
    // z tym samym identyfikatorem dwa komputery wyglądałyby dla YouTube jak jeden
    "visitor",
    "zenith_pot",
];

fn is_secret(key: &str) -> bool {
    let l = key.to_ascii_lowercase();
    SECRET.iter().any(|s| l.contains(s)) || l.ends_with("_pin")
}

fn columns(c: &rusqlite::Connection, table: &str) -> rusqlite::Result<Vec<String>> {
    let mut q = c.prepare(&format!("PRAGMA table_info({table})"))?;
    let cols = q
        .query_map([], |r| r.get::<_, String>(1))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(cols)
}

/// Wiersz po wierszu, bo cała historia w pamięci to po latach słuchania kilkadziesiąt MB.
fn dump(c: &rusqlite::Connection, out: &mut impl Write) -> rusqlite::Result<()> {
    let io = |e: std::io::Error| rusqlite::Error::ToSqlConversionFailure(e.into());
    let mut before = '{';
    for t in TABLES {
        let cols = columns(c, t)?;
        write!(
            out,
            "{before}\"{t}\":{{\"columns\":{},\"rows\":[",
            json!(cols)
        )
        .map_err(io)?;
        before = ',';
        let mut q = c.prepare(&format!("SELECT * FROM {t}"))?;
        let mut rows = q.query([])?;
        let mut comma = "";
        while let Some(r) = rows.next()? {
            let mut row = Vec::with_capacity(cols.len());
            for i in 0..cols.len() {
                row.push(match r.get::<_, Sql>(i)? {
                    Sql::Null | Sql::Blob(_) => Value::Null,
                    Sql::Integer(n) => json!(n),
                    Sql::Real(f) => json!(f),
                    Sql::Text(s) => json!(s),
                });
            }
            write!(out, "{comma}{}", Value::Array(row)).map_err(io)?;
            comma = ",";
        }
        write!(out, "]}}").map_err(io)?;
    }
    write!(out, "}}").map_err(io)
}

/// Wiersze z kopii trafiają tylko do znanych tabel i kolumn; duplikaty są pomijane, więc import dwa razy nic nie psuje.
/// Zwraca dodane i odrzucone wiersze, żeby okno mogło powiedzieć, czego z kopii brakuje, oraz nowe numery kolekcji.
fn restore(c: &rusqlite::Connection, db: &Value) -> rusqlite::Result<(usize, usize, Numbers)> {
    let tx = c.unchecked_transaction()?;
    let (mut n, mut bad) = (0, 0);
    for t in TABLES {
        let Some(part) = db.get(t) else { continue };
        if matches!(t, "lib_collections" | "lib_collection_items") {
            continue;
        }
        let known = columns(&tx, t)?;
        let cols: Vec<&str> = part["columns"]
            .as_array()
            .map(|a| a.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        // id wiersza odtworzeń pochodzi z innej bazy i zderzyłby się z lokalnymi
        let keep: Vec<usize> = (0..cols.len())
            .filter(|&i| known.iter().any(|k| k == cols[i]) && !(t == "plays" && cols[i] == "id"))
            .collect();
        if keep.is_empty() {
            continue;
        }
        let names: Vec<&str> = keep.iter().map(|&i| cols[i]).collect();
        let marks = vec!["?"; keep.len()].join(",");
        let sql = if t == "plays" {
            // odtworzenia nie mają klucza z treści, więc ten sam czas i utwór uznajemy za duplikat
            format!(
                "INSERT INTO plays({}) SELECT {marks} WHERE NOT EXISTS (SELECT 1 FROM plays WHERE at=?{} AND video_id=?{})",
                names.join(","),
                keep.len() + 1,
                keep.len() + 2
            )
        } else {
            format!(
                "INSERT OR IGNORE INTO {t}({}) VALUES({marks})",
                names.join(",")
            )
        };
        let mut q = tx.prepare(&sql)?;
        let at_i = cols.iter().position(|c| *c == "at");
        let vid_i = cols.iter().position(|c| *c == "video_id");
        for row in part["rows"].as_array().into_iter().flatten() {
            let Some(row) = row.as_array() else {
                bad += 1;
                continue;
            };
            let val = |i: usize| -> Sql {
                match row.get(i) {
                    Some(Value::String(s)) => Sql::Text(s.clone()),
                    Some(Value::Number(x)) => x
                        .as_i64()
                        .map(Sql::Integer)
                        .unwrap_or_else(|| Sql::Real(x.as_f64().unwrap_or(0.0))),
                    Some(Value::Bool(b)) => Sql::Integer(*b as i64),
                    _ => Sql::Null,
                }
            };
            let mut vals: Vec<Sql> = keep.iter().map(|&i| val(i)).collect();
            if t == "plays" {
                vals.push(at_i.map(val).unwrap_or(Sql::Null));
                vals.push(vid_i.map(val).unwrap_or(Sql::Null));
            }
            match q.execute(rusqlite::params_from_iter(vals)) {
                Ok(k) => n += k,
                Err(_) => bad += 1,
            }
        }
    }
    let (added, ids) = merge_collections(&tx, db)?;
    n += added;
    n = n.saturating_sub(crate::db::drop_import_dupes(&tx)?);
    tx.commit()?;
    Ok((n, bad, ids))
}

fn backup_rows(db: &Value, table: &str, names: &[&str]) -> Vec<Vec<Value>> {
    let cols = db[table]["columns"].as_array();
    // kolumny dodanej w nowszej wersji stara kopia nie ma, a reszta jej wierszy jest dobra
    let idx: Vec<Option<usize>> = names
        .iter()
        .map(|n| cols?.iter().position(|c| c == n))
        .collect();
    db[table]["rows"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| {
            let r = r.as_array()?;
            Some(
                idx.iter()
                    .map(|i| i.and_then(|i| r.get(i)).cloned().unwrap_or(Value::Null))
                    .collect(),
            )
        })
        .collect()
}

/// Numer kolekcji w kopii i ten, który ta sama kolekcja ma tutaj.
type Numbers = HashMap<i64, i64>;

// kolekcje łączymy po nazwie: id z innej bazy wskazałoby inną, lokalną kolekcję
fn merge_collections(tx: &rusqlite::Connection, db: &Value) -> rusqlite::Result<(usize, Numbers)> {
    let mut ids = Numbers::new();
    let mut n = 0;
    for r in backup_rows(
        db,
        "lib_collections",
        &["id", "name", "folder", "created_at", "rule"],
    ) {
        let (Some(old), Some(name)) = (r[0].as_i64(), r[1].as_str()) else {
            continue;
        };
        let folder = r[2].as_str().unwrap_or("");
        // dwie kolekcje o tej samej nazwie mają zostać dwiema, więc każda bierze inną
        let found = tx
            .prepare_cached(
                "SELECT id FROM lib_collections WHERE name=?1 AND folder IN (?2, '') ORDER BY id<>?3",
            )?
            .query_map(params![name, folder, old], |x| x.get(0))?
            .collect::<rusqlite::Result<Vec<i64>>>()?
            .into_iter()
            .find(|id| !ids.values().any(|v| v == id));
        let id = match found {
            Some(id) => id,
            None => {
                tx.execute(
                    "INSERT INTO lib_collections(name,folder,created_at,rule) VALUES(?1,?2,?3,?4)",
                    params![
                        name,
                        folder,
                        r[3].as_i64().unwrap_or_else(crate::db::now_ms),
                        r[4].as_str()
                    ],
                )?;
                n += 1;
                tx.last_insert_rowid()
            }
        };
        ids.insert(old, id);
    }
    let mut items = backup_rows(
        db,
        "lib_collection_items",
        &["collection_id", "video_id", "pos"],
    );
    // kolejność z kopii zostaje, a utwory, których kolekcja nie ma, idą za jej obecnymi
    items.sort_by_key(|r| r[2].as_i64().unwrap_or(0));
    for r in items {
        let (Some(&id), Some(video_id)) = (r[0].as_i64().and_then(|o| ids.get(&o)), r[1].as_str())
        else {
            continue;
        };
        n += tx.execute(
            "INSERT OR IGNORE INTO lib_collection_items(collection_id,video_id,pos)
             SELECT ?1, ?2, COALESCE(MAX(pos), -1) + 1 FROM lib_collection_items WHERE collection_id=?1",
            params![id, video_id],
        )?;
    }
    Ok((n, ids))
}

/// Przypięcia i foldery z kopii wskazują kolekcje po numerach „lib:5”, a tutaj te same mają inne.
fn renumber(v: Value, ids: &Numbers) -> Value {
    let id = |s: String| {
        let new = s.strip_prefix("lib:").and_then(|n| n.parse().ok());
        new.and_then(|n: i64| ids.get(&n))
            .map_or(s, |n| format!("lib:{n}"))
    };
    match v {
        Value::String(s) => Value::String(id(s)),
        Value::Array(a) => a.into_iter().map(|x| renumber(x, ids)).collect(),
        Value::Object(o) => o
            .into_iter()
            .map(|(k, x)| (id(k), renumber(x, ids)))
            .collect(),
        other => other,
    }
}

// ulubione dodane po zrobieniu kopii zostają na początku, z kopii dochodzą tylko brakujące
fn merge_favorites(current: &str, backup: &[&Value]) -> Vec<Value> {
    let mut out: Vec<Value> = serde_json::from_str(current).unwrap_or_default();
    let mut seen: HashSet<String> = out
        .iter()
        .filter_map(|f| f["id"].as_str().map(String::from))
        .collect();
    for f in backup
        .iter()
        .flat_map(|b| b.as_array().into_iter().flatten())
    {
        let id = f["id"].as_str().unwrap_or("");
        if !id.is_empty() && id.len() <= 64 && seen.insert(id.to_string()) {
            out.push(f.clone());
        }
    }
    out.truncate(crate::prefs::FAVORITES_MAX_TRACKS);
    out
}

fn stamp() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    // data cywilna z dni od epoki (algorytm Howarda Hinnanta), bez zależności od chrono
    let z = secs.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

/// Kopia zapasowa: ustawienia bierze wprost z bazy.
pub fn export_native() -> Result<String, String> {
    export(crate::prefs::prefs_load())
}

fn export(prefs: HashMap<String, String>) -> Result<String, String> {
    let dir = crate::export_file::downloads()?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let base = format!("zenith-backup-{}", stamp());
    let mut path = dir.join(format!("{base}.json"));
    let mut n = 2;
    while path.exists() {
        path = dir.join(format!("{base} ({n}).json"));
        n += 1;
    }
    save(&path, prefs)?;
    Ok(path.display().to_string())
}

fn save(path: &Path, prefs: HashMap<String, String>) -> Result<(), String> {
    // kopia bez ulubionych, bo pliku nie dało się odczytać, nie może wyglądać na pełną
    let favorites = crate::prefs::favorites_read()?.body;
    // kopia bez historii nie może wyglądać na udaną
    save_to(path, prefs, &favorites, |out| {
        crate::db::with_read(|c| dump(c, out)).map_err(std::io::Error::other)
    })
}

type Out<'a> = std::io::BufWriter<&'a mut std::fs::File>;

fn save_to(
    path: &Path,
    prefs: HashMap<String, String>,
    favorites: &str,
    history: impl FnOnce(&mut Out) -> std::io::Result<()>,
) -> Result<(), String> {
    let prefs: HashMap<String, String> = prefs.into_iter().filter(|(k, _)| !is_secret(k)).collect();
    let favorites: Value = serde_json::from_str(favorites).unwrap_or(json!([]));
    let head = json!({
        "format": FORMAT,
        "version": VERSION,
        "app": env!("CARGO_PKG_VERSION"),
        "createdAt": stamp(),
        "prefs": prefs,
        "favorites": favorites,
    })
    .to_string();
    let written = crate::fsx::write_with(path, |f| {
        let mut out = std::io::BufWriter::new(f);
        write!(
            out,
            "{},\"db\":",
            head.strip_suffix('}').unwrap_or_default()
        )?;
        history(&mut out)?;
        write!(out, "}}")?;
        out.flush()
    });
    written.map_err(|e| e.to_string())
}

/// Raz dziennie po cichu, ostatnie siedem; pierwsza czeka, aż start się skończy. `failed` tylko raz.
pub fn start(failed: fn(String)) {
    crate::rt::spawn(async move {
        tokio::time::sleep(Duration::from_secs(5 * 60)).await;
        let mut told = false;
        loop {
            if let Ok(Err(e)) = crate::rt::spawn_blocking(daily).await {
                crate::diag::warn(format!("[backup] {e}"));
                if !std::mem::replace(&mut told, true) {
                    failed(e);
                }
            }
            tokio::time::sleep(Duration::from_secs(6 * 3600)).await;
        }
    });
}

pub fn auto_dir() -> Result<PathBuf, String> {
    let dir = crate::host::local_data_dir().map_err(|e| e.to_string())?;
    Ok(dir.join("backups"))
}

fn daily() -> Result<(), String> {
    if crate::prefs::value(AUTO).as_deref() == Some("0") {
        return Ok(());
    }
    let any = |c: &rusqlite::Connection| {
        c.query_row(
            "SELECT EXISTS(SELECT 1 FROM plays) OR EXISTS(SELECT 1 FROM lib_tracks)",
            [],
            |r| r.get(0),
        )
    };
    // pusta baza po awarii nie może w tydzień wyprzeć dobrych kopii
    if !crate::db::with_read(any)? {
        return Ok(());
    }
    let dir = auto_dir()?;
    let path = dir.join(format!("zenith-backup-{}.json", stamp()));
    if path.exists() {
        return Ok(());
    }
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    save(&path, crate::prefs::prefs_load())?;
    let names = std::fs::read_dir(&dir).map_err(|e| e.to_string())?;
    let names = names.filter_map(|e| e.ok()?.file_name().into_string().ok());
    for name in too_old(names.collect()) {
        let _ = std::fs::remove_file(dir.join(name));
    }
    Ok(())
}

/// Data jest w nazwie, więc najstarsze stoją na początku.
fn too_old(mut names: Vec<String>) -> Vec<String> {
    names.retain(|n| n.starts_with("zenith-backup-") && n.ends_with(".json"));
    names.sort();
    names.truncate(names.len().saturating_sub(KEPT));
    names
}

pub(crate) fn parse(body: &str) -> Result<Value, &'static str> {
    if body.len() > MAX_BYTES {
        return Err("backup too big");
    }
    let v: Value = serde_json::from_str(body).map_err(|_| "not a Zenith backup")?;
    if v["format"] != FORMAT {
        return Err("not a Zenith backup");
    }
    if v["version"].as_i64().is_none_or(|n| n > VERSION) {
        return Err("backup from a newer Zenith");
    }
    Ok(v)
}

#[derive(serde::Serialize)]
pub struct Restored {
    prefs: HashMap<String, String>,
    skipped: usize,
}

/// Przywrócenie w oknie: ustawienia od razu do bazy; zwraca liczbę pominiętych wpisów.
pub fn import_native(path: &Path) -> Result<usize, String> {
    let size = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    if size > MAX_BYTES as u64 {
        return Err("backup too big".into());
    }
    let body = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let r = import(&body)?;
    for k in back_to_default(&crate::prefs::prefs_load(), &r.prefs) {
        crate::prefs::clear(k);
    }
    for (k, v) in &r.prefs {
        // folder z innego komputera albo odłączonego dysku zatrzymałby każde pobieranie
        if k != crate::downloads::FOLDER || Path::new(v).is_dir() {
            crate::prefs::put(k, v);
        }
    }
    // kolejkę mają w sobie tylko kopie z 4.x
    if crate::from4::queue(0).is_some() {
        crate::native_audio::headless::yield_queue();
    }
    crate::db::with(crate::library::adopt_folders)?;
    Ok(r.skipped)
}

/// Klucze, których nie ma w kopii, były w niej domyślne. Sekretów kopia nie nosi, więc te zostają.
fn back_to_default<'a>(
    current: &'a HashMap<String, String>,
    backup: &HashMap<String, String>,
) -> Vec<&'a String> {
    // kopia bez żadnych ustawień to uszkodzony plik, a nie same wartości domyślne
    if backup.keys().all(|k| k == "zenith_saved_tracks") {
        return Vec::new();
    }
    current
        .keys()
        .filter(|k| k.starts_with("zenith") && !backup.contains_key(*k))
        .filter(|k| {
            !is_secret(k) && *k != "zenith_onboarding_done" && *k != crate::downloads::FOLDER
        })
        .collect()
}

fn import(body: &str) -> Result<Restored, String> {
    let v = parse(body)?;
    let in_prefs: Value = v["prefs"]["zenith_saved_tracks"]
        .as_str()
        .and_then(|s| serde_json::from_str(s).ok())
        .unwrap_or_default();
    let favorites = merge_favorites(
        &crate::prefs::favorites_read()?.body,
        &[&v["favorites"], &in_prefs],
    );
    if !favorites.is_empty() {
        crate::prefs::favorites_save(Value::from(favorites).to_string())?;
    }
    let (skipped, ids) = if v["db"].is_object() {
        let (_, skipped, ids) = crate::db::with(|c| restore(c, &v["db"]))?;
        (skipped, ids)
    } else {
        (0, Numbers::new())
    };
    let mut prefs: HashMap<String, String> = v["prefs"]
        .as_object()
        .map(|m| {
            m.iter()
                .filter(|(k, _)| k.starts_with("zenith") && !is_secret(k))
                .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string())))
                .collect()
        })
        .unwrap_or_default();
    // ulubione są już w pliku; w ustawieniach trafiłyby do następnych kopii i wróciły po zdjęciu serca
    prefs.remove("zenith_saved_tracks");
    if let Some(shelf) = prefs.get_mut("zenith.playlistFolders") {
        if let Ok(v) = serde_json::from_str(shelf) {
            *shelf = renumber(v, &ids).to_string();
        }
    }
    Ok(Restored { prefs, skipped })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(c: &rusqlite::Connection, d: &Value) -> (usize, usize) {
        let (n, bad, _) = restore(c, d).unwrap();
        (n, bad)
    }

    fn mem() -> rusqlite::Connection {
        let c = rusqlite::Connection::open_in_memory().unwrap();
        c.execute_batch(crate::db::SCHEMA).unwrap();
        crate::library::migrate(&c);
        c
    }

    #[test]
    fn what_opens_an_account_or_the_remote_stays_out_of_a_backup() {
        for key in [
            crate::remote::PIN_KEY,
            "zenith_visitor",
            "zenith_pot",
            "zenith_webhook_url",
            "zenith_lastfm_session",
        ] {
            assert!(is_secret(key), "{key}");
        }
    }

    #[test]
    fn settings_missing_from_a_backup_go_back_to_default() {
        let map = |keys: &[&str]| -> HashMap<String, String> {
            keys.iter()
                .map(|k| (k.to_string(), "1".to_string()))
                .collect()
        };
        let secret = format!("zenith_{}", SECRET[0]);
        let now = map(&[
            "zenith_skin",
            "zenith_lang",
            "zenith_onboarding_done",
            &secret,
            "other",
        ]);
        assert_eq!(
            back_to_default(&now, &map(&["zenith_lang"])),
            ["zenith_skin"]
        );
        for empty in [&[][..], &["zenith_saved_tracks"]] {
            assert!(back_to_default(&now, &map(empty)).is_empty());
        }
    }

    fn dumped(c: &rusqlite::Connection) -> Value {
        let mut out = Vec::new();
        dump(c, &mut out).unwrap();
        serde_json::from_slice(&out).unwrap()
    }

    #[test]
    fn a_week_of_copies_stays() {
        let day = |d: usize| format!("zenith-backup-2026-12-{d:02}.json");
        let mut names: Vec<String> = (1..=9).rev().map(day).collect();
        names.push("notes.json".into());
        assert_eq!(too_old(names), [day(1), day(2)]);
        assert!(too_old((1..=7).map(day).collect()).is_empty());
    }

    #[test]
    fn rows_that_do_not_fit_are_counted_not_hidden() {
        let d = json!({
            "plays": {
                "columns": ["video_id", "title", "artist", "at", "artist_key", "title_key"],
                "rows": [["v1", "T", "A", 1, "a", "t"], ["v2", null, "A", 2, "a", "t"], "junk"]
            }
        });
        assert_eq!(put(&mem(), &d), (1, 2));
    }

    #[test]
    fn a_backup_from_4_8_comes_back_whole() {
        let old = rusqlite::Connection::open_in_memory().unwrap();
        old.execute_batch(crate::db::FROM_4_8).unwrap();
        // własnych tekstów 4.8 jeszcze nie miało, więc ich tabeli nie ma też w kopii
        old.execute_batch("CREATE TABLE own_lyrics(id)").unwrap();
        let mut d = dumped(&old);
        d.as_object_mut().unwrap().remove("own_lyrics");
        let c = mem();
        assert_eq!(put(&c, &d), (9, 0));
        assert_eq!(put(&c, &d), (0, 0));
    }

    #[test]
    fn only_backups_this_version_can_read_are_taken() {
        let with = |version: Value| {
            parse(&json!({ "format": FORMAT, "version": version }).to_string()).err()
        };
        assert_eq!(with(json!(1)), None);
        assert_eq!(with(json!(VERSION + 1)), Some("backup from a newer Zenith"));
        assert_eq!(with(json!("1.5")), Some("backup from a newer Zenith"));
        assert_eq!(parse("{}").err(), Some("not a Zenith backup"));
        assert_eq!(parse("[").err(), Some("not a Zenith backup"));
    }

    #[test]
    fn a_broken_table_fails_the_export_instead_of_leaving_it_out() {
        let c = mem();
        c.execute_batch("DROP TABLE ratings").unwrap();
        assert!(dump(&c, &mut Vec::new()).is_err());
    }

    #[test]
    fn dump_and_restore_round_trip_without_duplicates() {
        let a = mem();
        a.execute(
            "INSERT INTO plays(video_id,title,artist,listened,at,artist_key,title_key) VALUES('v1','T','A',100,5,'a','t')",
            [],
        )
        .unwrap();
        a.execute(
            "INSERT INTO ratings(video_id,rating,at) VALUES('v2',-1,7)",
            [],
        )
        .unwrap();
        let mut d = dumped(&a);
        // kolumna, której nie ma w schemacie, nie może trafić do zapytania
        d["ratings"]["columns"]
            .as_array_mut()
            .unwrap()
            .push(json!("evil); DROP TABLE plays;--"));
        let b = mem();
        assert_eq!(put(&b, &d), (2, 0));
        assert_eq!(put(&b, &d), (0, 0));
        let n: i64 = b
            .query_row("SELECT COUNT(*) FROM plays", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 1);
    }

    #[test]
    fn restore_drops_lastfm_copies_of_zenith_plays() {
        let a = mem();
        let add = |source: &str, at: i64| {
            a.execute(
                "INSERT INTO plays(title,artist,listened,at,source,artist_key,title_key) VALUES('Hit','A',200,?1,?2,'a','hit')",
                rusqlite::params![at, source],
            )
            .unwrap();
        };
        add("zenith", 1_000_000);
        add("lastfm", 1_240_000);
        add("lastfm", 9_000_000);
        let d = dumped(&a);
        let b = mem();
        assert_eq!(put(&b, &d), (2, 0));
        let n: i64 = b
            .query_row(
                "SELECT COUNT(*) FROM plays WHERE source='lastfm'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 1);
    }

    #[test]
    fn collections_merge_by_name_not_by_id() {
        let local = mem();
        local
            .execute_batch(
                "INSERT INTO lib_collections(id,name,folder,created_at) VALUES(1,'Siłownia','',1);
                 INSERT INTO lib_collection_items VALUES(1,'localAAAAAA',0);",
            )
            .unwrap();
        let other = mem();
        other
            .execute_batch(
                "INSERT INTO lib_collections(id,name,folder,created_at) VALUES(1,'Chill','',2),(2,'Siłownia','',3);
                 INSERT INTO lib_collection_items VALUES(1,'backupCCCCC',1),(1,'backupBBBBB',0),(2,'backupDDDDD',0);",
            )
            .unwrap();
        let d = dumped(&other);
        assert_eq!(put(&local, &d), (4, 0));
        assert_eq!(put(&local, &d), (0, 0));
        let items = |name: &str| -> Vec<String> {
            let mut q = local
                .prepare(
                    "SELECT i.video_id FROM lib_collection_items i JOIN lib_collections c ON c.id=i.collection_id
                     WHERE c.name=?1 ORDER BY i.pos",
                )
                .unwrap();
            q.query_map([name], |r| r.get(0))
                .unwrap()
                .flatten()
                .collect()
        };
        assert_eq!(items("Siłownia"), ["localAAAAAA", "backupDDDDD"]);
        assert_eq!(items("Chill"), ["backupBBBBB", "backupCCCCC"]);
    }

    #[test]
    fn collections_keep_their_folder_and_pin_under_a_new_number() {
        let local = mem();
        local
            .execute_batch(
                "INSERT INTO lib_collections(id,name,folder,created_at) VALUES(1,'Chill','',1),(2,'Mix','',1);",
            )
            .unwrap();
        let other = mem();
        other
            .execute_batch(
                "INSERT INTO lib_collections(id,name,folder,created_at) VALUES(1,'Mix','Praca',2),(5,'Mix','',3);",
            )
            .unwrap();
        let (n, _, ids) = restore(&local, &dumped(&other)).unwrap();
        assert_eq!((n, ids[&1], ids[&5]), (1, 2, 3));
        let shelf = json!({"assign": {"lib:1": "f1", "VLPL": "f1"}, "pins": [{"id": "lib:5"}], "hidden": ["lib:9"]});
        assert_eq!(
            renumber(shelf, &ids),
            json!({"assign": {"lib:2": "f1", "VLPL": "f1"}, "pins": [{"id": "lib:3"}], "hidden": ["lib:9"]})
        );
    }

    #[test]
    fn favorites_merge_instead_of_replacing() {
        let backup = json!([{"id": "b"}, {"id": "c"}, {"id": ""}]);
        let in_prefs = json!([{"id": "d"}]);
        let out = merge_favorites(
            r#"[{"id":"a"},{"id":"b","title":"new"}]"#,
            &[&backup, &in_prefs],
        );
        let ids: Vec<&str> = out.iter().filter_map(|f| f["id"].as_str()).collect();
        assert_eq!(ids, ["a", "b", "c", "d"]);
        assert_eq!(out[1]["title"], "new");
        let many: Value = (0..3000)
            .map(|i| json!({ "id": format!("x{i}") }))
            .collect();
        assert_eq!(
            merge_favorites("[]", &[&many]).len(),
            crate::prefs::FAVORITES_MAX_TRACKS
        );
    }

    #[test]
    fn no_secret_reaches_the_file() {
        let secret = "kanarek-9f3aB";
        let keys = [
            "zenith_lastfm_session",
            "zenith_mxm_usertoken",
            "zenith_pot",
            "zenith_spotify_token",
            "zenith_visitor",
            crate::remote::PIN_KEY,
            "zenith_webhook_url",
        ];
        let mut prefs: HashMap<_, _> = keys.map(|k| (k.to_string(), secret.to_string())).into();
        prefs.insert("zenith_lang".into(), "pl".into());
        let c = mem();
        for k in keys {
            c.execute("INSERT INTO prefs VALUES (?1, ?2)", [k, secret])
                .unwrap();
        }
        let path = std::env::temp_dir().join(format!("zenith-copy-{}.json", std::process::id()));
        save_to(&path, prefs, "[]", |out| {
            dump(&c, out).map_err(std::io::Error::other)
        })
        .unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert!(!text.contains(secret), "{text}");
        assert_eq!(
            parse(&text).unwrap()["prefs"],
            json!({ "zenith_lang": "pl" })
        );
    }

    #[test]
    fn secrets_stay_out() {
        assert!(is_secret("zenith_lastfm_session"));
        assert!(is_secret("zenith_remote_pin"));
        assert!(!is_secret("zenith_plugins_enabled"));
        assert_eq!(stamp().len(), 10);
    }
}
