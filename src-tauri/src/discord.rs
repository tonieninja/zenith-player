use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use discord_rich_presence::{DiscordIpc, DiscordIpcClient};
use serde::Deserialize;
use serde_json::{json, Value};
use tauri::command;

struct Conn {
    id: String,
    user: String,
    client: DiscordIpcClient,
}

static CLIENT: Mutex<Option<Conn>> = Mutex::new(None);
static STATUS: Mutex<String> = Mutex::new(String::new());
static NONCE: AtomicU64 = AtomicU64::new(0);
// odczyt, który przekroczył limit, wciąż wisi w swoim wątku; do jego powrotu nie otwieramy następnego
static STUCK: AtomicBool = AtomicBool::new(false);
const REPLY_WAIT: Duration = Duration::from_secs(5);

/// recv() z crate blokuje bez limitu, więc rozmowa idzie w osobnym wątku; None po czasie albo przy zawieszonym.
fn timed<T: Send + 'static>(wait: Duration, f: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    if STUCK.swap(true, Ordering::SeqCst) {
        return None;
    }
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let r = f();
        STUCK.store(false, Ordering::SeqCst);
        let _ = tx.send(r);
    });
    rx.recv_timeout(wait).ok()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PresencePayload {
    pub client_id: String,
    pub title: String,
    pub artist: String,
    pub duration: f64,
    pub position: f64,
    pub is_playing: bool,
    pub cover_url: Option<String>,
    pub track_url: Option<String>,
    #[serde(default)]
    pub context: Option<String>,
    #[serde(default)]
    pub album: Option<String>,
    #[serde(default)]
    pub paused_text: Option<String>,
}

/// Wybory z ustawień; pusta baza to wygląd sprzed ich dodania.
#[derive(Debug, PartialEq)]
struct Look {
    list: u8,
    on_pause: bool,
    buttons: bool,
}

impl Look {
    fn of(value: impl Fn(&str) -> Option<String>) -> Look {
        let on = |key: &str| value(key).as_deref() != Some("0");
        Look {
            // status_display_type: 0 to nazwa aplikacji, 1 linia wykonawcy, 2 linia tytułu
            list: match value("zenith_discord_list").as_deref() {
                Some("app") => 0,
                Some("artist") => 1,
                _ => 2,
            },
            on_pause: on("zenith_discord_paused"),
            buttons: on("zenith_discord_buttons"),
        }
    }
}

const ICON: &str =
    "https://raw.githubusercontent.com/tonieninja/zenith-player/main/src-tauri/icons/128x128@2x.png";
// URL zamiast klucza assetu, bo własne ID aplikacji z ustawień nie ma naszych assetów; plik to site/img
const PAUSED_ICON: &str = "https://zenithplayer.me/img/discord-paused.png";
const REPO: &str = "https://github.com/tonieninja/zenith-player";
// Discord nie podaje limitów obrazów i linków; po 256 znakach inne klienty widzą odrzucone SET_ACTIVITY
const URL_MAX: usize = 256;
const BUTTON_URL_MAX: usize = 512;

// Discord odrzuca całe SET_ACTIVITY, gdy tekst ma mniej niż 2 albo więcej niż 128 jednostek UTF-16
fn fit(s: &str) -> String {
    let mut n = 0;
    let mut out: String = s
        .trim()
        .chars()
        .take_while(|c| {
            n += c.len_utf16();
            n <= 128
        })
        .collect();
    while out.chars().count() < 2 {
        out.push('\u{2800}');
    }
    out
}

fn url_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 3);
    for b in input.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn set_status(s: String) {
    *STATUS.lock().unwrap_or_else(|p| p.into_inner()) = s;
}

// crate połyka odpowiedź na handshake, a zły ID dostaje CLOSE 4000 i wyglądał jak połączony
fn check_handshake(op: u32, v: &Value) -> Result<String, String> {
    if op == 1 && v["evt"] == "READY" {
        let u = &v["data"]["user"];
        let name = u["global_name"]
            .as_str()
            .filter(|s| !s.is_empty())
            .or_else(|| u["username"].as_str());
        return Ok(name.unwrap_or_default().to_string());
    }
    if v["code"].as_u64() == Some(4000) {
        return Err("invalid-app-id".into());
    }
    Err(format!(
        "rejected:{}",
        v["message"].as_str().unwrap_or("handshake")
    ))
}

