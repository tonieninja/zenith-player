use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine;
use futures_util::future::{join_all, BoxFuture, FutureExt, Shared};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::http::{Http, Reply};
use super::matching::{is_acceptable, score, song, sync_length_fits, title_variants};
use super::parse::{atob, parse_musixmatch_synced};
use super::sources::LYRICS_BROWSER_UA;
use super::{js_len, js_num, js_string, now_ms, round_str, squash, str_of, truthy, Line};

struct App {
    id: &'static str,
    ua: &'static str,
    version: Option<&'static str>,
}

const IOS: App = App {
    id: "mac-ios-v2.0",
    ua: "Musixmatch/2025120901 CFNetwork/3860.300.31 Darwin/25.2.0",
    version: Some("10.1.1"),
};

const ANDROID: App = App {
    id: "android-player-v1.0",
    ua: "okhttp/4.12.0",
    version: None,
};

pub(crate) struct Client {
    id: &'static str,
    host: &'static str,
    app: &'static App,
}

const CLIENTS: [Client; 3] = [
    Client {
        id: "ios-mobile",
        host: "apic-appmobile.musixmatch.com",
        app: &IOS,
    },
    Client {
        id: "ios",
        host: "apic.musixmatch.com",
        app: &IOS,
    },
    Client {
        id: "android",
        host: "apic.musixmatch.com",
        app: &ANDROID,
    },
];

const WEB_HOST: &str = "www.musixmatch.com";
const WEB_APP_ID: &str = "web-desktop-app-v1.0";
const WEB_COOKIE: &str = "mxm_bab=AB";
// paczki JS strony wolno brać tylko z tych hostów, jak wcześniej w zakresie wtyczki http
const BUNDLE_HOSTS: [&str; 2] = [WEB_HOST, "s.mxmcdn.net"];

const DECOY_TRACK_IDS: [f64; 2] = [115_264_642.0, 226_291_677.0];
const DECOY_LYRICS_IDS: [f64; 1] = [35_776_330.0];
const DECOY_TEXT: &str = "wob gopini den tefe woxica";

const TOKEN_MAX_AGE_MS: u64 = 7 * 24 * 60 * 60 * 1000;
const CAPTCHA_COOLDOWN_MS: u64 = 2 * 60 * 1000;
const SECRET_MAX_AGE_MS: u64 = 3 * 24 * 60 * 60 * 1000;
const WEB_DOWN_MS: u64 = 30 * 60 * 1000;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(6);
const RECENT_MS: u64 = 10 * 60 * 1000;
const RECENT_LIMIT: usize = 30;
pub(crate) const SECRET_MISSING: &str =
    "Musixmatch signature is unavailable (the site layout may have changed)";

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum MxmError {
    Auth(String),
    Miss(String),
    Other(String),
}

impl MxmError {
    pub(crate) fn message(&self) -> &str {
        match self {
            MxmError::Auth(m) | MxmError::Miss(m) | MxmError::Other(m) => m,
        }
    }
}

use MxmError::{Auth, Miss, Other};

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct MxmLyrics {
    pub text: Option<String>,
    pub synced: Option<Vec<Line>>,
    pub score: i32,
    pub source: String,
}

#[derive(Clone, Debug)]
pub(crate) struct MxmQuery {
    pub title: String,
    pub artist: String,
    pub duration: Option<f64>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
struct TokenEntry {
    token: String,
    at: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
struct SecretEntry {
    secret: String,
    build: String,
    chunk: String,
    at: u64,
}

/// To, co JS trzymał w localStorage; teraz zaszyfrowany plik w danych aplikacji.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
struct Saved {
    tokens: HashMap<String, TokenEntry>,
    client: String,
    secret: Option<SecretEntry>,
    web_down: u64,
}

type Job = Shared<BoxFuture<'static, Result<MxmLyrics, MxmError>>>;

struct Recent {
    key: String,
    at: u64,
    id: u64,
    job: Job,
}

#[derive(Default)]
struct State {
    saved: Saved,
    cooldowns: HashMap<&'static str, u64>,
    web_fails: u32,
    recent: Vec<Recent>,
    next_id: u64,
}

pub(crate) struct Mxm {
    path: Option<PathBuf>,
    state: Mutex<State>,
    token_locks: [tokio::sync::Mutex<()>; 2],
}

#[derive(Clone, Copy)]
enum Api {
    App(&'static Client),
    Web,
}

type Params = Vec<(&'static str, String)>;

struct Macro {
    synced: Option<(Vec<Line>, &'static str)>,
    text: Option<String>,
    instrumental: bool,
}

enum MacroOutcome {
    Decoy,
    Done(Option<(Value, i32, Macro)>),
}

pub(crate) fn token_looks_valid(token: &str) -> bool {
    let first = token.chars().next();
    js_len(token) >= 20
        && !token.contains("UpgradeOnly")
        && !token.chars().all(|c| Some(c) == first)
}

fn looks_like_decoy_text(body: Option<&Value>) -> bool {
    let raw = if truthy(body) {
        js_string(body)
    } else {
        String::new()
    };
    let flat = re!(r"\[[^\]]*\]").replace_all(&raw, " ").to_lowercase();
    squash(&flat).starts_with(DECOY_TEXT)
}

fn at<'a>(v: Option<&'a Value>, path: &[&str]) -> Option<&'a Value> {
    path.iter().try_fold(v?, |acc, k| acc.get(*k))
}

fn is_decoy_id(v: Option<&Value>, ids: &[f64]) -> bool {
    ids.contains(&js_num(v))
}

pub(crate) fn is_decoy_match(matcher: Option<&Value>, lyrics: Option<&Value>) -> bool {
    let Some(track) = at(matcher, &["body", "track"]).filter(|t| truthy(Some(t))) else {
        return false;
    };
    if is_decoy_id(track.get("track_id"), &DECOY_TRACK_IDS) {
        return true;
    }
    let lyr = at(lyrics, &["body", "lyrics"]);
    if is_decoy_id(at(lyr, &["lyrics_id"]), &DECOY_LYRICS_IDS)
        || looks_like_decoy_text(at(lyr, &["lyrics_body"]))
    {
        return true;
    }
    at(matcher, &["header", "confidence"]).is_none_or(Value::is_null)
        && candidate_duration(track).is_none()
        && !truthy(track.get("track_isrc"))
}

fn candidate_duration(track: &Value) -> Option<f64> {
    Some(js_num(track.get("track_length"))).filter(|n| n.is_finite() && *n > 0.0)
}

pub(crate) fn artist_variants(artist: &str) -> Vec<String> {
    let sep = re!(
        r"(?i)\s*(?:,|&|(?-u:\b)x(?-u:\b)|(?-u:\b)and(?-u:\b)|(?-u:\b)i(?-u:\b)|(?-u:\b)feat\.?|(?-u:\b)ft\.?)\s*"
    );
    let first = sep.split(artist).next().unwrap_or("").trim();
    let mut out = vec![artist.trim().to_string()];
    if !first.is_empty() && first != out[0] {
        out.push(first.to_string());
    }
    out.retain(|a| !a.is_empty());
    out
}

fn accept_track(q: &MxmQuery, track: Option<&Value>) -> (bool, i32) {
    let mut best = (false, 0);
    let Some(track) = track.filter(|t| truthy(Some(t))) else {
        return best;
    };
    if is_decoy_id(track.get("track_id"), &DECOY_TRACK_IDS) {
        return best;
    }
    let title = super::js_or_str(&[track.get("track_name")]);
    let artist = super::js_or_str(&[track.get("artist_name")]);
    let cand = song(&title, &artist, candidate_duration(track));
    for a in artist_variants(&q.artist) {
        let query = song(&q.title, &a, q.duration);
        let s = score(query, cand);
        let ok = is_acceptable(query, cand, Some(s));
        if if ok == best.0 { s > best.1 } else { ok } {
            best = (ok, s);
        }
    }
    best
}

pub(crate) fn rank_versions(q: &MxmQuery, list: &[Value]) -> Vec<(Value, i32)> {
    let mut out: Vec<(Value, i32, bool)> = Vec::new();
    let mut seen: Vec<f64> = Vec::new();
    for item in list {
        let track = item.get("track").filter(|t| !t.is_null()).unwrap_or(item);
        let id = js_num(track.get("track_id"));
        if id == 0.0 || id.is_nan() || seen.contains(&id) {
            continue;
        }
        seen.push(id);
        let (ok, s) = accept_track(q, Some(track));
        if ok {
            let fits = sync_length_fits(candidate_duration(track), q.duration);
            out.push((track.clone(), s, fits));
        }
    }
    let sync_rank = |t: &Value| {
        (if truthy(t.get("has_richsync")) { 2 } else { 0 })
            + i32::from(truthy(t.get("has_subtitles")))
    };
    out.sort_by(|a, b| {
        b.2.cmp(&a.2)
            .then(b.1.cmp(&a.1))
            .then(sync_rank(&b.0).cmp(&sync_rank(&a.0)))
    });
    out.into_iter().map(|(t, s, _)| (t, s)).collect()
}

fn synced_from_body(
    body: Option<&Value>,
    length: Option<&Value>,
    d: Option<f64>,
) -> Option<Vec<Line>> {
    if !truthy(body) || looks_like_decoy_text(body) {
        return None;
    }
    let len = Some(js_num(length)).filter(|n| *n != 0.0 && !n.is_nan());
    if !sync_length_fits(len, d) {
        return None;
    }
    let lines = parse_musixmatch_synced(&js_string(body));
    (!lines.is_empty()).then_some(lines)
}

fn lyrics_from_macro(calls: &Value, d: Option<f64>) -> Macro {
    let msg = |name: &str| at(Some(calls), &[name, "message", "body"]);
    let rich = at(msg("track.richsync.get"), &["richsync"]);
    let sub = at(msg("track.subtitles.get"), &["subtitle_list"])
        .and_then(|l| l.get(0))
        .and_then(|s| s.get("subtitle"));
    let lyr = at(msg("track.lyrics.get"), &["lyrics"]);
    let track = at(msg("matcher.track.get"), &["track"]);
    let rich_lines = synced_from_body(
        at(rich, &["richsync_body"]),
        at(rich, &["richsync_length"]),
        d,
    );
    let synced = match rich_lines {
        Some(lines) => Some((lines, "richsync")),
        None => synced_from_body(
            at(sub, &["subtitle_body"]),
            at(sub, &["subtitle_length"]),
            d,
        )
        .map(|lines| (lines, "subtitles")),
    };
    let body = at(lyr, &["lyrics_body"]);
    Macro {
        synced,
        text: truthy(body).then(|| js_string(body)),
        instrumental: truthy(at(track, &["instrumental"])) || truthy(at(lyr, &["instrumental"])),
    }
}

fn length_filter(rich: bool, d: Option<f64>) -> Params {
    let Some(d) = d.filter(|d| *d != 0.0) else {
        return Vec::new();
    };
    let d = d.round();
    let dev = round_str(4f64.max(d * 0.025));
    if rich {
        vec![
            ("f_richsync_length", round_str(d)),
            ("f_richsync_length_max_deviation", dev),
        ]
    } else {
        vec![
            ("f_subtitle_length", round_str(d)),
            ("f_subtitle_length_max_deviation", dev),
        ]
    }
}

fn form(pairs: &[(&str, String)]) -> String {
    let mut s = url::form_urlencoded::Serializer::new(String::new());
    for (k, v) in pairs {
        s.append_pair(k, v);
    }
    s.finish()
}

async fn get(http: &Http, url: &str, headers: &[(&str, &str)]) -> Result<Reply, MxmError> {
    match tokio::time::timeout(REQUEST_TIMEOUT, http.get(url, headers)).await {
        Err(_) => Err(Other("Musixmatch request timed out".into())),
        Ok(r) => r.map_err(Other),
    }
}

fn header<'a>(m: &'a Value, key: &str) -> Option<&'a Value> {
    at(Some(m), &["header", key])
}

fn hint_or(m: &Value, fallback: &str) -> String {
    let hint = header(m, "hint");
    if truthy(hint) {
        js_string(hint)
    } else {
        fallback.into()
    }
}

fn track_list(m: &Value) -> &[Value] {
    at(Some(m), &["body", "track_list"])
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice)
}

