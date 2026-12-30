use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use regex::Regex;
use serde::de::{DeserializeSeed, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::auth_store::Identity;
use crate::lyrics::http::{Http, Reply};
use crate::lyrics::matching::{artist_similarity, title_similarity};
use crate::lyrics::{truthy, Lang};
use crate::scrobble_clean::credited_artist;

pub mod channels;
pub mod cover;
pub mod credits;
mod pages;
mod parse;
pub mod releases;
mod search;
pub mod song_by_description;
pub mod uploads;

use parse::{
    about_text, account_profile, arr, artist_header, artist_names, artist_photo, chart_countries,
    continuation_token, correction, created_playlist_id, episode_about, extract_all_tracks,
    find_renderer, greyed_count, header_covers, home_chips, like_status, list_info, mood_groups,
    page_library, parse_shelves, playlist_entries, playlist_head, playlist_root, radio_chips,
    related_browse_id, says_logged_in, says_logged_out, search_chips, song_credits,
    suggested_songs, suggestions, suggestions_token, taste_picks, AccountProfile, ArtistHeader,
    Chip, Correction, Credits, Labels, ListInfo, MoodGroup, PlaylistEntry, PlaylistHead, RadioChip,
    Section, TastePick, Track, UPLOADED_ALBUM,
};

pub use pages::*;
pub(crate) use parse::is_video_id;
pub use parse::UPLOADED_TYPE;
pub use parse::{is_generated_mix_id, to_plain_playlist_id};
pub use search::{
    find_on_youtube_native, near_search, search_filter_native, search_page_native,
    suggestions_native, video_twin_native,
};
pub(crate) use search::{other_versions_native, similarity, song_by, song_twin_native};
pub use uploads::{uploads_native, uploads_stop};

const ORIGIN: &str = "https://music.youtube.com";
const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
const SESSION_EXPIRED: &str = "session expired";
const ACTIONS: [&str; 10] = [
    "playlist/create",
    "playlist/delete",
    "browse/edit_playlist",
    "like/like",
    "like/dislike",
    "like/removelike",
    "subscription/subscribe",
    "subscription/unsubscribe",
    "feedback",
    "music/delete_privately_owned_entity",
];

pub(crate) struct Ctx {
    http: Http,
    lang: Lang,
    cookie: String,
    client_version: String,
    api_key: String,
    who: Identity,
}

impl Ctx {
    fn with_cookie(lang: &str, cookie: String) -> Result<Ctx, String> {
        crate::ytm_api::hydrate_innertube();
        let cfg = crate::ytm_api::current_innertube();
        Ok(Ctx {
            http: Http::api().ok_or("HTTP client unavailable")?,
            lang: Lang::of(lang),
            cookie,
            client_version: cfg.client_version,
            api_key: cfg.api_key,
            who: crate::auth_store::identity(),
        })
    }

    fn authorization(&self) -> String {
        crate::ytm_api::sapisid_authorization(&self.cookie, ORIGIN, crate::now_secs())
    }
}

static RESTRICTED: AtomicBool = AtomicBool::new(false);

pub(crate) fn restricted() -> bool {
    RESTRICTED.load(Ordering::Relaxed)
}

pub(crate) fn restore_restricted() {
    RESTRICTED.store(
        crate::prefs::plugin_on("restricted-mode"),
        Ordering::Relaxed,
    );
}

pub fn set_restricted_native(on: bool) -> bool {
    let changed = RESTRICTED.swap(on, Ordering::Relaxed) != on;
    if changed {
        crate::stream::clear_stream_cache();
    }
    changed
}

pub(crate) fn context(client: Value) -> Value {
    context_for(client, restricted())
}

fn context_for(client: Value, safe: bool) -> Value {
    if safe {
        json!({ "client": client, "user": { "enableSafetyMode": true } })
    } else {
        json!({ "client": client })
    }
}

fn request(ctx: &Ctx, fields: Value) -> Value {
    let mut body = json!({ "context": context(json!({
        "clientName": "WEB_REMIX",
        "clientVersion": ctx.client_version,
        "hl": ctx.lang.hl,
        "gl": crate::region::content(ctx.lang.gl),
    })) });
    if let (Some(b), Value::Object(f)) = (body.as_object_mut(), fields) {
        b.extend(f);
    }
    body
}

async fn post(ctx: &Ctx, action: &str, body: &Value, secs: u64) -> Result<Reply, String> {
    let key = early_key(ctx, action, body);
    let ready = {
        let mut sent = early();
        sent.iter()
            .position(|e| e.key == key)
            .map(|i| sent.swap_remove(i))
    };
    if let Some(e) = ready.filter(|e| e.at.elapsed() < EARLY_FOR) {
        if let Some(reply) = e.task.await.ok().and_then(Result::ok).filter(Reply::ok) {
            return Ok(reply);
        }
    }
    post_masked(ctx, action, body, secs, None).await
}

struct Early {
    action: &'static str,
    key: String,
    at: Instant,
    task: tokio::task::JoinHandle<Result<Reply, String>>,
}

static EARLY: Mutex<Vec<Early>> = Mutex::new(Vec::new());
const EARLY_FOR: Duration = Duration::from_secs(20);

fn early() -> std::sync::MutexGuard<'static, Vec<Early>> {
    EARLY.lock().unwrap_or_else(|p| p.into_inner())
}

