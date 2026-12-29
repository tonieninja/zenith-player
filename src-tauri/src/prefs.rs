use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use rusqlite::{params, Connection, OptionalExtension};

static LOCK: Mutex<()> = Mutex::new(());
static FAVORITES_PENDING: Mutex<Option<(PathBuf, String)>> = Mutex::new(None);
static FAVORITES_RESULT: Mutex<Result<(), String>> = Mutex::new(Ok(()));

// komenda zostaje synchroniczna, więc kolejność treści to kolejność wywołań; zapis pliku idzie poza wątek okna
// zapisuje najnowszą treść; wywołanie, którego treść zapisało już inne, dostaje wynik tamtego zapisu
fn write_latest(
    slot: &Mutex<Option<(PathBuf, String)>>,
    result: &Mutex<Result<(), String>>,
    path: PathBuf,
    body: String,
) -> Result<(), String> {
    *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some((path, body));
    write_waiting(slot, result)
}

fn write_waiting(
    slot: &Mutex<Option<(PathBuf, String)>>,
    result: &Mutex<Result<(), String>>,
) -> Result<(), String> {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let Some((path, body)) = slot.lock().unwrap_or_else(|e| e.into_inner()).take() else {
        return result.lock().unwrap_or_else(|e| e.into_inner()).clone();
    };
    let r = path
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|_| crate::fsx::write_atomic(&path, body))
        .map_err(|e| {
            crate::diag::error(format!("[Zenith] {} not saved: {e}", path.display()));
            e.to_string()
        });
    *result.lock().unwrap_or_else(|e| e.into_inner()) = r.clone();
    SAVES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    r
}

static SAVES: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);

/// Rośnie z każdym zapisem ulubionych.
pub(crate) fn favorites_rev() -> i64 {
    SAVES.load(std::sync::atomic::Ordering::Relaxed)
}

// daleko ponad to, co zapisuje program; profil po 4.x niesie też klucze jego strony i wtyczek
const MAX_KEYS: usize = 4000;
// biblioteka gościa siedzi w jednym kluczu (ok. 300 B na pozycję); limit chroni bazę przed zrzutem pamięci podręcznej
const MAX_VALUE: usize = 8 << 20;
const FAVORITES_MAX_BYTES: usize = 4_000_000;
pub const FAVORITES_MAX_TRACKS: usize = 2000;

fn file() -> Option<PathBuf> {
    Some(crate::host::local_data_dir().ok()?.join("prefs.json"))
}

fn favorites_file() -> Option<PathBuf> {
    Some(crate::host::local_data_dir().ok()?.join("favorites.json"))
}

pub fn normalize_favorites(body: &str) -> Result<String, String> {
    if body.len() > FAVORITES_MAX_BYTES {
        return Err("favorites too big".into());
    }
    let value: serde_json::Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
    let arr = value.as_array().ok_or("favorites must be a list")?;
    if arr.len() > FAVORITES_MAX_TRACKS {
        return Err("too many favorites".into());
    }
    for item in arr {
        let id = item.get("id").and_then(|v| v.as_str()).unwrap_or("");
        if id.is_empty() || id.len() > 64 {
            return Err("bad favorite id".into());
        }
    }
    serde_json::to_string(arr).map_err(|e| e.to_string())
}

/// Ulubione z dysku; `damaged`: plik był uszkodzony i lista pochodzi z kopii z poprzedniego startu.
#[derive(Debug, PartialEq)]
pub struct Favorites {
    pub body: String,
    pub damaged: bool,
}

/// Błąd znaczy, że plik jest, ale nie daje się odczytać; zapis skasowałby wtedy całą listę.
pub fn favorites_read() -> Result<Favorites, String> {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    read_favorites(&favorites_file().ok_or("no data dir")?)
}

