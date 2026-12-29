use std::collections::HashSet;
use std::sync::LazyLock;

use regex::Regex;
use serde::Serialize;
use serde_json::{Map, Value};

use crate::lyrics::{js_num, squash, truthy};

static NULL: Value = Value::Null;

macro_rules! re {
    ($s:expr) => {{
        static R: LazyLock<Regex> = LazyLock::new(|| crate::lyrics::rx($s));
        &*R
    }};
}

/// Teksty zastępcze w języku interfejsu.
#[derive(Clone, Debug, Default)]
pub struct Labels {
    pub unknown_track: String,
    pub various_artists: String,
    pub section_title: String,
    pub search_results: String,
}

impl Labels {
    pub fn of(lang: &str) -> Self {
        let t = crate::i18n::texts(lang);
        Self {
            unknown_track: t.get("unknownTrack").into(),
            various_artists: t.get("variousArtists").into(),
            section_title: t.get("defaultSectionTitle").into(),
            search_results: t.get("searchResults").into(),
        }
    }
}

#[derive(Serialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Track {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: &'static str,
    pub title: String,
    pub artist: String,
    pub cover: String,
    pub cover_small: String,
    pub cover_large: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration_sec: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub artist_id: Option<String>,
    /// Wszyscy wykonawcy ze stroną, gdy jest ich kilku; `artist_id` to pierwszy z nich.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub artists: Vec<Named>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub album_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub album: Option<String>,
    /// „1,2 mld odtworzeń”, gotowy napis YouTube w języku aplikacji.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub play_count: Option<String>,
    /// Tylko na stronie historii konta: token, którym wpis z niej znika.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub history_token: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub explicit: bool,
    /// Tylko przy odcinku podcastu: strona audycji (MPSP…), pusta, gdy YouTube jej nie podał.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub show: Option<String>,
    /// „1 gru • 3 godz. 40 min”, gotowy napis YouTube przy odcinku.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// Tylko przy własnym pliku wgranym na konto: id do usunięcia, puste, gdy YouTube go nie podał.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub upload: Option<String>,
    /// Oficjalny teledysk, czyli nie nagranie z albumu.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub clip: bool,
    /// Polubiony na koncie; na liście z kontem YouTube podaje to przy każdym wierszu.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub liked: bool,
    /// Teledysk, wrzutka fana albo odcinek: nie pasuje do radia zaczętego od nagrania z albumu.
    #[serde(skip)]
    pub not_song: bool,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Named {
    pub id: String,
    pub name: String,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct More {
    pub browse_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub params: Option<String>,
}

#[derive(Serialize, Clone, Debug, Default, PartialEq)]
pub struct Section {
    pub title: String,
    pub items: Vec<Track>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub more: Option<More>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub strapline: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layout: Option<&'static str>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ArtistHeader {
    pub name: String,
    pub description: String,
    pub subscribers: String,
    pub listeners: String,
    pub banner: String,
    pub songs_id: Option<String>,
    pub songs_title: String,
    pub shuffle_id: Option<String>,
    pub radio_id: Option<String>,
    /// Kanał do subskrypcji; bywa inny niż strona, z której przyszedł nagłówek.
    pub channel_id: Option<String>,
    pub subscribed: bool,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MoodCategory {
    pub id: String,
    pub title: String,
    pub browse_id: String,
    pub color: String,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct MoodGroup {
    pub title: String,
    pub items: Vec<MoodCategory>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Chip {
    pub title: String,
    pub params: String,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Run {
    pub text: String,
    pub bold: bool,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Suggestion {
    pub query: String,
    pub runs: Vec<Run>,
}

#[derive(Serialize, Clone, Debug, Default, PartialEq)]
pub struct Suggestions {
    pub texts: Vec<Suggestion>,
    pub items: Vec<Track>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RadioChip {
    pub label: String,
    pub playlist_id: String,
    pub params: String,
    pub selected: bool,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AccountProfile {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub avatar_url: Option<String>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistEntry {
    pub video_id: String,
    pub set_video_id: Option<String>,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_sec: Option<f64>,
    pub cover: String,
}

#[derive(Serialize, Clone, Debug, Default, PartialEq)]
pub struct PlaylistHead {
    pub title: String,
    pub description: String,
    pub privacy: Option<String>,
    pub owned: bool,
}

fn t(v: &Value) -> bool {
    truthy(Some(v))
}

/// `a || b || …` z JS: pierwsza prawdziwa wartość.
fn or<const N: usize>(vals: [&Value; N]) -> &Value {
    vals.into_iter().find(|v| t(v)).unwrap_or(&NULL)
}

/// `a ?? b ?? …` z JS: pierwsza wartość różna od null.
fn nullish<const N: usize>(vals: [&Value; N]) -> Option<&Value> {
    vals.into_iter().find(|v| !v.is_null())
}

pub(super) fn arr(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or(&[])
}

fn text(v: &Value) -> Option<&str> {
    v.as_str().filter(|s| !s.is_empty())
}

pub fn non_empty(s: &str) -> Option<String> {
    (!s.is_empty()).then(|| s.to_string())
}

/// `String(x ?? '')` z JS.
fn js_text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        _ => String::new(),
    }
}

fn join_text<'a>(runs: impl IntoIterator<Item = &'a Value>) -> String {
    runs.into_iter().map(|r| js_text(&r["text"])).collect()
}

pub fn runs_text(node: &Value) -> String {
    if let Some(runs) = node.get("runs").and_then(Value::as_array) {
        let joined: String = runs
            .iter()
            .map(|r| r["text"].as_str().unwrap_or(""))
            .collect();
        return joined.trim().to_string();
    }
    node.get("simpleText")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

pub fn first_text(node: &Value) -> Option<String> {
    match node {
        Value::String(s) => non_empty(s.trim()),
        Value::Array(a) => a.iter().find_map(first_text),
        Value::Object(o) => {
            for key in ["simpleText", "text"] {
                if let Some(s) = o
                    .get(key)
                    .and_then(Value::as_str)
                    .and_then(|s| non_empty(s.trim()))
                {
                    return Some(s);
                }
            }
            if let Some(runs) = o.get("runs").and_then(Value::as_array) {
                let joined: String = runs
                    .iter()
                    .map(|r| r["text"].as_str().unwrap_or(""))
                    .collect();
                if let Some(s) = non_empty(joined.trim()) {
                    return Some(s);
                }
            }
            o.values().find_map(first_text)
        }
        _ => None,
    }
}

pub fn find_renderer<'a>(node: &'a Value, key: &str) -> Option<&'a Value> {
    fn go<'a>(node: &'a Value, key: &str, depth: usize) -> Option<&'a Value> {
        if depth > 24 {
            return None;
        }
        match node {
            Value::Array(a) => a.iter().find_map(|n| go(n, key, depth + 1)),
            Value::Object(o) => match o.get(key).filter(|v| t(v)) {
                Some(hit) => Some(hit),
                None => o.values().find_map(|v| go(v, key, depth + 1)),
            },
            _ => None,
        }
    }
    go(node, key, 0)
}

pub fn continuation_token(node: &Value) -> Option<String> {
    match node {
        Value::Array(a) => a.iter().find_map(continuation_token),
        Value::Object(o) => {
            let modern = &node["continuationItemRenderer"]["continuationEndpoint"]
                ["continuationCommand"]["token"];
            let legacy = &node["nextContinuationData"]["continuation"];
            text(modern)
                .or_else(|| text(legacy))
                .map(String::from)
                .or_else(|| o.values().find_map(continuation_token))
        }
        _ => None,
    }
}

pub fn to_plain_playlist_id(id: &str) -> &str {
    id.strip_prefix("VL").unwrap_or(id)
}

pub fn is_generated_mix_id(id: &str) -> bool {
    to_plain_playlist_id(id).starts_with("RD")
}

pub fn to_playlist_browse_id(id: &str) -> String {
    let raw = id.trim();
    if ["VL", "FE", "UC", "MPRE", "MPSP"]
        .iter()
        .any(|p| raw.starts_with(p))
    {
        return raw.into();
    }
    if ["PL", "OL", "LM", "UU", "RD"]
        .iter()
        .any(|p| raw.starts_with(p))
    {
        return format!("VL{raw}");
    }
    raw.into()
}

pub fn is_video_id(id: &str) -> bool {
    id.len() == 11
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

const YTIMG_BASE: &str = "https://i.ytimg.com/vi/";
pub(super) const LETTER_COVER: &str = "data:image/svg+xml;charset=utf-8,";

pub(super) fn encode_uri_component(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

// okładka z liter rysowana lokalnie, żeby nazwy playlist nie szły do zewnętrznego serwisu
pub fn letter_cover(title: &str) -> String {
    let source = if title.is_empty() { "?" } else { title };
    let two: String = source.trim().chars().take(2).collect();
    let two = if two.is_empty() { "?".into() } else { two };
    let label = two
        .to_uppercase()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><rect width="100" height="100" fill="#1a1a2e"/><text x="50" y="50" dy=".35em" text-anchor="middle" font-family="Segoe UI,Arial,sans-serif" font-size="40" font-weight="700" fill="#ffffff">{label}</text></svg>"##
    );
    format!("{LETTER_COVER}{}", encode_uri_component(&svg))
}

#[derive(Clone, Copy)]
enum Size {
    Small,
    Medium,
    Large,
}

// adresy ui-avatars zostają bez zmian, bo YouTube Music ich nie wysyła
fn optimized_cover(url: &str, size: Size) -> String {
    if url.starts_with(LETTER_COVER) || url.contains("ui-avatars") {
        return url.into();
    }
    let u = match url.strip_prefix("//") {
        Some(rest) => format!("https://{rest}"),
        None => url.to_string(),
    };
    // okładka wgranego pliku (vi_locker) ma podpis na jeden rozmiar, więc adres zostaje bez zmian
    if u.contains("ytimg.com/vi/") {
        let res = if matches!(size, Size::Small) {
            "/mqdefault.jpg"
        } else {
            "/hqdefault.jpg"
        };
        return re!(r"(?i)/[a-z0-9_]+\.jpg(\?.*)?$")
            .replace(&u, regex::NoExpand(res))
            .into_owned();
    }
    let px = match size {
        Size::Small => 120,
        Size::Medium => 226,
        Size::Large => 544,
    };
    let wh = re!(r"(?i)=w[0-9]+-h[0-9]+");
    if wh.is_match(&u) {
        return wh.replace(&u, format!("=w{px}-h{px}")).into_owned();
    }
    let s = re!(r"(?i)=s[0-9]+");
    if s.is_match(&u) {
        return s.replace(&u, format!("=s{px}")).into_owned();
    }
    u
}

struct Thumb<'a> {
    url: &'a str,
    area: f64,
}

fn dim(v: &Value) -> f64 {
    if t(v) {
        js_num(Some(v))
    } else {
        0.0
    }
}

fn thumb_obj(v: &Value) -> Thumb<'_> {
    Thumb {
        url: v["url"].as_str().unwrap_or(""),
        area: dim(&v["width"]) * dim(&v["height"]),
    }
}

fn thumb_list(v: &Value) -> Vec<Thumb<'_>> {
    match v {
        Value::String(u) if !u.is_empty() => vec![Thumb { url: u, area: 0.0 }],
        Value::Array(a) => a
            .iter()
            .filter_map(|it| match it {
                Value::String(u) if !u.is_empty() => Some(Thumb { url: u, area: 0.0 }),
                Value::Object(o) if o.get("url").is_some_and(Value::is_string) => {
                    Some(thumb_obj(it))
                }
                _ => None,
            })
            .collect(),
        Value::Object(o) => match o.get("thumbnails") {
            Some(list @ Value::Array(_)) => thumb_list(list),
            _ if o.get("url").is_some_and(Value::is_string) => vec![thumb_obj(v)],
            _ => Vec::new(),
        },
        _ => Vec::new(),
    }
}

fn thumbnails(r: &Value) -> Vec<Thumb<'_>> {
    let mtr = &r["thumbnailRenderer"]["musicThumbnailRenderer"];
    [
        &mtr["thumbnail"]["thumbnails"],
        &mtr["thumbnail"],
        &r["thumbnailRenderer"]["thumbnail"]["thumbnails"],
        &r["thumbnail"]["musicThumbnailRenderer"]["thumbnail"]["thumbnails"],
        &r["thumbnail"]["thumbnails"],
        &r["thumbnailRenderer"]["thumbnails"],
        &r["customThumbnail"]["thumbnails"],
        &r["thumbnail"],
        &r["thumbnails"],
    ]
    .into_iter()
    .map(thumb_list)
    .find(|l| !l.is_empty())
    .unwrap_or_default()
}