fn early_key(ctx: &Ctx, action: &str, body: &Value) -> String {
    format!("{}{:?}\n{action}{body}", ctx.cookie, ctx.who.headers())
}

fn ask_early(action: &'static str, fields: Vec<Value>, sure: bool) {
    let mut sent = Vec::new();
    for f in fields {
        let Ok((ctx, _)) = pages::native() else {
            return;
        };
        let body = request(&ctx, f);
        let key = early_key(&ctx, action, &body);
        if early()
            .iter()
            .any(|e| e.key == key && e.at.elapsed() < EARLY_FOR)
        {
            return;
        }
        let task = crate::rt::spawn(async move {
            if !sure && !crate::quality::may_guess().await {
                return Err("metered".into());
            }
            post_masked(&ctx, action, &body, 14, None).await
        });
        sent.push(Early {
            action,
            key,
            at: Instant::now(),
            task,
        });
    }
    let mut all = early();
    all.retain(|e| {
        let other = e.action != action;
        if !other {
            e.task.abort();
        }
        other
    });
    all.extend(sent);
    drop(all);
    crate::rt::spawn(async {
        tokio::time::sleep(EARLY_FOR).await;
        early().retain(|e| e.at.elapsed() < EARLY_FOR);
    });
}

pub fn is_page_id(id: &str) -> bool {
    let page = parse::to_playlist_browse_id(id);
    !is_video_id(id)
        && !id.contains(':')
        && ["VL", "UC", "MPRE", "MPSP"]
            .iter()
            .any(|p| page.starts_with(p))
}

pub fn near_page(id: &str, sure: bool) {
    if !sure
        && ["artist", "list"]
            .iter()
            .any(|k| crate::offline_pages::has(&format!("{k}:{id}")))
    {
        return;
    }
    ask_early(
        "browse",
        vec![json!({ "browseId": parse::to_playlist_browse_id(id) })],
        sure,
    );
}

async fn post_masked(
    ctx: &Ctx,
    action: &str,
    body: &Value,
    secs: u64,
    fields: Option<&str>,
) -> Result<Reply, String> {
    let url = format!(
        "https://music.youtube.com/youtubei/v1/{action}?prettyPrint=false&key={}",
        ctx.api_key
    );
    let accept = ctx.lang.accept_language();
    let auth = ctx.authorization();
    let who = ctx.who.headers();
    let mut headers = vec![
        ("Content-Type", "application/json"),
        ("Origin", ORIGIN),
        ("X-Origin", ORIGIN),
        ("User-Agent", UA),
        ("Accept", "*/*"),
        ("Accept-Language", accept.as_str()),
    ];
    headers.extend(fields.map(|f| ("X-Goog-FieldMask", f)));
    if !auth.is_empty() {
        headers.extend([
            ("Cookie", ctx.cookie.as_str()),
            ("Authorization", auth.as_str()),
        ]);
        headers.extend(who.iter().map(|(k, v)| (*k, v.as_str())));
    }
    let send = ctx.http.post(&url, &headers, body.to_string());
    tokio::time::timeout(Duration::from_secs(secs), send)
        .await
        .map_err(|_| format!("{action} timed out"))?
}

fn parse_json(reply: &Reply) -> Result<Value, String> {
    let mut de = serde_json::Deserializer::from_str(&reply.body);
    let v = Slim.deserialize(&mut de).map_err(|e| e.to_string())?;
    de.end().map_err(|e| e.to_string())?;
    Ok(v)
}

struct Slim;

const UNREAD: [&str; 4] = [
    "trackingParams",
    "clickTrackingParams",
    "queueAddEndpoint",
    "modalEndpoint",
];

impl<'de> DeserializeSeed<'de> for Slim {
    type Value = Value;
    fn deserialize<D: serde::Deserializer<'de>>(self, d: D) -> Result<Value, D::Error> {
        d.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Slim {
    type Value = Value;
    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("JSON")
    }
    fn visit_unit<E>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }
    fn visit_bool<E>(self, v: bool) -> Result<Value, E> {
        Ok(v.into())
    }
    fn visit_i64<E>(self, v: i64) -> Result<Value, E> {
        Ok(v.into())
    }
    fn visit_u64<E>(self, v: u64) -> Result<Value, E> {
        Ok(v.into())
    }
    fn visit_f64<E>(self, v: f64) -> Result<Value, E> {
        Ok(v.into())
    }
    fn visit_str<E>(self, v: &str) -> Result<Value, E> {
        Ok(v.into())
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> Result<Value, A::Error> {
        let mut out = Vec::new();
        while let Some(v) = a.next_element_seed(Slim)? {
            out.push(v);
        }
        Ok(Value::Array(out))
    }
    fn visit_map<A: MapAccess<'de>>(self, mut a: A) -> Result<Value, A::Error> {
        let mut out = serde_json::Map::new();
        while let Some(k) = a.next_key::<String>()? {
            if UNREAD.contains(&k.as_str()) {
                a.next_value::<IgnoredAny>()?;
            } else {
                out.insert(k, a.next_value_seed(Slim)?);
            }
        }
        Ok(Value::Object(out))
    }
}