fn read_favorites(path: &Path) -> Result<Favorites, String> {
    let bak = path.with_extension("json.bak");
    let mut tries = 0;
    let raw = loop {
        match std::fs::read(path) {
            Ok(raw) => break Some(raw),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => break None,
            // antywirus trzyma świeży plik przez chwilę
            Err(_) if tries < 10 => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            Err(e) => return Err(e.to_string()),
        }
    };
    let list = |raw: &[u8]| normalize_favorites(&String::from_utf8_lossy(raw));
    let error = match raw.as_deref().map(list) {
        Some(Ok(body)) => {
            let _ = std::fs::copy(path, &bak);
            return Ok(Favorites {
                body,
                damaged: false,
            });
        }
        None if !bak.exists() => {
            return Ok(Favorites {
                body: "[]".into(),
                damaged: false,
            });
        }
        Some(Err(e)) => e,
        None => "the file is gone".into(),
    };
    crate::diag::error(format!("[Zenith] favorites.json is unreadable: {error}"));
    if raw.is_some() {
        std::fs::rename(path, path.with_extension("json.broken")).map_err(|e| e.to_string())?;
    }
    let body = std::fs::read(&bak).ok().and_then(|b| list(&b).ok());
    let body = body.unwrap_or_else(|| "[]".into());
    crate::fsx::write_atomic(path, &body).map_err(|e| e.to_string())?;
    Ok(Favorites {
        body,
        damaged: true,
    })
}

pub fn favorites_save(body: String) -> Result<(), String> {
    let body = normalize_favorites(&body)?;
    let path = favorites_file().ok_or("no data dir")?;
    write_latest(&FAVORITES_PENDING, &FAVORITES_RESULT, path, body)
}

/// Zapis w tle z okna: treść trafia do kolejki już tutaj, bo wątki z puli ruszają w dowolnej kolejności.
pub fn favorites_save_later(list: String) -> impl std::future::Future<Output = Result<(), String>> {
    if let Some(path) = favorites_file() {
        *FAVORITES_PENDING.lock().unwrap_or_else(|e| e.into_inner()) = Some((path, list));
    }
    async {
        crate::rt::spawn_blocking(|| write_waiting(&FAVORITES_PENDING, &FAVORITES_RESULT))
            .await
            .map_err(|e| e.to_string())?
    }
}

fn allowed_key(k: &str) -> bool {
    let l = k.to_ascii_lowercase();
    !k.is_empty()
        && k.len() <= 128
        && ![
            "token",
            "secret",
            "session",
            "password",
            "apikey",
            "api_key",
            "cookie",
            "webhook_url",
        ]
        .iter()
        .any(|s| l.contains(s))
        && !l.ends_with("_pin")
}

// sekrety zostają na dysku, a kopia zapasowa ich nie zobaczy
const OWN_KEYS: [&str; 2] = [crate::remote::PIN_KEY, "zenith_webhook_url"];

fn native_key(k: &str) -> bool {
    allowed_key(k) || OWN_KEYS.contains(&k)
}

pub fn sanitize(map: HashMap<String, String>) -> HashMap<String, String> {
    map.into_iter()
        .filter(|(k, v)| allowed_key(k) && v.len() <= MAX_VALUE)
        .take(MAX_KEYS)
        .collect()
}

/// Ustawienia z prefs.json (do 4.10) trafiają do bazy raz; plik zostaje obok jako kopia .bak.
fn migrate_file(c: &Connection, legacy: &Path) -> rusqlite::Result<()> {
    let Ok(raw) = std::fs::read_to_string(legacy) else {
        return Ok(());
    };
    let map = match serde_json::from_str::<HashMap<String, String>>(&raw) {
        Ok(m) => m,
        Err(e) => {
            // jako .bak wyglądałby na przeniesiony; .broken zostaje do ręcznego odzyskania i trafia do logu
            let keep = legacy.with_extension("json.broken");
            let _ = std::fs::rename(legacy, &keep);
            crate::diag::error(format!(
                "[Zenith] prefs.json is unreadable ({e}), settings from it were not moved; kept as {}",
                keep.display()
            ));
            return Ok(());
        }
    };
    let tx = c.unchecked_transaction()?;
    for (k, v) in sanitize(map) {
        tx.execute(
            "INSERT OR IGNORE INTO prefs(key, value) VALUES (?1, ?2)",
            params![k, v],
        )?;
    }
    tx.commit()?;
    if let Err(e) = std::fs::rename(legacy, legacy.with_extension("json.bak")) {
        crate::diag::warn(format!("[Zenith] prefs.json kept after migration: {e}"));
    }
    Ok(())
}

