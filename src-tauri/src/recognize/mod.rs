//! Rozpoznawanie utworu z innego programu: kilka sekund dźwięku komputera zamienia w odcisk i pyta o niego Shazama.
mod ear;
mod print;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::Serialize;
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager};

const EVENT: &str = "zenith-recognize";
/// Pytanie pada po każdym takim kawałku, o wszystko, co dotąd słychać; trzy razy, potem koniec.
const PART: Duration = Duration::from_secs(4);
const PARTS: usize = 3;
/// Cichsze nagranie to szum karty dźwiękowej, a nie muzyka (ok. -60 dB).
const QUIET: u16 = 32;
const SHAZAM: &str = "https://amp.shazam.com/discovery/v5/en-US/GB/android/-/tag";
const AGENT: &str = "Dalvik/2.1.0 (Linux; U; Android 14; Pixel 8 Build/UQ1A)";

#[derive(Debug, PartialEq, Serialize)]
struct Found {
    title: String,
    artist: String,
}

/// Trwające słuchanie; wyłączony znacznik kończy nagrywanie i unieważnia wynik.
static NOW: Mutex<Option<Arc<AtomicBool>>> = Mutex::new(None);

#[tauri::command]
pub fn recognize_toggle(app: AppHandle) {
    toggle(&app);
}

/// Zaczyna słuchać, a w trakcie przerywa; wynik dostaje okno, a gdy nie jest na wierzchu, też powiadomienie.
pub fn toggle(app: &AppHandle) {
    let mut now = NOW.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(on) = now.take() {
        on.store(false, Ordering::SeqCst);
        let _ = app.emit_to("main", EVENT, json!({ "on": false }).to_string());
        return;
    }
    let on = Arc::new(AtomicBool::new(true));
    *now = Some(on.clone());
    drop(now);
    let _ = app.emit_to("main", EVENT, json!({ "on": true }).to_string());
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let result = hear(&on).await;
        on.store(false, Ordering::SeqCst);
        {
            let mut now = NOW.lock().unwrap_or_else(|p| p.into_inner());
            if !now.as_ref().is_some_and(|n| Arc::ptr_eq(n, &on)) {
                return;
            }
            *now = None;
        }
        finish(&app, result);
    });
}

fn finish(app: &AppHandle, result: Result<Found, &'static str>) {
    let seen = app
        .get_webview_window("main")
        .is_some_and(|w| w.is_focused().unwrap_or(false));
    let (title, body, state) = match result {
        Ok(f) => {
            let state = json!({ "on": false, "found": f });
            (f.title, f.artist, state)
        }
        Err(key) => (
            crate::i18n::current().get(key).to_string(),
            String::new(),
            json!({ "on": false, "error": key }),
        ),
    };
    crate::deeplink::send(app, EVENT, &state.to_string());
    if !seen {
        crate::notify::recognized(app, title, body);
    }
}

/// Błąd to klucz tekstu, który zobaczy użytkownik.
async fn hear(on: &Arc<AtomicBool>) -> Result<Found, &'static str> {
    let heard = Arc::new(Mutex::new(Vec::<i16>::new()));
    let (sink, alive) = (heard.clone(), on.clone());
    let mut job = tauri::async_runtime::spawn_blocking(move || ear::listen(&sink, &alive));
    let mut loud = false;
    for _ in 0..PARTS {
        tokio::select! {
            end = &mut job => {
                let why = match end {
                    Ok(Err(e)) => e,
                    other => {
                        crate::diag::warn(format!("[zenith] listening ended early: {other:?}"));
                        "recBlocked"
                    }
                };
                return Err(why);
            }
            () = tokio::time::sleep(PART) => {}
        }
        let pcm = heard.lock().unwrap_or_else(|p| p.into_inner()).clone();
        if !pcm.iter().any(|s| s.unsigned_abs() > QUIET) {
            continue;
        }
        loud = true;
        let ms = pcm.len() as u64 * 1000 / u64::from(print::RATE);
        let uri = tauri::async_runtime::spawn_blocking(move || print::uri(&pcm))
            .await
            .map_err(|_| "recBlocked")?;
        if let Some(found) = ask(&uri, ms).await? {
            // wykluczenie własnego procesu nie działa, gdy dźwięk Zenitha wraca przez mikser (VoiceMeeter)
            let own = crate::native_audio::headless::playing_now();
            if own.is_some_and(|(title, artist)| same_song(&found, &title, &artist)) {
                return Err("recOwn");
            }
            return Ok(found);
        }
    }
    Err(if loud { "recNone" } else { "recSilence" })
}