async fn post_json(ctx: &Ctx, action: &str, fields: Value, secs: u64) -> Result<Value, String> {
    let reply = post(ctx, action, &request(ctx, fields), secs).await?;
    if !reply.ok() {
        return Err(format!("{action} HTTP {}", reply.status));
    }
    parse_json(&reply)
}

async fn api_json(ctx: &Ctx, action: &str, fields: Value, secs: u64) -> Result<Value, String> {
    let data = post_json(ctx, action, fields, secs).await?;
    if truthy(data.get("error")) {
        let msg = data["error"]["message"].as_str().filter(|m| !m.is_empty());
        return Err(format!("{action}: {}", msg.unwrap_or("api error")));
    }
    Ok(data)
}

async fn browse(ctx: &Ctx, fields: Value, visitor: Option<&str>) -> Result<Value, String> {
    let mut body = request(ctx, fields);
    if let Some(v) = visitor.filter(|v| !v.is_empty()) {
        body["context"]["client"]["visitorData"] = json!(v);
    }
    let reply = match post(ctx, "browse", &body, 14).await {
        Ok(r) => r,
        Err(e) if e.ends_with("timed out") => return Err(e),
        Err(e) => {
            crate::diag::warn(format!("[ytm_browse] send failed, retrying once: {e}"));
            tokio::time::sleep(Duration::from_millis(800)).await;
            post(ctx, "browse", &body, 14).await?
        }
    };
    if !reply.ok() {
        let head: String = reply.body.chars().take(240).collect();
        return Err(format!("HTTP {}: {head}", reply.status));
    }
    let data = parse_json(&reply)?;
    if truthy(data.get("error")) {
        return Err(format!("ytm error: {}", data["error"]));
    }
    Ok(data)
}

#[derive(Serialize, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct BrowsePage {
    sections: Vec<Section>,
    next: Option<String>,
    visitor: Option<String>,
    chips: Vec<Chip>,
    header: Option<ArtistHeader>,
    countries: Vec<String>,
    country: Option<String>,
}

async fn browse_page(
    ctx: &Ctx,
    l: &Labels,
    browse_id: Option<String>,
    params: Option<String>,
    continuation: Option<String>,
    visitor: Option<String>,
) -> Result<BrowsePage, String> {
    let fields = match continuation {
        Some(token) => json!({ "continuation": token }),
        None => {
            let id = browse_id.unwrap_or_default();
            let mut f = json!({ "browseId": id });
            let params = params.filter(|p| !p.trim().is_empty());
            if id == "FEmusic_charts" {
                let country = params.unwrap_or_else(|| crate::region::content(ctx.lang.gl).into());
                f["formData"] = json!({ "selectedValues": [country] });
            } else if let Some(p) = params {
                f["params"] = json!(p);
            }
            f
        }
    };
    let data = browse(ctx, fields, visitor.as_deref()).await?;
    Ok(page_of(&data, l))
}

fn page_of(data: &Value, l: &Labels) -> BrowsePage {
    let (countries, country) = chart_countries(data);
    BrowsePage {
        countries,
        country,
        sections: parse_shelves(data, l),
        next: continuation_token(data),
        visitor: data["responseContext"]["visitorData"]
            .as_str()
            .map(String::from),
        chips: home_chips(data),
        header: artist_header(data),
    }
}

pub fn native_lang() -> String {
    crate::i18n::chosen()
}

pub fn native_signed_in() -> bool {
    let cookie = crate::ytm_api::resolve_cookies_public();
    !crate::ytm_api::sapisid_authorization(&cookie, ORIGIN, 0).is_empty()
}

pub async fn browse_native(
    browse_id: Option<String>,
    params: Option<String>,
    continuation: Option<String>,
    visitor: Option<String>,
) -> Result<Value, String> {
    let lang = native_lang();
    let ctx = Ctx::with_cookie(&lang, crate::ytm_api::resolve_cookies_public())?;
    let labels = Labels::of(&lang);
    let page = browse_page(&ctx, &labels, browse_id, params, continuation, visitor).await?;
    serde_json::to_value(page).map_err(|e| e.to_string())
}

async fn mood_groups_of(ctx: &Ctx) -> Result<Vec<MoodGroup>, String> {
    let page = json!({ "browseId": "FEmusic_moods_and_genres" });
    Ok(mood_groups(&browse(ctx, page, None).await?))
}