fn best_thumbnail<'a>(thumbs: &[Thumb<'a>]) -> Option<&'a str> {
    let mut best: Option<&Thumb> = None;
    for th in thumbs.iter().filter(|th| !th.url.is_empty()) {
        if best.is_none_or(|b| th.area > b.area) {
            best = Some(th);
        }
    }
    best.map(|b| b.url)
}

/// Utwór z karty „Muzyka” pod filmem; karta bez odnośnika zostaje przy samym filmie.
pub fn card_track(card: &Value, video: &str) -> Option<Track> {
    let text = |v: &Value| v.as_str().unwrap_or("").trim().to_string();
    let title = text(&card["title"]);
    if title.is_empty() {
        return None;
    }
    let id = card["onTap"]["innertubeCommand"]["watchEndpoint"]["videoId"]
        .as_str()
        .filter(|id| crate::downloads::valid_id(id))
        .unwrap_or(video)
        .to_string();
    let image = card["image"]["sources"][0]["url"]
        .as_str()
        .map(|u| format!("{u}=w544-h544"));
    let c = covers_for(&thumb_list(&Value::from(image)), Some(&id), &title);
    Some(Track {
        id,
        kind: "track",
        artist: text(&card["subtitle"]).replace('|', ", "),
        album: Some(text(&card["secondarySubtitle"]["content"])).filter(|a| !a.is_empty()),
        title,
        cover: c.cover,
        cover_small: c.small,
        cover_large: c.large,
        ..Default::default()
    })
}

struct Covers {
    cover: String,
    small: String,
    large: String,
}

fn covers_for(thumbs: &[Thumb], video_id: Option<&str>, title: &str) -> Covers {
    if let Some(best) = best_thumbnail(thumbs) {
        let or_best = |s: String| if s.is_empty() { best.to_string() } else { s };
        return Covers {
            cover: or_best(optimized_cover(best, Size::Medium)),
            small: or_best(optimized_cover(best, Size::Small)),
            large: or_best(optimized_cover(best, Size::Large)),
        };
    }
    if let Some(id) = video_id.filter(|v| !v.is_empty() && *v != "undefined" && *v != "null") {
        return Covers {
            cover: format!("{YTIMG_BASE}{id}/hqdefault.jpg"),
            small: format!("{YTIMG_BASE}{id}/mqdefault.jpg"),
            large: format!("{YTIMG_BASE}{id}/hqdefault.jpg"),
        };
    }
    let cover = letter_cover(title);
    Covers {
        small: cover.clone(),
        large: cover.clone(),
        cover,
    }
}

fn card_covers(thumbs: &[Thumb]) -> Option<Value> {
    best_thumbnail(thumbs)?;
    let c = covers_for(thumbs, None, "");
    Some(serde_json::json!({ "cover": c.cover, "coverSmall": c.small, "coverLarge": c.large }))
}

/// Okładka albumu z nagłówka strony, pod kluczami karty.
pub fn header_covers(data: &Value) -> Option<Value> {
    card_covers(&thumbnails(find_renderer(
        data,
        "musicResponsiveHeaderRenderer",
    )?))
}

/// Zdjęcie z nagłówka strony wykonawcy: baner to jego szerszy kadr, a zwykły kanał ma osobny awatar.
pub fn artist_photo(data: &Value) -> Option<Value> {
    let head = &data["header"];
    let photo = or([
        &head["musicVisualHeaderRenderer"]["foregroundThumbnail"],
        &head["musicImmersiveHeaderRenderer"]["thumbnail"],
    ]);
    card_covers(&thumb_list(&photo["musicThumbnailRenderer"]["thumbnail"]))
}

fn video_id(r: &Value) -> Option<String> {
    let direct = [
        &r["playlistItemData"]["videoId"],
        &r["videoId"],
        &r["navigationEndpoint"]["watchEndpoint"]["videoId"],
        &r["playNavigationEndpoint"]["watchEndpoint"]["videoId"],
        &r["doubleTapCommand"]["watchEndpoint"]["videoId"],
        &r["onTap"]["watchEndpoint"]["videoId"],
        &r["overlay"]["musicItemThumbnailOverlayRenderer"]["content"]["musicPlayButtonRenderer"]
            ["playNavigationEndpoint"]["watchEndpoint"]["videoId"],
    ];
    let mut lists = vec![&r["title"]["runs"], &r["subtitle"]["runs"]];
    lists.extend(
        arr(&r["flexColumns"])
            .iter()
            .map(|c| &c["musicResponsiveListItemFlexColumnRenderer"]["text"]["runs"]),
    );
    let in_runs = lists
        .into_iter()
        .flat_map(arr)
        .map(|run| &run["navigationEndpoint"]["watchEndpoint"]["videoId"]);
    direct
        .into_iter()
        .chain(in_runs)
        .filter_map(Value::as_str)
        .find(|id| is_video_id(id))
        .map(String::from)
}

pub fn clock_duration(text: &str) -> Option<f64> {
    let raw = text.trim();
    if !re!(r"^[0-9]+:[0-9]{2}(:[0-9]{2})?$").is_match(raw) {
        return None;
    }
    let parts: Vec<f64> = raw.split(':').filter_map(|n| n.parse().ok()).collect();
    if parts.iter().any(|n| !n.is_finite()) {
        return None;
    }
    match parts[..] {
        [m, s] => Some(m * 60.0 + s),
        [h, m, s] => Some(h * 3600.0 + m * 60.0 + s),
        _ => None,
    }
}

fn duration_sec(r: &Value) -> Option<f64> {
    let fixed =
        |i: usize| &r["fixedColumns"][i]["musicResponsiveListItemFixedColumnRenderer"]["text"];
    let mut texts = vec![
        &r["lengthText"]["runs"][0]["text"],
        &r["lengthText"]["simpleText"],
        &fixed(0)["runs"][0]["text"],
        &fixed(0)["simpleText"],
        &fixed(1)["runs"][0]["text"],
        &fixed(1)["simpleText"],
    ];
    for o in arr(&r["thumbnailOverlays"]) {
        let node = &o["thumbnailOverlayTimeStatusRenderer"]["text"];
        texts.extend([&node["simpleText"], &node["runs"][0]["text"]]);
    }
    // wiersz piosenki w wyszukiwarce ma czas tylko w podpisie „Wykonawca • Album • 3:43”
    let byline =
        arr(&r["flexColumns"][1]["musicResponsiveListItemFlexColumnRenderer"]["text"]["runs"]);
    texts.push(byline.last().map_or(&NULL, |run| &run["text"]));
    // na wspólnej liście czas stoi w osobnej kolumnie między wykonawcą a albumem
    texts.push(&flex_runs(r, 2)[0]["text"]);
    if let Some(sec) = texts
        .into_iter()
        .filter_map(Value::as_str)
        .filter_map(clock_duration)
        .find(|s| *s != 0.0)
    {
        return Some(sec);
    }
    let ms = js_num(nullish([
        &r["lengthMs"],
        &r["durationMs"],
        &r["length"]["milliseconds"],
    ]));
    if ms.is_finite() && ms > 0.0 {
        return Some((ms / 1000.0).round());
    }
    let sec = js_num(nullish([&r["lengthSeconds"], &r["duration"]["seconds"]]));
    (sec.is_finite() && sec > 0.0).then_some(sec)
}