fn load(c: &Connection) -> rusqlite::Result<HashMap<String, String>> {
    let mut stmt = c.prepare("SELECT key, value FROM prefs")?;
    let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(sanitize(rows.collect::<rusqlite::Result<_>>()?))
}

/// None usuwa klucz; za dużej wartości baza nie przyjmie i zostaje poprzednia.
fn apply(
    c: &Connection,
    changes: HashMap<String, Option<String>>,
    allowed: fn(&str) -> bool,
) -> rusqlite::Result<()> {
    let tx = c.unchecked_transaction()?;
    for (k, v) in changes.into_iter().filter(|(k, _)| allowed(k)) {
        match v {
            Some(v) if v.len() > MAX_VALUE => {
                crate::diag::error(format!("[Zenith] pref {k} not saved: {} bytes", v.len()));
            }
            None => {
                tx.execute("DELETE FROM prefs WHERE key = ?1", [&k])?;
            }
            Some(v) => {
                let saved = tx.execute(
                    "INSERT INTO prefs(key, value) SELECT ?1, ?2
                       WHERE EXISTS (SELECT 1 FROM prefs WHERE key = ?1)
                          OR (SELECT COUNT(*) FROM prefs) < ?3
                     ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                    params![k, v, MAX_KEYS as i64],
                )?;
                if saved == 0 {
                    crate::diag::error(format!("[Zenith] pref {k} not saved: too many keys"));
                }
            }
        }
    }
    tx.commit()
}

pub fn value(key: &str) -> Option<String> {
    read(key).ok().flatten()
}

/// Numer ostatniego zapisu w bazie i odczytane od niego ustawienia; samo odświeżenie paska pyta o kilkanaście.
static KNOWN: Mutex<(u64, BTreeMap<String, Option<String>>)> = Mutex::new((0, BTreeMap::new()));

/// Po każdym zapisie w bazie, bo ustawienia zmienia też kopia zapasowa i drugi komputer.
pub(crate) fn changed() {
    let mut k = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    *k = (k.0 + 1, BTreeMap::new());
}

/// `value`, które odróżnia brak ustawienia od nieczytelnej bazy.
pub fn read(key: &str) -> Result<Option<String>, String> {
    let rev = {
        let k = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(v) = k.1.get(key) {
            return Ok(v.clone());
        }
        k.0
    };
    let v: Option<String> = crate::db::with_idle(|c| {
        c.prepare_cached("SELECT value FROM prefs WHERE key = ?1")?
            .query_row([key], |r| r.get(0))
            .optional()
    })?;
    let mut k = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    // zapis w trakcie odczytu zostawiłby tu starą wartość, a biblioteka gościa zajmuje w jednym kluczu nawet 8 MB
    if k.0 == rev && v.as_ref().is_none_or(|v| v.len() <= 4096) {
        k.1.insert(key.into(), v.clone());
    }
    Ok(v)
}