fn reply_for(v: &Value, nonce: &str) -> Option<Result<(), String>> {
    if v["nonce"].as_str() != Some(nonce) {
        return None;
    }
    if v["evt"] == "ERROR" {
        let msg = v["data"]["message"].as_str().unwrap_or("unknown");
        return Some(Err(format!("rejected:{msg}")));
    }
    Some(Ok(()))
}

// zewnętrzny Err to zerwany pipe (połączenie do wyrzucenia), wewnętrzny to odrzucony payload
fn exchange(client: &mut DiscordIpcClient, mut cmd: Value) -> Result<Result<(), String>, String> {
    let nonce = format!("{}-{}", now_millis(), NONCE.fetch_add(1, Ordering::Relaxed));
    cmd["nonce"] = json!(nonce);
    client.send(cmd, 1).map_err(|e| e.to_string())?;
    loop {
        let (op, v) = client.recv().map_err(|e| e.to_string())?;
        match op {
            2 => return Err(v["message"].as_str().unwrap_or("closed").to_string()),
            3 => client.send(v, 4).map_err(|e| e.to_string())?,
            _ => {
                if let Some(r) = reply_for(&v, &nonce) {
                    return Ok(r);
                }
            }
        }
    }
}

fn ensure_connected(guard: &mut Option<Conn>, client_id: &str) -> Result<(), String> {
    if guard.as_ref().is_some_and(|c| c.id == client_id) {
        return Ok(());
    }
    if let Some(mut old) = guard.take() {
        let _ = old.client.close();
    }
    if STUCK.load(Ordering::SeqCst) {
        set_status("no-discord".into());
        return Err("Discord isn't answering".into());
    }
    let mut client =
        DiscordIpcClient::new(client_id).map_err(|e| format!("Discord client init failed: {e}"))?;
    if let Err(e) = client.connect_ipc() {
        set_status("no-discord".into());
        return Err(format!("Discord connect failed (is Discord running?): {e}"));
    }
    let hello = json!({ "v": 1, "client_id": client_id });
    let answer = timed(REPLY_WAIT, move || {
        let r = client
            .send(hello, 0)
            .and_then(|_| client.recv())
            .map_err(|e| e.to_string())
            .and_then(|(op, v)| check_handshake(op, &v));
        (client, r)
    });
    let Some((mut client, shake)) = answer else {
        set_status("no-discord".into());
        return Err("Discord isn't answering".into());
    };
    match shake {
        Ok(user) => {
            set_status(format!("connected:{user}"));
            *guard = Some(Conn {
                id: client_id.to_string(),
                user,
                client,
            });
            Ok(())
        }
        Err(e) => {
            let _ = client.close();
            set_status(e.clone());
            Err(e)
        }
    }
}

// okładki z lh3/yt3 przychodzą jako 544 px; Discord pokazuje je większe w profilu, więc prosimy o 1024
fn big_cover(u: &str) -> String {
    let google = u.contains(".googleusercontent.com/") || u.contains(".ggpht.com/");
    match u.rfind('=') {
        Some(i)
            if google
                && u[i + 1..].starts_with(['w', 's'])
                && u[i + 2..].starts_with(|c: char| c.is_ascii_digit()) =>
        {
            format!("{}=w1024-h1024-l90-rj", &u[..i])
        }
        _ => u.to_string(),
    }
}