// słowa typu z YouTube Music w językach interfejsu, sprawdzone na odpowiedziach z hl
#[rustfmt::skip]
const BYLINE_TYPE_WORDS: &[&str] = &[
    "Utwór",
    "Film",
    "Wideo",
    "Video",
    "Audio",
    "Song",
    "Album",
    "Single",
    "Singiel",
    "EP",
    "Playlist",
    "Playlista",
    "Podcast",
    "Episode",
    "Odcinek",
    "Titel",
    "Folge",
    "Canción",
    "Vídeo",
    "Álbum",
    "Lista de reproducción",
    "Pódcast",
    "Episodio",
    "Titre",
    "Vidéo",
    "Épisode",
    "Brano",
    "Singolo",
    "Puntata",
    "Música",
    "Episódio",
    "曲", "動画", "アルバム", "シングル", "プレイリスト", "エピソード", "ポッドキャスト", "노래", "동영상", "앨범", "싱글", "재생목록",
    "에피소드", "팟캐스트", "歌曲", "视频", "专辑", "单曲", "播放列表", "分集", "播客", "影片", "專輯", "單曲", "播放清單", "單集",
    "Bài hát", "Đĩa nhạc", "Đĩa đơn", "Danh sách phát", "Tập podcast", "गाना", "वीडियो",
    "एल्\u{200d}बम", "सिंगल", "प्लेलिस्ट", "एपिसोड", "पॉडकास्ट", "Lagu", "Композиция", "Видео",
    "Альбом", "Сингл", "Плейлист", "Выпуск", "Подкаст", "Пісня", "Відео", "Список відтворення",
    "Серія", "เพลง", "วิดีโอ", "อัลบั้ม", "ซิงเกิล", "เพลย์ลิสต์", "ตอน", "พอดแคสต์",
    "Şarkı", "Albüm", "Oynatma listesi", "Bölüm",
    "Nummer", "Aflevering", "أغنية", "فيديو", "ألبوم", "أغنية منفردة", "قائمة تشغيل", "حلقة",
    "بودكاست",
];
// licznik odtworzeń w językach, w których liczba stoi raz przed słowem, raz po nim
#[rustfmt::skip]
const COUNT_WORDS: &[&str] = &[
    "再生回数", "回視聴", "회 재생", "조회수", "播放次数", "次观看", "播放次數", "觀看次數", "lượt phát", "lượt xem",
    "बार चलाया गया", "व्यू", "pemutaran", "ditonton", "прослушиван", "просмотр", "відтворен", "перегляд", "ครั้ง",
    "dinlenme", "görüntüleme", "keer afgespeeld", "weergaven", "تشغيل", "مشاهدة",
];

/// Spójnik w języku interfejsu („et”, „und”, „oraz”) robiłby z tej samej pary innego wykonawcę w historii i scrobblach.
pub(super) fn artist_names(runs: &[Value]) -> String {
    let name = |r: &Value| {
        let s = js_text(&r["text"]);
        let word = s.trim();
        // arabskie „و” klei się do następnego wykonawcy
        let between =
            s.starts_with(char::is_whitespace) && (s.ends_with(char::is_whitespace) || word == "و");
        match between && !word.is_empty() && word.chars().all(char::is_alphabetic) {
            true => " & ".into(),
            false => s,
        }
    };
    runs.iter().map(name).collect()
}

pub fn byline_from_runs(runs: &[Value]) -> String {
    let joined = artist_names(runs);
    let parts: Vec<String> = joined
        .split('•')
        .map(squash)
        .filter(|p| !p.is_empty() && !BYLINE_TYPE_WORDS.contains(&p.as_str()))
        .collect();
    tidy_byline(&parts.join(" • "))
}

// „65 Mio. Aufrufe”, „51 M de visualizaciones”, „2,5 Md lectures”, „Tocou 989 mi vezes” i ich odpowiedniki;
// \p{L} zamiast [^\s0-9] kosztowałoby 0,7 MB pamięci
fn is_play_count(text: &str) -> bool {
    let counted = || COUNT_WORDS.iter().any(|w| text.contains(w));
    if text.bytes().any(|b| b.is_ascii_digit()) && counted() {
        return true;
    }
    re!(
        r"(?i)^(?:[0-9][0-9.,\s]*\s*(?:[KMB]|tys\.|mln|mld|mio\.|mrd\.|tsd\.|md|mil|mi|bi)?\s*(?:d[ei]\s+)?(?:plays?|views?|odtworze[^\s0-9]*|wyświetle[^\s0-9]*|wiedergaben|aufrufe|reprodu[^\s0-9]+|riprodu[^\s0-9]+|visuali[^\s0-9]+|lectures?|vues?)|tocou\s+[0-9][0-9.,\s]*\s*(?:mil|mi|bi)?\s*vez(?:es)?)$"
    )
    .is_match(text)
}

// licznik odsłuchań i czas z kafelka to nie wykonawca, a trafiłyby do MediaSession, Discorda i scrobbli
pub fn tidy_byline(artist: &str) -> String {
    if !artist.contains('•') {
        return artist.into();
    }
    let a = re!(r"\s*•\s*,\s*•\s*").replace_all(artist, ", ");
    let a = re!(r"\s*•\s*([&/+])\s*•\s*").replace_all(&a, " ${1} ");
    let parts: Vec<&str> = a.split(" • ").collect();
    let clock = re!(
        r"(?i)^(?:no views|[0-9]{1,2}(?::[0-9]{2}){1,2}|[0-9]+\s*min(?:\s*[0-9]+\s*s(?:ec)?)?|[0-9]+\s*s(?:ec)?)$"
    );
    let kept: Vec<&str> = parts
        .iter()
        .copied()
        .filter(|p| !is_play_count(p.trim()) && !clock.is_match(p.trim()))
        .collect();
    let shown = if kept.is_empty() { parts } else { kept };
    shown.join(" • ")
}

#[derive(Default)]
struct Refs {
    artists: Vec<Named>,
    album_id: Option<String>,
    album: Option<String>,
    play_count: Option<String>,
}

pub(super) const UPLOADED_ALBUM: &str = "FEmusic_library_privately_owned_release_detail";

// wykonawca (UC…) i album (MPRE…) z runów bylinu, żeby dało się otworzyć ich strony, oraz licznik odtworzeń
fn refs_from_runs<'a>(runs: impl IntoIterator<Item = &'a Value>) -> Refs {
    let mut out = Refs::default();
    for run in runs {
        let Some(id) = run["navigationEndpoint"]["browseEndpoint"]["browseId"].as_str() else {
            let text = js_text(&run["text"]);
            if out.play_count.is_none() && is_play_count(text.trim()) {
                out.play_count = non_empty(text.trim());
            }
            continue;
        };
        if id.starts_with("UC") {
            if out.artists.iter().all(|a| a.id != id) {
                out.artists.push(Named {
                    id: id.into(),
                    name: js_text(&run["text"]).trim().into(),
                });
            }
        } else if out.album_id.is_none()
            && (id.starts_with("MPRE") || id.starts_with(UPLOADED_ALBUM))
        {
            out.album_id = Some(id.into());
            out.album = non_empty(js_text(&run["text"]).trim());
        }
    }
    out
}

// album wiersza playlisty siedzi w 2. lub 3. kolumnie, nie w podtytule
fn row_runs(r: &Value) -> impl Iterator<Item = &Value> {
    let cols = arr(&r["flexColumns"]).iter().skip(1);
    arr(&r["subtitle"]["runs"]).iter().chain(
        cols.flat_map(|c| arr(&c["musicResponsiveListItemFlexColumnRenderer"]["text"]["runs"])),
    )
}

fn history_token(r: &Value) -> Option<String> {
    arr(&r["menu"]["menuRenderer"]["items"])
        .iter()
        .map(|i| &i["menuServiceItemRenderer"])
        .find(|m| m["icon"]["iconType"] == "REMOVE_FROM_HISTORY")
        .and_then(|m| text(&m["serviceEndpoint"]["feedbackEndpoint"]["feedbackToken"]))
        .map(String::from)
}

