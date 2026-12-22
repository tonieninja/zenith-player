use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use rusqlite::{params, Connection};
use tauri::Manager;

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
    r
}

const MAX_KEYS: usize = 400;
// kolejka z setkami utworów ma kilkaset KB; limit chroni bazę przed przypadkowym zrzutem pamięci podręcznej
const MAX_VALUE: usize = 1 << 20;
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

#[tauri::command(async)]
pub fn favorites_load() -> String {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let Some(path) = favorites_file() else {
        return "[]".into();
    };
    let Ok(raw) = std::fs::read_to_string(path) else {
        return "[]".into();
    };
    normalize_favorites(&raw).unwrap_or_else(|_| "[]".into())
}

#[tauri::command(async)]
pub fn favorites_save(body: String) -> Result<(), String> {
    let body = normalize_favorites(&body)?;
    let path = favorites_file().ok_or("no data dir")?;
    write_latest(&FAVORITES_PENDING, &FAVORITES_RESULT, path, body)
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

/// None usuwa klucz; za duża wartość też go usuwa, żeby przywracanie nie wskrzesiło starej wersji.
fn apply(c: &Connection, changes: HashMap<String, Option<String>>) -> rusqlite::Result<()> {
    let tx = c.unchecked_transaction()?;
    for (k, v) in changes.into_iter().filter(|(k, _)| allowed_key(k)) {
        match v.filter(|v| v.len() <= MAX_VALUE) {
            None => {
                tx.execute("DELETE FROM prefs WHERE key = ?1", [&k])?;
            }
            Some(v) => {
                tx.execute(
                    "INSERT INTO prefs(key, value) SELECT ?1, ?2
                       WHERE EXISTS (SELECT 1 FROM prefs WHERE key = ?1)
                          OR (SELECT COUNT(*) FROM prefs) < ?3
                     ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                    params![k, v, MAX_KEYS as i64],
                )?;
            }
        }
    }
    tx.commit()
}

pub fn value(key: &str) -> Option<String> {
    crate::db::with(|c| {
        c.query_row("SELECT value FROM prefs WHERE key = ?1", [key], |r| {
            r.get(0)
        })
    })
    .ok()
}

/// Zapis z okna natywnego: bez okna Tauri nie ma tu tła, powiększenia ani ikony do odświeżenia.
pub fn put(key: &str, value: &str) {
    debug_assert!(allowed_key(key), "{key} would be dropped");
    let changes = HashMap::from([(key.to_string(), Some(value.to_string()))]);
    if let Err(e) = crate::db::with(|c| apply(c, changes)) {
        crate::diag::warn(format!("[Zenith] pref {key} not saved: {e}"));
    }
}

/// Usunięcie z okna natywnego, np. przy „Przywróć domyślne”.
pub fn clear(key: &str) {
    let changes = HashMap::from([(key.to_string(), None)]);
    if let Err(e) = crate::db::with(|c| apply(c, changes)) {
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
    value("zenith_plugins_enabled")
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .and_then(|v| v[id].as_bool())
}

#[tauri::command(async)]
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

#[tauri::command(async)]
pub fn prefs_apply(
    webview: tauri::Webview,
    changes: HashMap<String, Option<String>>,
) -> Result<(), String> {
    crate::auth_store::main_window_only(&webview)?;
    let background = ["zenith_theme_light", "zenith_glass"]
        .iter()
        .any(|k| changes.contains_key(*k));
    let language = changes.contains_key("zenith_lang");
    let zoom = changes.contains_key("zenith_zoom");
    let icon = changes.contains_key("zenith_app_icon");
    let others = changes.contains_key(crate::other_players::KEY);
    crate::db::with(|c| apply(c, changes))?;
    if background {
        crate::windows::apply_background(webview.app_handle());
    }
    if zoom {
        crate::windows::apply_zoom(webview.app_handle());
    }
    if icon {
        crate::app_icon::apply(webview.app_handle());
    }
    if others {
        crate::other_players::watch();
    }
    if language {
        crate::i18n::changed(webview.app_handle());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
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
        super::apply(&c, changes.into_iter().collect()).unwrap();
        let got = super::load(&c).unwrap();
        assert_eq!(got.len(), 1);
        assert_eq!(got["zenith_queue_persist"], big);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn caps_key_count_but_updates_existing() {
        let c = rusqlite::Connection::open_in_memory().unwrap();
        c.execute_batch(crate::db::SCHEMA).unwrap();
        let many =
            (0..super::MAX_KEYS + 5).map(|i| (format!("zenith_k{i}"), Some("v".to_string())));
        super::apply(&c, many.collect()).unwrap();
        assert_eq!(super::load(&c).unwrap().len(), super::MAX_KEYS);
        let first = super::load(&c).unwrap().into_keys().next().unwrap();
        super::apply(
            &c,
            [(first.clone(), Some("w".to_string()))]
                .into_iter()
                .collect(),
        )
        .unwrap();
        assert_eq!(super::load(&c).unwrap()[&first], "w");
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