/// `put` poza wątkiem okna, bo SQLite potrafi czekać na blokadę; z kilku zmian naraz zostaje ostatnia.
pub fn put_later(key: &'static str, value: impl Into<String>) {
    static WAITING: Mutex<Vec<(&str, String)>> = Mutex::new(Vec::new());
    static ONE: Mutex<()> = Mutex::new(());
    let mut w = WAITING.lock().unwrap_or_else(|e| e.into_inner());
    w.retain(|(k, _)| *k != key);
    w.push((key, value.into()));
    drop(w);
    crate::rt::spawn_blocking(move || {
        let _g = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let mut w = WAITING.lock().unwrap_or_else(|e| e.into_inner());
        let mine = w.iter().position(|(k, _)| *k == key).map(|i| w.remove(i));
        drop(w);
        if let Some((_, v)) = mine {
            put(key, &v);
        }
    });
}

/// Zapis ustawienia z okna.
pub fn put(key: &str, value: &str) {
    debug_assert!(native_key(key), "{key} would be dropped");
    let changes = HashMap::from([(key.to_string(), Some(value.to_string()))]);
    if let Err(e) = crate::db::with(|c| apply(c, changes, native_key)) {
        crate::diag::warn(format!("[Zenith] pref {key} not saved: {e}"));
    }
}

/// Wartości z okna 4.x, których baza nie ma; strony głównej sprzed aktualizacji nikt nie potrzebuje.
#[cfg(windows)]
pub fn add_missing(mut found: HashMap<String, String>) {
    found.remove("zenith_home_cache_v1");
    let new = found.into_iter().filter(|(k, _)| value(k).is_none());
    let new = new.map(|(k, v)| (k, Some(v))).collect();
    if let Err(e) = crate::db::with(|c| apply(c, new, native_key)) {
        crate::diag::warn(format!("[Zenith] prefs of the 4.x window not moved: {e}"));
    }
}

/// Usunięcie ustawienia, np. przy „Przywróć domyślne”.
pub fn clear(key: &str) {
    let changes = HashMap::from([(key.to_string(), None)]);
    if let Err(e) = crate::db::with(|c| apply(c, changes, native_key)) {
        crate::diag::warn(format!("[Zenith] pref {key} not cleared: {e}"));
    }
}

pub fn plugin_on(id: &str) -> bool {
    plugin_flag(id) == Some(true)
}

/// Przełącznik wtyczki z ustawień; None, gdy użytkownik go nie ruszał i obowiązuje domyślny.
/// Tryb awaryjny wyłącza wszystkie, ale wybór zostaje w `plugin_choice`.
pub fn plugin_flag(id: &str) -> Option<bool> {
    if crate::safe_mode::on() {
        return Some(false);
    }
    plugin_choice(id)
}

pub fn plugin_choice(id: &str) -> Option<bool> {
    choice(value("zenith_plugins_enabled")?, id)
}

/// Pasek pyta o kilkanaście wtyczek w każdym takcie, a zapis zmienia się tylko w ustawieniach.
fn choice(saved: String, id: &str) -> Option<bool> {
    static LAST: Mutex<(String, serde_json::Value)> =
        Mutex::new((String::new(), serde_json::Value::Null));
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if last.0 != saved {
        let all = serde_json::from_str(&saved).unwrap_or_default();
        *last = (saved, all);
    }
    last.1[id].as_bool()
}

/// Ustawienia z pliku 4.3–4.9 do bazy, zanim ktokolwiek je przeczyta.
pub fn move_file() {
    let Some(p) = file().filter(|p| p.exists()) else {
        return;
    };
    if let Err(e) = crate::db::with(|c| migrate_file(c, &p)) {
        crate::diag::warn(format!("[Zenith] prefs.json not moved: {e}"));
    }
}