fn build_activity(p: &PresencePayload, look: &Look, now_ms: i64) -> Value {
    if !p.is_playing && !look.on_pause {
        return Value::Null;
    }
    let link = |u: Option<&str>, max: usize| {
        u.filter(|u| u.starts_with("https://") && u.len() <= max)
            .map(str::to_string)
    };
    let track_url = link(p.track_url.as_deref(), URL_MAX);
    // wiersz wyszukiwania niesie w artyście także album, a Discord pokazałby „Daft Punk • TRON”
    let artist = crate::scrobble_clean::credited_artist(&p.artist);
    let artist_url = (!artist.is_empty())
        .then(|| format!("https://music.youtube.com/search?q={}", url_encode(artist)))
        .filter(|u| u.len() <= URL_MAX);
    let caption = [p.album.as_deref(), p.context.as_deref()]
        .into_iter()
        .flatten()
        .find(|c| !c.trim().is_empty())
        .unwrap_or("Zenith");
    let cover = link(p.cover_url.as_deref(), URL_MAX)
        .map(|c| big_cover(&c))
        .filter(|c| c.len() <= URL_MAX);

    let mut a = json!({
        "type": 2,
        "status_display_type": look.list,
        "details": fit(&p.title),
        "state": fit(artist),
        "assets": {
            "large_image": cover.as_deref().unwrap_or(ICON),
            "large_text": fit(caption),
        },
    });
    if !p.is_playing {
        // Discord nie umie zatrzymać paska, więc pauza to karta bez timestamps z ikoną i napisem w linii wykonawcy
        let paused = p
            .paused_text
            .as_deref()
            .filter(|t| !t.trim().is_empty())
            .unwrap_or("Paused");
        let state = if artist.is_empty() {
            paused.to_string()
        } else {
            format!("{paused} · {artist}")
        };
        a["state"] = json!(fit(&state));
        a["assets"]["small_image"] = json!(PAUSED_ICON);
        a["assets"]["small_text"] = json!(fit(paused));
    } else if cover.is_some() {
        a["assets"]["small_image"] = json!(ICON);
        a["assets"]["small_text"] = json!("Zenith");
    }
    if let Some(u) = &track_url {
        a["details_url"] = json!(u);
        a["assets"]["large_url"] = json!(u);
    }
    if let Some(u) = &artist_url {
        a["state_url"] = json!(u);
    }
    if p.is_playing && p.duration.is_finite() && p.duration > 0.0 {
        let start = now_ms - (p.position.max(0.0) * 1000.0) as i64;
        let end = start + (p.duration * 1000.0) as i64;
        a["timestamps"] = json!({ "start": start, "end": end });
    }
    if look.buttons {
        let mut buttons = Vec::new();
        if let Some(u) = link(p.track_url.as_deref(), BUTTON_URL_MAX) {
            buttons.push(json!({ "label": "Listen on YouTube Music", "url": u }));
        }
        buttons.push(json!({ "label": "Get Zenith", "url": REPO }));
        a["buttons"] = json!(buttons);
    }
    a
}

fn set_activity(conn: &mut Option<Conn>, activity: Value) -> Result<(), String> {
    let Some(Conn { id, user, client }) = conn.take() else {
        return Ok(());
    };
    // surowe SET_ACTIVITY, bo builder w crate nie zna pól *_url ani status_display_type
    let cmd = json!({
        "cmd": "SET_ACTIVITY",
        "args": { "pid": std::process::id(), "activity": activity },
    });
    let answer = timed(REPLY_WAIT, move || {
        let mut client = client;
        let r = exchange(&mut client, cmd);
        (client, r)
    });
    // bez odpowiedzi połączenie zostaje w zawieszonym wątku, a następna aktualizacja połączy się od nowa
    let Some((mut client, r)) = answer else {
        set_status("no-discord".into());
        return Err("Discord isn't answering".into());
    };
    match r {
        Ok(Ok(())) => {
            set_status(format!("connected:{user}"));
            *conn = Some(Conn { id, user, client });
            Ok(())
        }
        Ok(Err(rejected)) => {
            set_status(rejected.clone());
            *conn = Some(Conn { id, user, client });
            Err(rejected)
        }
        Err(io) => {
            let _ = client.close();
            set_status("no-discord".into());
            Err(format!("Discord set_activity failed: {io}"))
        }
    }
}

// odczyt z pipe'a zawieszonego Discorda blokuje bez limitu, więc nie może zajmować wątku tokio obsługującego IPC i proxy
async fn off_runtime(
    f: impl FnOnce() -> Result<(), String> + Send + 'static,
) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| e.to_string())?
}

fn update_presence(guard: &mut Option<Conn>, payload: &PresencePayload) -> Result<(), String> {
    ensure_connected(guard, &payload.client_id)?;
    let look = Look::of(crate::prefs::value);
    set_activity(guard, build_activity(payload, &look, now_millis()))
}

// wołane z własnego wątku silnika natywnego, który wysyła tylko najświeższy stan, więc może czekać na blokadę
pub fn discord_update_presence(payload: PresencePayload) -> Result<(), String> {
    let mut guard = CLIENT
        .lock()
        .map_err(|e| format!("Discord lock error: {e}"))?;
    update_presence(&mut guard, &payload)
}

// osobny moduł, bo komenda musi nazywać się jak funkcja wyżej, z której korzysta silnik natywny
pub mod cmd {
    use super::*;