fn same_song(f: &Found, title: &str, artist: &str) -> bool {
    let key = |s: &str| -> String {
        s.chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect()
    };
    let first = |s: &str| key(s.split([',', '&', '•']).next().unwrap_or(s));
    let near =
        |a: String, b: String| a.len() >= 2 && b.len() >= 2 && (a.contains(&b) || b.contains(&a));
    // YouTube dopisuje „(Official Video)”, a Shazam „feat. …”, więc wystarczy, że jeden tytuł zawiera drugi
    near(key(&f.title), key(title)) && near(first(&f.artist), first(artist))
}

/// Idzie sam odcisk: bez nagrania, położenia, strefy czasowej i konta.
async fn ask(uri: &str, ms: u64) -> Result<Option<Found>, &'static str> {
    let now = crate::now_secs() * 1000;
    let body = json!({
        "context": {},
        "geolocation": {},
        "signature": { "samplems": ms, "timestamp": now, "uri": uri },
        "timestamp": now,
        "timezone": "Europe/London",
    });
    let url = format!(
        "{SHAZAM}/{}/{}?sync=true&webv3=true&sampling=true&connected=&shazamapiversion=v3&sharehub=true&video=v3",
        uuid(),
        uuid()
    );
    let res = crate::player::client(AGENT, 15, true)
        .ok_or("errNetwork")?
        .post(url)
        .header("Content-Language", "en_US")
        .json(&body)
        .send()
        .await
        .map_err(|_| "errNetwork")?;
    match res.status().as_u16() {
        200..=299 => {}
        404 => return Ok(None),
        code => {
            crate::diag::warn(format!("[zenith] Shazam answered {code}"));
            return Err("recBusy");
        }
    }
    Ok(found(&res.json().await.map_err(|_| "recBusy")?))
}

fn uuid() -> String {
    let mut b = [0u8; 16];
    let _ = getrandom::getrandom(&mut b);
    b[6] = b[6] & 0x0f | 0x40;
    b[8] = b[8] & 0x3f | 0x80;
    let hex = b.map(|x| format!("{x:02X}")).concat();
    format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    )
}

fn found(answer: &Value) -> Option<Found> {
    let text = |key: &str| {
        answer["track"][key]
            .as_str()
            .map(str::trim)
            .unwrap_or_default()
    };
    (!text("title").is_empty()).then(|| Found {
        title: text("title").into(),
        artist: text("subtitle").into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_song_zenith_plays_is_told_apart_from_another() {
        let f = |title: &str, artist: &str| Found {
            title: title.into(),
            artist: artist.into(),
        };
        let on = f("On & On (feat. Daniel Levi)", "Cartoon, Jéja");
        assert!(same_song(&on, "On & On", "Cartoon • Jéja"));
        assert!(same_song(
            &f("Blue", "Eiffel 65"),
            "Blue (Da Ba Dee) [Official Video]",
            "Eiffel 65"
        ));
        assert!(!same_song(&on, "Mortals", "Warriyo"));
        assert!(!same_song(
            &f("On & On", "Someone Else"),
            "On & On",
            "Cartoon"
        ));
    }

    #[test]
    fn answer_without_a_track_is_no_match() {
        assert_eq!(found(&json!({ "matches": [], "tagid": "x" })), None);
        let hit = json!({ "track": { "title": " Song ", "subtitle": "Band" } });
        let song = Found {
            title: "Song".into(),
            artist: "Band".into(),
        };
        assert_eq!(found(&hit), Some(song));
    }
}
