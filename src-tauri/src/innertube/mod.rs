use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

use futures_util::StreamExt;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::Webview;

use crate::auth_store::Identity;
use crate::lyrics::http::{Http, Reply};
use crate::lyrics::matching::{artist_similarity, title_similarity};
use crate::lyrics::{truthy, Lang};
use crate::scrobble_clean::credited_artist;

pub mod channels;
pub mod cover;
pub mod credits;
mod find;
pub mod guess;
mod native;
mod parse;
pub mod releases;
pub mod uploads;

use parse::{
    about_text, account_profile, arr, artist_header, artist_names, chart_countries,
    continuation_token, correction, created_playlist_id, episode_about, extract_all_tracks,
    find_renderer, home_chips, is_video_id, like_status, mood_groups, page_library, parse_shelves,
    playlist_entries, playlist_head, playlist_root, radio_chips, related_browse_id, says_logged_in,
    says_logged_out, search_chips, song_credits, suggested_songs, suggestions, suggestions_token,
    taste_picks, AccountProfile, ArtistHeader, Chip, Correction, Credits, Labels, MoodGroup,
    PlaylistEntry, PlaylistHead, RadioChip, Section, Suggestions, TastePick, Track, UPLOADED_ALBUM,
};

pub use find::{
    find_on_youtube_native, search_filter_native, search_page_native, suggestions_native,
    video_twin_native,
};
pub(crate) use find::{other_versions_native, similarity, song_by};
pub use native::*;
pub use parse::is_generated_mix_id;
pub use parse::UPLOADED_TYPE;
pub use uploads::{uploads_native, uploads_stop};

const ORIGIN: &str = "https://music.youtube.com";
const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
const SESSION_EXPIRED: &str = "session expired";
// tylko zmiany, których używa frontend; ciasteczko konta nie może podpisać dowolnego wywołania z okna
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
    /// Wzięte raz, żeby zmiana kanału w trakcie długiej operacji nie przeniosła jej reszty gdzie indziej.
    who: Identity,
}

// sesję dostaje tylko okno główne; mini i nakładki tekstu jej nie potrzebują, więc pytają jako gość
pub(crate) fn signs_for(label: &str) -> bool {
    label == "main"
}

fn session_cookie(webview: &Webview) -> String {
    if signs_for(webview.label()) {
        crate::ytm_api::resolve_cookies_public()
    } else {
        String::new()
    }
}

impl Ctx {
    fn new(webview: &Webview, lang: &str) -> Result<Ctx, String> {
        Ctx::with_cookie(lang, session_cookie(webview))
    }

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

// okno wysyła stan dopiero po wczytaniu, a pierwsze zapytania nie mogą pójść bez filtra
pub(crate) fn restore_restricted() {
    RESTRICTED.store(
        crate::prefs::plugin_on("restricted-mode"),
        Ordering::Relaxed,
    );
}

/// Zwraca, czy stan się zmienił; adresy pobrane przed zmianą ominęłyby filtr, więc znikają.
#[tauri::command(async)]
pub fn set_restricted(webview: Webview, on: bool) -> Result<bool, String> {
    crate::auth_store::main_window_only(&webview)?;
    let changed = RESTRICTED.swap(on, Ordering::Relaxed) != on;
    if changed {
        crate::stream::clear_stream_cache();
    }
    Ok(changed)
}

/// Tryb ograniczony YouTube działa po stronie serwera: wyszukiwanie, albumy, wykonawcy i samo odtwarzanie.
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
    post_masked(ctx, action, body, secs, None).await
}