    #[command]
    pub async fn discord_update_presence(payload: PresencePayload) -> Result<(), String> {
        off_runtime(move || {
            // czekanie w kolejce mnożyłoby zawieszone wątki przy każdej zmianie utworu; JS ponawia odrzuconą aktualizację
            let mut guard = CLIENT.try_lock().map_err(|e| match e {
                std::sync::TryLockError::WouldBlock => "busy".to_string(),
                std::sync::TryLockError::Poisoned(p) => format!("Discord lock error: {p}"),
            })?;
            update_presence(&mut guard, &payload)
        })
        .await
    }
}

#[command]
pub async fn discord_clear_presence() -> Result<(), String> {
    off_runtime(|| {
        let mut guard = CLIENT
            .lock()
            .map_err(|e| format!("Discord lock error: {e}"))?;
        let _ = set_activity(&mut guard, Value::Null);
        Ok(())
    })
    .await
}

#[command]
pub async fn discord_disconnect() -> Result<(), String> {
    off_runtime(|| {
        let mut guard = CLIENT
            .lock()
            .map_err(|e| format!("Discord lock error: {e}"))?;
        let _ = set_activity(&mut guard, Value::Null);
        if let Some(mut c) = guard.take() {
            let _ = c.client.close();
        }
        set_status(String::new());
        Ok(())
    })
    .await
}