#[derive(Serialize, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistPage {
    tracks: Vec<Track>,
    greyed: usize,
    next: Option<String>,
    empty: bool,
    album_artist: String,
    title: String,
    playlist_id: Option<String>,
    saved: Option<bool>,
    suggest: Option<String>,
    covers: Option<Value>,
    info: ListInfo,
}

async fn playlist_page(
    ctx: &Ctx,
    l: &Labels,
    browse_id: &str,
    continuation: Option<String>,
) -> Result<PlaylistPage, String> {
    if let Some(token) = continuation {
        let data = post_json(ctx, "browse", json!({ "continuation": token }), 14).await?;
        return Ok(PlaylistPage {
            tracks: extract_all_tracks(&data, l),
            greyed: greyed_count(&data),
            next: continuation_token(&data),
            ..Default::default()
        });
    }
    let secs = if is_generated_mix_id(browse_id) {
        15
    } else {
        20
    };
    let data = post_json(ctx, "browse", json!({ "browseId": browse_id }), secs).await?;
    if truthy(data.get("error")) || !truthy(data.get("contents")) {
        return Err("playlist without contents".into());
    }
    let Some(root) = playlist_root(&data, browse_id) else {
        return Ok(PlaylistPage {
            empty: true,
            ..Default::default()
        });
    };
    let PlaylistHead {
        title, description, ..
    } = playlist_head(&data);
    let album_artist = if browse_id.starts_with("MPRE") {
        find_renderer(&data, "musicResponsiveHeaderRenderer")
            .map(|h| artist_names(arr(&h["straplineTextOne"]["runs"])))
            .unwrap_or_default()
    } else if browse_id.starts_with("MPSP") {
        title.clone()
    } else if browse_id.starts_with(UPLOADED_ALBUM) {
        let runs =
            find_renderer(&data, "musicDetailHeaderRenderer").map(|h| &h["subtitle"]["runs"]);
        let linked = |r: &&Value| r["navigationEndpoint"].is_object();
        let names = runs.map_or(&[][..], arr).iter().find(linked);
        names.map_or_else(String::new, |r| artist_names(std::slice::from_ref(r)))
    } else {
        String::new()
    };
    let (playlist_id, saved) = page_library(&data, browse_id);
    Ok(PlaylistPage {
        playlist_id,
        saved,
        suggest: suggestions_token(&data),
        info: ListInfo {
            about: description,
            ..list_info(&data, l)
        },
        covers: header_covers(&data).filter(|_| browse_id.starts_with("MPRE")),
        tracks: extract_all_tracks(root, l),
        greyed: greyed_count(root),
        next: continuation_token(root),
        empty: false,
        album_artist,
        title,
    })
}

fn resolvable_path(p: &str) -> bool {
    p.len() <= 200
        && p.starts_with('/')
        && !p.starts_with("//")
        && p.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"@._-/%".contains(&b))
}

fn resolved_browse_id(data: &Value) -> Option<String> {
    data.pointer("/endpoint/browseEndpoint/browseId")
        .and_then(Value::as_str)
        .map(str::to_string)
}

async fn resolve_url(ctx: &Ctx, path: &str) -> Result<Option<String>, String> {
    if !resolvable_path(path) {
        return Err("bad path".into());
    }
    let url = format!("https://music.youtube.com{path}");
    let data = api_json(ctx, "navigation/resolve_url", json!({ "url": url }), 10).await?;
    Ok(resolved_browse_id(&data))
}

#[derive(Serialize)]
pub struct SuggestedPage {
    tracks: Vec<Track>,
    next: Option<String>,
}

async fn suggested_page(ctx: &Ctx, l: &Labels, token: String) -> Result<SuggestedPage, String> {
    let data = post_json(ctx, "browse", json!({ "continuation": token }), 14).await?;
    let (tracks, next) = suggested_songs(&data, l);
    Ok(SuggestedPage { tracks, next })
}

#[derive(Serialize)]
pub struct DetailsPage {
    #[serde(flatten)]
    head: PlaylistHead,
    entries: Vec<PlaylistEntry>,
    next: Option<String>,
}

async fn details_page(
    ctx: &Ctx,
    browse_id: Option<String>,
    continuation: Option<String>,
) -> Result<DetailsPage, String> {
    let fields = match continuation {
        Some(token) => json!({ "continuation": token }),
        None => json!({ "browseId": browse_id.unwrap_or_default() }),
    };
    let data = post_json(ctx, "browse", fields, 14).await?;
    Ok(DetailsPage {
        head: playlist_head(&data),
        entries: playlist_entries(&data),
        next: continuation_token(&data),
    })
}

async fn episode_about_of(ctx: &Ctx, video_id: &str) -> Result<String, String> {
    if !is_video_id(video_id) {
        return Err("bad id".into());
    }
    let page = json!({ "browseId": format!("MPED{video_id}") });
    Ok(episode_about(&post_json(ctx, "browse", page, 14).await?))
}

