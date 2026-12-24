use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::Mutex;

use crate::scrobble_clean::{name, Listen, Named};

const API: &str = "https://api.listenbrainz.org/1";

#[derive(Serialize, Deserialize, Default, Clone)]
struct Creds {
    token: String,
    user: String,
    /// Korzeń API zgodnego z ListenBrainz (Maloja, Koito, własny serwer); pusty to listenbrainz.org.
    #[serde(default)]
    api: String,
}

impl Creds {
    fn root(&self) -> &str {
        if self.api.is_empty() {
            API
        } else {
            &self.api
        }
    }
}

/// Adres bez zapytania i loginu w URL-u; token idzie w nagłówku, więc http zostaje dla serwerów w sieci domowej.
fn normalize_api(raw: &str) -> Result<String, String> {
    let raw = raw.trim().trim_end_matches('/');
    if raw.is_empty() || raw == API {
        return Ok(String::new());
    }
    let bad = || Err("listenbrainz url".to_string());
    let Ok(url) = url::Url::parse(raw) else {
        return bad();
    };
    if raw.len() > 300
        || !matches!(url.scheme(), "http" | "https")
        || url.host_str().is_none()
        || url.query().is_some()
        || url.fragment().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return bad();
    }
    Ok(raw.to_string())
}

static CACHE: Mutex<Option<Creds>> = Mutex::new(None);

fn path() -> Option<std::path::PathBuf> {
    let dir = crate::host::data_dir().ok()?;
    let _ = std::fs::create_dir_all(&dir);
    Some(dir.join("listenbrainz.bin"))
}

// nieudany odczyt nie trafia do pamięci: następne wywołanie spróbuje znowu, a zapis nie nadpisze danych pustymi
fn load() -> Result<Creds, String> {
    if let Some(c) = CACHE.lock().ok().and_then(|g| g.clone()) {
        return Ok(c);
    }
    let p = path().ok_or("no app data dir")?;
    let c: Creds = crate::secret_store::load_json(&p)?.unwrap_or_default();
    if let Ok(mut g) = CACHE.lock() {
        *g = Some(c.clone());
    }
    Ok(c)
}

fn save(c: &Creds) -> Result<(), String> {
    let p = path().ok_or("no app data dir")?;
    crate::secret_store::write_session(&p, &serde_json::to_string(c).map_err(|e| e.to_string())?)?;
    if let Ok(mut g) = CACHE.lock() {
        *g = Some(c.clone());
    }
    Ok(())
}

fn client() -> Result<crate::player::Http, String> {
    crate::player::client(concat!("Zenith/", env!("CARGO_PKG_VERSION")), 12, true)
        .ok_or_else(|| "http client".to_string())
}

async fn reply(res: reqwest::Response) -> Result<Value, String> {
    let status = res.status().as_u16();
    let body = crate::rules::body(res, 4 << 20).await.unwrap_or_default();
    let v: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    if !(200..300).contains(&status) {
        let msg = v.get("error").and_then(Value::as_str).unwrap_or("");
        return Err(format!("listenbrainz {status}: {msg}"));
    }
    Ok(v)
}

#[derive(Serialize)]
pub struct ListenbrainzStatus {
    pub user: Option<String>,
    pub server: Option<String>,
}

fn status_of(c: &Creds) -> ListenbrainzStatus {
    ListenbrainzStatus {
        user: (!c.token.is_empty()).then(|| c.user.clone()),
        server: (!c.api.is_empty()).then(|| c.api.clone()),
    }
}

pub fn listenbrainz_status() -> ListenbrainzStatus {
    status_of(&load().unwrap_or_default())
}