fn with_refs(mut track: Track, refs: Refs) -> Track {
    track.artist_id = refs.artists.first().map(|a| a.id.clone());
    if refs.artists.len() > 1 {
        track.artists = refs.artists;
    }
    track.album_id = refs.album_id;
    track.album = refs.album;
    track.play_count = refs.play_count;
    track
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Credits {
    title: String,
    names: Vec<String>,
}

/// Wykonawcy, autorzy, producenci i wytwórnia; pusto przy teledysku i pliku użytkownika.
pub fn song_credits(page: &Value) -> Vec<Credits> {
    let dialog = find_renderer(
        &page["onResponseReceivedActions"],
        "dismissableDialogRenderer",
    )
    .unwrap_or(&NULL);
    arr(&dialog["sections"])
        .iter()
        .map(|s| &s["dismissableDialogContentSectionRenderer"])
        .map(|s| Credits {
            title: runs_text(&s["title"]),
            names: runs_text(&s["subtitle"])
                .lines()
                .map(str::trim)
                .filter(|n| !n.is_empty())
                .map(String::from)
                .collect(),
        })
        .filter(|c| !c.names.is_empty())
        .collect()
}

#[derive(Serialize, Debug, PartialEq)]
pub struct TastePick {
    name: String,
    cover: String,
    selection: String,
    impression: String,
}

/// Wykonawcy z pytania YouTube Music „kogo lubisz”; bez konta strona ich nie ma.
pub fn taste_picks(page: &Value) -> Vec<TastePick> {
    arr(&page["contents"]["tastebuilderRenderer"]["contents"])
        .iter()
        .flat_map(|l| arr(&l["tastebuilderItemListRenderer"]["contents"]))
        .map(|i| &i["tastebuilderItemRenderer"])
        .filter_map(|i| {
            Some(TastePick {
                name: non_empty(&runs_text(&i["title"]))?,
                cover: thumbnails(i)
                    .last()
                    .map(|t| t.url.into())
                    .unwrap_or_default(),
                selection: text(&i["selectionFormValue"])?.into(),
                impression: text(&i["impressionFormValue"])?.into(),
            })
        })
        .collect()
}

pub fn episode_about(page: &Value) -> String {
    let shelf = &page["contents"]["twoColumnBrowseResultsRenderer"]["secondaryContents"];
    let about = find_renderer(shelf, "musicDescriptionShelfRenderer").unwrap_or(&NULL);
    arr(&about["description"]["runs"])
        .iter()
        .map(|run| {
            let url = text(&run["navigationEndpoint"]["urlEndpoint"]["url"]);
            url.map_or_else(|| js_text(&run["text"]), String::from)
        })
        .collect::<String>()
        .trim()
        .into()
}

fn has_video_type(r: &Value, kind: &str) -> bool {
    let play = &r["overlay"]["musicItemThumbnailOverlayRenderer"]["content"]
        ["musicPlayButtonRenderer"]["playNavigationEndpoint"];
    let title = &flex_runs(r, 0)[0]["navigationEndpoint"];
    [&r["onTap"], &r["navigationEndpoint"], play, title]
        .iter()
        .any(|n| {
            n["watchEndpoint"]["watchEndpointMusicSupportedConfigs"]["watchEndpointMusicConfig"]
                ["musicVideoType"]
                == kind
        })
}

fn is_episode(r: &Value) -> bool {
    // własny wiersz mają tylko odcinki; tylko w nim są te dwa pola
    t(&r["secondTitle"])
        || t(&r["playbackProgress"])
        || has_video_type(r, "MUSIC_VIDEO_TYPE_PODCAST_EPISODE")
}

pub const UPLOADED_TYPE: &str = "MUSIC_VIDEO_TYPE_PRIVATELY_OWNED_TRACK";

fn upload_id(r: &Value) -> Option<String> {
    let delete = |i: &Value| {
        let ask = &i["menuNavigationItemRenderer"]["navigationEndpoint"]["confirmDialogEndpoint"];
        let button = &ask["content"]["confirmDialogRenderer"]["confirmButton"]["buttonRenderer"];
        text(&button["command"]["musicDeletePrivatelyOwnedEntityCommand"]["entityId"])
            .map(String::from)
    };
    has_video_type(r, UPLOADED_TYPE).then(|| {
        let menu = arr(&r["menu"]["menuRenderer"]["items"]);
        menu.iter().find_map(delete).unwrap_or_default()
    })
}

/// Odcinek: wykonawcą jest audycja, a data i długość idą do dopisku. Wgrany plik dostaje swoje id.
fn with_kind(mut track: Track, r: &Value, l: &Labels) -> Track {
    track.upload = upload_id(r);
    track.clip = has_video_type(r, "MUSIC_VIDEO_TYPE_OMV");
    track.not_song = track.clip || has_video_type(r, "MUSIC_VIDEO_TYPE_UGC") || is_episode(r);
    if !is_episode(r) {
        return track;
    }
    let second = &r["secondTitle"];
    let show = arr(&second["runs"])
        .iter()
        .chain(row_runs(r))
        .chain(arr(&r["longBylineText"]["runs"]))
        .find_map(|run| {
            let id = run["navigationEndpoint"]["browseEndpoint"]["browseId"].as_str()?;
            let name = js_text(&run["text"]).trim().to_string();
            id.starts_with("MPSP").then(|| (id.to_string(), name))
        });
    let name = show
        .as_ref()
        .map(|s| s.1.clone())
        .or_else(|| non_empty(&runs_text(second)));
    let length = &r["playbackProgress"]["musicPlaybackProgressRenderer"]["durationText"]["runs"];
    let mut note: Vec<String> = Vec::new();
    for run in row_runs(r).chain(arr(length)) {
        let part = js_text(&run["text"]).trim().to_string();
        let known = part.is_empty()
            || part == "•"
            || name.as_ref() == Some(&part)
            || BYLINE_TYPE_WORDS.contains(&part.as_str())
            || is_play_count(&part)
            || note.contains(&part);
        if !known {
            note.push(part);
        }
    }
    track.artist = name.unwrap_or_else(|| l.various_artists.clone());
    track.show = Some(show.map(|s| s.0).unwrap_or_default());
    track.note = non_empty(&note.join(" • "));
    track
}

pub fn resolve_feed_item(
    video_id: Option<&str>,
    browse_id: Option<&str>,
    page_type: &str,
    subtitle: &str,
    primary_is_browse: Option<bool>,
) -> Option<(String, &'static str)> {
    let video = video_id.filter(|v| !v.is_empty());
    let browse =
        browse_id
            .filter(|b| !b.is_empty())
            .map(|b| if b.starts_with("MPLAUC") { &b[4..] } else { b });
    let page = page_type.to_uppercase();
    let profile_word = re!(r"(?-u:\b)(profile|profil)(?-u:\b)").is_match(&subtitle.to_lowercase());
    let primary = primary_is_browse.unwrap_or(browse.is_some() && video.is_none());
    let found = |id: &str, kind: &'static str| Some((id.to_string(), kind));
    let playlist_like =
        |b: &str| b.starts_with("VL") || b.starts_with("PL") || b.starts_with("MPSP");

    if let Some(b) = browse {
        if page == "MUSIC_PAGE_TYPE_ARTIST"
            || page == "MUSIC_PAGE_TYPE_USER_CHANNEL"
            || (primary
                && b.starts_with("UC")
                && !page.contains("ALBUM")
                && !page.contains("PLAYLIST"))
        {
            let profile = page == "MUSIC_PAGE_TYPE_USER_CHANNEL" || profile_word;
            return found(b, if profile { "profile" } else { "artist" });
        }
        // MPED to strona odcinka z id filmu w środku; jako „album” otworzyłaby pustą stronę zamiast grać
        if let Some(rest) = b.strip_prefix("MPED") {
            return found(video.unwrap_or(rest), "track");
        }
        if page == "MUSIC_PAGE_TYPE_ALBUM" {
            return found(b, "album");
        }
        if page == "MUSIC_PAGE_TYPE_PLAYLIST" || page.contains("PODCAST") {
            return found(
                b,
                if page.contains("PODCAST") {
                    "podcast"
                } else {
                    "playlist"
                },
            );
        }
        if b.starts_with("MPREb") || b.starts_with("OLAK5uy") {
            return found(b, "album");
        }
        if to_plain_playlist_id(b).starts_with("RD") || (primary && playlist_like(b)) {
            return found(b, "playlist");
        }
    }
    if let Some(v) = video {
        return found(v, "track");
    }
    let b = browse?;
    if playlist_like(b) || b.starts_with("MPPL") {
        return found(b, "playlist");
    }
    if b.starts_with("UC") {
        return found(b, if profile_word { "profile" } else { "artist" });
    }
    found(b, "album")
}

fn flex_runs(r: &Value, col: usize) -> &Value {
    &r["flexColumns"][col]["musicResponsiveListItemFlexColumnRenderer"]["text"]["runs"]
}

fn item_title(r: &Value, l: &Labels) -> String {
    let title = join_text(arr(or([&r["title"]["runs"], flex_runs(r, 0)])));
    if title.is_empty() {
        l.unknown_track.clone()
    } else {
        title
    }
}

fn item_artist(r: &Value, l: &Labels) -> String {
    let artist = byline_from_runs(arr(or([&r["subtitle"]["runs"], flex_runs(r, 1)])));
    if artist.is_empty() {
        l.various_artists.clone()
    } else {
        artist
    }
}

// wiersze i kolejka mają plakietki w `badges`, karty i albumy w `subtitleBadges`
fn explicit(r: &Value) -> bool {
    let all = arr(&r["badges"]).iter().chain(arr(&r["subtitleBadges"]));
    all.into_iter()
        .any(|b| b["musicInlineBadgeRenderer"]["icon"]["iconType"] == "MUSIC_EXPLICIT_BADGE")
}

fn track_of(
    r: &Value,
    id: String,
    kind: &'static str,
    title: String,
    artist: String,
    vid: Option<&str>,
) -> Track {
    let c = covers_for(&thumbnails(r), vid, &title);
    Track {
        id,
        kind,
        title,
        artist,
        cover: c.cover,
        cover_small: c.small,
        cover_large: c.large,
        duration_sec: duration_sec(r),
        explicit: explicit(r),
        liked: r["menu"]["menuRenderer"]["topLevelButtons"][0]["likeButtonRenderer"]["likeStatus"]
            == "LIKE",
        ..Default::default()
    }
}

fn first_str<const N: usize>(vals: [&Value; N]) -> Option<&str> {
    or(vals).as_str()
}

// utwór niedostępny w regionie ma wciąż videoId, ale w kolejce skończyłby się błędem odtwarzania
fn greyed(r: &Value) -> bool {
    r["musicItemRendererDisplayPolicy"] == "MUSIC_ITEM_RENDERER_DISPLAY_POLICY_GREY_OUT"
}

/// Ile wierszy strony jest niedostępnych; strona z samymi takimi to jeszcze nie koniec listy.
pub fn greyed_count(v: &Value) -> usize {
    match v {
        Value::Array(a) => a.iter().map(greyed_count).sum(),
        Value::Object(o) => usize::from(greyed(v)) + o.values().map(greyed_count).sum::<usize>(),
        _ => 0,
    }
}

fn extract_items(contents: &[Value], l: &Labels) -> Vec<Track> {
    let mut items = Vec::new();
    for content in contents {
        let episode = &content["musicMultiRowListItemRenderer"];
        let nested = or([
            &content["richItemRenderer"]["content"],
            &content["musicResponsiveListItemRenderer"],
            &content["musicTwoRowItemRenderer"],
            &content["gridVideoRenderer"],
        ]);
        let r = if episode.is_object() {
            episode
        } else {
            let bare = if t(nested) && !t(&nested["musicTwoRowItemRenderer"]) {
                nested
            } else {
                &NULL
            };
            or([
                &nested["musicResponsiveListItemRenderer"],
                &nested["musicTwoRowItemRenderer"],
                &nested["gridVideoRenderer"],
                &content["musicResponsiveListItemRenderer"],
                &content["musicTwoRowItemRenderer"],
                &content["gridVideoRenderer"],
                bare,
            ])
        };
        if !r.is_object() || greyed(r) {
            continue;
        }
        let vid = video_id(r);
        if vid.is_none()
            && t(&r["navigationEndpoint"]["watchPlaylistEndpoint"])
            && r["flexColumns"].as_array().is_some_and(|c| c.len() < 2)
        {
            continue;
        }
        let playlist_id = first_str([
            &r["navigationEndpoint"]["watchPlaylistEndpoint"]["playlistId"],
            &r["playNavigationEndpoint"]["watchPlaylistEndpoint"]["playlistId"],
            &r["overlay"]["musicItemThumbnailOverlayRenderer"]["content"]
                ["musicPlayButtonRenderer"]["playNavigationEndpoint"]["watchPlaylistEndpoint"]
                ["playlistId"],
            &r["doubleTapCommand"]["watchPlaylistEndpoint"]["playlistId"],
            &r["playlistId"],
        ]);
        let first_run_browse = &flex_runs(r, 0)[0]["navigationEndpoint"]["browseEndpoint"];
        let mut browse = first_str([
            &r["navigationEndpoint"]["browseEndpoint"]["browseId"],
            &r["title"]["runs"][0]["navigationEndpoint"]["browseEndpoint"]["browseId"],
            &first_run_browse["browseId"],
            &r["browseEndpoint"]["browseId"],
        ])
        .map(String::from);
        if browse.is_none() {
            browse = playlist_id
                .map(to_playlist_browse_id)
                .filter(|b| !b.is_empty());
        }
        if let Some(b) = browse
            .as_deref()
            .and_then(|b| b.strip_prefix("MPLA"))
            .filter(|b| b.starts_with("UC"))
        {
            browse = Some(b.to_string());
        }
        if vid.is_none() && browse.is_none() {
            continue;
        }
        let title = item_title(r, l);
        let artist = item_artist(r, l);
        let row_browse = or([
            &r["navigationEndpoint"]["browseEndpoint"],
            &r["title"]["runs"][0]["navigationEndpoint"]["browseEndpoint"],
            first_run_browse,
            &r["browseEndpoint"],
        ]);
        let page_type = row_browse["browseEndpointContextSupportedConfigs"]
            ["browseEndpointContextMusicConfig"]["pageType"]
            .as_str()
            .unwrap_or("");
        let Some((id, kind)) = resolve_feed_item(
            vid.as_deref(),
            browse.as_deref(),
            page_type,
            &artist,
            Some(t(&row_browse["browseId"])),
        ) else {
            continue;
        };
        let mut track = track_of(r, id, kind, title, artist, vid.as_deref());
        // audycja bez podpisu nie ma autora, a „Różni wykonawcy” pod nią to nieprawda
        if kind == "podcast" && track.artist == l.various_artists {
            track.artist.clear();
        }
        items.push(if kind == "track" {
            track.history_token = history_token(r);
            with_kind(with_refs(track, refs_from_runs(row_runs(r))), r, l)
        } else {
            track
        });
    }
    items
}

/// Kraje z listy rozwijanej na stronie przebojów i ten, który YouTube wybrał.
pub fn chart_countries(data: &Value) -> (Vec<String>, Option<String>) {
    let picks = arr(&data["frameworkUpdates"]["entityBatchUpdate"]["mutations"])
        .iter()
        .map(|m| &m["payload"]["musicFormBooleanChoice"])
        .filter_map(|c| Some((text(&c["opaqueToken"])?.to_string(), c["selected"] == true)));
    let (mut all, mut chosen) = (Vec::new(), None);
    for (code, on) in picks {
        if on {
            chosen = Some(code.clone());
        }
        all.push(code);
    }
    (all, chosen)
}

pub struct ReleaseRow {
    pub track: Track,
    /// „Singiel” albo „EP” w języku aplikacji; półka albumów nie podaje nic.
    pub kind: String,
    pub year: i32,
}

/// Półki z płytami na stronie wykonawcy, każda ułożona od najnowszych.
pub fn release_shelves(data: &Value, l: &Labels) -> Vec<Vec<ReleaseRow>> {
    let page = &data["contents"]["singleColumnBrowseResultsRenderer"]["tabs"][0]["tabRenderer"]
        ["content"]["sectionListRenderer"]["contents"];
    let row = |item: &Value| {
        let runs = arr(&item["musicTwoRowItemRenderer"]["subtitle"]["runs"]);
        let year = runs.last().and_then(|r| text(&r["text"]))?.trim();
        let kind = runs.first().and_then(|r| text(&r["text"]))?.trim();
        Some(ReleaseRow {
            track: extract_items(std::slice::from_ref(item), l)
                .into_iter()
                .find(|t| t.id.starts_with("MPRE"))?,
            kind: if kind == year { "" } else { kind }.into(),
            year: year.parse().ok()?,
        })
    };
    let shelves = arr(page).iter().map(|s| {
        let items = arr(&s["musicCarouselShelfRenderer"]["contents"]);
        items.iter().filter_map(row).collect::<Vec<_>>()
    });
    shelves.filter(|rows| !rows.is_empty()).collect()
}

/// Utwory albumu, które już można odtworzyć, i liczba wszystkich.
pub fn tracks_out(album: &Value) -> (Vec<&str>, usize) {
    let shelf = &album["contents"]["twoColumnBrowseResultsRenderer"]["secondaryContents"]
        ["sectionListRenderer"]["contents"][0]["musicShelfRenderer"];
    let rows = arr(&shelf["contents"]);
    let out = rows
        .iter()
        .map(|r| &r["musicResponsiveListItemRenderer"])
        .filter(|r| !greyed(r))
        .filter_map(|r| text(&r["playlistItemData"]["videoId"]));
    (out.collect(), rows.len())
}

const SHELF_KEYS: [&str; 10] = [
    "musicCarouselShelfRenderer",
    "musicShelfRenderer",
    "musicCardShelfRenderer",
    "musicImmersiveCarouselShelfRenderer",
    "musicPlaylistShelfRenderer",
    "musicGridRenderer",
    "gridRenderer",
    "richShelfRenderer",
    "musicShelfContinuation",
    "gridContinuation",
];

fn card_items(card: &Value, l: &Labels) -> Vec<Track> {
    let mut r = Map::new();
    let play = &card["thumbnailOverlay"]["musicItemThumbnailOverlayRenderer"]["content"]
        ["musicPlayButtonRenderer"]["playNavigationEndpoint"];
    for (key, v) in [
        ("title", &card["title"]),
        ("subtitle", &card["subtitle"]),
        ("subtitleBadges", &card["subtitleBadges"]),
        ("thumbnailRenderer", &card["thumbnail"]),
        ("thumbnail", &card["thumbnail"]),
        (
            "navigationEndpoint",
            or([&card["onTap"], &card["navigationEndpoint"]]),
        ),
        ("overlay", or([&card["thumbnailOverlay"], &card["overlay"]])),
        ("playlistItemData", &card["playlistItemData"]),
        ("playNavigationEndpoint", or([&card["onTap"], play])),
    ] {
        if !v.is_null() {
            r.insert(key.into(), v.clone());
        }
    }
    let wrapped = serde_json::json!({ "musicTwoRowItemRenderer": r });
    let mut all = extract_items(std::slice::from_ref(&wrapped), l);
    let mut more = extract_items(arr(&card["contents"]), l);
    // utwory w karcie wykonawcy mają podpis „Utwór • 1:36”, więc parser brał czas za wykonawcę
    let owner = match all.first() {
        Some(own) if own.kind == "artist" => own.title.clone(),
        _ => String::new(),
    };
    for m in &mut more {
        if clock_duration(&m.artist).is_some() {
            m.artist = owner.clone();
        }
    }
    all.extend(more);
    all
}

fn shelf_section(obj: &Value, renderer: &Value, l: &Labels) -> Option<Section> {
    let head = &renderer["header"]["musicCarouselShelfBasicHeaderRenderer"];
    let title = [
        &head["title"],
        &renderer["header"]["musicShelfHeaderRenderer"]["title"],
        &renderer["header"]["gridHeaderRenderer"]["title"],
        &renderer["title"],
        &renderer["header"]["title"],
    ]
    .into_iter()
    .find_map(first_text)
    .unwrap_or_else(|| l.section_title.clone());
    let more_ep = nullish([
        &head["moreContentButton"]["buttonRenderer"]["navigationEndpoint"]["browseEndpoint"],
        &head["title"]["runs"][0]["navigationEndpoint"]["browseEndpoint"],
    ])
    .unwrap_or(&NULL);
    let more = more_ep["browseId"].as_str().map(|b| More {
        browse_id: b.into(),
        params: text(&more_ep["params"]).map(String::from),
    });
    let contents = arr(&renderer["contents"]);
    let layout = if t(&obj["musicCarouselShelfRenderer"])
        && !contents.is_empty()
        && contents
            .iter()
            .all(|c| t(&c["musicResponsiveListItemRenderer"]))
    {
        Some("list")
    } else if t(&obj["gridRenderer"]) || t(&obj["musicGridRenderer"]) {
        Some("grid")
    } else {
        None
    };
    let card = &obj["musicCardShelfRenderer"];
    let items = if t(card) {
        card_items(card, l)
    } else {
        extract_items(arr(or([&renderer["contents"], &renderer["items"]])), l)
    };
    (!items.is_empty()).then(|| Section {
        title,
        items,
        more,
        strapline: first_text(&head["strapline"]),
        layout,
    })
}

fn find_shelves(obj: &Value, l: &Labels, out: &mut Vec<Section>) {
    let o = match obj {
        Value::Array(a) => {
            for x in a {
                find_shelves(x, l, out);
            }
            return;
        }
        Value::Object(o) => o,
        _ => return,
    };
    let renderer = SHELF_KEYS.iter().map(|k| &obj[*k]).find(|v| t(v));
    if let Some(r) = renderer {
        out.extend(shelf_section(obj, r, l));
    }
    let nested = &obj["itemSectionRenderer"]["contents"];
    if t(nested) && renderer.is_none() {
        let items = extract_items(arr(nested), l);
        if !items.is_empty() {
            out.push(Section {
                title: l.search_results.clone(),
                items,
                ..Default::default()
            });
        }
    }
    let rich = &obj["richSectionRenderer"]["content"];
    if t(rich) {
        find_shelves(rich, l, out);
    }
    for (k, v) in o {
        if !SHELF_KEYS.contains(&k.as_str()) {
            find_shelves(v, l, out);
        }
    }
}

pub fn parse_shelves(data: &Value, l: &Labels) -> Vec<Section> {
    let mut found = Vec::new();
    find_shelves(data, l, &mut found);
    let mut merged: Vec<Section> = Vec::new();
    for section in found {
        let Some(at) = merged.iter().position(|s| s.title == section.title) else {
            merged.push(section);
            continue;
        };
        let existing = &mut merged[at];
        let mut seen: HashSet<String> = existing.items.iter().map(|i| i.id.clone()).collect();
        for item in section.items {
            if seen.insert(item.id.clone()) {
                existing.items.push(item);
            }
        }
    }
    merged
}

fn all_tracks(obj: &Value, l: &Labels, out: &mut Vec<Track>) {
    let o = match obj {
        Value::Array(a) => {
            for x in a {
                all_tracks(x, l, out);
            }
            return;
        }
        Value::Object(o) => o,
        _ => return,
    };
    // para utwór/teledysk: drugi ma inne videoId, więc radio zagrałoby tę samą piosenkę dwa razy
    let wrapped = &obj["playlistPanelVideoWrapperRenderer"];
    if t(wrapped) {
        return all_tracks(&wrapped["primaryRenderer"], l, out);
    }
    let panel = &obj["playlistPanelVideoRenderer"];
    if t(panel) {
        if let Some(vid) = video_id(panel) {
            let title = non_empty(&join_text(arr(&panel["title"]["runs"])))
                .unwrap_or_else(|| l.unknown_track.clone());
            let byline_runs = arr(or([
                &panel["longBylineText"]["runs"],
                &panel["shortBylineText"]["runs"],
            ]));
            let byline = artist_names(byline_runs);
            let artist = non_empty(byline.split(" • ").next().unwrap_or("").trim())
                .unwrap_or_else(|| l.various_artists.clone());
            let track = track_of(panel, vid.clone(), "track", title, artist, Some(&vid));
            let track = with_refs(track, refs_from_runs(byline_runs));
            out.push(with_kind(track, panel, l));
        }
        return;
    }
    let r = or([
        &obj["musicMultiRowListItemRenderer"],
        &obj["musicResponsiveListItemRenderer"],
        &obj["musicTwoRowItemRenderer"],
    ]);
    if let Some(vid) = (t(r) && !greyed(r)).then(|| video_id(r)).flatten() {
        let track = track_of(
            r,
            vid.clone(),
            "track",
            item_title(r, l),
            item_artist(r, l),
            Some(&vid),
        );
        out.push(with_kind(
            with_refs(track, refs_from_runs(row_runs(r))),
            r,
            l,
        ));
    }
    for v in o.values() {
        all_tracks(v, l, out);
    }
}

pub fn extract_all_tracks(data: &Value, l: &Labels) -> Vec<Track> {
    let mut found = Vec::new();
    all_tracks(data, l, &mut found);
    let mut seen = HashSet::new();
    found.retain(|tr| seen.insert(tr.id.clone()));
    found
}

pub fn artist_header(data: &Value) -> Option<ArtistHeader> {
    let h = or([
        &data["header"]["musicImmersiveHeaderRenderer"],
        &data["header"]["musicVisualHeaderRenderer"],
    ]);
    if !t(h) {
        return None;
    }
    let mut thumbs: Vec<&Value> =
        arr(&h["thumbnail"]["musicThumbnailRenderer"]["thumbnail"]["thumbnails"])
            .iter()
            .collect();
    thumbs.sort_by(|a, b| dim(&a["width"]).total_cmp(&dim(&b["width"])));
    // baner ma proporcje 2,4:1, a okładki są kwadratowe, więc bierzemy gotowy rozmiar do 1920 px
    let fits = thumbs.iter().rfind(|th| dim(&th["width"]) <= 1920.0);
    let banner = [fits, thumbs.last()]
        .into_iter()
        .flatten()
        .find_map(|th| text(&th["url"]))
        .unwrap_or("")
        .to_string();
    let watch = |b: &Value| {
        text(&b["buttonRenderer"]["navigationEndpoint"]["watchEndpoint"]["playlistId"])
            .map(String::from)
    };
    let follow = &h["subscriptionButton"]["subscribeButtonRenderer"];
    let shelf = find_renderer(&data["contents"], "musicShelfRenderer").unwrap_or(&NULL);
    let songs_id = first_str([
        &shelf["bottomEndpoint"]["browseEndpoint"]["browseId"],
        &shelf["title"]["runs"][0]["navigationEndpoint"]["browseEndpoint"]["browseId"],
    ]);
    Some(ArtistHeader {
        name: runs_text(&h["title"]),
        description: runs_text(&h["description"]),
        subscribers: runs_text(&follow["subscriberCountText"]),
        listeners: runs_text(&h["monthlyListenerCount"]),
        banner,
        songs_id: songs_id.filter(|s| s.starts_with("VL")).map(String::from),
        songs_title: first_text(&shelf["header"]["musicShelfHeaderRenderer"]["title"])
            .or_else(|| first_text(&shelf["title"]))
            .unwrap_or_default(),
        shuffle_id: watch(&h["playButton"]),
        radio_id: watch(&h["startRadioButton"]),
        channel_id: text(&follow["channelId"]).map(String::from),
        subscribed: t(&follow["subscribed"]),
    })
}

/// Id listy strony i to, czy jest w bibliotece; stan jest tylko tam, gdzie YouTube daje zakładkę.
pub fn page_library(data: &Value, browse_id: &str) -> (Option<String>, Option<bool>) {
    let head = find_renderer(data, "musicResponsiveHeaderRenderer").unwrap_or(&NULL);
    let buttons = arr(&head["buttons"]);
    let id = buttons
        .iter()
        .find_map(|b| {
            let play = &b["musicPlayButtonRenderer"]["playNavigationEndpoint"];
            first_str([
                &play["watchEndpoint"]["playlistId"],
                &play["watchPlaylistEndpoint"]["playlistId"],
            ])
        })
        .unwrap_or_else(|| {
            let plain = to_plain_playlist_id(browse_id);
            plain.strip_prefix("MPSP").unwrap_or(plain)
        });
    let saved = buttons.iter().find_map(|b| {
        let mark = &b["toggleButtonRenderer"];
        let icon = mark["defaultIcon"]["iconType"].as_str()?;
        // po zalogowaniu stan bywa tylko w tym, co zrobi kliknięcie: INDIFFERENT cofa zapis
        let click = &mark["defaultServiceEndpoint"]["likeEndpoint"]["status"];
        icon.starts_with("BOOKMARK")
            .then(|| t(&mark["isToggled"]) || click == "INDIFFERENT")
    });
    let id = Some(id).filter(|i| !i.starts_with("MPRE"));
    (id.map(String::from), saved)
}

/// Token półki „Propozycje”: wisi przy liście sekcji, a nie przy utworach, i tylko na własnej playliście.
pub fn suggestions_token(data: &Value) -> Option<String> {
    find_renderer(data, "musicEditablePlaylistDetailHeaderRenderer")?;
    let list = &data["contents"]["twoColumnBrowseResultsRenderer"]["secondaryContents"]
        ["sectionListRenderer"];
    let last = arr(&list["contents"]).last().unwrap_or(&NULL);
    continuation_token(&list["continuations"]).or_else(|| {
        last.get("continuationItemRenderer")
            .and_then(|_| continuation_token(last))
    })
}

/// Propozycje i token następnych; odświeżenie oddaje samą półkę, bez listy sekcji.
pub fn suggested_songs(data: &Value, l: &Labels) -> (Vec<Track>, Option<String>) {
    let reloaded = &data["continuationContents"]["musicShelfContinuation"];
    let shelf = find_renderer(data, "musicShelfRenderer").unwrap_or(reloaded);
    let next = &shelf["continuations"][0]["reloadContinuationData"]["continuation"];
    (extract_all_tracks(shelf, l), text(next).map(String::from))
}

pub const BROWSE_PARAMS_SEP: &str = "::";

pub fn mood_groups(data: &Value) -> Vec<MoodGroup> {
    fn walk(n: &Value, out: &mut Vec<MoodGroup>) {
        let o = match n {
            Value::Array(a) => return a.iter().for_each(|x| walk(x, out)),
            Value::Object(o) => o,
            _ => return,
        };
        let grid = &n["gridRenderer"];
        if !t(grid) {
            return o.values().for_each(|x| walk(x, out));
        }
        let mut items = Vec::new();
        for it in arr(&grid["items"]) {
            let b = &it["musicNavigationButtonRenderer"];
            let ep = &b["clickCommand"]["browseEndpoint"];
            let title = runs_text(&b["buttonText"]);
            let Some(browse) = ep["browseId"].as_str().filter(|_| !title.is_empty()) else {
                continue;
            };
            let browse_id = match text(&ep["params"]) {
                Some(p) => format!("{browse}{BROWSE_PARAMS_SEP}{p}"),
                None => browse.to_string(),
            };
            // kolor przychodzi jako ARGB w jednej liczbie
            let color = match b["solid"]["leftStripeColor"].as_f64() {
                Some(argb) => format!("#{:06x}", (argb as i64) & 0xff_ffff),
                None => "#607D8B".into(),
            };
            items.push(MoodCategory {
                id: browse_id.clone(),
                title,
                browse_id,
                color,
            });
        }
        if !items.is_empty() {
            out.push(MoodGroup {
                title: runs_text(&grid["header"]["gridHeaderRenderer"]["title"]),
                items,
            });
        }
    }
    let mut out = Vec::new();
    walk(data, &mut out);
    out
}

pub fn home_chips(data: &Value) -> Vec<Chip> {
    let list = find_renderer(&data["contents"], "sectionListRenderer").unwrap_or(&NULL);
    arr(&list["header"]["chipCloudRenderer"]["chips"])
        .iter()
        .filter_map(|chip| {
            let r = &chip["chipCloudChipRenderer"];
            let ep = &r["navigationEndpoint"]["browseEndpoint"];
            let title = non_empty(&runs_text(&r["text"]))?;
            let params = ep["params"]
                .as_str()
                .filter(|_| ep["browseId"] == "FEmusic_home")?;
            Some(Chip {
                title,
                params: params.into(),
            })
        })
        .collect()
}

/// Literówka w zapytaniu: YouTube pokazał wyniki poprawionego albo tylko je proponuje (`original` puste).
/// Podpisy przychodzą gotowe w języku zapytania.
#[derive(Serialize, Default, Debug, Clone, PartialEq)]
pub struct Correction {
    pub label: String,
    pub query: String,
    pub instead: String,
    pub original: String,
}

pub fn correction(data: &Value) -> Option<Correction> {
    let query = |r: &Value, k: &str| js_text(&r[k]["searchEndpoint"]["query"]);
    let c = if let Some(r) = find_renderer(data, "showingResultsForRenderer") {
        Correction {
            label: first_text(&r["showingResultsFor"])?,
            query: query(r, "correctedQueryEndpoint"),
            instead: first_text(&r["searchInsteadFor"])?,
            original: query(r, "originalQueryEndpoint"),
        }
    } else {
        let r = find_renderer(data, "didYouMeanRenderer")?;
        Correction {
            label: first_text(&r["didYouMean"])?,
            query: query(r, "correctedQueryEndpoint"),
            ..Default::default()
        }
    };
    (!c.query.is_empty()).then_some(c)
}

// chip „Wyczyść filtry” nie ma ani tekstu, ani params, więc odpada sam
pub fn search_chips(data: &Value) -> Vec<Chip> {
    let cloud = find_renderer(data, "chipCloudRenderer").unwrap_or(&NULL);
    arr(&cloud["chips"])
        .iter()
        .filter_map(|c| {
            let r = &c["chipCloudChipRenderer"];
            Some(Chip {
                title: first_text(&r["text"])?,
                params: text(&r["navigationEndpoint"]["searchEndpoint"]["params"])?.into(),
            })
        })
        .collect()
}

pub fn suggestions(data: &Value, l: &Labels) -> Suggestions {
    let mut texts = Vec::new();
    let mut rows = Vec::new();
    for section in arr(&data["contents"]) {
        for c in arr(&section["searchSuggestionsSectionRenderer"]["contents"]) {
            // historia konta przychodzi jako historySuggestionRenderer o tym samym kształcie
            let s = nullish([
                &c["searchSuggestionRenderer"],
                &c["historySuggestionRenderer"],
            ])
            .unwrap_or(&NULL);
            if let Some(query) = text(&s["navigationEndpoint"]["searchEndpoint"]["query"]) {
                let mut runs: Vec<Run> = arr(&s["suggestion"]["runs"])
                    .iter()
                    .map(|r| Run {
                        text: js_text(&r["text"]),
                        bold: t(&r["bold"]),
                    })
                    .collect();
                if runs.is_empty() {
                    runs.push(Run {
                        text: query.into(),
                        bold: false,
                    });
                }
                texts.push(Suggestion {
                    query: query.into(),
                    runs,
                });
            } else if t(&c["musicResponsiveListItemRenderer"]) {
                rows.push(c.clone());
            }
        }
    }
    let shelf = serde_json::json!({ "musicShelfRenderer": { "contents": rows } });
    Suggestions {
        texts,
        items: parse_shelves(&shelf, l)
            .into_iter()
            .flat_map(|s| s.items)
            .map(|mut i| {
                // teledysk w podpowiedziach bywa bez wykonawcy, z samą liczbą wyświetleń
                if is_play_count(&i.artist) {
                    i.artist.clear();
                }
                i
            })
            .collect(),
    }
}

pub fn radio_chips(data: &Value) -> Vec<RadioChip> {
    let queue = find_renderer(data, "musicQueueRenderer").unwrap_or(&NULL);
    arr(&queue["subHeaderChipCloud"]["chipCloudRenderer"]["chips"])
        .iter()
        .filter_map(|c| {
            let r = &c["chipCloudChipRenderer"];
            let ep = &r["navigationEndpoint"]["queueUpdateCommand"]["fetchContentsCommand"]
                ["watchEndpoint"];
            let label = non_empty(&runs_text(&r["text"]))?;
            Some(RadioChip {
                label,
                playlist_id: ep["playlistId"].as_str()?.into(),
                params: ep["params"].as_str().unwrap_or("").into(),
                selected: t(&r["isSelected"]),
            })
        })
        .collect()
}

pub fn like_status(data: &Value) -> Option<&'static str> {
    fn walk(node: &Value, depth: usize) -> Option<&'static str> {
        if depth > 40 {
            return None;
        }
        let o = match node {
            Value::Array(a) => return a.iter().find_map(|n| walk(n, depth + 1)),
            Value::Object(o) => o,
            _ => return None,
        };
        let st = nullish([
            &node["likeButtonRenderer"]["likeStatus"],
            &node["likeStatus"],
        ])
        .and_then(Value::as_str);
        if let Some(found) = ["LIKE", "DISLIKE", "INDIFFERENT"]
            .into_iter()
            .find(|s| st == Some(*s))
        {
            return Some(found);
        }
        o.values().find_map(|v| walk(v, depth + 1))
    }
    walk(data, 0)
}