async fn credits_of(ctx: &Ctx, video_id: &str) -> Result<Vec<Credits>, String> {
    if !is_video_id(video_id) {
        return Err("bad id".into());
    }
    let page = json!({ "browseId": format!("MPTC{video_id}") });
    Ok(song_credits(&post_json(ctx, "browse", page, 14).await?))
}

async fn taste(ctx: &Ctx) -> Result<Vec<TastePick>, String> {
    let page = json!({ "browseId": "FEmusic_tastebuilder" });
    Ok(taste_picks(&post_json(ctx, "browse", page, 14).await?))
}

async fn taste_save(ctx: &Ctx, shown: Vec<String>, picked: Vec<String>) -> Result<(), String> {
    if ctx.authorization().is_empty() {
        return Err(SESSION_EXPIRED.into());
    }
    let form = json!({ "impressionValues": shown, "selectedValues": picked });
    let page = json!({ "browseId": "FEmusic_home", "formData": form });
    post_json(ctx, "browse", page, 14).await.map(drop)
}

#[derive(Serialize, Default, Debug)]
pub struct NextQueue {
    tracks: Vec<Track>,
    chips: Vec<RadioChip>,
}

async fn next_queue(
    ctx: &Ctx,
    l: &Labels,
    video_id: Option<String>,
    playlist_id: String,
    params: Option<String>,
) -> Result<NextQueue, String> {
    let mut fields = json!({});
    if let Some(v) = video_id {
        fields["videoId"] = json!(v);
    }
    fields["playlistId"] = json!(playlist_id);
    if let Some(p) = params {
        fields["params"] = json!(p);
    }
    fields["enablePersistentPlaylistPanel"] = json!(true);
    fields["isAudioOnly"] = json!(true);
    let reply = post(ctx, "next", &request(ctx, fields), 15).await?;
    if !reply.ok() {
        return Err(format!("next: HTTP {}", reply.status));
    }
    let data = parse_json(&reply)?;
    Ok(NextQueue {
        tracks: extract_all_tracks(&data, l),
        chips: radio_chips(&data),
    })
}

fn like_seed(mut tracks: Vec<Track>, seed: &str) -> Vec<Track> {
    let first = tracks.iter().find(|t| t.id == seed).or(tracks.first());
    if first.is_some_and(|t| !t.not_song) {
        tracks.retain(|t| !t.not_song);
    }
    tracks
}

pub(crate) async fn radio_for(seed: &str, cfg: &Value) -> Result<Vec<Value>, String> {
    let lang = cfg["lang"].as_str().unwrap_or("en");
    let Ok(ctx) = Ctx::with_cookie(lang, crate::ytm_api::resolve_cookies_public()) else {
        return Ok(Vec::new());
    };
    let tune = &cfg["tune"];
    let (playlist, params) = match tune["playlistId"].as_str().filter(|p| !p.is_empty()) {
        Some(p) => (p.to_string(), tune["params"].as_str().map(str::to_string)),
        None => (format!("RDAMVM{seed}"), Some("wAEB".to_string())),
    };
    let tracks = next_queue(&ctx, &Labels::of(lang), Some(seed.into()), playlist, params)
        .await?
        .tracks;
    Ok(like_seed(tracks, seed)
        .into_iter()
        .filter(|t| t.kind == "track" && t.id != seed)
        .filter_map(|t| serde_json::to_value(t).ok())
        .collect())
}

pub(crate) async fn songs_like(seed: &str, cfg: &Value) -> Result<Vec<Value>, String> {
    let lang = cfg["lang"].as_str().unwrap_or("en");
    let Ok(ctx) = Ctx::with_cookie(lang, crate::ytm_api::resolve_cookies_public()) else {
        return Ok(Vec::new());
    };
    let page = related(&ctx, &Labels::of(lang), seed).await?;
    let songs = page.sections.into_iter().flat_map(|s| s.items);
    Ok(songs
        .filter(|t| t.kind == "track" && t.id != seed)
        .filter_map(|t| serde_json::to_value(t).ok())
        .collect())
}

const SONGS_PARAMS: &str = "EgWKAQIIAWoKEAMQBBAJEAoQBQ==";

#[derive(Deserialize)]
pub struct Song {
    id: String,
    title: String,
    artist: String,
}

fn clean_version(title: &str) -> bool {
    static RE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)[(\[–-][^)\]]*(?-u:\b)clean(?-u:\b)").unwrap());
    RE.is_match(title)
}

async fn is_explicit(ctx: &Ctx, s: &Song) -> Result<bool, String> {
    if clean_version(&s.title) {
        return Ok(false);
    }
    let artist = credited_artist(&s.artist);
    let query = format!("{} {artist}", s.title);
    let params = Some(SONGS_PARAMS.to_string());
    let page = search(ctx, &Labels::default(), Some(query), params, None).await?;
    let rows = || page.sections.iter().flat_map(|x| &x.items);
    let closest = || {
        rows()
            .filter(|t| artist_similarity(artist, credited_artist(&t.artist)) >= 4)
            .map(|t| (title_similarity(&s.title, &t.title), t))
            .filter(|(score, _)| *score >= 4)
            .min_by_key(|(score, _)| -score)
            .map(|(_, t)| t)
    };
    let hit = rows().find(|t| t.id == s.id).or_else(closest);
    Ok(hit.is_some_and(|t| t.explicit))
}

