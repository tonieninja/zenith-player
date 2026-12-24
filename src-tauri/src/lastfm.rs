use md5::{Digest, Md5};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Mutex;

use crate::scrobble_clean::{name, Listen, Named};

const API: &str = "https://ws.audioscrobbler.com/2.0/";
const LIBRE_API: &str = "https://libre.fm/2.0/";
const LIBREFM: &str = "librefm";
const UA: &str = concat!(
    "Zenith/",
    env!("CARGO_PKG_VERSION"),
    " (desktop music player)"
);

#[derive(Serialize, Deserialize, Default, Clone)]
struct Creds {
    api_key: String,
    secret: String,
    session: String,
    user: String,
    #[serde(default)]
    pending_token: String,
    /// Puste to Last.fm; `librefm` mówi tym samym API 2.0 pod innym adresem.
    #[serde(default)]
    service: String,
}

impl Creds {
    fn libre(&self) -> bool {
        self.service == LIBREFM
    }
    fn api(&self) -> &'static str {
        if self.libre() {
            LIBRE_API
        } else {
            API
        }
    }
    fn auth_url(&self, token: &str) -> String {
        let host = if self.libre() {
            "libre.fm"
        } else {
            "www.last.fm"
        };
        format!(
            "https://{host}/api/auth/?api_key={}&token={token}",
            self.api_key
        )
    }
}

lazy_static::lazy_static! {
    static ref CACHE: Mutex<Option<Creds>> = Mutex::new(None);
}