pub fn created_playlist_id(data: &Value) -> Option<String> {
    fn walk(node: &Value, depth: usize) -> Option<String> {
        if depth > 8 {
            return None;
        }
        let o = match node {
            Value::Array(a) => return a.iter().find_map(|n| walk(n, depth + 1)),
            Value::Object(o) => o,
            _ => return None,
        };
        for key in ["playlistId", "playlist_id"] {
            if let Some(id) = o
                .get(key)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                return Some(to_plain_playlist_id(id).into());
            }
        }
        o.values().find_map(|v| walk(v, depth + 1))
    }
    walk(data, 0)
}

pub fn last_url(thumbs: &Value) -> Option<String> {
    arr(thumbs)
        .last()
        .and_then(|t| t["url"].as_str())
        .map(String::from)
}

pub fn account_profile(node: &Value) -> Option<AccountProfile> {
    fn first_run(title: &Value) -> Option<String> {
        title["runs"][0]["text"]
            .as_str()
            .and_then(|s| non_empty(s.trim()))
    }
    fn walk(node: &Value, depth: usize) -> Option<AccountProfile> {
        if depth > 14 {
            return None;
        }
        let values: Vec<&Value> = match node {
            Value::Array(a) => a.iter().collect(),
            Value::Object(o) => o.values().collect(),
            _ => return None,
        };
        let active = &node["activeAccountHeaderRenderer"];
        if t(active) {
            let name = non_empty(&runs_text(&active["accountName"]))
                .or_else(|| non_empty(&runs_text(&active["title"])));
            if let Some(name) = name {
                return Some(AccountProfile {
                    name,
                    email: non_empty(&runs_text(&active["email"]))
                        .or_else(|| non_empty(&runs_text(&active["accountByline"]))),
                    avatar_url: last_url(&active["accountPhoto"]["thumbnails"]),
                });
            }
        }
        let header = &node["musicResponsiveHeaderRenderer"];
        if let Some(name) = t(&header["title"])
            .then(|| first_run(&header["title"]))
            .flatten()
        {
            return Some(AccountProfile {
                name,
                email: None,
                avatar_url: last_url(
                    &header["thumbnail"]["musicThumbnailRenderer"]["thumbnail"]["thumbnails"],
                ),
            });
        }
        let settings = &node["accountSettingsPage"];
        if let Some(name) = t(&settings["title"])
            .then(|| first_run(&settings["title"]))
            .flatten()
        {
            return Some(AccountProfile {
                name,
                email: None,
                avatar_url: None,
            });
        }
        for v in values {
            let found = match v {
                Value::Array(a) => a.iter().find_map(|item| walk(item, depth + 1)),
                _ => walk(v, depth + 1),
            };
            if found.is_some() {
                return found;
            }
        }
        None
    }
    walk(node, 0)
}