async fn explicit_among(ctx: &Ctx, songs: Vec<Song>) -> (Vec<String>, bool) {
    static KNOWN: Mutex<BTreeMap<String, bool>> = Mutex::new(BTreeMap::new());
    let known = || KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    let asked: Vec<Option<(String, bool)>> = futures_util::stream::iter(songs)
        .map(|s| async move {
            let cached = known().get(&s.id).copied();
            let explicit = match cached {
                Some(v) => v,
                None => {
                    let v = is_explicit(ctx, &s).await.ok()?;
                    known().insert(s.id.clone(), v);
                    v
                }
            };
            Some((s.id, explicit))
        })
        .buffered(6)
        .collect()
        .await;
    let complete = asked.iter().all(Option::is_some);
    let bad = asked.into_iter().flatten().filter(|a| a.1).map(|a| a.0);
    (bad.collect(), complete)
}

pub async fn ytm_explicit(songs: Vec<Song>) -> Result<Vec<String>, String> {
    let ctx = Ctx::with_cookie("en", String::new())?;
    Ok(explicit_among(&ctx, songs).await.0)
}

pub(crate) async fn without_explicit(mut list: Vec<Value>) -> Vec<Value> {
    let songs = serde_json::from_value(json!(list)).unwrap_or_default();
    let ids = ytm_explicit(songs).await.unwrap_or_default();
    list.retain(|t| !ids.iter().any(|id| t["id"] == id.as_str()));
    list
}

async fn like_of(ctx: &Ctx, video_id: &str) -> Result<Option<&'static str>, String> {
    if ctx.authorization().is_empty() {
        return Ok(None);
    }
    let fields = json!({ "videoId": video_id, "isAudioOnly": true });
    let reply = post(ctx, "next", &request(ctx, fields), 12).await?;
    if !reply.ok() || says_logged_out(&reply.body) {
        return Ok(None);
    }
    Ok(parse_json(&reply)
        .ok()
        .and_then(|data| like_status(&data["playerOverlays"])))
}

#[derive(Serialize, Default, Debug)]
pub struct Related {
    sections: Vec<Section>,
    about: Option<String>,
}

async fn related(ctx: &Ctx, l: &Labels, video_id: &str) -> Result<Related, String> {
    let next = post_json(ctx, "next", json!({ "videoId": video_id }), 14).await?;
    let Some(browse_id) = related_browse_id(&next) else {
        return Ok(Related::default());
    };
    let rel = post_json(ctx, "browse", json!({ "browseId": browse_id }), 14).await?;
    Ok(Related {
        sections: parse_shelves(&rel, l),
        about: about_text(&rel),
    })
}

pub async fn related_native(video_id: String) -> Result<Value, String> {
    let lang = native_lang();
    let ctx = Ctx::with_cookie(&lang, crate::ytm_api::resolve_cookies_public())?;
    let rel = related(&ctx, &Labels::of(&lang), &video_id).await?;
    serde_json::to_value(rel).map_err(|e| e.to_string())
}

#[derive(Serialize, Default, Debug)]
pub struct SearchPage {
    pub(crate) sections: Vec<Section>,
    chips: Vec<Chip>,
    next: Option<String>,
    fix: Option<Correction>,
}

fn search_fields(query: &str, params: Option<&str>) -> Value {
    let mut f = json!({ "query": query });
    if let Some(p) = params.filter(|p| !p.is_empty()) {
        f["params"] = json!(p);
    }
    f
}

async fn search(
    ctx: &Ctx,
    l: &Labels,
    query: Option<String>,
    params: Option<String>,
    continuation: Option<String>,
) -> Result<SearchPage, String> {
    let paged = continuation.is_some();
    let fields = match continuation {
        Some(token) => json!({ "continuation": token }),
        None => search_fields(&query.unwrap_or_default(), params.as_deref()),
    };
    let data = api_json(ctx, "search", fields, 10).await?;
    let root = if paged {
        &data["continuationContents"]
    } else {
        &data
    };
    Ok(SearchPage {
        sections: parse_shelves(root, l),
        chips: search_chips(&data),
        fix: correction(root),
        next: continuation_token(root),
    })
}

async fn session_state(ctx: &Ctx) -> &'static str {
    if ctx.authorization().is_empty() {
        return "out";
    }
    let Ok(reply) = post(ctx, "account/account_menu", &request(ctx, json!({})), 6).await else {
        return "network";
    };
    if says_logged_out(&reply.body) {
        return "out";
    }
    match reply.status {
        401 => return "out",
        403 => return "inconclusive",
        _ if !reply.ok() => return "network",
        _ => {}
    }
    let data = if reply.body.is_empty() {
        Value::Null
    } else {
        match parse_json(&reply) {
            Ok(d) => d,
            Err(_) => return "network",
        }
    };
    if truthy(data.get("error")) || !says_logged_in(&reply.body) {
        "out"
    } else {
        "in"
    }
}