fn path() -> Option<std::path::PathBuf> {
    let dir = crate::host::data_dir().ok()?;
    let _ = std::fs::create_dir_all(&dir);
    Some(dir.join("lastfm.bin"))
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

pub fn sign(params: &BTreeMap<String, String>, secret: &str) -> String {
    let mut h = Md5::new();
    for (k, v) in params {
        if k == "format" || k == "callback" {
            continue;
        }
        h.update(k.as_bytes());
        h.update(v.as_bytes());
    }
    h.update(secret.as_bytes());
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

async fn call(
    c: &Creds,
    method: &str,
    mut p: BTreeMap<String, String>,
    post: bool,
) -> Result<serde_json::Value, String> {
    p.insert("method".into(), method.into());
    p.insert("api_key".into(), c.api_key.clone());
    let sig = sign(&p, &c.secret);
    p.insert("api_sig".into(), sig);
    p.insert("format".into(), "json".into());
    let client = crate::player::client(UA, 12, true).ok_or("http client")?;
    let req = if post {
        client.post(c.api()).form(&p)
    } else {
        client.get(c.api()).query(&p)
    };
    // adres zapytania niesie klucz i podpis konta, a błąd trafia do dziennika
    let res = req.send().await.map_err(|e| e.without_url().to_string())?;
    let body = crate::rules::body(res, 4 << 20).await?;
    let v: serde_json::Value = serde_json::from_slice(&body).map_err(|e| e.to_string())?;
    if let Some(err) = v.get("error") {
        if err.as_i64() == Some(INVALID_SESSION) {
            session_gone(&c.session);
        }
        return Err(format!(
            "last.fm {}: {}",
            err,
            v.get("message").and_then(|m| m.as_str()).unwrap_or("")
        ));
    }
    Ok(v)
}

const INVALID_SESSION: i64 = 9;

/// Konto cofnęło Zenithowi dostęp: ustawienia mają pokazać „Połącz”, a odsłuchy czekają na nowe połączenie.
fn session_gone(used: &str) {
    // w trakcie zapytania ktoś mógł połączyć konto na nowo
    let same = load().is_ok_and(|c| !used.is_empty() && c.session == used);
    if !same {
        return;
    }
    if let Ok(s) = lastfm_logout() {
        let name = if s.service == LIBREFM {
            "Libre.fm"
        } else {
            "Last.fm"
        };
        crate::host::emit("zenith-scrobble-lost", name);
    }
}

/// Ostatni utwór każdego znajomego; bez połączonego konta pusto i bez sieci.
pub(crate) async fn friends() -> Result<Vec<crate::friends::Heard>, String> {
    let c = load()?;
    if c.session.is_empty() {
        return Ok(Vec::new());
    }
    let ask = |user: &str, limit: &str| {
        BTreeMap::from([
            ("user".to_string(), user.to_string()),
            ("limit".to_string(), limit.to_string()),
        ])
    };
    let list = match call(&c, "user.getFriends", ask(&c.user, "50"), false).await {
        Ok(v) => crate::friends::lastfm_names(&v),
        // 6 to „brak znajomych”, a nie awaria
        Err(e) if e.starts_with("last.fm 6:") => Vec::new(),
        Err(e) => return Err(e),
    };
    let mut out = Vec::new();
    for four in list.chunks(4) {
        let asked = four
            .iter()
            .map(|n| call(&c, "user.getRecentTracks", ask(n, "1"), false));
        let got = futures_util::future::join_all(asked).await;
        // znajomy z ukrytą historią odpowiada błędem i po prostu wypada
        out.extend(
            four.iter()
                .zip(got)
                .filter_map(|(n, v)| crate::friends::lastfm_heard(n, &v.ok()?)),
        );
    }
    Ok(out)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LastfmStatus {
    pub configured: bool,
    pub user: Option<String>,
    pub pending: bool,
    pub service: &'static str,
}

fn status_of(c: &Creds) -> LastfmStatus {
    LastfmStatus {
        configured: !c.api_key.is_empty() && !c.secret.is_empty(),
        user: (!c.session.is_empty()).then(|| c.user.clone()),
        pending: !c.pending_token.is_empty(),
        service: if c.libre() { LIBREFM } else { "lastfm" },
    }
}

fn random_hex() -> Result<String, String> {
    let mut b = [0u8; 16];
    getrandom::getrandom(&mut b).map_err(|e| e.to_string())?;
    Ok(b.iter().map(|x| format!("{x:02x}")).collect())
}

/// Libre.fm nie rejestruje aplikacji i przyjmuje dowolną parę kluczy, więc losujemy ją za użytkownika.
pub fn lastfm_set_service(service: String) -> Result<LastfmStatus, String> {
    let c = if service == LIBREFM {
        Creds {
            api_key: random_hex()?,
            secret: random_hex()?,
            service: LIBREFM.into(),
            ..Default::default()
        }
    } else {
        Creds::default()
    };
    save(&c)?;
    Ok(status_of(&c))
}

pub fn lastfm_status() -> LastfmStatus {
    status_of(&load().unwrap_or_default())
}

pub fn lastfm_set_keys(api_key: String, secret: String) -> Result<LastfmStatus, String> {
    let ok = |s: &str| s.len() == 32 && s.chars().all(|c| c.is_ascii_hexdigit());
    let (k, s) = (api_key.trim().to_string(), secret.trim().to_string());
    if !ok(&k) || !ok(&s) {
        return Err("API key and shared secret are 32 hex characters each".into());
    }
    let c = Creds {
        api_key: k,
        secret: s,
        ..Default::default()
    };
    save(&c)?;
    Ok(status_of(&c))
}

pub async fn lastfm_begin_auth() -> Result<String, String> {
    let mut c = load()?;
    if c.api_key.is_empty() {
        return Err("set the API key first".into());
    }
    let v = call(&c, "auth.getToken", BTreeMap::new(), false).await?;
    let token = v
        .get("token")
        .and_then(|t| t.as_str())
        .ok_or("no token")?
        .to_string();
    c.pending_token = token.clone();
    save(&c)?;
    Ok(c.auth_url(&token))
}

pub async fn lastfm_finish_auth() -> Result<LastfmStatus, String> {
    let mut c = load()?;
    if c.pending_token.is_empty() {
        return Err("start the connection first".into());
    }
    let mut p = BTreeMap::new();
    p.insert("token".into(), c.pending_token.clone());
    let v = call(&c, "auth.getSession", p, false).await?;
    let s = v
        .get("session")
        .ok_or("no session (did you click Allow?)")?;
    c.session = s
        .get("key")
        .and_then(|k| k.as_str())
        .unwrap_or("")
        .to_string();
    c.user = s
        .get("name")
        .and_then(|k| k.as_str())
        .unwrap_or("")
        .to_string();
    c.pending_token.clear();
    save(&c)?;
    Ok(status_of(&c))
}

pub fn lastfm_logout() -> Result<LastfmStatus, String> {
    let mut c = load()?;
    c.session.clear();
    c.user.clear();
    c.pending_token.clear();
    save(&c)?;
    Ok(status_of(&c))
}

fn track_params(n: &Named, duration: Option<u32>) -> BTreeMap<String, String> {
    let mut p: BTreeMap<String, String> = [
        ("artist", &n.artist),
        ("track", &n.track),
        ("album", &n.album),
        ("albumArtist", &n.album_artist),
    ]
    .into_iter()
    .filter(|(_, v)| !v.is_empty())
    .map(|(k, v)| (k.to_string(), v.chars().take(300).collect()))
    .collect();
    if let Some(d) = duration.filter(|d| *d > 0) {
        p.insert("duration".into(), d.to_string());
    }
    p
}

pub async fn lastfm_now_playing(t: Listen) -> Result<(), String> {
    let c = load()?;
    if c.session.is_empty() {
        return Ok(());
    }
    let mut p = track_params(&name(&t).await, t.duration);
    p.insert("sk".into(), c.session.clone());
    call(&c, "track.updateNowPlaying", p, true)
        .await
        .map(|_| ())
}

/// Serduszko w Zenith to „loved” na Last.fm, gdy użytkownik o to poprosił; każde inne przejście nic nie wysyła.
pub async fn love(t: &Listen, on: bool) -> Result<(), String> {
    // setki polubień naraz Last.fm by odrzucił, więc idą po kolei
    static ONE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let wanted = crate::prefs::value("zenith_lastfm_love").as_deref() == Some("1")
        && crate::prefs::plugin_on("lastfm-scrobbler")
        && !crate::native_audio::is_private();
    if !wanted {
        return Ok(());
    }
    let _one = ONE.lock().await;
    let c = load()?;
    if c.session.is_empty() {
        return Ok(());
    }
    let mut p = track_params(&name(t).await, None);
    p.retain(|k, _| k == "artist" || k == "track");
    p.insert("sk".into(), c.session.clone());
    let method = if on { "track.love" } else { "track.unlove" };
    call(&c, method, p, true).await.map(|_| ())
}

/// Kod i opis odrzucenia z `scrobbles.@attr.ignored`; Last.fm podaje liczby raz jako liczby, raz jako tekst.
fn ignored(v: &serde_json::Value) -> Option<(u64, String)> {
    let num = |x: &serde_json::Value| {
        x.as_u64()
            .or_else(|| x.as_str().and_then(|s| s.parse().ok()))
    };
    let s = v.get("scrobbles")?;
    if num(s.pointer("/@attr/ignored")?)? == 0 {
        return None;
    }
    let one = s.get("scrobble")?;
    let one = one.as_array().and_then(|a| a.first()).unwrap_or(one);
    let msg = one.get("ignoredMessage");
    let code = msg.and_then(|m| m.get("code")).and_then(num).unwrap_or(0);
    let text = msg
        .and_then(|m| m.get("#text"))
        .and_then(|t| t.as_str())
        .unwrap_or("")
        .to_string();
    Some((code, text))
}

// kod 5 to dzienny limit Last.fm, jedyne odrzucenie, które jutro przejdzie
const IGNORED_DAILY_LIMIT: u64 = 5;

pub async fn lastfm_scrobble(t: Listen) -> Result<(), String> {
    let c = load()?;
    if c.session.is_empty() {
        return Err("not connected".into());
    }
    let mut p = track_params(&name(&t).await, t.duration);
    // bez znacznika czasu Last.fm dostałby 0, czyli rok 1970, i odrzucił odsłuch jako za stary
    let ts = t.timestamp.filter(|&s| s > 0).unwrap_or_else(|| {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs())
    });
    p.insert("timestamp".into(), ts.to_string());
    p.insert("sk".into(), c.session.clone());
    let v = call(&c, "track.scrobble", p, true).await?;
    match ignored(&v) {
        None => Ok(()),
        Some((IGNORED_DAILY_LIMIT, _)) => Err("last.fm daily scrobble limit".into()),
        Some((code, text)) => {
            // ponawianie nic nie da (za stary, filtr wykonawcy), ale ślad w logu zostaje
            crate::diag::warn(format!(
                "[zenith] last.fm ignored the scrobble of {} - {}: {code} {text}",
                t.artist, t.track
            ));
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignored_scrobbles_are_told_apart_from_accepted_ones() {
        let ok = serde_json::json!({"scrobbles": {"@attr": {"accepted": 1, "ignored": 0},
            "scrobble": {"ignoredMessage": {"code": "0", "#text": ""}}}});
        assert_eq!(ignored(&ok), None);
        let old = serde_json::json!({"scrobbles": {"@attr": {"accepted": "0", "ignored": "1"},
            "scrobble": {"ignoredMessage": {"code": "3", "#text": "Timestamp too old"}}}});
        assert_eq!(ignored(&old), Some((3, "Timestamp too old".into())));
        let limit = serde_json::json!({"scrobbles": {"@attr": {"accepted": 0, "ignored": 1},
            "scrobble": [{"ignoredMessage": {"code": 5, "#text": "Daily scrobble limit exceeded"}}]}});
        assert_eq!(ignored(&limit).map(|x| x.0), Some(IGNORED_DAILY_LIMIT));
    }
    #[test]
    fn libre_fm_uses_its_own_api_and_login_page() {
        let libre = Creds {
            api_key: "k".into(),
            service: LIBREFM.into(),
            ..Default::default()
        };
        assert_eq!(libre.api(), LIBRE_API);
        assert_eq!(
            libre.auth_url("t"),
            "https://libre.fm/api/auth/?api_key=k&token=t"
        );
        let fm = Creds {
            api_key: "k".into(),
            ..Default::default()
        };
        assert_eq!(fm.api(), API);
        assert_eq!(
            fm.auth_url("t"),
            "https://www.last.fm/api/auth/?api_key=k&token=t"
        );
        let key = random_hex().unwrap();
        assert!(key.len() == 32 && key.chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn signature_matches_spec_example() {
        let mut p = BTreeMap::new();
        p.insert("api_key".to_string(), "xxx".to_string());
        p.insert("method".to_string(), "auth.getSession".to_string());
        p.insert("token".to_string(), "yyy".to_string());
        p.insert("format".to_string(), "json".to_string());
        let mut h = Md5::new();
        h.update(b"api_keyxxxmethodauth.getSessiontokenyyysecret");
        let want: String = h.finalize().iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(sign(&p, "secret"), want);
    }

    #[test]
    fn empty_fields_are_left_out() {
        let mut n = Named {
            artist: "Rammstein".into(),
            track: "Sonne".into(),
            album: String::new(),
            album_artist: String::new(),
        };
        let p = track_params(&n, Some(272));
        assert_eq!(
            p.keys().collect::<Vec<_>>(),
            ["artist", "duration", "track"]
        );
        n.album = "Mutter".into();
        n.album_artist = "Various Artists".into();
        let p = track_params(&n, Some(0));
        assert_eq!(p["album"], "Mutter");
        assert_eq!(p["albumArtist"], "Various Artists");
        assert!(!p.contains_key("duration"));
    }
}