pub fn related_browse_id(data: &Value) -> Option<String> {
    match data {
        Value::Array(a) => a.iter().find_map(related_browse_id),
        Value::Object(o) => text(&data["tabRenderer"]["endpoint"]["browseEndpoint"]["browseId"])
            .filter(|id| id.starts_with("MPTRt"))
            .map(String::from)
            .or_else(|| o.values().find_map(related_browse_id)),
        _ => None,
    }
}

pub fn about_text(data: &Value) -> Option<String> {
    match data {
        Value::Array(a) => a.iter().find_map(about_text),
        Value::Object(o) => {
            let desc = &data["musicDescriptionShelfRenderer"]["description"];
            t(desc)
                .then(|| first_text(desc))
                .flatten()
                .or_else(|| o.values().find_map(about_text))
        }
        _ => None,
    }
}

/// Półka z utworami playlisty; None znaczy pustą listę, a nie błąd.
pub fn playlist_root<'a>(data: &'a Value, browse_id: &str) -> Option<&'a Value> {
    if let Some(shelf) = find_renderer(data, "musicPlaylistShelfRenderer") {
        return Some(shelf);
    }
    let plain = find_renderer(data, "musicShelfRenderer");
    if browse_id.starts_with("VL") && !is_generated_mix_id(browse_id) {
        return plain.filter(|_| browse_id == "VLSE");
    }
    Some(plain.unwrap_or(data))
}

