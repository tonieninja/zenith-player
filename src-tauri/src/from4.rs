//! Przejście z 4.x: rzeczy, które stara wersja trzymała inaczej.
use crate::prefs::{clear, plugin_choice, value};
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use std::path::PathBuf;

/// „4”: profil przyszedł ze starej wersji, „5”: zaczął się od tej.
const CAME_FROM: &str = "zenith_came_from";
/// Tempo, tonacja i reszta zapisane kiedyś przy wyłączonej wtyczce nie mogą same zagrać po aktualizacji.
const OFF: [(&str, &[&str]); 2] = [
    (
        "playback-speed",
        &[
            "zenith_playback_speed",
            "zenith_playback_pitch",
            "zenith_playback_reverb",
            "zenith_skip_silence",
            "zenith_trim_tails",
        ],
    ),
    ("karaoke", &["zenith_karaoke_vocals_off"]),
];
const QUEUE: &str = "zenith_queue_persist";
const PLACE: &str = "zenith_queue_pos";
const PLUGINS: &str = "zenith_plugins_enabled";

/// Wartości domyślne 5.0, inne niż w 4.x. Dostaje je tylko nowy profil, bo w starym brak wpisu znaczy „jak w 4.x”.
const NEW_PREFS: &[(&str, &str)] = &[
    ("zenith_audio_pause_on_loss", "1"),
    ("zenith_queue_start", "pause"),
];
const NEW_PLUGINS: &[(&str, bool)] = &[
    ("fade-on-pause", true),
    ("smooth-volume", true),
    // Ctrl+Alt+Spacja i strzałki zabierają skróty innym programom, a klawisze multimedialne działają bez nich
    ("global-hotkeys", false),
];

/// Przed pierwszym odczytem ustawień; to, co 4.x zapisuje po swojemu, przy każdym starcie, reszta raz na profil.
pub fn run() {
    crate::prefs::move_file();
    let again = value(CAME_FROM).is_some();
    if again && old_window().is_some_and(|(profile, _)| profile.is_dir()) {
        plugins_back();
    }
    // Linux i macOS trzymają tę pamięć inaczej; tam webhook i PIN trzeba wpisać jeszcze raz
    #[cfg(windows)]
    if let (false, Some((_, storage))) = (again, old_window()) {
        crate::prefs::add_missing(crate::old_storage::read(&storage.join("leveldb")));
    }
    if let Err(e) = crate::db::with(crate::library::adopt_folders) {
        crate::diag::warn(format!("[Zenith] collection folders not moved: {e}"));
    }
    missed_listens();
    if again {
        return;
    }
    for (plugin, keys) in OFF {
        if plugin_choice(plugin) != Some(true) {
            keys.iter().for_each(|k| clear(k));
        }
    }
    if let Err(e) = crate::db::with(|c| settle(c, NEW_PREFS, NEW_PLUGINS)) {
        crate::diag::warn(format!("[Zenith] profile not marked: {e}"));
    }
}

/// 4.x uruchomione po 5.0 zapisuje przełączniki tylko tych wtyczek, które zna; pozostałe wracają z kopii dziennej.
fn plugins_back() {
    let (Some(now), Some(copy)) = (value(PLUGINS), crate::db::pref_in_copy(PLUGINS)) else {
        return;
    };
    if let Some(all) = with_missing(&now, &copy) {
        crate::prefs::put(PLUGINS, &all);
    }
}

fn with_missing(now: &str, copy: &str) -> Option<String> {
    let read = |s: &str| serde_json::from_str::<serde_json::Map<String, Value>>(s).ok();
    let (mut now, copy) = (read(now)?, read(copy)?);
    let had = now.len();
    for (id, on) in copy {
        now.entry(id).or_insert(on);
    }
    (now.len() > had).then(|| Value::Object(now).to_string())
}

fn missed_listens() {
    for service in ["lastfm", "listenbrainz"] {
        let key = format!("zenith.{service}.queue");
        let Some(saved) = value(&key) else {
            continue;
        };
        if let Ok(missed) = serde_json::from_str(&saved) {
            crate::native_audio::missed_listens(service, missed);
        }
        clear(&key);
    }
}