pub(crate) fn absolutize(src: &str) -> String {
    if let Some(rest) = src.strip_prefix("//") {
        format!("https://{rest}")
    } else if src.starts_with('/') {
        format!("https://{WEB_HOST}{src}")
    } else {
        src.to_string()
    }
}

pub(crate) fn collect_bundle_urls(html: &str) -> Vec<String> {
    let mut urls: Vec<String> = Vec::new();
    let patterns = [
        re!(r#"src="([^"]+\.js[^"]*)""#),
        re!(r"src='([^']+\.js[^']*)'"),
        re!(r#"href="([^"]+\.js[^"]*)""#),
    ];
    for re in patterns {
        for m in re.captures_iter(html) {
            let src = absolutize(&m[1]);
            if src.contains(".js") && !urls.contains(&src) {
                urls.push(src);
            }
        }
    }
    let rank = |u: &String| {
        let name = u.to_lowercase();
        if name.contains("pages/_app-") {
            0
        } else if name.contains("_app-") {
            1
        } else if name.contains("manifest")
            || name.contains("turbopack")
            || name.contains("middleware")
        {
            100
        } else if name.contains("mxmcdn.net") && name.contains("/chunks/") {
            2
        } else if name.contains("/_next/static/chunks/") {
            3
        } else {
            10
        }
    };
    urls.sort_by_key(rank);
    urls
}

pub(crate) fn extract_secret(js: &str) -> Option<String> {
    let patterns = [
        re!(r#"from\(\s*"([^"]+)"\s*\.split"#),
        re!(r"from\(\s*'([^']+)'\s*\.split"),
    ];
    for re in patterns {
        for m in re.captures_iter(js) {
            if js_len(&m[1]) < 8 {
                continue;
            }
            let reversed: String = m[1].chars().rev().collect();
            let Some(bytes) = atob(&reversed) else {
                continue;
            };
            if (8..=128).contains(&bytes.len()) && bytes.iter().all(|b| (0x20..=0x7e).contains(b)) {
                return String::from_utf8(bytes).ok();
            }
        }
    }
    None
}

pub(crate) fn build_id(html: &str) -> String {
    re!(r#"/mxm-com/[^/"']+/([0-9.]+)/_next/"#)
        .captures(html)
        .map(|c| c[1].to_string())
        .unwrap_or_default()
}

fn utc_stamp(ms: u64) -> String {
    let z = (ms / 86_400_000) as i64 + 719_468;
    let (era, doe) = (z.div_euclid(146_097), z.rem_euclid(146_097));
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}{m:02}{d:02}")
}

/// Podpis jak na stronie: HMAC-SHA256 z adresu po normalizacji parametrów i daty UTC.
pub(crate) fn sign_url(url: &str, secret: &str, now: u64) -> String {
    let Ok(mut u) = url::Url::parse(url) else {
        return url.to_string();
    };
    let pairs: Vec<(String, String)> = u
        .query_pairs()
        .filter(|(k, _)| k != "signature" && k != "signature_protocol")
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    u.query_pairs_mut().clear().extend_pairs(&pairs);
    let plain = format!("{u}{}", utc_stamp(now));
    let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, secret.as_bytes());
    let sig = ring::hmac::sign(&key, plain.as_bytes());
    let b64 = base64::engine::general_purpose::STANDARD.encode(sig.as_ref());
    u.query_pairs_mut()
        .append_pair("signature", &b64)
        .append_pair("signature_protocol", "sha256");
    u.to_string()
}

impl Mxm {
    pub(crate) fn new(path: Option<PathBuf>) -> Mxm {
        let saved = path
            .as_ref()
            .filter(|p| p.exists())
            .and_then(|p| crate::secret_store::read_private(p).ok())
            .and_then(|(json, _)| serde_json::from_str(&json).ok())
            .unwrap_or_default();
        Mxm {
            path,
            state: Mutex::new(State {
                saved,
                ..State::default()
            }),
            token_locks: Default::default(),
        }
    }

    fn with<T>(&self, f: impl FnOnce(&mut State) -> T) -> T {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        f(&mut st)
    }

    fn persist(&self, saved: &Saved) {
        let Some(path) = &self.path else {
            return;
        };
        if let Ok(json) = serde_json::to_string(saved) {
            // anonimowe tokeny, nie logowanie użytkownika
            if let Err(e) = crate::secret_store::write_private(path, &json) {
                crate::diag::warn(format!("[lyrics] musixmatch state not saved: {e}"));
            }
        }
    }

    fn stored_token(&self, app: &App) -> Option<String> {
        self.with(|st| {
            let hit = st.saved.tokens.get(app.id)?;
            let fresh = now_ms().saturating_sub(hit.at) <= TOKEN_MAX_AGE_MS;
            (token_looks_valid(&hit.token) && fresh).then(|| hit.token.clone())
        })
    }

    fn store_token(&self, app: &App, token: Option<&str>) {
        let saved = self.with(|st| {
            let tokens = &mut st.saved.tokens;
            tokens.retain(|id, _| CLIENTS.iter().any(|c| c.app.id == id));
            match token {
                Some(t) => {
                    tokens.insert(
                        app.id.into(),
                        TokenEntry {
                            token: t.into(),
                            at: now_ms(),
                        },
                    );
                }
                None => {
                    tokens.remove(app.id);
                }
            }
            st.saved.clone()
        });
        self.persist(&saved);
    }

    fn cooling_down(&self, app: &App) -> bool {
        self.with(|st| st.cooldowns.get(app.id).is_some_and(|t| *t > now_ms()))
    }

    fn cool_down(&self, app: &App) {
        self.with(|st| st.cooldowns.insert(app.id, now_ms() + CAPTCHA_COOLDOWN_MS));
    }

    fn client_order(&self) -> Vec<&'static Client> {
        let last = self.with(|st| st.saved.client.clone());
        let mut order: Vec<&'static Client> = CLIENTS.iter().collect();
        if let Some(i) = order.iter().position(|c| c.id == last) {
            let first = order.remove(i);
            order.insert(0, first);
        }
        order
    }

    fn remember_client(&self, client: &Client) {
        let changed = self.with(|st| {
            (st.saved.client != client.id).then(|| {
                st.saved.client = client.id.into();
                st.saved.clone()
            })
        });
        if let Some(saved) = changed {
            self.persist(&saved);
        }
    }

    async fn request(
        &self,
        http: &Http,
        client: &Client,
        endpoint: &str,
        params: &[(&str, String)],
    ) -> Result<Value, MxmError> {
        let mut pairs = vec![
            ("app_id", client.app.id.to_string()),
            ("format", "json".into()),
        ];
        pairs.extend(params.iter().cloned());
        let url = format!("https://{}/ws/1.1/{endpoint}?{}", client.host, form(&pairs));
        let mut headers = vec![
            ("Accept", "application/json"),
            ("Accept-Language", "en-US,en;q=0.9"),
            ("User-Agent", client.app.ua),
        ];
        if let Some(v) = client.app.version {
            headers.push(("x-mxm-app-version", v));
        }
        let res = get(http, &url, &headers).await?;
        if !res.ok() {
            return Err(Other(format!("{endpoint} HTTP {}", res.status)));
        }
        serde_json::from_str::<Value>(&res.body)
            .ok()
            .and_then(|v| v.get("message").cloned())
            .filter(|m| truthy(m.get("header")))
            .ok_or_else(|| Other(format!("{endpoint} returned no json")))
    }

    async fn fetch_token(&self, http: &Http, client: &Client) -> Result<String, MxmError> {
        let params = [
            ("user_language", "en".to_string()),
            ("t", now_ms().to_string()),
        ];
        let m = self.request(http, client, "token.get", &params).await?;
        if str_of(header(&m, "hint")) == Some("captcha") {
            self.cool_down(client.app);
            return Err(Auth("token.get failed (captcha)".into()));
        }
        let token = str_of(at(Some(&m), &["body", "user_token"])).filter(|t| token_looks_valid(t));
        let Some(token) = token else {
            return Err(Auth(format!(
                "token.get failed ({})",
                hint_or(&m, "restricted token")
            )));
        };
        self.store_token(client.app, Some(token));
        Ok(token.to_string())
    }

    async fn ensure_token(&self, http: &Http, client: &Client) -> Result<String, MxmError> {
        if let Some(t) = self.stored_token(client.app) {
            return Ok(t);
        }
        // jedno token.get na aplikację naraz; czekający dostaje gotowy token albo ten sam captcha
        let lock = &self.token_locks[usize::from(client.app.id == ANDROID.id)];
        let _guard = lock.lock().await;
        if let Some(t) = self.stored_token(client.app) {
            return Ok(t);
        }
        if self.cooling_down(client.app) {
            return Err(Auth("token.get failed (captcha)".into()));
        }
        self.fetch_token(http, client).await
    }

    async fn call(
        &self,
        http: &Http,
        client: &Client,
        endpoint: &str,
        params: &[(&str, String)],
    ) -> Result<Value, MxmError> {
        let mut retried = false;
        loop {
            let token = self.ensure_token(http, client).await?;
            let mut p = vec![("usertoken", token.clone())];
            p.extend(params.iter().cloned());
            let m = self.request(http, client, endpoint, &p).await?;
            if header(&m, "status_code").and_then(Value::as_f64) != Some(401.0) {
                return Ok(m);
            }
            if self.stored_token(client.app).as_deref() == Some(token.as_str()) {
                self.store_token(client.app, None);
            }
            if str_of(header(&m, "hint")) == Some("captcha") {
                self.cool_down(client.app);
                return Err(Auth(format!("{endpoint} failed (captcha)")));
            }
            if retried {
                return Err(Auth(format!(
                    "{endpoint} failed ({})",
                    hint_or(&m, "unauthorized")
                )));
            }
            retried = true;
        }
    }

    async fn api(
        &self,
        http: &Http,
        api: Api,
        endpoint: &str,
        params: &[(&str, String)],
    ) -> Result<Value, MxmError> {
        match api {
            Api::App(client) => self.call(http, client, endpoint, params).await,
            Api::Web => self.web_call(http, endpoint, params).await,
        }
    }

    async fn synced_for_track(
        &self,
        http: &Http,
        api: Api,
        track: &Value,
        d: Option<f64>,
    ) -> Result<Option<(Vec<Line>, &'static str)>, MxmError> {
        let id = js_string(track.get("track_id"));
        let tries: [(bool, &str, &str, &str, &'static str); 2] = [
            (
                true,
                "has_richsync",
                "track.richsync.get",
                "richsync",
                "richsync",
            ),
            (
                false,
                "has_subtitles",
                "track.subtitle.get",
                "subtitle",
                "subtitles",
            ),
        ];
        for (rich, flag, endpoint, field, kind) in tries {
            if !truthy(track.get(flag)) {
                continue;
            }
            let mut params: Params = vec![("track_id", id.clone())];
            if !rich {
                params.push(("subtitle_format", "lrc".into()));
            }
            params.extend(length_filter(rich, d));
            match self.api(http, api, endpoint, &params).await {
                Ok(m) => {
                    let body = at(Some(&m), &["body", field]);
                    let lines = synced_from_body(
                        at(body, &[&format!("{field}_body")]),
                        at(body, &[&format!("{field}_length")]),
                        d,
                    );
                    if let Some(lines) = lines {
                        return Ok(Some((lines, kind)));
                    }
                }
                Err(e @ Auth(_)) => return Err(e),
                Err(_) => {}
            }
        }
        Ok(None)
    }

    async fn search_versions(
        &self,
        http: &Http,
        api: Api,
        q: &MxmQuery,
    ) -> Result<Vec<(Value, i32)>, MxmError> {
        let mut shapes: Vec<Params> = artist_variants(&q.artist)
            .into_iter()
            .map(|a| vec![("q_track", q.title.clone()), ("q_artist", a)])
            .collect();
        shapes.push(vec![(
            "q_track_artist",
            format!("{} {}", q.title, q.artist),
        )]);
        // dopisek miksu albo drugi tytuł bywa przyczyną pudła, więc krótsze tytuły idą na końcu
        for t in title_variants(&q.title) {
            shapes.push(vec![("q_track", t), ("q_artist", q.artist.clone())]);
        }
        for mut shape in shapes {
            shape.extend([
                ("f_has_lyrics", "1".into()),
                ("s_track_rating", "desc".into()),
                ("page_size", "15".into()),
                ("page", "1".into()),
            ]);
            let m = self.api(http, api, "track.search", &shape).await?;
            let ranked = rank_versions(q, track_list(&m));
            if !ranked.is_empty() {
                return Ok(ranked);
            }
        }
        Ok(Vec::new())
    }

    async fn macro_match(
        &self,
        http: &Http,
        client: &Client,
        q: &MxmQuery,
    ) -> Result<MacroOutcome, MxmError> {
        for artist in artist_variants(&q.artist) {
            let mut params: Params = vec![
                ("q_track", q.title.clone()),
                ("q_artist", artist),
                ("namespace", "lyrics_richsynched".into()),
                ("subtitle_format", "lrc".into()),
                ("optional_calls", "track.richsync".into()),
            ];
            if let Some(d) = q.duration.filter(|d| *d != 0.0) {
                params.push(("q_duration", round_str(d)));
            }
            let m = self
                .call(http, client, "macro.subtitles.get", &params)
                .await?;
            let Some(calls) = at(Some(&m), &["body", "macro_calls"]).filter(|c| truthy(Some(c)))
            else {
                continue;
            };
            let matcher = at(Some(calls), &["matcher.track.get", "message"]);
            if is_decoy_match(matcher, at(Some(calls), &["track.lyrics.get", "message"])) {
                return Ok(MacroOutcome::Decoy);
            }
            let track = at(matcher, &["body", "track"]);
            let (ok, s) = accept_track(q, track);
            if ok {
                let track = track.cloned().unwrap_or_default();
                return Ok(MacroOutcome::Done(Some((
                    track,
                    s,
                    lyrics_from_macro(calls, q.duration),
                ))));
            }
        }
        Ok(MacroOutcome::Done(None))
    }

    async fn lookup_with(
        &self,
        http: &Http,
        client: &'static Client,
        q: &MxmQuery,
    ) -> Result<MxmLyrics, MxmError> {
        let api = Api::App(client);
        let found =
            |score: i32, kind: &str, text: Option<String>, synced: Option<Vec<Line>>| MxmLyrics {
                text,
                synced,
                score,
                source: format!("{} {kind}", client.id),
            };
        let mut matched = None;
        for retried in [false, true] {
            match self.macro_match(http, client, q).await? {
                MacroOutcome::Done(m) => {
                    matched = m;
                    break;
                }
                MacroOutcome::Decoy => {
                    self.store_token(client.app, None);
                    if retried {
                        self.cool_down(client.app);
                        return Err(Auth(
                            "Musixmatch answered with a decoy track (restricted token)".into(),
                        ));
                    }
                }
            }
        }
        if let Some((_, s, mac)) = &matched {
            if let Some((lines, kind)) = &mac.synced {
                return Ok(found(*s, kind, None, Some(lines.clone())));
            }
            if mac.instrumental && mac.text.is_none() {
                return Err(Miss("Musixmatch marks this track as instrumental".into()));
            }
        }
        let versions = match self.search_versions(http, api, q).await {
            Ok(v) => v,
            Err(e) if matches!(e, Auth(_)) || matched.is_none() => return Err(e),
            Err(_) => Vec::new(),
        };
        for (track, s) in versions.iter().take(3) {
            if !sync_length_fits(candidate_duration(track), q.duration) {
                continue;
            }
            if !truthy(track.get("has_richsync")) && !truthy(track.get("has_subtitles")) {
                continue;
            }
            if let Some((lines, kind)) = self.synced_for_track(http, api, track, q.duration).await?
            {
                return Ok(found(*s, kind, None, Some(lines)));
            }
        }
        if let Some((_, s, mac)) = &matched {
            if let Some(text) = &mac.text {
                return Ok(found(*s, "text", Some(text.clone()), None));
            }
        }
        let Some((best, s)) = versions.first() else {
            return Err(Miss("No matching track in the Musixmatch catalog".into()));
        };
        let params = [("track_id", js_string(best.get("track_id")))];
        let m = self.api(http, api, "track.lyrics.get", &params).await?;
        let body = at(Some(&m), &["body", "lyrics", "lyrics_body"]);
        if truthy(body) && !looks_like_decoy_text(body) {
            return Ok(found(*s, "text", Some(js_string(body)), None));
        }
        Err(no_body(best))
    }

    fn web_is_down(&self) -> bool {
        self.with(|st| {
            let now = now_ms();
            // pauza dłuższa niż sama przerwa to śmieć po zmianie zegara, nie powód do czekania
            if st.saved.web_down.saturating_sub(now) > WEB_DOWN_MS {
                st.saved.web_down = 0;
            }
            st.saved.web_down > now
        })
    }

    // jeden timeout to jeszcze nie awaria: półgodzinna przerwa dopiero po dwóch błędach z rzędu
    fn note_web_failure(&self) {
        let saved = self.with(|st| {
            st.web_fails += 1;
            if st.web_fails < 2 {
                return None;
            }
            st.web_fails = 0;
            st.saved.web_down = now_ms() + WEB_DOWN_MS;
            Some(st.saved.clone())
        });
        if let Some(saved) = saved {
            self.persist(&saved);
        }
    }

    async fn web_secret(&self, http: &Http, force: bool) -> Result<String, MxmError> {
        let cached = self
            .with(|st| st.saved.secret.clone())
            .filter(|c| !c.secret.is_empty());
        if let Some(c) = cached.as_ref().filter(|_| !force) {
            if now_ms().saturating_sub(c.at) < SECRET_MAX_AGE_MS {
                return Ok(c.secret.clone());
            }
        }
        let page_headers = [
            ("User-Agent", LYRICS_BROWSER_UA),
            ("Cookie", WEB_COOKIE),
            ("Accept", "text/html"),
        ];
        let page = get(http, &format!("https://{WEB_HOST}/search"), &page_headers).await?;
        if !page.ok() {
            return match cached {
                Some(c) => Ok(c.secret),
                None => Err(Other(format!("Musixmatch site HTTP {}", page.status))),
            };
        }
        let build = build_id(&page.body);
        if let Some(c) = cached
            .as_ref()
            .filter(|c| !force && !build.is_empty() && c.build == build)
        {
            self.save_secret(SecretEntry {
                at: now_ms(),
                ..c.clone()
            });
            return Ok(c.secret.clone());
        }
        let mut urls = collect_bundle_urls(&page.body);
        if let Some(c) = &cached {
            if let Some(i) = urls.iter().position(|u| *u == c.chunk).filter(|i| *i > 0) {
                let chunk = urls.remove(i);
                urls.insert(0, chunk);
            }
        }
        urls.truncate(24);
        for batch in urls.chunks(8) {
            let found = join_all(batch.iter().map(|src| async move {
                let u = url::Url::parse(src).ok()?;
                if u.scheme() != "https" || !BUNDLE_HOSTS.contains(&u.host_str()?) {
                    return None;
                }
                let js = get(http, src, &[("User-Agent", LYRICS_BROWSER_UA)])
                    .await
                    .ok()?;
                if !js.ok() {
                    return None;
                }
                extract_secret(&js.body).map(|secret| (secret, src.clone()))
            }))
            .await;
            if let Some((secret, chunk)) = found.into_iter().flatten().next() {
                self.save_secret(SecretEntry {
                    secret: secret.clone(),
                    build,
                    chunk,
                    at: now_ms(),
                });
                return Ok(secret);
            }
        }
        Err(Other(SECRET_MISSING.into()))
    }

    fn save_secret(&self, entry: SecretEntry) {
        let saved = self.with(|st| {
            st.saved.secret = Some(entry);
            st.saved.clone()
        });
        self.persist(&saved);
    }

    async fn web_call(
        &self,
        http: &Http,
        endpoint: &str,
        params: &[(&str, String)],
    ) -> Result<Value, MxmError> {
        let mut retried = false;
        loop {
            let secret = self.web_secret(http, retried).await?;
            let mut pairs = vec![
                ("app_id", WEB_APP_ID.to_string()),
                ("format", "json".into()),
            ];
            pairs.extend(params.iter().cloned());
            let url = sign_url(
                &format!("https://{WEB_HOST}/ws/1.1/{endpoint}?{}", form(&pairs)),
                &secret,
                now_ms(),
            );
            let headers = [
                ("User-Agent", LYRICS_BROWSER_UA),
                ("Cookie", WEB_COOKIE),
                ("Accept", "application/json"),
            ];
            let res = get(http, &url, &headers).await?;
            if !res.ok() {
                return Err(Other(format!("Community API HTTP {}", res.status)));
            }
            let message = serde_json::from_str::<Value>(&res.body)
                .ok()
                .and_then(|v| v.get("message").cloned())
                .filter(|m| truthy(m.get("header")))
                .ok_or_else(|| Other("Community API unavailable".into()))?;
            let status = header(&message, "status_code");
            let code = status.and_then(Value::as_f64);
            if code == Some(401.0) && !retried {
                retried = true;
                continue;
            }
            if code != Some(200.0) {
                let hint = header(&message, "hint");
                let hint = if truthy(hint) {
                    format!(" ({})", js_string(hint))
                } else {
                    String::new()
                };
                return Err(Other(format!("API status {}{hint}", js_string(status))));
            }
            return Ok(message);
        }
    }

    async fn lookup_web(&self, http: &Http, q: &MxmQuery) -> Result<MxmLyrics, MxmError> {
        let mut versions = Vec::new();
        for artist in artist_variants(&q.artist) {
            let params: Params = vec![
                ("q_track", q.title.clone()),
                ("q_artist", artist),
                ("f_has_lyrics", "true".into()),
                ("page_size", "15".into()),
                ("page", "1".into()),
            ];
            let m = self.web_call(http, "track.search", &params).await?;
            versions = rank_versions(q, track_list(&m));
            if !versions.is_empty() {
                break;
            }
        }
        let Some((best, best_score)) = versions.first() else {
            return Err(Miss("No matching track in the Musixmatch catalog".into()));
        };
        for (track, s) in versions.iter().take(2) {
            if !sync_length_fits(candidate_duration(track), q.duration) {
                continue;
            }
            if let Ok(Some((lines, kind))) = self
                .synced_for_track(http, Api::Web, track, q.duration)
                .await
            {
                return Ok(MxmLyrics {
                    text: None,
                    synced: Some(lines),
                    score: *s,
                    source: format!("web {kind}"),
                });
            }
        }
        let params = [("track_id", js_string(best.get("track_id")))];
        let m = self.web_call(http, "track.lyrics.get", &params).await?;
        let body = at(Some(&m), &["body", "lyrics", "lyrics_body"]);
        if truthy(body) {
            return Ok(MxmLyrics {
                text: Some(js_string(body)),
                synced: None,
                score: *best_score,
                source: "web text".into(),
            });
        }
        Err(no_body(best))
    }

    async fn lookup(&self, http: &Http, q: &MxmQuery) -> Result<MxmLyrics, MxmError> {
        let mut errors: Vec<String> = Vec::new();
        for client in self.client_order() {
            if self.cooling_down(client.app) {
                errors.push("token request is cooling down after a captcha".into());
                continue;
            }
            match self.lookup_with(http, client, q).await {
                Ok(res) => {
                    self.remember_client(client);
                    return Ok(res);
                }
                Err(Miss(m)) => {
                    self.remember_client(client);
                    return Err(Miss(m));
                }
                Err(e) => errors.push(e.message().to_string()),
            }
        }
        let app_error = errors
            .first()
            .cloned()
            .unwrap_or_else(|| "no client".into());
        if self.web_is_down() {
            return Err(Other(app_error));
        }
        match self.lookup_web(http, q).await {
            Ok(res) => {
                self.with(|st| st.web_fails = 0);
                Ok(res)
            }
            Err(Miss(m)) => {
                self.with(|st| st.web_fails = 0);
                Err(Miss(m))
            }
            Err(e) => {
                self.note_web_failure();
                Err(Other(format!(
                    "app API: {app_error}; web API: {}",
                    e.message()
                )))
            }
        }
    }

    /// Ta sama piosenka w ciągu 10 minut dostaje ten sam wynik, także gdy pyta drugie okno.
    pub(crate) async fn lyrics(
        self: &Arc<Self>,
        http: Http,
        q: MxmQuery,
    ) -> Result<MxmLyrics, MxmError> {
        let key = format!(
            "{}\n{}\n{}",
            q.title,
            q.artist,
            round_str(q.duration.unwrap_or(0.0))
        );
        let job = self.with(|st| {
            let now = now_ms();
            if let Some(r) = st
                .recent
                .iter()
                .find(|r| r.key == key && now.saturating_sub(r.at) < RECENT_MS)
            {
                return r.job.clone();
            }
            st.next_id += 1;
            let id = st.next_id;
            let me = self.clone();
            let k = key.clone();
            // zapytanie biegnie dalej, gdy pytający zrezygnuje, żeby następny dostał gotowy wynik
            let task = tokio::spawn(async move {
                let res = me.lookup(&http, &q).await;
                if res.is_err() {
                    me.with(|st| st.recent.retain(|r| !(r.key == k && r.id == id)));
                }
                res
            });
            let job: Job = async move {
                task.await
                    .unwrap_or_else(|e| Err(Other(format!("Musixmatch lookup failed: {e}"))))
            }
            .boxed()
            .shared();
            let entry = Recent {
                key: key.clone(),
                at: now,
                id,
                job: job.clone(),
            };
            match st.recent.iter_mut().find(|r| r.key == key) {
                Some(r) => *r = entry,
                None => st.recent.push(entry),
            }
            if st.recent.len() > RECENT_LIMIT {
                st.recent.remove(0);
            }
            job
        });
        job.await
    }
}

fn no_body(best: &Value) -> MxmError {
    Miss(format!(
        "Matched \"{}\" but Musixmatch returned no lyrics body (restricted?)",
        js_string(best.get("track_name"))
    ))
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    use serde_json::json;

    use super::*;
    use crate::lyrics::http::fake::{json as jreply, later, reply, serve, Req};

    const TOKEN: &str = "fixturetoken0123456789abcdef0123456789abcdef0123456789";
    const LRC: &str = "[00:01.00] line one\n[00:04.00] line two\n[00:07.00] line three\n";

    fn msg(status: i32, body: Value) -> Value {
        json!({"message": {"header": {"status_code": status}, "body": body}})
    }

    fn token_ok() -> Value {
        msg(200, json!({ "user_token": TOKEN }))
    }

    fn token_zero() -> Value {
        msg(200, json!({ "user_token": "0".repeat(56) }))
    }

    fn track(id: u64, title: &str, artist: &str, len: u32, rich: bool) -> Value {
        json!({"track_id": id, "track_name": title, "artist_name": artist, "track_length": len,
               "track_isrc": "XX0000000001", "has_subtitles": 1, "has_richsync": u8::from(rich)})
    }

    fn macro_calls(track: Value, sub_len: u32) -> Value {
        msg(
            200,
            json!({"macro_calls": {
                "matcher.track.get": {"message": {"header": {"status_code": 200, "confidence": 1000}, "body": {"track": track}}},
                "track.subtitles.get": {"message": {"header": {"status_code": 200}, "body": {"subtitle_list": [
                    {"subtitle": {"subtitle_body": LRC, "subtitle_length": sub_len}}]}}},
                "track.lyrics.get": {"message": {"header": {"status_code": 200}, "body": {"lyrics": {"lyrics_id": 7, "lyrics_body": "line one\nline two"}}}}
            }}),
        )
    }

    fn song_macro() -> Value {
        macro_calls(track(1, "Song One", "Band", 201, false), 201)
    }

    fn decoy_macro() -> Value {
        macro_calls(
            json!({"track_id": 115_264_642, "track_name": "Other", "artist_name": "Someone"}),
            0,
        )
    }

    fn album_macro() -> Value {
        macro_calls(track(10, "Get Lucky", "Daft Punk", 369, true), 369)
    }

    fn search_list() -> Value {
        msg(
            200,
            json!({"track_list": [
                {"track": track(10, "Get Lucky", "Daft Punk", 369, true)},
                {"track": track(11, "Get Lucky - Live", "Daft Punk", 296, true)},
                {"track": track(12, "Get Lucky (Radio Edit)", "Daft Punk", 248, true)},
                {"track": track(12, "Get Lucky (Radio Edit)", "Daft Punk", 248, true)}
            ]}),
        )
    }

    fn richsync() -> Value {
        let body = json!([{"ts": 14.94, "te": 16.5, "x": "line one"}, {"ts": 17.0, "te": 19.0, "x": "line two"},
                          {"ts": 20.0, "te": 22.0, "x": "line three"}]);
        msg(
            200,
            json!({"richsync": {"richsync_body": body.to_string(), "richsync_length": 248}}),
        )
    }

    fn song() -> MxmQuery {
        MxmQuery {
            title: "Song One".into(),
            artist: "Band".into(),
            duration: Some(201.0),
        }
    }

    fn radio_edit() -> MxmQuery {
        MxmQuery {
            title: "Get Lucky (Radio Edit)".into(),
            artist: "Daft Punk".into(),
            duration: Some(248.0),
        }
    }

    fn with_len(q: MxmQuery, d: f64) -> MxmQuery {
        MxmQuery {
            duration: Some(d),
            ..q
        }
    }

    fn host(r: &Req) -> String {
        let u = url::Url::parse(&r.url).unwrap();
        u.host_str().unwrap().split('.').next().unwrap().to_string()
    }

    fn endpoint(r: &Req) -> &str {
        r.url.split('?').next().unwrap().rsplit('/').next().unwrap()
    }

    fn android(r: &Req) -> bool {
        r.param("app_id").as_deref() == Some("android-player-v1.0")
    }

    fn count(log: &Mutex<Vec<String>>, host: &str, ep: &str) -> usize {
        log.lock()
            .unwrap()
            .iter()
            .filter(|u| u.starts_with(&format!("https://{host}.")))
            .filter(|u| u.split('?').next().unwrap().ends_with(&format!("/{ep}")))
            .count()
    }

    fn mxm() -> Arc<Mxm> {
        Arc::new(Mxm::new(None))
    }

    fn not_found() -> super::super::http::fake::Out {
        jreply(200, msg(404, json!({})))
    }

    #[test]
    fn spots_decoys_and_tokens_that_cannot_work() {
        let d = decoy_macro();
        let c = &d["message"]["body"]["macro_calls"];
        let lyr = Some(&c["track.lyrics.get"]["message"]);
        assert!(is_decoy_match(
            Some(&c["matcher.track.get"]["message"]),
            lyr
        ));
        let mut real = song_macro();
        let c = &real["message"]["body"]["macro_calls"];
        assert!(!is_decoy_match(
            Some(&c["matcher.track.get"]["message"]),
            None
        ));
        real["message"]["body"]["macro_calls"]["track.lyrics.get"]["message"]["body"]["lyrics"]
            ["lyrics_body"] = json!("Wob gopini den\nTefe woxica fero");
        let c = &real["message"]["body"]["macro_calls"];
        let lyr = Some(&c["track.lyrics.get"]["message"]);
        assert!(is_decoy_match(
            Some(&c["matcher.track.get"]["message"]),
            lyr
        ));
        assert!(!token_looks_valid(&"0".repeat(56)));
        assert!(!token_looks_valid(""));
        assert!(token_looks_valid(TOKEN));
    }

    #[test]
    fn ranks_the_cut_of_the_same_length_first() {
        let list = search_list();
        let ranked = rank_versions(&radio_edit(), track_list(&list["message"]));
        assert_eq!(ranked[0].0["track_id"], 12);
        assert_eq!(
            ranked.iter().filter(|(t, _)| t["track_id"] == 12).count(),
            1
        );
        assert!(!ranked
            .iter()
            .any(|(t, _)| t["track_name"].as_str().unwrap().contains("Live")));
    }

    #[test]
    fn matches_a_full_credit_against_the_lead_artist() {
        let q = MxmQuery {
            title: "Get Lucky (Radio Edit)".into(),
            artist: "Daft Punk, Pharrell Williams & Nile Rodgers".into(),
            duration: Some(248.0),
        };
        let t = json!({"track_id": 1, "track_name": "Get Lucky", "artist_name": "Daft Punk", "track_length": 370});
        assert!(accept_track(&q, Some(&t)).0);
        let band = MxmQuery {
            title: "September".into(),
            artist: "Earth, Wind & Fire".into(),
            duration: Some(216.0),
        };
        let t = json!({"track_id": 2, "track_name": "September", "artist_name": "Earth, Wind & Fire", "track_length": 215});
        assert!(accept_track(&band, Some(&t)).0);
    }

    #[tokio::test]
    async fn talks_like_the_app_without_a_webview_origin() {
        let (http, log) = serve(|r| {
            assert_eq!(r.header("origin"), None);
            assert!(r.header("user-agent").unwrap().starts_with("Musixmatch/"));
            match endpoint(r) {
                "token.get" => jreply(200, token_ok()),
                "macro.subtitles.get" => jreply(200, song_macro()),
                _ => not_found(),
            }
        });
        let res = mxm().lyrics(http, song()).await.unwrap();
        assert_eq!(res.source, "ios-mobile subtitles");
        assert_eq!(res.synced.unwrap()[0], crate::lyrics::line(1.0, "line one"));
        assert!(log
            .lock()
            .unwrap()
            .iter()
            .all(|u| u.starts_with("https://apic-appmobile.musixmatch.com/")));
    }

    #[tokio::test(start_paused = true)]
    async fn gives_up_on_a_reply_that_never_arrives() {
        let (http, _) = serve(|_| later(60_000, reply(200, "{}")));
        let err = mxm().lyrics(http, song()).await.unwrap_err();
        assert!(err.message().contains("timed out"), "{}", err.message());
    }

    #[tokio::test]
    async fn finds_the_radio_edit_sync_when_the_matcher_returns_the_album_cut() {
        let (http, log) = serve(|r| match endpoint(r) {
            "token.get" => jreply(200, token_ok()),
            "macro.subtitles.get" => {
                assert_eq!(r.param("usertoken").as_deref(), Some(TOKEN));
                assert_eq!(r.param("app_id").as_deref(), Some("mac-ios-v2.0"));
                jreply(200, album_macro())
            }
            "track.search" => jreply(200, search_list()),
            "track.richsync.get" if r.param("track_id").as_deref() == Some("12") => {
                assert_eq!(r.param("f_richsync_length").as_deref(), Some("248"));
                jreply(200, richsync())
            }
            _ => not_found(),
        });
        let res = mxm().lyrics(http, radio_edit()).await.unwrap();
        assert_eq!(res.source, "ios-mobile richsync");
        assert_eq!(
            res.synced.unwrap()[0],
            crate::lyrics::line(14.94, "line one")
        );
        assert_eq!(count(&log, "apic-appmobile", "track.richsync.get"), 1);
    }

    #[tokio::test]
    async fn the_player_call_sends_the_cleaned_title_and_the_whole_credit() {
        let (http, _) = serve(|r| match endpoint(r) {
            "token.get" => jreply(200, token_ok()),
            "macro.subtitles.get" => {
                assert_eq!(
                    r.param("q_track").as_deref(),
                    Some("Get Lucky (Radio Edit)")
                );
                let artist = r.param("q_artist").unwrap();
                assert!(
                    artist == "Daft Punk, Pharrell Williams & Nile Rodgers"
                        || artist == "Daft Punk"
                );
                assert_eq!(r.param("q_duration").as_deref(), Some("248"));
                jreply(200, album_macro())
            }
            "track.search" => jreply(200, search_list()),
            "track.richsync.get" => jreply(200, richsync()),
            _ => not_found(),
        });
        let track = crate::lyrics::TrackIn {
            id: "getLuckyRadio".into(),
            title: "Get Lucky (Radio Edit - feat. Pharrell Williams and Nile Rodgers)".into(),
            artist: "Daft Punk, Pharrell Williams & Nile Rodgers".into(),
            duration_sec: Some(248.0),
        };
        let ctx = crate::lyrics::Ctx::test(http);
        let res = crate::lyrics::provider_lyrics(&ctx, &track, crate::lyrics::Provider::Musixmatch)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(res.provider, "Musixmatch");
        assert_eq!(res.via.as_deref(), Some("ios-mobile richsync"));
        assert!(res.text.is_none() && res.has_synced());
    }

    #[tokio::test]
    async fn keeps_the_token_between_lookups() {
        let (http, log) = serve(|r| match endpoint(r) {
            "token.get" => jreply(200, token_ok()),
            "macro.subtitles.get" => jreply(200, song_macro()),
            _ => not_found(),
        });
        let m = mxm();
        m.lyrics(http.clone(), song()).await.unwrap();
        let second = m.lyrics(http, with_len(song(), 200.0)).await.unwrap();
        assert!(second.synced.is_some());
        assert_eq!(count(&log, "apic-appmobile", "token.get"), 1);
        assert_eq!(count(&log, "apic-appmobile", "macro.subtitles.get"), 2);
    }

    #[tokio::test]
    async fn is_not_held_back_by_what_an_older_build_saved() {
        let m = mxm();
        m.with(|st| {
            st.saved.client = "desktop".into();
            st.saved.tokens.insert(
                "web-desktop-app-v1.0".into(),
                TokenEntry {
                    token: "0".repeat(56),
                    at: now_ms(),
                },
            );
        });
        let (http, _) = serve(|r| match endpoint(r) {
            "token.get" => jreply(200, token_ok()),
            "macro.subtitles.get" => jreply(200, song_macro()),
            _ => not_found(),
        });
        assert_eq!(
            m.lyrics(http, song()).await.unwrap().source,
            "ios-mobile subtitles"
        );
        let keys: Vec<String> = m.with(|st| st.saved.tokens.keys().cloned().collect());
        assert_eq!(keys, ["mac-ios-v2.0"]);
    }

    #[tokio::test]
    async fn gives_the_web_api_another_go_when_the_saved_pause_is_nonsense() {
        let m = mxm();
        m.with(|st| st.saved.web_down = now_ms() + 24 * 60 * 60 * 1000);
        let (http, _) = serve(|r| match host(r).as_str() {
            "apic" | "apic-appmobile" => jreply(200, token_zero()),
            _ => reply(503, ""),
        });
        let err = m.lyrics(http, radio_edit()).await.unwrap_err();
        assert!(err.message().contains("web API"));
    }

    #[tokio::test]
    async fn answers_a_repeated_question_without_another_request() {
        let (http, log) = serve(|r| match endpoint(r) {
            "token.get" => jreply(200, token_ok()),
            "macro.subtitles.get" => jreply(200, song_macro()),
            _ => not_found(),
        });
        let m = mxm();
        let (a, b) = tokio::join!(
            m.lyrics(http.clone(), song()),
            m.lyrics(http.clone(), song())
        );
        m.lyrics(http, song()).await.unwrap();
        assert_eq!(a.unwrap(), b.unwrap());
        assert_eq!(count(&log, "apic-appmobile", "macro.subtitles.get"), 1);
    }

    #[tokio::test]
    async fn uses_the_other_host_with_the_same_token_when_the_first_is_down() {
        let (http, log) = serve(|r| match (host(r).as_str(), endpoint(r)) {
            ("apic-appmobile", "token.get") => jreply(200, token_ok()),
            ("apic-appmobile", "macro.subtitles.get") => reply(502, "bad gateway"),
            ("apic", "macro.subtitles.get") => {
                assert_eq!(r.param("usertoken").as_deref(), Some(TOKEN));
                jreply(200, song_macro())
            }
            _ => not_found(),
        });
        let m = mxm();
        assert_eq!(
            m.lyrics(http.clone(), song()).await.unwrap().source,
            "ios subtitles"
        );
        assert_eq!(count(&log, "apic", "token.get"), 0);
        log.lock().unwrap().clear();
        m.lyrics(http, with_len(song(), 200.0)).await.unwrap();
        assert_eq!(count(&log, "apic-appmobile", "macro.subtitles.get"), 0);
    }

    #[tokio::test]
    async fn gets_a_new_token_when_the_answer_is_the_decoy() {
        let issued = Arc::new(AtomicUsize::new(0));
        let n = issued.clone();
        let (http, _) = serve(move |r| match endpoint(r) {
            "token.get" => {
                let i = n.fetch_add(1, Ordering::SeqCst) + 1;
                jreply(
                    200,
                    msg(200, json!({ "user_token": format!("{i}{TOKEN}") })),
                )
            }
            "macro.subtitles.get" if r.param("usertoken") == Some(format!("1{TOKEN}")) => {
                jreply(200, decoy_macro())
            }
            "macro.subtitles.get" => jreply(200, song_macro()),
            _ => not_found(),
        });
        let m = mxm();
        let res = m.lyrics(http, song()).await.unwrap();
        assert_eq!(res.synced.unwrap()[0].text, "line one");
        assert_eq!(issued.load(Ordering::SeqCst), 2);
        let stored = m.with(|st| st.saved.tokens["mac-ios-v2.0"].token.clone());
        assert_eq!(stored, format!("2{TOKEN}"));
    }

    #[tokio::test]
    async fn moves_to_the_android_app_when_ios_keeps_getting_the_decoy() {
        let (http, _) = serve(|r| match endpoint(r) {
            "token.get" => jreply(200, token_ok()),
            "macro.subtitles.get" if android(r) => jreply(200, song_macro()),
            "macro.subtitles.get" => jreply(200, decoy_macro()),
            _ => not_found(),
        });
        let m = mxm();
        assert_eq!(
            m.lyrics(http, song()).await.unwrap().source,
            "android subtitles"
        );
        assert_eq!(m.with(|st| st.saved.client.clone()), "android");
    }

    #[tokio::test]
    async fn sits_out_a_captcha_then_tries_the_same_app_again() {
        let captcha = Arc::new(AtomicBool::new(true));
        let flag = captcha.clone();
        let (http, log) = serve(move |r| match endpoint(r) {
            "token.get" if !android(r) && flag.load(Ordering::SeqCst) => jreply(
                200,
                json!({"message": {"header": {"status_code": 401, "hint": "captcha"}}}),
            ),
            "token.get" => jreply(200, token_ok()),
            "macro.subtitles.get" => jreply(200, song_macro()),
            _ => not_found(),
        });
        let ios_tokens = || {
            log.lock()
                .unwrap()
                .iter()
                .filter(|u| u.contains("/token.get?") && !u.contains("android-player"))
                .count()
        };
        let m = mxm();
        assert_eq!(
            m.lyrics(http.clone(), song()).await.unwrap().source,
            "android subtitles"
        );
        m.with(|st| st.saved.client.clear());
        m.lyrics(http.clone(), with_len(song(), 200.0))
            .await
            .unwrap();
        assert_eq!(ios_tokens(), 1);
        captcha.store(false, Ordering::SeqCst);
        // upływ dwóch minut przerwy po captchy
        m.with(|st| {
            st.saved.client.clear();
            st.cooldowns.clear();
        });
        let later = m.lyrics(http, with_len(song(), 202.0)).await.unwrap();
        assert_eq!(later.source, "ios-mobile subtitles");
        assert_eq!(ios_tokens(), 2);
    }

    #[tokio::test]
    async fn renews_the_token_once_when_the_api_says_renew() {
        let m = mxm();
        m.with(|st| {
            st.saved.tokens.insert(
                IOS.id.into(),
                TokenEntry {
                    token: format!("old{TOKEN}"),
                    at: now_ms(),
                },
            )
        });
        let (http, log) = serve(|r| match endpoint(r) {
            "token.get" => jreply(200, token_ok()),
            "macro.subtitles.get" if r.param("usertoken").as_deref() == Some(TOKEN) => {
                jreply(200, song_macro())
            }
            "macro.subtitles.get" => jreply(
                200,
                json!({"message": {"header": {"status_code": 401, "hint": "renew"}}}),
            ),
            _ => not_found(),
        });
        assert_eq!(
            m.lyrics(http, song()).await.unwrap().source,
            "ios-mobile subtitles"
        );
        assert_eq!(count(&log, "apic-appmobile", "token.get"), 1);
        assert_eq!(count(&log, "apic-appmobile", "macro.subtitles.get"), 2);
    }

    #[tokio::test]
    async fn never_accepts_a_wrong_song_from_the_matcher() {
        let (http, log) = serve(|r| match endpoint(r) {
            "token.get" => jreply(200, token_ok()),
            "macro.subtitles.get" => jreply(200, song_macro()),
            "track.search" => jreply(200, msg(200, json!({"track_list": []}))),
            _ => not_found(),
        });
        let err = mxm().lyrics(http, radio_edit()).await.unwrap_err();
        assert_eq!(
            err,
            Miss("No matching track in the Musixmatch catalog".into())
        );
        assert!(log
            .lock()
            .unwrap()
            .iter()
            .all(|u| u.starts_with("https://apic-appmobile.")));
    }

    #[test]
    fn signs_like_the_site() {
        let url = "https://www.musixmatch.com/ws/1.1/track.search?app_id=web-desktop-app-v1.0&format=json&q_track=Get%20Lucky&q_artist=Daft+Punk";
        // 2026-11-10T12:00:00Z
        let signed = sign_url(url, "fixture-secret-123", 1_794_312_000_000);
        let u = url::Url::parse(&signed).unwrap();
        let param = |k: &str| {
            u.query_pairs()
                .find(|(n, _)| n == k)
                .map(|(_, v)| v.into_owned())
        };
        assert_eq!(
            param("signature").as_deref(),
            Some("MM8jJJupN/p7VDgjb0gVjGg9JOGLdheipFa3wbHPR50=")
        );
        assert_eq!(param("signature_protocol").as_deref(), Some("sha256"));
        assert!(signed.contains("q_track=Get+Lucky"));
    }

    #[test]
    fn reads_the_build_id_and_orders_the_bundles() {
        let html = r#"<script src="https://s.mxmcdn.net/mxm-com/prod/1.43.0/_next/static/chunks/0a3swv2oz8k_v.js"></script><script src="/_next/static/chunks/pages/_app-1.js"></script>"#;
        assert_eq!(build_id(html), "1.43.0");
        let urls = collect_bundle_urls(html);
        assert_eq!(
            urls[0],
            "https://www.musixmatch.com/_next/static/chunks/pages/_app-1.js"
        );
        assert_eq!(urls.len(), 2);
    }

    #[tokio::test]
    async fn the_web_api_is_the_last_resort_and_caches_the_secret_per_build() {
        let secret = "fixture-secret-123";
        let payload: String = base64::engine::general_purpose::STANDARD
            .encode(secret)
            .chars()
            .rev()
            .collect();
        let html = concat!(
            r#"<script src="https://s.mxmcdn.net/mxm-com/prod/1.43.0/_next/static/chunks/aaa.js"></script>"#,
            r#"<script src="https://s.mxmcdn.net/mxm-com/prod/1.43.0/_next/static/chunks/bbb.js"></script>"#,
            r#"<script src="https://evil.example/_app-x.js"></script>"#
        );
        let (http, log) = serve(move |r| {
            let path = url::Url::parse(&r.url).unwrap().path().to_string();
            match host(r).as_str() {
                "apic" | "apic-appmobile" => return jreply(200, token_zero()),
                "evil" => panic!("bundle from a foreign host"),
                _ => {}
            }
            if path == "/search" {
                return reply(200, html);
            }
            if path.ends_with("/aaa.js") {
                return reply(200, "var x=1;");
            }
            if path.ends_with("/bbb.js") {
                let js = format!(
                    r#"u=i.Buffer.from("{payload}".split("").reverse().join(""),"base64")"#
                );
                return reply(200, &js);
            }
            assert!(r.param("signature").is_some());
            match endpoint(r) {
                "track.search" => jreply(200, search_list()),
                "track.richsync.get" => jreply(200, richsync()),
                _ => not_found(),
            }
        });
        let m = mxm();
        let res = m.lyrics(http.clone(), radio_edit()).await.unwrap();
        assert_eq!(res.source, "web richsync");
        assert_eq!(res.synced.unwrap()[0].text, "line one");
        let saved = m.with(|st| st.saved.secret.clone()).unwrap();
        assert_eq!(
            (saved.secret.as_str(), saved.build.as_str()),
            (secret, "1.43.0")
        );
        assert!(saved.chunk.ends_with("bbb.js"));
        log.lock().unwrap().clear();
        m.lyrics(http, with_len(radio_edit(), 247.0)).await.unwrap();
        assert!(!log.lock().unwrap().iter().any(|u| u.ends_with(".js")));
    }

    #[tokio::test]
    async fn reports_both_sides_then_leaves_the_web_api_alone_after_two_failures() {
        let (http, log) = serve(|r| match host(r).as_str() {
            "apic" | "apic-appmobile" => jreply(200, token_zero()),
            _ => reply(503, ""),
        });
        let m = mxm();
        let first = m.lyrics(http.clone(), radio_edit()).await.unwrap_err();
        let first = first.message();
        assert!(
            first.starts_with("app API: token.get failed (restricted token)"),
            "{first}"
        );
        assert!(first.ends_with("; web API: Musixmatch site HTTP 503"));
        let second = m.lyrics(http.clone(), radio_edit()).await.unwrap_err();
        assert!(second
            .message()
            .ends_with("; web API: Musixmatch site HTTP 503"));
        log.lock().unwrap().clear();
        let third = m.lyrics(http, radio_edit()).await.unwrap_err();
        assert!(third.message().starts_with("token.get failed"));
        assert!(!log
            .lock()
            .unwrap()
            .iter()
            .any(|u| u.starts_with("https://www.")));
    }

    #[test]
    fn state_round_trips_through_the_encrypted_file() {
        let dir = std::env::temp_dir().join(format!("zenith-mxm-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("musixmatch.bin");
        let m = Mxm::new(Some(path.clone()));
        m.store_token(&IOS, Some(TOKEN));
        m.remember_client(&CLIENTS[2]);
        let again = Mxm::new(Some(path));
        assert_eq!(again.stored_token(&IOS).as_deref(), Some(TOKEN));
        assert_eq!(again.client_order()[0].id, "android");
        std::fs::remove_dir_all(dir).ok();
    }
}