fn session_flag(raw: &str) -> Option<bool> {
    re!(r#""key":"logged_in"\s*,\s*"value":\s*"(0|1)""#)
        .captures(raw)
        .map(|c| &c[1] == "1")
}

pub fn says_logged_out(raw: &str) -> bool {
    session_flag(raw) == Some(false)
}

pub fn says_logged_in(raw: &str) -> bool {
    let account = [
        "activeAccountHeaderRenderer",
        "accountItemRenderer",
        "\"accountItem\"",
    ]
    .iter()
    .any(|k| raw.contains(k));
    match session_flag(raw) {
        Some(flag) => flag,
        None => account,
    }
}

fn plain_runs(node: &Value) -> String {
    node.get("runs")
        .and_then(Value::as_array)
        .map(join_text)
        .unwrap_or_default()
}

pub fn parse_duration(text: &str) -> Option<f64> {
    let raw = text.trim();
    re!(r"^[0-9]+(:[0-9]{1,2}){1,2}$").is_match(raw).then(|| {
        raw.split(':').fold(0.0, |acc, part| {
            acc * 60.0 + part.parse::<f64>().unwrap_or(f64::NAN)
        })
    })
}

fn entry_from_row(r: &Value) -> Option<PlaylistEntry> {
    let data = &r["playlistItemData"];
    let video_id = text(&data["videoId"])?;
    let col = |i: usize| {
        plain_runs(&r["flexColumns"][i]["musicResponsiveListItemFlexColumnRenderer"]["text"])
    };
    let fixed =
        plain_runs(&r["fixedColumns"][0]["musicResponsiveListItemFixedColumnRenderer"]["text"]);
    // wspólna lista trzyma czas między wykonawcą a albumem; album „4:44” na zwykłej ma czas w stałej kolumnie
    let inline = parse_duration(&col(2)).filter(|_| fixed.is_empty());
    Some(PlaylistEntry {
        video_id: video_id.into(),
        set_video_id: data["playlistSetVideoId"].as_str().map(String::from),
        title: col(0),
        artist: col(1),
        album: col(if inline.is_some() { 3 } else { 2 }),
        duration_sec: inline.or_else(|| parse_duration(&fixed)),
        cover: last_url(&r["thumbnail"]["musicThumbnailRenderer"]["thumbnail"]["thumbnails"])
            .unwrap_or_default(),
    })
}

pub fn playlist_entries(data: &Value) -> Vec<PlaylistEntry> {
    #[derive(Clone, Copy, PartialEq)]
    enum Shelf {
        Playlist,
        Other,
        Suggestions,
    }
    fn walk(n: &Value, shelf: Shelf, out: &mut Vec<PlaylistEntry>) {
        let o = match n {
            Value::Array(a) => return a.iter().for_each(|x| walk(x, shelf, out)),
            Value::Object(o) => o,
            _ => return,
        };
        let row = &n["musicResponsiveListItemRenderer"];
        if t(row) {
            // utwór spoza playlisty nie ma w niej slotu, więc w zwykłej półce to propozycja w dowolnym języku
            let slot = t(&row["playlistItemData"]["playlistSetVideoId"]);
            if shelf == Shelf::Playlist || (shelf == Shelf::Other && slot) {
                out.extend(entry_from_row(row));
            }
            return;
        }
        for (k, v) in o {
            let next = match k.as_str() {
                _ if shelf == Shelf::Suggestions => shelf,
                "musicShelfRenderer"
                    if re!(r"(?i)suggest|sugest|suger|sugger|vorschl|propozy")
                        .is_match(&plain_runs(&v["title"])) =>
                {
                    Shelf::Suggestions
                }
                "musicShelfRenderer" => Shelf::Other,
                "musicPlaylistShelfRenderer" => Shelf::Playlist,
                _ => shelf,
            };
            walk(v, next, out);
        }
    }
    let mut out = Vec::new();
    walk(data, Shelf::Playlist, &mut out);
    out
}

/// To, co strona listy mówi poza utworami: autor, rok, opis i półki pod albumem.
#[derive(Serialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ListInfo {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub by: String,
    /// Brak, gdy autor nie ma strony, np. lista od YouTube Music.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub by_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub year: Option<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub about: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub shelves: Vec<Section>,
}