/// Oznacza profil i wpisuje nowemu wartości domyślne 5.0; staremu nie zmienia niczego.
fn settle(c: &Connection, new: &[(&str, &str)], plugins: &[(&str, bool)]) -> rusqlite::Result<()> {
    let tx = c.unchecked_transaction()?;
    // zgoda zostaje także po „Pokaż wprowadzenie”, które kasuje sam znacznik ukończenia
    let old: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM prefs WHERE key IN ('zenith_onboarding_done', 'zenith_legal_ack'))",
        [],
        |r| r.get(0),
    )?;
    let add = |k: &str, v: &str| {
        tx.execute(
            "INSERT OR IGNORE INTO prefs(key, value) VALUES (?1, ?2)",
            params![k, v],
        )
    };
    if !old {
        for (k, v) in new {
            add(k, v)?;
        }
        if !plugins.is_empty() {
            let on: serde_json::Map<String, Value> = plugins
                .iter()
                .map(|(id, on)| (id.to_string(), (*on).into()))
                .collect();
            add(PLUGINS, &Value::Object(on).to_string())?;
        }
    }
    add(CAME_FROM, if old { "4" } else { "5" })?;
    tx.commit()
}

fn from5() -> bool {
    value(CAME_FROM).as_deref() == Some("5")
}

/// Wartość, do której wraca „Przywróć domyślne”; None: brak wpisu, jak w 4.x.
pub fn default_pref(key: &str) -> Option<&'static str> {
    let new = NEW_PREFS.iter().find(|d| d.0 == key)?.1;
    from5().then_some(new)
}

pub fn default_plugin(id: &str) -> Option<bool> {
    let new = NEW_PLUGINS.iter().find(|d| d.0 == id)?.1;
    from5().then_some(new)
}

/// Stary użytkownik nie widział przełącznika raportów na ekranie powitalnym, więc trzeba go zapytać.
pub fn asks_about_reports() -> bool {
    value(CAME_FROM).as_deref() == Some("4") && value(crate::crash_send::PREF).is_none()
}

/// Poza Windows adres webhooka i PIN pilota zostały w pamięci starego okna, więc trzeba je wpisać jeszcze raz.
pub fn secrets_left_behind() -> bool {
    let empty = |plugin, key| plugin_choice(plugin) == Some(true) && value(key).is_none();
    cfg!(not(windows))
        && (empty("webhook", "zenith_webhook_url")
            || empty("remote-control", crate::remote::PIN_KEY))
}

/// Kolejka zapisana przez 4.x w postaci pliku stanu.
pub fn queue(newer_than: u64) -> Option<Value> {
    let read = |k: &str| value(k).and_then(|v| serde_json::from_str::<Value>(&v).ok());
    let (saved, place) = (read(QUEUE)?, read(PLACE).unwrap_or_default());
    state(saved, &place).filter(|s| s["savedAt"].as_u64().unwrap_or(0) > newer_than)
}

/// Dopiero gdy kolejka jest już w pliku 5.0: program przerwany na pierwszym starcie zgubiłby ją w obu miejscach.
pub fn forget_queue() {
    for key in [QUEUE, PLACE] {
        if value(key).is_some() {
            clear(key);
        }
    }
}

fn state(mut saved: Value, place: &Value) -> Option<Value> {
    let n = saved["queue"].as_array().filter(|q| !q.is_empty())?.len();
    let index = (saved["index"].as_u64().unwrap_or(0) as usize).min(n - 1);
    let at = |v: &Value| v["savedAt"].as_u64().unwrap_or(0);
    let same = place["id"].is_string() && place["id"] == saved["queue"][index]["id"];
    let last = if same && at(place) > at(&saved) {
        place
    } else {
        &saved
    };
    let (progress, playing, saved_at) = (
        last["progress"].clone(),
        last["wasPlaying"].clone(),
        at(last),
    );
    let order = saved["shuffle"].take();
    Some(json!({
        "plan": {
            "queue": saved["queue"].take(),
            "index": index,
            "playingFrom": saved["playingFrom"].take(),
            "playingFromId": saved["playingFromId"].take(),
            "shuffle": order.is_array(),
            "unshuffled": order,
        },
        "progress": progress,
        "wasPlaying": playing,
        "savedAt": saved_at,
    }))
}

/// Profil okna z 4.x i pamięć jego strony. 5.0 usuwa go po starcie, więc gdy jest, ostatnio działało 4.x.
fn old_window() -> Option<(PathBuf, PathBuf)> {
    // macOS trzyma go w ~/Library/WebKit razem z logowaniem; dopisać, gdy będzie na czym sprawdzić
    let dir = crate::host::local_data_dir().ok()?;
    Some(if cfg!(windows) {
        (
            dir.join("EBWebView"),
            dir.join("EBWebView/Default/Local Storage"),
        )
    } else {
        (dir.join("localstorage"), dir.join("localstorage"))
    })
}