#[command]
pub fn discord_status() -> String {
    STATUS.lock().unwrap_or_else(|p| p.into_inner()).clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn payload(playing: bool) -> PresencePayload {
        PresencePayload {
            client_id: "1".into(),
            title: "Sonne".into(),
            artist: "Rammstein".into(),
            duration: 272.0,
            position: 10.0,
            is_playing: playing,
            cover_url: Some("https://lh3.googleusercontent.com/abc=w544-h544-l90-rj".into()),
            track_url: Some("https://music.youtube.com/watch?v=StZcUAPRRac".into()),
            context: Some("Liked songs".into()),
            album: None,
            paused_text: Some("Wstrzymano".into()),
        }
    }

    // ręcznie przy działającym Discordzie: cargo test --lib discord::tests::live -- --ignored --nocapture
    #[test]
    #[ignore]
    fn live() {
        use tauri::async_runtime::block_on;
        let mut p = payload(true);
        p.client_id = "1514342633374486709".into();
        let r = block_on(cmd::discord_update_presence(p));
        println!("play: {r:?} status={}", discord_status());
        std::thread::sleep(std::time::Duration::from_secs(3));
        let mut p = payload(false);
        p.client_id = "1514342633374486709".into();
        let r = discord_update_presence(p);
        println!("pause: {r:?} status={}", discord_status());
        std::thread::sleep(std::time::Duration::from_secs(2));
        println!("disconnect: {:?}", block_on(discord_disconnect()));
        let mut p = payload(true);
        p.client_id = "123".into();
        println!(
            "bad id: {:?} status={}",
            discord_update_presence(p),
            discord_status()
        );
        let _ = block_on(discord_disconnect());
    }

    #[test]
    fn a_hung_discord_frees_the_caller_and_holds_back_new_attempts() {
        let (go, wait) = mpsc::channel::<()>();
        let at = std::time::Instant::now();
        let short = Duration::from_millis(50);
        assert_eq!(timed(short, move || wait.recv().is_ok()), None);
        assert!(at.elapsed() < Duration::from_secs(2));
        assert_eq!(
            timed(short, || 2),
            None,
            "drugi wątek nie może zawisnąć obok pierwszego"
        );
        go.send(()).unwrap();
        while STUCK.load(Ordering::SeqCst) {
            assert!(at.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(timed(Duration::from_secs(5), || 3), Some(3));
    }

    #[test]
    fn fit_keeps_discord_text_limits() {
        assert_eq!(fit("A").chars().count(), 2);
        assert_eq!(fit("  Song  "), "Song");
        assert_eq!(fit(&"x".repeat(300)).len(), 128);
        assert!(fit(&"🎵".repeat(100)).encode_utf16().count() <= 128);
    }

    #[test]
    fn handshake_answers_are_checked() {
        let ready =
            json!({"evt": "READY", "data": {"user": {"username": "u", "global_name": "Ola"}}});
        assert_eq!(check_handshake(1, &ready).as_deref(), Ok("Ola"));
        let bad = json!({"code": 4000, "message": "Invalid Client ID"});
        assert_eq!(check_handshake(2, &bad), Err("invalid-app-id".into()));
        assert!(check_handshake(1, &json!({"evt": "ERROR"})).is_err());
    }

    #[test]
    fn replies_match_our_nonce_and_report_rejections() {
        assert_eq!(reply_for(&json!({"nonce": "other"}), "n1"), None);
        assert_eq!(
            reply_for(&json!({"nonce": "n1", "evt": null}), "n1"),
            Some(Ok(()))
        );
        let err = json!({"nonce": "n1", "evt": "ERROR", "data": {"message": "bad"}});
        assert_eq!(reply_for(&err, "n1"), Some(Err("rejected:bad".into())));
    }

    fn card(p: &PresencePayload, now_ms: i64) -> Value {
        build_activity(p, &Look::of(|_| None), now_ms)
    }

    #[test]
    fn the_card_follows_the_settings() {
        let look = Look::of(|key| {
            let v = if key == "zenith_discord_list" {
                "artist"
            } else {
                "0"
            };
            Some(v.into())
        });
        let a = build_activity(&payload(true), &look, 0);
        assert_eq!(a["status_display_type"], 1);
        assert!(a.get("buttons").is_none());
        assert_eq!(build_activity(&payload(false), &look, 0), Value::Null);
        assert_eq!(card(&payload(true), 0)["status_display_type"], 2);
    }

    #[test]
    fn playing_card_has_progress_big_cover_and_buttons() {
        let a = card(&payload(true), 1_000_000);
        assert_eq!(a["type"], 2);
        let t = &a["timestamps"];
        assert_eq!(
            t["end"].as_i64().unwrap() - t["start"].as_i64().unwrap(),
            272_000
        );
        assert_eq!(t["start"], 990_000);
        assert!(a["assets"]["large_image"]
            .as_str()
            .unwrap()
            .ends_with("=w1024-h1024-l90-rj"));
        assert_eq!(a["assets"]["small_image"], ICON);
        assert_eq!(a["assets"]["large_text"], "Liked songs");
        let b = a["buttons"].as_array().unwrap();
        assert_eq!(b.len(), 2);
        assert!(b.iter().all(|b| b["label"].as_str().unwrap().len() <= 32));
    }

    #[test]
    fn pause_keeps_the_card_without_a_running_bar() {
        let a = card(&payload(false), 1_000_000);
        assert_eq!(a["type"], 2);
        assert!(a.get("timestamps").is_none());
        assert_eq!(a["details"], "Sonne");
        assert_eq!(a["state"], "Wstrzymano · Rammstein");
        assert_eq!(a["assets"]["small_image"], PAUSED_ICON);
        assert_eq!(a["assets"]["small_text"], "Wstrzymano");
        assert!(a["assets"]["large_image"]
            .as_str()
            .unwrap()
            .ends_with("=w1024-h1024-l90-rj"));
        assert_eq!(a["buttons"].as_array().unwrap().len(), 2);
        let mut p = payload(false);
        p.paused_text = None;
        p.artist = String::new();
        assert_eq!(card(&p, 0)["state"], "Paused");
    }

    #[test]
    fn album_names_the_cover_before_the_queue_source() {
        let mut p = payload(true);
        p.album = Some("Mutter".into());
        assert_eq!(card(&p, 0)["assets"]["large_text"], "Mutter");
        p.album = Some("  ".into());
        assert_eq!(card(&p, 0)["assets"]["large_text"], "Liked songs");
        p.context = None;
        assert_eq!(card(&p, 0)["assets"]["large_text"], "Zenith");
    }

    #[test]
    fn long_or_plain_links_are_left_out() {
        let mut p = payload(true);
        p.cover_url = Some(format!("https://x.com/{}", "a".repeat(300)));
        p.artist = "東京事変".repeat(10);
        let a = card(&p, 0);
        assert_eq!(a["assets"]["large_image"], ICON);
        assert!(a["assets"].get("small_image").is_none());
        assert!(a.get("state_url").is_none());
        p.cover_url = Some("http://insecure/cover.jpg".into());
        assert_eq!(card(&p, 0)["assets"]["large_image"], ICON);
        let yt = "https://i.ytimg.com/vi/x/hqdefault.jpg";
        assert_eq!(big_cover(yt), yt);
    }
}