pub fn list_info(data: &Value, l: &Labels) -> ListInfo {
    let head = find_renderer(data, "musicResponsiveHeaderRenderer").unwrap_or(&NULL);
    // album i audycja podpisują się nad tytułem, a playlista przy awatarze autora
    let line = arr(&head["straplineTextOne"]["runs"]);
    let face = &head["facepile"]["avatarStackViewModel"];
    let by = match line {
        [] => js_text(&face["text"]["content"]).trim().to_string(),
        runs => artist_names(runs).trim().to_string(),
    };
    let person = |id: &&str| id.starts_with("UC");
    let link = |v: &Value| {
        v["browseEndpoint"]["browseId"]
            .as_str()
            .filter(person)
            .map(String::from)
    };
    let by_id = line
        .iter()
        .find_map(|r| link(&r["navigationEndpoint"]))
        .or_else(|| link(&face["rendererContext"]["commandContext"]["onTap"]["innertubeCommand"]));
    // przy playliście stoi tu rok ostatniej zmiany, a nie wydania
    let year = arr(&head["subtitle"]["runs"])
        .iter()
        .filter(|_| !line.is_empty())
        .filter_map(|r| r["text"].as_str().map(str::trim))
        .find(|y| y.len() == 4 && y.bytes().all(|b| b.is_ascii_digit()))
        .map(String::from);
    let mut shelves = Vec::new();
    let below = find_renderer(data, "secondaryContents").unwrap_or(&NULL);
    for s in arr(&below["sectionListRenderer"]["contents"]) {
        // zwykła półka to same utwory listy
        if t(&s["musicCarouselShelfRenderer"]) {
            find_shelves(s, l, &mut shelves);
        }
    }
    ListInfo {
        by,
        by_id,
        year,
        shelves,
        ..Default::default()
    }
}

pub fn playlist_head(data: &Value) -> PlaylistHead {
    fn walk(n: &Value, h: &mut PlaylistHead) {
        let o = match n {
            Value::Array(a) => return a.iter().for_each(|x| walk(x, h)),
            Value::Object(o) => o,
            _ => return,
        };
        let edit = &n["musicPlaylistEditHeaderRenderer"];
        if t(edit) {
            h.owned = true;
            if let Some(p) = edit["privacy"]
                .as_str()
                .filter(|p| ["PRIVATE", "PUBLIC", "UNLISTED"].contains(p))
            {
                h.privacy = Some(p.into());
            }
            if h.title.is_empty() {
                h.title = plain_runs(&edit["title"]);
            }
            if h.description.is_empty() {
                h.description = plain_runs(&edit["description"]);
            }
        }
        let head = or([
            &n["musicResponsiveHeaderRenderer"],
            &n["musicDetailHeaderRenderer"],
        ]);
        if t(head) {
            if h.title.is_empty() {
                h.title = plain_runs(&head["title"]);
            }
            let d = nullish([
                &head["description"]["musicDescriptionShelfRenderer"]["description"],
                &head["description"],
            ]);
            if h.description.is_empty() {
                h.description = plain_runs(d.unwrap_or(&NULL));
            }
        }
        o.values().for_each(|x| walk(x, h));
    }
    let mut h = PlaylistHead::default();
    walk(data, &mut h);
    h
}