pub async fn listenbrainz_set_token(
    token: String,
    api: Option<String>,
) -> Result<ListenbrainzStatus, String> {
    let token = token.trim().to_string();
    if token.is_empty() || token.len() > 100 || !token.chars().all(|c| c.is_ascii_graphic()) {
        return Err("listenbrainz 401: invalid token".into());
    }
    let api = normalize_api(api.as_deref().unwrap_or(""))?;
    let mut c = Creds {
        token,
        user: String::new(),
        api,
    };
    let checked = reply(
        client()?
            .get(format!("{}/validate-token", c.root()))
            .header("Authorization", format!("Token {}", c.token))
            .send()
            .await
            .map_err(|e| e.to_string())?,
    )
    .await;
    match checked {
        Ok(v) => {
            if v.get("valid").and_then(Value::as_bool) != Some(true) {
                return Err("listenbrainz 401: invalid token".into());
            }
            c.user = v
                .get("user_name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
        }
        // multi-scrobbler i część serwerów nie mają validate-token; token sprawdzi wtedy pierwszy scrobbl
        Err(e) if !c.api.is_empty() && e.starts_with("listenbrainz 404") => {}
        Err(e) => return Err(e),
    }
    save(&c)?;
    Ok(status_of(&c))
}

pub fn listenbrainz_logout() -> Result<ListenbrainzStatus, String> {
    let c = Creds::default();
    save(&c)?;
    Ok(status_of(&c))
}

fn listen_body(t: &Listen, n: &Named, playing_now: bool) -> Value {
    let clip = |s: &str| s.chars().take(300).collect::<String>();
    let mut info = json!({
        "media_player": t.player.as_deref().unwrap_or("Zenith"),
        "submission_client": "Zenith",
        "submission_client_version": env!("CARGO_PKG_VERSION"),
    });
    if t.player.is_none() {
        info["music_service"] = json!("youtube.com");
    }
    if let Some(d) = t.duration.filter(|d| *d > 0) {
        info["duration_ms"] = json!(d as u64 * 1000);
    }
    if let Some(id) = t
        .video_id
        .as_ref()
        .filter(|id| id.len() == 11 && !crate::local_files::is_local_id(id))
    {
        info["origin_url"] = json!(format!("https://music.youtube.com/watch?v={id}"));
    }
    if !n.album_artist.is_empty() {
        info["release_artist_name"] = json!(clip(&n.album_artist));
    }
    let mut meta = json!({
        "artist_name": clip(&n.artist),
        "track_name": clip(&n.track),
        "additional_info": info,
    });
    if !n.album.is_empty() {
        meta["release_name"] = json!(clip(&n.album));
    }
    let mut listen = json!({ "track_metadata": meta });
    if !playing_now {
        listen["listened_at"] = json!(t.timestamp.unwrap_or(0));
    }
    json!({
        "listen_type": if playing_now { "playing_now" } else { "single" },
        "payload": [listen],
    })
}

async fn submit(t: &Listen, playing_now: bool) -> Result<(), String> {
    let c = load()?;
    if c.token.is_empty() {
        return if playing_now {
            Ok(())
        } else {
            Err("not connected".into())
        };
    }
    let sent = reply(
        client()?
            .post(format!("{}/submit-listens", c.root()))
            .header("Authorization", format!("Token {}", c.token))
            .json(&listen_body(t, &name(t).await, playing_now))
            .send()
            .await
            .map_err(|e| e.to_string())?,
    )
    .await;
    if sent
        .as_ref()
        .is_err_and(|e| e.starts_with("listenbrainz 401"))
    {
        token_gone(&c.token);
    }
    sent.map(|_| ())
}

/// Token przestał działać: ustawienia mają o niego poprosić, a odsłuchy czekają na nowy. Adres serwera zostaje.
fn token_gone(used: &str) {
    let Ok(mut c) = load() else { return };
    // w trakcie zapytania ktoś mógł wpisać nowy
    if c.token != used {
        return;
    }
    c.token.clear();
    c.user.clear();
    if save(&c).is_ok() {
        crate::host::emit("zenith-scrobble-lost", "ListenBrainz");
    }
}

/// Ostatnie odsłuchy obserwowanych; bez połączonego konta pusto i bez sieci.
pub(crate) async fn following() -> Result<Vec<crate::friends::Heard>, String> {
    let c = load()?;
    if c.token.is_empty() {
        return Ok(Vec::new());
    }
    let user = url::form_urlencoded::byte_serialize(c.user.as_bytes()).collect::<String>();
    let url = format!(
        "{}/user/{user}/feed/events/listens/following?count=100",
        c.root()
    );
    let req = client()?
        .get(url)
        .header("Authorization", format!("Token {}", c.token));
    let v = reply(req.send().await.map_err(|e| e.without_url().to_string())?).await?;
    Ok(crate::friends::listenbrainz_heard(&v))
}

pub async fn listenbrainz_now_playing(t: Listen) -> Result<(), String> {
    submit(&t, true).await
}

pub async fn listenbrainz_submit(t: Listen) -> Result<(), String> {
    submit(&t, false).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_custom_server_address_is_kept_clean_or_refused() {
        assert_eq!(normalize_api(""), Ok(String::new()));
        assert_eq!(
            normalize_api(" https://api.listenbrainz.org/1/ "),
            Ok(String::new())
        );
        assert_eq!(
            normalize_api("http://192.168.1.10:42010/apis/listenbrainz/1/"),
            Ok("http://192.168.1.10:42010/apis/listenbrainz/1".into())
        );
        for bad in [
            "maloja.local/apis/listenbrainz/1",
            "ftp://host/1",
            "https://user:pw@host/1",
            "https://host/1?token=x",
            "https://host/1#x",
        ] {
            assert!(normalize_api(bad).is_err(), "{bad}");
        }
        let c = Creds {
            api: "http://h/apis/listenbrainz/1".into(),
            ..Default::default()
        };
        assert_eq!(c.root(), "http://h/apis/listenbrainz/1");
        assert_eq!(Creds::default().root(), API);
    }

    #[test]
    fn single_listens_carry_a_timestamp_and_playing_now_does_not() {
        let t = Listen {
            duration: Some(200),
            timestamp: Some(1_700_000_000),
            video_id: Some("4NRXx6U8ABQ".into()),
            ..Default::default()
        };
        let mut n = Named {
            artist: "The Weeknd".into(),
            track: "Blinding Lights".into(),
            album: String::new(),
            album_artist: String::new(),
        };
        let single = listen_body(&t, &n, false);
        assert_eq!(single["listen_type"], "single");
        assert_eq!(single["payload"][0]["listened_at"], 1_700_000_000);
        let meta = &single["payload"][0]["track_metadata"];
        assert_eq!(meta["track_name"], "Blinding Lights");
        assert!(meta.get("release_name").is_none());
        assert_eq!(meta["additional_info"]["duration_ms"], 200_000);
        assert_eq!(
            meta["additional_info"]["origin_url"],
            "https://music.youtube.com/watch?v=4NRXx6U8ABQ"
        );
        n.album = "After Hours".into();
        n.album_artist = "Various Artists".into();
        let now = listen_body(&t, &n, true);
        assert_eq!(now["listen_type"], "playing_now");
        assert!(now["payload"][0].get("listened_at").is_none());
        let meta = &now["payload"][0]["track_metadata"];
        assert_eq!(meta["release_name"], "After Hours");
        let by = &meta["additional_info"]["release_artist_name"];
        assert_eq!(by, "Various Artists");
        let other = Listen {
            player: Some("Spotify".into()),
            ..Default::default()
        };
        let body = listen_body(&other, &n, true);
        let info = &body["payload"][0]["track_metadata"]["additional_info"];
        assert_eq!(info["media_player"], "Spotify");
        assert!(info.get("music_service").is_none());
    }
}