pub fn prefs_load() -> HashMap<String, String> {
    let legacy = file();
    let from_db = crate::db::with(|c| {
        if let Some(p) = legacy.as_deref() {
            migrate_file(c, p)?;
        }
        load(c)
    });
    from_db.unwrap_or_else(|e| {
        crate::diag::warn(format!(
            "[Zenith] prefs read from file, database unavailable: {e}"
        ));
        legacy
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|s| serde_json::from_str::<HashMap<String, String>>(&s).ok())
            .map(sanitize)
            .unwrap_or_default()
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_new_choice_of_plugins_is_read_again() {
        let on = |saved: &str| super::choice(saved.into(), "x");
        let all = [r#"{"x":true}"#, r#"{"x":false}"#, "{", r#"{"y":true}"#].map(on);
        assert_eq!(all, [Some(true), Some(false), None, None]);
    }

    #[test]
    fn newest_body_wins_and_every_caller_gets_the_result() {
        use std::sync::Mutex;
        static SLOT: Mutex<Option<(std::path::PathBuf, String)>> = Mutex::new(None);
        static RESULT: Mutex<Result<(), String>> = Mutex::new(Ok(()));
        let dir = std::env::temp_dir().join(format!("zprefs_test_{}", std::process::id()));
        let path = dir.join("favorites.json");
        let calls: Vec<_> = (0..20)
            .map(|i| {
                let path = path.clone();
                std::thread::spawn(move || super::write_latest(&SLOT, &RESULT, path, i.to_string()))
            })
            .collect();
        let results: Vec<_> = calls.into_iter().map(|c| c.join().unwrap()).collect();
        assert!(results.iter().all(|r| r.is_ok()));
        assert!(SLOT.lock().unwrap().is_none());
        super::write_latest(&SLOT, &RESULT, path.clone(), "last".into()).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "last");
        // plik w miejscu folderu: zapis nie może się udać i wołający musi się o tym dowiedzieć
        let blocked = path.join("favorites.json");
        assert!(super::write_latest(&SLOT, &RESULT, blocked, "x".into()).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn damaged_favorites_come_back_from_the_last_good_start() {
        let dir = std::env::temp_dir().join(format!("zfavs_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("favorites.json");
        let read = || super::read_favorites(&path).unwrap();
        assert_eq!((read().body.as_str(), read().damaged), ("[]", false));
        std::fs::write(&path, r#"[{"id":"a"},{"id":"b"}]"#).unwrap();
        assert!(!read().damaged);
        std::fs::write(&path, r#"[{"id":"a"},{"i"#).unwrap();
        let back = read();
        assert!(back.damaged && back.body.contains("\"b\""));
        assert!(path.with_extension("json.broken").exists());
        assert!(!read().damaged);
        // plik zabrany w całości, np. przez antywirus
        std::fs::remove_file(&path).unwrap();
        assert!(read().body.contains("\"b\""));
        // katalog w miejscu pliku: nie ma czego czytać, ale też nie wolno niczego zakładać
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(&path).unwrap();
        assert!(super::read_favorites(&path).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn drops_big_values() {
        let mut m = std::collections::HashMap::new();
        m.insert("zenith_legal_ack".to_string(), "1".to_string());
        m.insert(
            "zenith_queue_persist".to_string(),
            "x".repeat(super::MAX_VALUE + 1),
        );
        m.insert("zenith_mxm_usertoken".to_string(), "t".to_string());
        let s = super::sanitize(m);
        assert_eq!(s.len(), 1);
        assert!(s.contains_key("zenith_legal_ack"));
    }

    #[test]
    fn a_broken_prefs_file_is_kept_aside_instead_of_looking_migrated() {
        let c = rusqlite::Connection::open_in_memory().unwrap();
        c.execute_batch(crate::db::SCHEMA).unwrap();
        let dir = std::env::temp_dir().join(format!("zprefs_broken_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let legacy = dir.join("prefs.json");
        std::fs::write(&legacy, r#"{"zenith_lang":"pl","zenith_vol"#).unwrap();
        super::migrate_file(&c, &legacy).unwrap();
        assert!(!legacy.exists() && !legacy.with_extension("json.bak").exists());
        assert!(legacy.with_extension("json.broken").exists());
        assert!(super::load(&c).unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn migrates_file_once_then_applies_changes() {
        let c = rusqlite::Connection::open_in_memory().unwrap();
        c.execute_batch(crate::db::SCHEMA).unwrap();
        let dir = std::env::temp_dir().join(format!("zprefs_mig_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let legacy = dir.join("prefs.json");
        std::fs::write(
            &legacy,
            r#"{"zenith_lang":"pl","zenith_spotify_token":"x"}"#,
        )
        .unwrap();
        c.execute("INSERT INTO prefs VALUES ('zenith_lang', 'de')", [])
            .unwrap();
        super::migrate_file(&c, &legacy).unwrap();
        assert!(!legacy.exists() && legacy.with_extension("json.bak").exists());
        let got = super::load(&c).unwrap();
        // baza wygrywa z plikiem, a sekret z pliku nie trafia do bazy
        assert_eq!(got.get("zenith_lang").map(String::as_str), Some("de"));
        assert_eq!(got.len(), 1);
        let big = "q".repeat(200_000);
        let changes = [
            ("zenith_queue_persist".to_string(), Some(big.clone())),
            ("zenith_lang".to_string(), None),
            ("zenith_session_x".to_string(), Some("s".to_string())),
        ];
        super::apply(&c, changes.into_iter().collect(), super::allowed_key).unwrap();
        let got = super::load(&c).unwrap();
        assert_eq!(got.len(), 1);
        assert_eq!(got["zenith_queue_persist"], big);
        let over = "q".repeat(super::MAX_VALUE + 1);
        let changes = [("zenith_queue_persist".to_string(), Some(over))];
        super::apply(&c, changes.into_iter().collect(), super::allowed_key).unwrap();
        assert_eq!(super::load(&c).unwrap()["zenith_queue_persist"], big);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn caps_key_count_but_updates_existing() {
        let c = rusqlite::Connection::open_in_memory().unwrap();
        c.execute_batch(crate::db::SCHEMA).unwrap();
        let many =
            (0..super::MAX_KEYS + 5).map(|i| (format!("zenith_k{i}"), Some("v".to_string())));
        super::apply(&c, many.collect(), super::allowed_key).unwrap();
        assert_eq!(super::load(&c).unwrap().len(), super::MAX_KEYS);
        let first = super::load(&c).unwrap().into_keys().next().unwrap();
        super::apply(
            &c,
            [(first.clone(), Some("w".to_string()))]
                .into_iter()
                .collect(),
            super::allowed_key,
        )
        .unwrap();
        assert_eq!(super::load(&c).unwrap()[&first], "w");
    }

    #[test]
    fn the_remote_pin_is_saved_only_by_the_native_window() {
        let c = rusqlite::Connection::open_in_memory().unwrap();
        c.execute_batch(crate::db::SCHEMA).unwrap();
        let pin = || {
            [(crate::remote::PIN_KEY.to_string(), Some("1234".to_string()))]
                .into_iter()
                .collect()
        };
        super::apply(&c, pin(), super::allowed_key).unwrap();
        assert!(super::load(&c).unwrap().is_empty());
        super::apply(&c, pin(), super::native_key).unwrap();
        let saved: String = c
            .query_row("SELECT value FROM prefs", [], |r| r.get(0))
            .unwrap();
        assert_eq!(saved, "1234");
        // kopia zapasowa bierze `load`, więc PIN do niej nie trafia
        assert!(super::load(&c).unwrap().is_empty());
    }

    #[test]
    fn favorites_list_round_trips_and_rejects_junk() {
        let raw = r#"[{"id":"dQw4w9WgXcQ","title":"x","artist":"y","type":"track","cover":""}]"#;
        let norm = super::normalize_favorites(raw).unwrap();
        assert!(norm.contains("dQw4w9WgXcQ"));
        assert!(super::normalize_favorites("[]").is_ok());
        assert!(super::normalize_favorites(r#"{"id":"nope"}"#).is_err());
        assert!(super::normalize_favorites(r#"[{"title":"no id"}]"#).is_err());
    }
}