/// `fields` przycina odpowiedź po stronie YouTube do wymienionych pól.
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
    // ciasteczka bez podpisu dałyby pół-zalogowaną sesję zamiast gościa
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
    serde_json::from_str(&reply.body).map_err(|e| e.to_string())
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
    // bez visitorData z pierwszej odpowiedzi gość dostaje pustą kontynuację i puste podstrony wykonawcy
    if let Some(v) = visitor.filter(|v| !v.is_empty()) {
        body["context"]["client"]["visitorData"] = json!(v);
    }
    let reply = match post(ctx, "browse", &body, 14).await {
        Ok(r) => r,
        // po przekroczeniu czasu wywołujący już zrezygnował, więc druga próba tylko by wisiała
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
    /// Kraje, dla których są listy przebojów; tylko na ich stronie.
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
            // samego `gl` strona przebojów nie słucha i daje kraj łącza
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
    let (countries, country) = chart_countries(&data);
    Ok(BrowsePage {
        countries,
        country,
        sections: parse_shelves(&data, l),
        next: continuation_token(&data),
        visitor: data["responseContext"]["visitorData"]
            .as_str()
            .map(String::from),
        chips: home_chips(&data),
        header: artist_header(&data),
    })
}

/// Strona browse już rozłożona na półki; JS dostaje gotowe kształty zamiast surowego JSON-a.
#[tauri::command]
pub async fn ytm_browse_page(
    webview: Webview,
    lang: String,
    browse_id: Option<String>,
    params: Option<String>,
    continuation: Option<String>,
    visitor: Option<String>,
) -> Result<BrowsePage, String> {
    let ctx = Ctx::new(&webview, &lang)?;
    browse_page(
        &ctx,
        &Labels::of(&lang),
        browse_id,
        params,
        continuation,
        visitor,
    )
    .await
}

/// Język zapytań okna natywnego: ten sam, w którym pokazuje teksty.
pub fn native_lang() -> String {
    crate::i18n::chosen()
}

/// Czy okno natywne pyta z sesją konta; ten sam test co ytm_signed_in dla okna głównego.
pub fn native_signed_in() -> bool {
    let cookie = crate::ytm_api::resolve_cookies_public();
    !crate::ytm_api::sapisid_authorization(&cookie, ORIGIN, 0).is_empty()
}

/// Strona browse dla okna natywnego, z sesją jak okno główne; kształt taki sam, jaki dostaje JS.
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

#[tauri::command]
pub async fn ytm_mood_groups(webview: Webview, lang: String) -> Result<Vec<MoodGroup>, String> {
    mood_groups_of(&Ctx::new(&webview, &lang)?).await
}