async fn account(ctx: &Ctx) -> Option<AccountProfile> {
    if ctx.authorization().is_empty() {
        return None;
    }
    let reply = post(ctx, "account/account_menu", &request(ctx, json!({})), 8)
        .await
        .ok()?;
    let data = parse_json(&reply).ok().filter(|_| reply.ok())?;
    if truthy(data.get("error")) {
        return None;
    }
    account_profile(&data)
}

async fn change(ctx: &Ctx, endpoint: &str, fields: Value) -> Result<Value, String> {
    if !ACTIONS.contains(&endpoint) || !fields.is_object() || fields.get("context").is_some() {
        return Err(format!("{endpoint}: not allowed"));
    }
    if ctx.authorization().is_empty() {
        return Err(SESSION_EXPIRED.into());
    }
    let reply = post(ctx, endpoint, &request(ctx, fields), 12).await?;
    if says_logged_out(&reply.body) || reply.status == 401 {
        return Err(SESSION_EXPIRED.into());
    }
    if !reply.ok() {
        return Err(format!("{endpoint} HTTP {}", reply.status));
    }
    let data = if reply.body.is_empty() {
        json!({})
    } else {
        parse_json(&reply).map_err(|_| format!("{endpoint}: bad response"))?
    };
    if truthy(data.get("error")) {
        let msg = data["error"]["message"].as_str().filter(|m| !m.is_empty());
        return Err(format!("{endpoint}: {}", msg.unwrap_or("api error")));
    }
    let refused = |r: &Value| r["isProcessed"] == false;
    if data["feedbackResponses"]
        .as_array()
        .is_some_and(|a| a.iter().any(refused))
    {
        return Err(format!("{endpoint}: refused"));
    }
    if let Some(status) = data["status"].as_str().filter(|s| *s != "STATUS_SUCCEEDED") {
        return Err(format!("{endpoint}: {status}"));
    }
    Ok(data)
}

async fn action(ctx: &Ctx, endpoint: &str, fields: Value) -> Result<Option<String>, String> {
    let data = change(ctx, endpoint, fields).await?;
    let invite = data["collaborationInviteLink"].as_str().map(String::from);
    Ok(invite.or_else(|| created_playlist_id(&data)))
}

pub async fn save_queue_native(name: String, tracks: Vec<Value>) -> Result<(), String> {
    let mut seen = std::collections::HashSet::new();
    let online: Vec<&str> = tracks
        .iter()
        .filter_map(|t| t["id"].as_str())
        .filter(|id| is_video_id(id) && seen.insert(*id))
        .collect();
    if native_signed_in() && !online.is_empty() {
        let ctx = Ctx::with_cookie(&native_lang(), crate::ytm_api::resolve_cookies_public())?;
        let title: String = name.trim().chars().take(150).collect();
        let body =
            serde_json::json!({ "title": title, "description": "", "privacyStatus": "PRIVATE" });
        let id = action(&ctx, "playlist/create", body)
            .await?
            .ok_or("no playlist id")?;
        let plain = id.strip_prefix("VL").unwrap_or(&id);
        for batch in online.chunks(100) {
            let actions: Vec<Value> = batch
                .iter()
                .map(|v| serde_json::json!({ "action": "ACTION_ADD_VIDEO", "addedVideoId": v }))
                .collect();
            let body = serde_json::json!({ "playlistId": plain, "actions": actions });
            action(&ctx, "browse/edit_playlist", body).await?;
        }
        return Ok(());
    }
    let rows: Vec<crate::library::TrackIn> = tracks
        .iter()
        .filter_map(|t| {
            let cover = t["coverSmall"]
                .as_str()
                .filter(|c| !c.is_empty())
                .or(t["cover"].as_str());
            serde_json::from_value(serde_json::json!({
                "id": t["id"], "title": t["title"], "artist": t["artist"], "album": t["album"],
                "durationSec": t["durationSec"], "cover": cover,
            }))
            .ok()
        })
        .collect();
    crate::rt::spawn_blocking(move || {
        let id = crate::library::lib_collection_save(None, name, None)?;
        rows.into_iter()
            .try_for_each(|t| crate::library::lib_collection_add(id, t))
    })
    .await
    .map_err(|e| e.to_string())?
}

pub async fn like_status_native(video_id: String) -> Option<&'static str> {
    if !on_youtube(&video_id) || !native_signed_in() {
        return None;
    }
    let ctx = Ctx::with_cookie(&native_lang(), crate::ytm_api::resolve_cookies_public()).ok()?;
    like_of(&ctx, &video_id).await.ok().flatten()
}