/// Starsza wersja uruchomiona po tej nadpisałaby ze swojego profilu polubienia i ustawienia.
/// Bez profilu bierze je z bazy.
pub fn retire_webview() {
    let Some((profile, storage)) = old_window() else {
        return;
    };
    if !profile.is_dir() {
        return;
    }
    let kept = profile.with_file_name("localstorage.4x");
    // sama pamięć strony waży kilka MB i zostaje na wypadek ratowania; resztę profilu zjada pamięć podręczna
    if storage.is_dir() && !kept.exists() {
        if let Err(e) = std::fs::rename(&storage, &kept) {
            return crate::diag::warn(format!("[Zenith] old window profile kept: {e}"));
        }
    }
    if let Err(e) = std::fs::remove_dir_all(&profile) {
        if profile.exists() {
            crate::diag::warn(format!("[Zenith] old window profile not removed: {e}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NEW: &[(&str, &str)] = &[("zenith_night_mode", "1"), ("zenith_lang", "en")];
    const ON: &[(&str, bool)] = &[("fade-on-pause", true), ("system-tray", false)];

    fn profile(prefs: &[(&str, &str)]) -> Vec<(String, String)> {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(crate::db::SCHEMA).unwrap();
        for (k, v) in prefs {
            c.execute("INSERT INTO prefs(key, value) VALUES (?1, ?2)", [k, v])
                .unwrap();
        }
        settle(&c, NEW, ON).unwrap();
        let mut q = c
            .prepare("SELECT key, value FROM prefs ORDER BY key")
            .unwrap();
        let rows = q.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        rows.map(Result::unwrap).collect()
    }

    #[test]
    fn a_profile_from_4_10_2_keeps_its_defaults() {
        // świeżo po powitaniu 4.10.2: użytkownik niczego nie ruszał, więc liczą się domyślne z 4.x
        let old = [
            ("zenith_lang", "pl"),
            ("zenith_legal_ack", "1"),
            ("zenith_onboarding_done", "1"),
            ("zenith_plugins_enabled", r#"{"crossfade":true}"#),
        ];
        let kept: Vec<_> = old
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        let now = profile(&old);
        assert_eq!(now[0], (CAME_FROM.to_string(), "4".to_string()));
        assert_eq!(now[1..], kept);
        // otwarte wprowadzenie od nowa nie robi z niego nowego profilu
        assert_eq!(profile(&old[1..2])[0].1, "4");
    }

    #[test]
    fn a_new_profile_gets_the_new_defaults() {
        let now = profile(&[]);
        let get = |k: &str| now.iter().find(|p| p.0 == k).map(|p| p.1.as_str());
        assert_eq!(get(CAME_FROM), Some("5"));
        assert_eq!(get("zenith_night_mode"), Some("1"));
        assert_eq!(
            get(PLUGINS),
            Some(r#"{"fade-on-pause":true,"system-tray":false}"#)
        );
    }

    #[test]
    fn plugins_unknown_to_4_10_2_come_back_and_its_own_changes_stay() {
        let copy = r#"{"crossfade":true,"glass":true,"hide-explicit":false}"#;
        let back = with_missing(r#"{"crossfade":false}"#, copy).unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&back).unwrap(),
            json!({ "crossfade": false, "glass": true, "hide-explicit": false })
        );
        assert!(with_missing(copy, copy).is_none());
        assert!(with_missing(copy, "null").is_none());
    }

    #[test]
    fn an_old_queue_becomes_the_engine_state_with_its_latest_place() {
        let saved = json!({
            "queue": [{ "id": "a" }, { "id": "b" }], "index": 1, "playingFrom": "Mix",
            "progress": 10.0, "wasPlaying": false, "savedAt": 100, "shuffle": ["b", "a"],
        });
        let place = json!({ "id": "b", "progress": 42.0, "wasPlaying": true, "savedAt": 101 });
        let s = state(saved.clone(), &place).unwrap();
        assert_eq!(
            (&s["progress"], &s["wasPlaying"], &s["savedAt"]),
            (&json!(42.0), &json!(true), &json!(101))
        );
        assert_eq!(s["plan"]["index"], 1);
        assert_eq!(s["plan"]["unshuffled"], json!(["b", "a"]));
        assert_eq!(s["plan"]["shuffle"], true);
        let other = json!({ "id": "a", "progress": 42.0, "savedAt": 101 });
        assert_eq!(state(saved, &other).unwrap()["progress"], 10.0);
        assert!(state(json!({ "queue": [] }), &Value::Null).is_none());
    }
}