#[derive(Serialize, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistPage {
    tracks: Vec<Track>,
    next: Option<String>,
    empty: bool,
    album_artist: String,
    title: String,
    /// Id listy, którą zapisuje się w bibliotece: album ma tu listę audio, a nie swoje MPRE…
    playlist_id: Option<String>,
    /// Brak, gdy strony nie da się zapisać: własna playlista albo miks.
    saved: Option<bool>,
    /// Token propozycji pod własną playlistą.
    suggest: Option<String>,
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
    // utwory albumu nie mają wykonawcy, a odcinki nazwy audycji; nagłówek je zna
    let title = playlist_head(&data).title;
    let album_artist = if browse_id.starts_with("MPRE") {
        find_renderer(&data, "musicResponsiveHeaderRenderer")
            .map(|h| artist_names(arr(&h["straplineTextOne"]["runs"])))
            .unwrap_or_default()
    } else if browse_id.starts_with("MPSP") {
        title.clone()
    } else if browse_id.starts_with(UPLOADED_ALBUM) {
        // „Album • Wykonawca • 2015”, a tylko wykonawca jest linkiem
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
        tracks: extract_all_tracks(root, l),
        next: continuation_token(root),
        empty: false,
        album_artist,
        // otwarte z wklejonego linku nie ma karty, z której wziąć nazwę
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

/// Kanał z adresu `/@nazwa`, `/c/…` albo `/user/…`; host music.youtube.com zwraca od razu stronę wykonawcy.
#[tauri::command]
pub async fn ytm_resolve_url(
    webview: Webview,
    lang: String,
    path: String,
) -> Result<Option<String>, String> {
    resolve_url(&Ctx::new(&webview, &lang)?, &path).await
}

async fn resolve_url(ctx: &Ctx, path: &str) -> Result<Option<String>, String> {
    if !resolvable_path(path) {
        return Err("bad path".into());
    }
    let url = format!("https://music.youtube.com{path}");
    let data = api_json(ctx, "navigation/resolve_url", json!({ "url": url }), 10).await?;
    Ok(resolved_browse_id(&data))
}

/// Pierwsza strona albumu lub playlisty albo jej kontynuacja; pusta lista to `empty`, a błąd to Err.
#[tauri::command]
pub async fn ytm_playlist_page(
    webview: Webview,
    lang: String,
    browse_id: Option<String>,
    continuation: Option<String>,
) -> Result<PlaylistPage, String> {
    let ctx = Ctx::new(&webview, &lang)?;
    playlist_page(
        &ctx,
        &Labels::of(&lang),
        browse_id.as_deref().unwrap_or(""),
        continuation,
    )
    .await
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

/// Utwory, które YouTube podpowiada do własnej playlisty.
#[tauri::command]
pub async fn ytm_playlist_suggestions(
    webview: Webview,
    lang: String,
    continuation: String,
) -> Result<SuggestedPage, String> {
    let ctx = Ctx::new(&webview, &lang)?;
    suggested_page(&ctx, &Labels::of(&lang), continuation).await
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

/// Wpisy playlisty z id slotów do edycji, bez półki propozycji.
#[tauri::command]
pub async fn ytm_playlist_details(
    webview: Webview,
    lang: String,
    browse_id: Option<String>,
    continuation: Option<String>,
) -> Result<DetailsPage, String> {
    let ctx = Ctx::new(&webview, &lang)?;
    details_page(&ctx, browse_id, continuation).await
}

/// Opis odcinka ze strony MPED…; skrócony przez YouTube adres wraca w całości.
#[tauri::command]
pub async fn ytm_episode_about(
    webview: Webview,
    lang: String,
    video_id: String,
) -> Result<String, String> {
    episode_about_of(&Ctx::new(&webview, &lang)?, &video_id).await
}

async fn episode_about_of(ctx: &Ctx, video_id: &str) -> Result<String, String> {
    if !is_video_id(video_id) {
        return Err("bad id".into());
    }
    let page = json!({ "browseId": format!("MPED{video_id}") });
    Ok(episode_about(&post_json(ctx, "browse", page, 14).await?))
}

#[tauri::command]
pub async fn ytm_credits(
    webview: Webview,
    lang: String,
    video_id: String,
) -> Result<Vec<Credits>, String> {
    credits_of(&Ctx::new(&webview, &lang)?, &video_id).await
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

#[tauri::command]
pub async fn ytm_taste(webview: Webview, lang: String) -> Result<Vec<TastePick>, String> {
    taste(&Ctx::new(&webview, &lang)?).await
}

/// Wybór trafia do konta razem z tym, co pokazano, bo tak liczy go strona YouTube Music.
#[tauri::command]
pub async fn ytm_taste_save(
    webview: Webview,
    lang: String,
    shown: Vec<String>,
    picked: Vec<String>,
) -> Result<(), String> {
    taste_save(&Ctx::new(&webview, &lang)?, shown, picked).await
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
    // 429 albo 401 to nie puste radio: bez błędu kolejka bez okna uznałaby, że nie ma czego dokleić
    if !reply.ok() {
        return Err(format!("next: HTTP {}", reply.status));
    }
    let data = parse_json(&reply)?;
    Ok(NextQueue {
        tracks: extract_all_tracks(&data, l),
        chips: radio_chips(&data),
    })
}

/// Radio dla silnika bez okna: to samo żądanie, strojenie i parser co w oknie, z sesją jak okno główne.
/// Err to odmowa YouTube albo brak sieci, po których warto spróbować później.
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
    Ok(tracks
        .into_iter()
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

// „Clean Version” w tytule to wersja bez przekleństw, choć wyszukiwarka oddaje pod nią oryginał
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
    // „Tytuł ft. Ktoś” zawiera tytuł piosenki; najbliższy wygrywa, a przy remisie wyższy na liście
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

async fn explicit_among(ctx: &Ctx, songs: Vec<Song>) -> Vec<String> {
    static KNOWN: Mutex<BTreeMap<String, bool>> = Mutex::new(BTreeMap::new());
    let known = || KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    futures_util::stream::iter(songs)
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
            explicit.then_some(s.id)
        })
        .buffered(6)
        .filter_map(std::future::ready)
        .collect()
        .await
}

/// Radio nie oznacza utworów z „E”, wie o nich wyszukiwarka; pytana bez konta nie śmieci w jego historii.
#[tauri::command]
pub async fn ytm_explicit(songs: Vec<Song>) -> Result<Vec<String>, String> {
    let ctx = Ctx::with_cookie("en", String::new())?;
    Ok(explicit_among(&ctx, songs).await)
}

pub(crate) async fn without_explicit(mut list: Vec<Value>) -> Vec<Value> {
    let songs = serde_json::from_value(json!(list)).unwrap_or_default();
    let ids = ytm_explicit(songs).await.unwrap_or_default();
    list.retain(|t| !ids.iter().any(|id| t["id"] == id.as_str()));
    list
}

/// Kolejka radia, miksu lub strojenia z endpointu next razem z przełącznikami nad „Następne”.
#[tauri::command]
pub async fn ytm_next_queue(
    webview: Webview,
    lang: String,
    video_id: Option<String>,
    playlist_id: String,
    params: Option<String>,
) -> Result<NextQueue, String> {
    let ctx = Ctx::new(&webview, &lang)?;
    next_queue(&ctx, &Labels::of(&lang), video_id, playlist_id, params).await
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

#[tauri::command]
pub async fn ytm_like_status(
    webview: Webview,
    lang: String,
    video_id: String,
) -> Result<Option<&'static str>, String> {
    let ctx = Ctx::new(&webview, &lang)?;
    like_of(&ctx, &video_id).await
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

/// Zakładka „Powiązane” w oknie natywnym, z sesją jak okno główne; kształt taki sam, jaki dostaje JS.
pub async fn related_native(video_id: String) -> Result<Value, String> {
    let lang = native_lang();
    let ctx = Ctx::with_cookie(&lang, crate::ytm_api::resolve_cookies_public())?;
    let rel = related(&ctx, &Labels::of(&lang), &video_id).await?;
    serde_json::to_value(rel).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn ytm_related(
    webview: Webview,
    lang: String,
    video_id: String,
) -> Result<Related, String> {
    let ctx = Ctx::new(&webview, &lang)?;
    related(&ctx, &Labels::of(&lang), &video_id).await
}

#[derive(Serialize, Default, Debug)]
pub struct SearchPage {
    pub(crate) sections: Vec<Section>,
    chips: Vec<Chip>,
    next: Option<String>,
    fix: Option<Correction>,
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
        None => {
            let mut f = json!({ "query": query.unwrap_or_default() });
            if let Some(p) = params.filter(|p| !p.is_empty()) {
                f["params"] = json!(p);
            }
            f
        }
    };
    let data = api_json(ctx, "search", fields, 10).await?;
    // odpowiedź na token powtarza w `contents` nagłówek pierwszej strony, wyniki są tylko w continuationContents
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

/// Wyszukiwanie z chipami filtrów; z tokenem kolejna strona tego samego filtra.
#[tauri::command]
pub async fn ytm_search(
    webview: Webview,
    lang: String,
    query: Option<String>,
    params: Option<String>,
    continuation: Option<String>,
) -> Result<SearchPage, String> {
    let ctx = Ctx::new(&webview, &lang)?;
    search(&ctx, &Labels::of(&lang), query, params, continuation).await
}

#[tauri::command]
pub async fn ytm_suggestions(
    webview: Webview,
    lang: String,
    input: String,
) -> Result<Suggestions, String> {
    let ctx = Ctx::new(&webview, &lang)?;
    let data = api_json(
        &ctx,
        "music/get_search_suggestions",
        json!({ "input": input }),
        6,
    )
    .await?;
    Ok(suggestions(&data, &Labels::of(&lang)))
}

#[tauri::command(async)]
pub fn ytm_signed_in(webview: Webview) -> bool {
    let cookie = session_cookie(&webview);
    !crate::ytm_api::sapisid_authorization(&cookie, ORIGIN, 0).is_empty()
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
        // 403 bywa chwilową blokadą, więc nie wylogowuje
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

/// Stan sesji Google: in, out, network albo inconclusive.
#[tauri::command]
pub async fn ytm_session(webview: Webview, lang: String) -> Result<&'static str, String> {
    let ctx = Ctx::new(&webview, &lang)?;
    Ok(session_state(&ctx).await)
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

#[tauri::command]
pub async fn ytm_account(webview: Webview, lang: String) -> Option<AccountProfile> {
    account(&Ctx::new(&webview, &lang).ok()?).await
}

async fn change(ctx: &Ctx, endpoint: &str, fields: Value) -> Result<Value, String> {
    // własny context w treści podmieniłby klienta, w którego imieniu idzie podpisane żądanie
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
    // usuwanie z historii zawsze odpowiada 200, a odmowę podaje osobno przy każdym wpisie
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

/// Zmiana na koncie; zwraca id nowej playlisty albo link z zaproszeniem, wygasła sesja to „session expired”.
#[tauri::command]
pub async fn ytm_action(
    webview: Webview,
    lang: String,
    endpoint: String,
    body: Value,
) -> Result<Option<String>, String> {
    let ctx = Ctx::new(&webview, &lang)?;
    action(&ctx, &endpoint, body).await
}

/// saveAsPlaylist dla okna natywnego: z kontem utwory z YouTube idą na nową prywatną playlistę, bez konta do lokalnej.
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
    // trackIn z api/library.ts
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

/// Stan polubienia na koncie dla okna natywnego; bez konta albo przy błędzie None.
pub async fn like_status_native(video_id: String) -> Option<&'static str> {
    if !is_video_id(&video_id) || !native_signed_in() {
        return None;
    }
    let ctx = Ctx::with_cookie(&native_lang(), crate::ytm_api::resolve_cookies_public()).ok()?;
    like_of(&ctx, &video_id).await.ok().flatten()
}

static RATE_WANT: Mutex<BTreeMap<String, &'static str>> = Mutex::new(BTreeMap::new());
static RATE_TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Serce z okna natywnego na koncie (like/like, like/removelike). Chęć zapisana od razu, a wysyłka po jednej,
/// więc przy szybkim przełączaniu serwer kończy na ostatnim stanie jak w useRatings.
pub fn rate_native(
    video_id: String,
    like: bool,
) -> impl std::future::Future<Output = Result<(), String>> {
    rate_status_native(video_id, if like { "LIKE" } else { "INDIFFERENT" })
}

/// setTrackRating: LIKE, DISLIKE albo INDIFFERENT, z tą samą kolejką co serce.
pub fn rate_status_native(
    video_id: String,
    status: &'static str,
) -> impl std::future::Future<Output = Result<(), String>> {
    let real = is_video_id(&video_id) && native_signed_in();
    let wants = move |id: &str| {
        RATE_WANT.lock().unwrap_or_else(|e| e.into_inner()).get(id) == Some(&status)
    };
    if real {
        RATE_WANT
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(video_id.clone(), status);
    }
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
        }
        res.map(|_| ())
    }
}

#[cfg(test)]
mod tests;