fn on_youtube(id: &str) -> bool {
    is_video_id(id) && !crate::local_files::is_local_id(id)
}

static RATE_WANT: Mutex<BTreeMap<String, &'static str>> = Mutex::new(BTreeMap::new());
static RATE_TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
static UNSENT: LazyLock<Mutex<Unsent>> = LazyLock::new(|| {
    let saved = unsent_file().and_then(|p| crate::secret_store::load_json(&p).ok().flatten());
    Mutex::new(saved.unwrap_or_default())
});

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Unsent {
    owner: String,
    rates: BTreeMap<String, String>,
}

impl Unsent {
    fn keep(&mut self, owner: &str, id: &str, status: &str) {
        if self.owner != owner {
            self.rates.clear();
            self.owner = owner.into();
        }
        self.rates.insert(id.into(), status.into());
    }

    fn of(&self, owner: &str) -> Vec<(String, String)> {
        let mine = !owner.is_empty() && self.owner == owner;
        let rates = self.rates.iter().filter(|_| mine);
        rates.map(|(id, s)| (id.clone(), s.clone())).collect()
    }
}

fn unsent_file() -> Option<std::path::PathBuf> {
    Some(crate::host::data_dir().ok()?.join("unsent_rates.json"))
}

fn unsent<R>(change: impl FnOnce(&mut Unsent) -> (bool, R)) -> R {
    let mut all = UNSENT.lock().unwrap_or_else(|e| e.into_inner());
    let (save, out) = change(&mut all);
    if let Some(path) = unsent_file().filter(|_| save) {
        let json = serde_json::to_string(&*all).unwrap_or_default();
        if let Err(e) = crate::secret_store::write_private(&path, &json) {
            crate::diag::warn(format!("[zenith] unsent ratings not saved: {e}"));
        }
    }
    out
}

fn rate_owner() -> String {
    let cookie = crate::ytm_api::resolve_cookies_public();
    match crate::ytm_api::sapisid_authorization(&cookie, ORIGIN, 0) {
        sign if sign.is_empty() => sign,
        sign => sign + &crate::auth_store::identity().page_id,
    }
}

fn no_answer(endpoint: &str, e: &str) -> bool {
    let Some(said) = e.strip_prefix(endpoint) else {
        return e != SESSION_EXPIRED;
    };
    match said.strip_prefix(" HTTP ") {
        Some(code) => code.starts_with('5') || code.starts_with("429"),
        None => !said.starts_with(':'),
    }
}

pub async fn rates_resend() {
    while let Some((id, status)) = unsent(|u| (false, u.of(&rate_owner()).into_iter().next())) {
        let status = match status.as_str() {
            "LIKE" => "LIKE",
            "DISLIKE" => "DISLIKE",
            _ => "INDIFFERENT",
        };
        if let Err(e) = rate_status_native(id.clone(), status).await {
            crate::diag::warn(format!("[zenith] waiting rating refused: {e}"));
        }
        if unsent(|u| (false, u.rates.contains_key(&id))) {
            return;
        }
    }
}

pub fn rate_native(
    video_id: String,
    like: bool,
) -> impl std::future::Future<Output = Result<(), String>> {
    rate_status_native(video_id, if like { "LIKE" } else { "INDIFFERENT" })
}

pub fn rate_status_native(
    video_id: String,
    status: &'static str,
) -> impl std::future::Future<Output = Result<(), String>> {
    rate(video_id, status, true)
}

pub fn rate_now_native(
    video_id: String,
    status: &'static str,
) -> impl std::future::Future<Output = Result<(), String>> {
    rate(video_id, status, false)
}

fn rate(
    video_id: String,
    status: &'static str,
    keep: bool,
) -> impl std::future::Future<Output = Result<(), String>> {
    let real = on_youtube(&video_id) && native_signed_in();
    let wants = move |id: &str| {
        RATE_WANT.lock().unwrap_or_else(|e| e.into_inner()).get(id) == Some(&status)
    };
    if real {
        RATE_WANT
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(video_id.clone(), status);
        unsent(|u| (u.rates.remove(&video_id).is_some(), ()));
    }
    let owner = rate_owner();
    async move {
        if !real {
            return Ok(());
        }
        let _turn = RATE_TURN.lock().await;
        if !wants(&video_id) {
            return Ok(());
        }
        let ctx = Ctx::with_cookie(&native_lang(), crate::ytm_api::resolve_cookies_public())?;
        let endpoint = match status {
            "LIKE" => "like/like",
            "DISLIKE" => "like/dislike",
            _ => "like/removelike",
        };
        let res = change(&ctx, endpoint, json!({ "target": { "videoId": video_id } })).await;
        if wants(&video_id) {
            RATE_WANT
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&video_id);
            if keep && matches!(&res, Err(e) if no_answer(endpoint, e)) {
                unsent(|u| (true, u.keep(&owner, &video_id, status)));
                return Ok(());
            }
        }
        res.map(|_| ())
    }
}

#[cfg(test)]
mod tests;
