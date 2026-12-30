use std::collections::{BTreeSet, HashMap, HashSet};
use std::time::Instant;

use futures_util::future::join;

use super::parse::{
    non_empty, to_plain_playlist_id, to_playlist_browse_id, MoodCategory, BROWSE_PARAMS_SEP,
    LETTER_COVER,
};
use super::*;

pub(super) fn native() -> Result<(Ctx, Labels), String> {
    let lang = native_lang();
    let ctx = Ctx::with_cookie(&lang, crate::ytm_api::resolve_cookies_public())?;
    Ok((ctx, Labels::of(&lang)))
}

fn to_json(v: impl Serialize) -> Result<Value, String> {
    serde_json::to_value(v).map_err(|e| e.to_string())
}

fn text(ctx: &Ctx, key: &str) -> String {
    crate::i18n::texts(ctx.lang.code).get(key).into()
}

fn quiet<T: ?Sized>(_: &T) {}

pub(super) fn dedupe_sections(sections: Vec<Section>) -> Vec<Section> {
    let mut titles = HashSet::new();
    sections
        .into_iter()
        .filter(|s| {
            let key = s.title.trim().to_lowercase();
            !key.is_empty() && titles.insert(key)
        })
        .map(|mut s| {
            let mut ids = HashSet::new();
            s.items.retain(|i| ids.insert(i.id.clone()));
            s
        })
        .collect()
}

fn split_browse_id(raw: &str) -> (String, Option<String>) {
    match raw.split_once(BROWSE_PARAMS_SEP) {
        Some((id, params)) => (id.into(), Some(params.into())),
        None => (raw.into(), None),
    }
}

static VISITORS: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

pub(super) fn remember_visitor(sections: &[Section], visitor: &str) {
    for more in sections.iter().filter_map(|s| s.more.as_ref()) {
        if let Some(params) = &more.params {
            visitor_of_more(&more.browse_id, params, visitor);
        }
    }
}

fn visitor_of_more(browse_id: &str, params: &str, visitor: &str) {
    let key = format!("{browse_id}{BROWSE_PARAMS_SEP}{params}");
    let mut all = VISITORS.lock().unwrap_or_else(|e| e.into_inner());
    match all.iter_mut().find(|(k, _)| *k == key) {
        Some(hit) => hit.1 = visitor.into(),
        None => all.push((key, visitor.into())),
    }
    let over = all.len().saturating_sub(60);
    all.drain(..over);
}

pub(super) fn visitor_for(raw: &str) -> Option<String> {
    let all = VISITORS.lock().unwrap_or_else(|e| e.into_inner());
    all.iter().find(|(k, _)| k == raw).map(|(_, v)| v.clone())
}

async fn sections_of(ctx: &Ctx, l: &Labels, raw: &str) -> Vec<Section> {
    let (id, params) = split_browse_id(raw);
    let page = browse_page(ctx, l, Some(id), params, None, visitor_for(raw)).await;
    page.map(|p| dedupe_sections(p.sections))
        .unwrap_or_default()
}

fn explore_layout(title: &str) -> &'static str {
    const TRENDING: &str =
        "trending|trendy|chart|top|na czasie|przeboj|tendenc|tendanc|tendenz|angesagt\
|em alta|classific|classement|paradas";
    const VIDEOS: &str = "video|vídeo|vidéo|teledysk|clip|wideo";
    const ALBUMS: &str =
        "album|álbum|alben|single|release|nowo|neuerscheinung|nouveaut|lanzamiento\
|lançamento|novità|uscite";
    let tl = title.to_lowercase();
    let has = |words: &str| words.split('|').any(|k| tl.contains(k));
    if has(TRENDING) {
        "trending"
    } else if has(VIDEOS) {
        "videos"
    } else if has(ALBUMS) {
        "albums"
    } else {
        "carousel"
    }
}

fn is_trending20(t: &Track) -> bool {
    static RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?-u:\b)20(?-u:\b)").unwrap());
    RE.is_match(&t.title)
}

async fn first_list(ctx: &Ctx, l: &Labels, id: &str) -> Vec<Track> {
    load_items(ctx, l, id, &mut quiet).await.items
}

pub(super) async fn explore(ctx: &Ctx, l: &Labels, picked_country: bool) -> Vec<Section> {
    let top = async {
        if !picked_country {
            return Vec::new();
        }
        let charts = sections_of(ctx, l, "FEmusic_charts").await;
        let top = charts
            .iter()
            .flat_map(|s| &s.items)
            .find(|t| is_trending20(t));
        match top.map(|t| t.id.clone()) {
            Some(id) => first_list(ctx, l, &id).await,
            None => Vec::new(),
        }
    };
    let (page, top) = join(sections_of(ctx, l, "FEmusic_explore"), top).await;
    let mut explore: Vec<Section> = page
        .into_iter()
        .map(|s| match explore_layout(&s.title) {
            "trending" if !top.is_empty() => Section {
                title: s.title,
                items: top.clone(),
                ..Default::default()
            },
            _ => s,
        })
        .collect();
    if explore.is_empty() {
        explore = sections_of(ctx, l, "FEmusic_new_releases").await;
    }
    let mut merged = dedupe_sections(explore);
    merged.retain(|s| !s.items.is_empty());
    let order = ["albums", "trending", "videos", "carousel"];
    merged.sort_by_key(|s| order.iter().position(|k| *k == explore_layout(&s.title)));
    merged
}

pub const EMPTY_PAGE: &str = "empty page";

pub(super) fn shape(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::Array(a) => a.iter().for_each(|x| shape(x, out)),
        Value::Object(o) => {
            for (k, x) in o {
                if k.ends_with("Renderer") && !out.contains(k) {
                    out.push(k.clone());
                }
                if k == "messageRenderer" {
                    out.extend(x["text"]["runs"][0]["text"].as_str().map(String::from));
                }
                shape(x, out);
            }
        }
        _ => {}
    }
}

pub(super) async fn home(ctx: &Ctx, l: &Labels) -> Result<BrowsePage, String> {
    let data = browse(ctx, json!({ "browseId": "FEmusic_home" }), None).await?;
    let mut page = page_of(&data, l);
    if page.sections.is_empty() {
        let mut parts = Vec::new();
        shape(&data["contents"], &mut parts);
        crate::diag::warn(format!("[app] home: {EMPTY_PAGE}: {}", parts.join(", ")));
        page.sections = explore(ctx, l, false).await;
    }
    if page.sections.is_empty() {
        let charts = charts(ctx, l, "").await;
        page.sections = charts.map(|c| c.sections).unwrap_or_default();
    }
    if page.sections.is_empty() {
        return Err(EMPTY_PAGE.into());
    }
    Ok(page)
}

pub async fn home_native() -> Result<Value, String> {
    let (ctx, l) = native()?;
    to_json(home(&ctx, &l).await?)
}

pub async fn explore_native() -> Result<Value, String> {
    let (ctx, l) = native()?;
    to_json(explore(&ctx, &l, crate::region::picked()).await)
}

#[derive(Serialize, Debug)]
pub struct ChartsPage {
    sections: Vec<Section>,
    countries: Vec<String>,
    country: String,
}

pub(super) async fn charts(ctx: &Ctx, l: &Labels, country: &str) -> Result<ChartsPage, String> {
    let id = Some("FEmusic_charts".to_string());
    let page = browse_page(ctx, l, id, Some(country.into()), None, None).await?;
    let lists: Vec<&Track> = page
        .sections
        .iter()
        .flat_map(|s| &s.items)
        .filter(|i| i.kind == "playlist")
        .collect();
    let top = lists.iter().find(|t| is_trending20(t)).or(lists.first());
    let mut sections = Vec::new();
    if let Some(top) = top.map(|t| (t.id.clone(), t.title.clone())) {
        let items = first_list(ctx, l, &top.0).await;
        if !items.is_empty() {
            sections.push(Section {
                title: top.1,
                items,
                ..Default::default()
            });
        }
    }
    sections.extend(page.sections);
    Ok(ChartsPage {
        sections,
        countries: page.countries,
        country: page.country.unwrap_or_default(),
    })
}

pub async fn charts_native(country: String) -> Result<Value, String> {
    let (ctx, l) = native()?;
    to_json(charts(&ctx, &l, &country).await?)
}

pub async fn new_releases_native() -> Result<Value, String> {
    let (ctx, l) = native()?;
    to_json(sections_of(&ctx, &l, "FEmusic_new_releases").await)
}

#[rustfmt::skip]
type Mood = (&'static str, &'static str, &'static str, &'static str, &'static str);

#[rustfmt::skip]
const MOODS: [Mood; 12] = [
    ("chill", "Chill", "ggMPOg1uX1JOQWZFeDByc2Jm", "#4285F4", ""),
    ("christmas", "Christmas", "ggMPOg1uX280STVTNVQwRGZ0", "#0F9D58", ""),
    ("commute", "Commute", "ggMPOg1uX044Z2o5WERLckpU", "#F4B400", ""),
    ("energize", "Energize", "ggMPOg1uX2lRZUZiMnNrQnJW", "#F4B400", ""),
    ("feelgood", "Feel good", "ggMPOg1uXzZQbDB5eThLRTQ3", "#0F9D58", ""),
    ("focus", "Focus", "ggMPOg1uX0NvNGNhWThMYWRh", "#9C27B0", ""),
    ("gaming", "Gaming", "ggMPOg1uX3NmUVV4Vzl3WGQ0", "#009688", ""),
    ("party", "Party", "ggMPOg1uX2w1aW1CRDFTSUNo", "#9C27B0", ""),
    ("romance", "Romance", "ggMPOg1uX1JCQnB2QXVYVEIz", "#DB4437", ""),
    ("sad", "Sad", "ggMPOg1uX3NISTh4UmtWcFgz", "#607D8B", ""),
    ("sleep", "Sleep", "ggMPOg1uX1MxaFQ3Z0JMZkN4", "#673AB7", ""),
    ("workout", "Workout", "ggMPOg1uXzIxYkNac21YZ2Z0", "#FF5722", ""),
];

#[rustfmt::skip]
const GENRES: [Mood; 24] = [
    ("african", "African", "ggMPOg1uX0UzWGxlRE5jMDVk", "#0F9D58", "Afrykańska"),
    ("arabic", "Arabic", "ggMPOg1uX3VOQWxsblVZTFNE", "#FF9800", "Arabska"),
    ("autumn", "Autumn", "ggMPOg1uXzl4dDJmbUJXVGVU", "#795548", "Jesień"),
    ("blues", "Blues", "ggMPOg1uX2NXUkgxdW0zUHJp", "#2196F3", "Blues"),
    ("bollywood", "Bollywood & Indian", "ggMPOg1uX0JrcUJGUHhxaTFV", "#9C27B0", "Bollywood i Indie"),
    ("classical", "Classical", "ggMPOg1uX1N4VmduTmdUR3dm", "#E0E0E0", "Klasyczna"),
    ("country", "Country & Americana", "ggMPOg1uX1RXcFlyZEpRb1d3", "#2196F3", "Country i Americana"),
    ("dance", "Dance & electronic", "ggMPOg1uX1NPTld3SDN3WGs4", "#00BCD4", "Dance i elektroniczna"),
    ("decades", "Decades", "ggMPOg1uX1V4cTVVT0JjY0xI", "#4CAF50", "Dekady"),
    ("family", "Family", "ggMPOg1uXzMyY3J2SGM0bVh5", "#03A9F4", "Dla rodziny"),
    ("folk", "Folk & acoustic", "ggMPOg1uXzBTRFBmQ3N4b0R6", "#00E676", "Folk i akustyczna"),
    ("hiphop", "Hip-hop", "ggMPOg1uX2E4aVJuU05GOVQ0", "#FF5722", "Hip-hop"),
    ("indie", "Indie & alternative", "ggMPOg1uX21NWWpBbU01SDgy", "#9E9E9E", "Indie i alternatywa"),
    ("jpop", "J-Pop", "ggMPOg1uXzAwSjVITDBZckJR", "#E91E63", "J-Pop"),
    ("jazz", "Jazz", "ggMPOg1uX3lPcDFRaE9wM1BS", "#3F51B5", "Jazz"),
    ("kpop", "K-Pop", "ggMPOg1uX0JrbjBDOFFPSzJW", "#AB47BC", "K-Pop"),
    ("latin", "Latin", "ggMPOg1uX29wWTRjMHV1dWN5", "#FFC107", "Latynoska"),
    ("mandopop", "Mandopop & cantopop", "ggMPOg1uX2hXVUQwc0JTNXlE", "#F44336", "Mandopop i cantopop"),
    ("metal", "Metal", "ggMPOg1uXzdlSXhKZ0hMV1Z4", "#9E9E9E", "Metal"),
    ("pop", "Pop", "ggMPOg1uX1BmNzc2V2p0YXJ5", "#E040FB", "Pop"),
    ("rnb", "R&B & soul", "ggMPOg1uX2JxQ2hxc2J5UFhR", "#7E57C2", "R&B i soul"),
    ("reggae", "Reggae & caribbean", "ggMPOg1uX1JUc2lFcDFuUUth", "#FFEB3B", "Reggae i karaibska"),
    ("rock", "Rock", "ggMPOg1uXzJKTm5jUEZ5Uzlu", "#F44336", "Rock"),
    ("soundtracks", "Soundtracks & musicals", "ggMPOg1uX2tWZXBsRm05cHNR", "#00BCD4", "Ścieżki dźwiękowe i musicale"),
];

const MOOD_BROWSE_ID: &str = "FEmusic_moods_and_genres_category";

fn mood_browse(params: &str) -> String {
    format!("{MOOD_BROWSE_ID}{BROWSE_PARAMS_SEP}{params}")
}

fn mood_label(lang: &str, m: &Mood) -> String {
    if MOODS.iter().any(|x| x.0 == m.0) {
        let key = if m.0 == "feelgood" { "feelGood" } else { m.0 };
        let own = crate::i18n::texts(lang).get(key).to_string();
        if !own.is_empty() {
            return own;
        }
    }
    let name = if lang == "pl" && !m.4.is_empty() {
        m.4
    } else {
        m.1
    };
    name.into()
}

pub(super) fn fallback_mood_groups(lang: &str) -> Vec<MoodGroup> {
    let t = crate::i18n::texts(lang);
    let group = |title: &str, cats: &[Mood]| MoodGroup {
        title: title.into(),
        items: cats
            .iter()
            .map(|c| MoodCategory {
                id: mood_browse(c.2),
                title: mood_label(lang, c),
                browse_id: mood_browse(c.2),
                color: c.3.into(),
            })
            .collect(),
    };
    vec![
        group(t.get("moodsMoments"), &MOODS),
        group(t.get("genres"), &GENRES),
    ]
}

pub async fn mood_groups_native() -> Result<Value, String> {
    let (ctx, _) = native()?;
    let groups = mood_groups_of(&ctx).await.unwrap_or_default();
    if groups.is_empty() {
        return to_json(fallback_mood_groups(ctx.lang.code));
    }
    to_json(groups)
}

pub fn mood_browse_id(category_id: &str) -> Option<String> {
    if category_id.contains(BROWSE_PARAMS_SEP) {
        return Some(category_id.into());
    }
    let hit = MOODS.iter().chain(&GENRES).find(|c| c.0 == category_id);
    hit.map(|c| mood_browse(c.2))
}

fn is_personal_mix(t: &Track) -> bool {
    to_plain_playlist_id(&t.id).starts_with("RDTMAK")
}

async fn mood_mixes(ctx: &Ctx, l: &Labels, name: &str) -> Vec<Track> {
    if ctx.authorization().is_empty() {
        return Vec::new();
    }
    let home = Some("FEmusic_home".to_string());
    let Ok(home) = browse_page(ctx, l, home, None, None, None).await else {
        return Vec::new();
    };
    let want = name.trim().to_lowercase();
    let Some(chip) = home
        .chips
        .iter()
        .find(|c| c.title.trim().to_lowercase() == want)
    else {
        return Vec::new();
    };
    let feed = sections_of(
        ctx,
        l,
        &format!("FEmusic_home{BROWSE_PARAMS_SEP}{}", chip.params),
    )
    .await;
    let shelf = feed
        .into_iter()
        .find(|s| s.items.iter().any(is_personal_mix));
    shelf
        .map(|s| s.items.into_iter().filter(is_personal_mix).collect())
        .unwrap_or_default()
}

pub(super) async fn mood_page(ctx: &Ctx, l: &Labels, browse_id: &str, name: &str) -> Vec<Section> {
    let with_mixes = !name.is_empty() && !browse_id.starts_with("FEmusic_home");
    let mixes = async {
        if with_mixes {
            mood_mixes(ctx, l, name).await
        } else {
            Vec::new()
        }
    };
    let (page, mixes) = join(sections_of(ctx, l, browse_id), mixes).await;
    if mixes.is_empty() || page.iter().any(|s| s.items.iter().any(is_personal_mix)) {
        return page;
    }
    let head = Section {
        title: text(ctx, "mixesForYou"),
        items: mixes,
        ..Default::default()
    };
    dedupe_sections([vec![head], page].concat())
}

pub async fn mood_page_native(browse_id: String, name: String) -> Result<Value, String> {
    let (ctx, l) = native()?;
    to_json(mood_page(&ctx, &l, &browse_id, &name).await)
}

pub(super) fn retitled(mut sections: Vec<Section>, default: &str, title: &str) -> Vec<Section> {
    if let [only] = sections.as_mut_slice() {
        if only.title == default && !title.is_empty() {
            only.title = title.into();
        }
    }
    sections
}

pub async fn browse_sections_native(browse_id: String, title: String) -> Result<Value, String> {
    let (ctx, l) = native()?;
    let sections = sections_of(&ctx, &l, &browse_id).await;
    to_json(retitled(sections, &l.section_title, &title))
}

#[derive(Serialize, Debug)]
pub struct ArtistPage {
    header: Option<ArtistHeader>,
    sections: Vec<Section>,
    #[serde(skip_serializing_if = "Option::is_none")]
    visitor: Option<String>,
}

pub(super) async fn artist_page(ctx: &Ctx, l: &Labels, browse_id: &str) -> ArtistPage {
    let id = Some(browse_id.to_string());
    let Ok(page) = browse_page(ctx, l, id, None, None, None).await else {
        return ArtistPage {
            header: None,
            sections: Vec::new(),
            visitor: None,
        };
    };
    let sections = dedupe_sections(page.sections);
    if let Some(v) = &page.visitor {
        remember_visitor(&sections, v);
    }
    ArtistPage {
        header: page.header,
        sections,
        visitor: page.visitor,
    }
}

pub async fn artist_native(browse_id: String) -> Result<Value, String> {
    let (ctx, l) = native()?;
    to_json(artist_page(&ctx, &l, &browse_id).await)
}

pub async fn artist_opened_native(
    browse_id: String,
    shown: impl FnOnce(Value) + Send,
) -> Result<Value, String> {
    let name = format!("artist:{browse_id}");
    let place = crate::offline_pages::place(&name);
    let last = async {
        let page = crate::offline_pages::load(&name).await?;
        let visitor = page["visitor"].as_str().unwrap_or_default();
        for more in arr(&page["sections"]).iter().map(|s| &s["more"]) {
            if let (Some(id), Some(params)) = (more["browseId"].as_str(), more["params"].as_str()) {
                visitor_of_more(id, params, visitor);
            }
        }
        shown(page.clone());
        Some(page)
    };
    let (last, got) = join(last, artist_native(browse_id)).await;
    let got = got?;
    if got["header"].is_null() {
        return Ok(match last {
            Some(mut page) => {
                page["copy"] = true.into();
                page
            }
            None => got,
        });
    }
    crate::offline_pages::save(&place, &got);
    Ok(got)
}

const PHOTO_FIELDS: &str = "header.musicImmersiveHeaderRenderer.thumbnail,\
header.musicVisualHeaderRenderer.foregroundThumbnail";

pub(super) async fn photo_of(ctx: &Ctx, id: &str) -> Result<Value, String> {
    let page = json!({ "browseId": id });
    let data = super::releases::masked(ctx, "browse", page, PHOTO_FIELDS).await?;
    Ok(artist_photo(&data).unwrap_or_default())
}

pub async fn artist_photo_native(of: String) -> Result<Value, String> {
    let id = match is_video_id(&of) {
        true => {
            let refs = track_refs_native(of).await?;
            refs["artistId"].as_str().unwrap_or_default().to_string()
        }
        false => of,
    };
    if !id.starts_with("UC") {
        return Ok(Value::Null);
    }
    photo_of(&native()?.0, &id).await
}

const MIX_PAGES: usize = 2;
const PLAYLIST_PAGES: usize = 50;

#[derive(Serialize, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistLoad {
    items: Vec<Track>,
    status: &'static str,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    cut: bool,
    greyed: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    playlist_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    saved: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    suggest: Option<String>,
    #[serde(flatten)]
    info: ListInfo,
    #[serde(skip)]
    covers: Option<Value>,
}

fn browse_candidates(id: &str) -> Vec<String> {
    let raw = id.trim();
    if raw.is_empty() {
        return Vec::new();
    }
    if is_generated_mix_id(raw) {
        return vec![to_playlist_browse_id(to_plain_playlist_id(raw))];
    }
    let first = to_playlist_browse_id(raw);
    if first == raw {
        vec![first]
    } else {
        vec![first, raw.into()]
    }
}

pub(super) async fn load_items(
    ctx: &Ctx,
    l: &Labels,
    browse_id: &str,
    on_page: &mut (dyn FnMut(&PlaylistLoad) + Send),
) -> PlaylistLoad {
    let ids = browse_candidates(browse_id);
    let generated = is_generated_mix_id(browse_id);
    let max_pages = if generated { MIX_PAGES } else { PLAYLIST_PAGES };
    let mut saw_empty = false;
    for attempt in 0..2 {
        if attempt > 0 {
            tokio::time::sleep(Duration::from_millis(450)).await;
        }
        for id in &ids {
            let Ok(head) = playlist_page(ctx, l, id, None).await else {
                continue;
            };
            if head.empty {
                saw_empty = true;
                continue;
            }
            let PlaylistPage {
                tracks,
                greyed,
                next,
                album_artist,
                title,
                playlist_id,
                saved,
                suggest,
                covers,
                info,
                ..
            } = head;
            let mut load = PlaylistLoad {
                status: "ok",
                greyed,
                title: non_empty(&title),
                playlist_id,
                saved,
                suggest,
                info,
                covers,
                ..Default::default()
            };
            let mut seen = HashSet::new();
            let mut add = |load: &mut PlaylistLoad, page: Vec<Track>| {
                let before = load.items.len();
                for mut t in page.into_iter().filter(|t| seen.insert(t.id.clone())) {
                    if !album_artist.is_empty() && t.artist == l.various_artists {
                        t.artist = album_artist.clone();
                        if t.show.as_deref() == Some("") {
                            t.show = Some(id.clone());
                        }
                    }
                    load.items.push(t);
                }
                load.items.len() - before
            };
            add(&mut load, tracks);
            if !load.items.is_empty() {
                on_page(&load);
            }
            let mut token = next;
            for _ in 0..max_pages {
                let Some(tok) = token.take() else { break };
                let Ok(cont) = playlist_page(ctx, l, "", Some(tok.clone())).await else {
                    load.cut = true;
                    break;
                };
                load.greyed += cont.greyed;
                if add(&mut load, cont.tracks) == 0 && cont.greyed == 0 {
                    break;
                }
                on_page(&load);
                token = cont.next.filter(|n| *n != tok);
            }
            if !load.items.is_empty() {
                return load;
            }
            saw_empty = true;
        }
        if generated {
            let plain = to_plain_playlist_id(browse_id).to_string();
            let queue = next_queue(ctx, l, None, plain, None).await;
            if let Some(items) = queue.ok().map(|q| q.tracks).filter(|t| !t.is_empty()) {
                let load = PlaylistLoad {
                    items,
                    status: "ok",
                    ..Default::default()
                };
                on_page(&load);
                return load;
            }
        }
    }
    PlaylistLoad {
        status: if saw_empty { "empty" } else { "failed" },
        ..Default::default()
    }
}

fn is_placeholder_cover(url: &str) -> bool {
    url.starts_with(LETTER_COVER) || url.contains("ui-avatars")
}

pub(super) fn with_collection_meta(card: &Value, items: &[Track], various: &str) -> Vec<Track> {
    let s = |k: &str| card[k].as_str().unwrap_or_default();
    let album = s("type") == "album";
    let year = |x: &str| x.len() == 4 && x.bytes().all(|b| b.is_ascii_digit());
    let kind = |x: &str| {
        ["album", "single", "singiel", "ep"]
            .iter()
            .any(|k| x.eq_ignore_ascii_case(k))
    };
    let album_artist = match album {
        true => s("artist")
            .split(" • ")
            .map(str::trim)
            .find(|x| !x.is_empty() && !year(x) && !kind(x))
            .unwrap_or_default(),
        false => "",
    };
    let swap = |url: &str, key: &str| {
        let own = album
            && (url.is_empty() || is_placeholder_cover(url) || url.contains("i.ytimg.com/vi/"));
        if own && !s(key).is_empty() {
            s(key)
        } else {
            url
        }
        .to_string()
    };
    items
        .iter()
        .map(|i| {
            let mut t = i.clone();
            if t.artist == various && (!album_artist.is_empty() || t.show.is_some()) {
                t.artist = album_artist.into();
            }
            t.cover = swap(&i.cover, "cover");
            t.cover_small = swap(&i.cover_small, "coverSmall");
            t.cover_large = swap(&i.cover_large, "coverLarge");
            if album && t.album_id.is_none() {
                t.album_id = Some(s("id").into());
                t.album = Some(s("title").into());
            }
            t
        })
        .collect()
}

pub(super) fn collection_json(card: &Value, load: &PlaylistLoad, various: &str) -> Value {
    let mut out = json!(load);
    let mut card = card.clone();
    if let (Some(c), true) = (
        &load.covers,
        card["cover"].as_str().is_none_or(str::is_empty),
    ) {
        ["cover", "coverSmall", "coverLarge"]
            .iter()
            .for_each(|k| card[*k] = c[*k].clone());
    }
    out["items"] = json!(with_collection_meta(&card, &load.items, various));
    let title = card["title"].as_str().filter(|t| !t.is_empty());
    if let Some(title) = title.map(String::from).or(load.title.clone()) {
        out["title"] = json!(title);
    }
    out
}

pub async fn collection_native(
    card: Value,
    mut on_page: impl FnMut(Value) + Send,
) -> Result<Value, String> {
    let (ctx, l) = native()?;
    let id = card["id"].as_str().unwrap_or_default().to_string();
    if id.starts_with("mix:") {
        return Err("own mix".into());
    }
    let various = l.various_artists.clone();
    let mut shown = |load: &PlaylistLoad| on_page(collection_json(&card, load, &various));
    let load = load_items(&ctx, &l, &id, &mut shown).await;
    Ok(collection_json(&card, &load, &various))
}

pub async fn playlist_first_native(id: String) -> Result<Value, String> {
    let (ctx, l) = native()?;
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let mut first = |p: &PlaylistLoad| {
        let _ = tx.send(json!(p.items));
    };
    tokio::select! {
        biased;
        Some(items) = rx.recv() => Ok(items),
        load = load_items(&ctx, &l, &id, &mut first) => Ok(json!(load.items)),
    }
}

pub async fn newest_episodes_native(show: String, n: usize) -> Result<Vec<Value>, String> {
    let (ctx, l) = native()?;
    let head = playlist_page(&ctx, &l, &show, None).await?;
    head.tracks
        .into_iter()
        .take(n)
        .map(|t| {
            let mut v = to_json(t)?;
            if !head.album_artist.is_empty() {
                v["artist"] = head.album_artist.clone().into();
            }
            v["show"] = show.clone().into();
            Ok(v)
        })
        .collect()
}

pub async fn fresh_episodes_native(shows: Vec<String>) -> Vec<Value> {
    let lists = futures_util::future::join_all(
        shows
            .into_iter()
            .take(12)
            .map(|s| async move { newest_episodes_native(s, 3).await.unwrap_or_default() }),
    )
    .await;
    (0..3)
        .flat_map(|n| lists.iter().filter_map(move |l| l.get(n).cloned()))
        .collect()
}

pub async fn playlist_suggestions_native(token: String) -> Result<Value, String> {
    let (ctx, l) = native()?;
    to_json(suggested_page(&ctx, &l, token).await?)
}

pub(super) async fn playlist_details(
    ctx: &Ctx,
    id: &str,
    max_pages: usize,
    on_page: &mut (dyn FnMut(&DetailsPage) + Send),
) -> Result<DetailsPage, String> {
    let browse_id = to_playlist_browse_id(to_plain_playlist_id(id));
    let mut all = details_page(ctx, Some(browse_id), None).await?;
    let mut token = all.next.take();
    if token.is_some() {
        on_page(&all);
    }
    for _ in 0..max_pages {
        let Some(tok) = token.take() else { break };
        let page = details_page(ctx, None, Some(tok.clone())).await?;
        on_page(&page);
        all.entries.extend(page.entries);
        token = page.next.filter(|n| *n != tok);
    }
    Ok(all)
}

pub async fn playlist_details_native(
    id: String,
    mut on_page: impl FnMut(Value) + Send,
) -> Result<Value, String> {
    let (ctx, _) = native()?;
    let mut shown = |p: &DetailsPage| on_page(to_json(p).unwrap_or_default());
    to_json(playlist_details(&ctx, &id, 60, &mut shown).await?)
}

pub async fn playlist_owned_native(id: String) -> Result<bool, String> {
    let (ctx, _) = native()?;
    Ok(playlist_details(&ctx, &id, 0, &mut quiet).await?.head.owned)
}

pub async fn episode_about_native(video_id: String) -> Result<String, String> {
    episode_about_of(&native()?.0, &video_id).await
}

pub async fn credits_native(video_id: String) -> Result<Value, String> {
    to_json(credits_of(&native()?.0, &video_id).await?)
}

pub async fn tracks_by_id_native(ids: Vec<String>) -> Result<Vec<Value>, String> {
    let (ctx, l) = native()?;
    let ask = || post_json(&ctx, "music/get_queue", json!({ "videoIds": ids }), 15);
    let data = match ask().await {
        Ok(data) => data,
        Err(_) => {
            tokio::time::sleep(Duration::from_millis(800)).await;
            ask().await?
        }
    };
    match to_json(extract_all_tracks(&data["queueDatas"], &l))? {
        Value::Array(a) => Ok(a),
        _ => Ok(Vec::new()),
    }
}

pub(super) async fn radio_tracks(
    ctx: &Ctx,
    l: &Labels,
    video_id: &str,
    keep_seed: bool,
    tune: Option<(String, String)>,
) -> Result<Vec<Track>, String> {
    if !is_video_id(video_id) {
        return Ok(Vec::new());
    }
    let (playlist, params) = tune.unwrap_or_else(|| (format!("RDAMVM{video_id}"), "wAEB".into()));
    let queue = next_queue(ctx, l, Some(video_id.into()), playlist, Some(params)).await?;
    let keep = |t: &Track| t.kind == "track" && (keep_seed || t.id != video_id);
    let tracks = super::like_seed(queue.tracks, video_id);
    Ok(tracks.into_iter().filter(keep).collect())
}

pub async fn radio_native(
    video_id: String,
    keep_seed: bool,
    tune: Option<(String, String)>,
) -> Result<Value, String> {
    let (ctx, l) = native()?;
    to_json(radio_tracks(&ctx, &l, &video_id, keep_seed, tune).await?)
}

pub async fn radio_chips_native(video_id: String, playlist_id: String) -> Result<Value, String> {
    if !is_video_id(&video_id) {
        return Ok(json!([]));
    }
    let (ctx, l) = native()?;
    let tune = Some("wAEB".to_string());
    to_json(
        next_queue(&ctx, &l, Some(video_id), playlist_id, tune)
            .await?
            .chips,
    )
}

pub async fn track_refs_native(video_id: String) -> Result<Value, String> {
    let (ctx, l) = native()?;
    let list = radio_tracks(&ctx, &l, &video_id, true, None).await?;
    let seed = list.iter().find(|t| t.id == video_id).or(list.first());
    Ok(json!({
        "artistId": seed.and_then(|t| t.artist_id.clone()),
        "albumId": seed.and_then(|t| t.album_id.clone()),
        "album": seed.and_then(|t| t.album.clone()),
    }))
}

const LIBRARY: [(&str, &str); 10] = [
    ("landing", "FEmusic_library_landing"),
    ("playlists", "FEmusic_liked_playlists"),
    ("songs", "FEmusic_liked_videos"),
    ("albums", "FEmusic_liked_albums"),
    ("artists", "FEmusic_library_corpus_track_artists"),
    ("subscriptions", "FEmusic_library_corpus_artists"),
    ("history", "FEmusic_history"),
    ("podcasts", "FEmusic_library_non_music_audio_list"),
    ("uploads", "FEmusic_library_privately_owned_tracks"),
    ("uploadAlbums", "FEmusic_library_privately_owned_releases"),
];
const LIBRARY_PAGE_LIMIT: usize = 4000;
const DRY_PAGES: usize = 3;
const SHOW_EVERY: usize = 10;
const PAGE_RETRIES: u32 = 2;
const PAGE_PAUSE: Duration = Duration::from_millis(700);
const OVERRIDE_FOR: Duration = Duration::from_secs(600);

static OVERRIDES: Mutex<BTreeMap<String, (Option<String>, Instant)>> = Mutex::new(BTreeMap::new());

pub(super) fn remember_override(endpoint: &str, body: &Value) {
    let Some(id) = body["playlistId"].as_str().map(to_plain_playlist_id) else {
        return;
    };
    let renamed = || {
        let named = arr(&body["actions"])
            .iter()
            .find(|a| a["action"] == "ACTION_SET_PLAYLIST_NAME");
        named
            .and_then(|a| a["playlistName"].as_str())
            .map(String::from)
    };
    let change = match endpoint {
        "playlist/delete" => None,
        "browse/edit_playlist" => match renamed() {
            Some(name) => Some(name),
            None => return,
        },
        _ => return,
    };
    let mut all = OVERRIDES.lock().unwrap_or_else(|e| e.into_inner());
    all.retain(|_, (_, at)| at.elapsed() < OVERRIDE_FOR);
    all.insert(id.into(), (change, Instant::now()));
}

static HIDDEN: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

pub fn hide_playlist(id: &str, on: bool) {
    let id = to_plain_playlist_id(id).to_string();
    let mut all = HIDDEN.lock().unwrap_or_else(|e| e.into_inner());
    match on {
        true => all.insert(id),
        false => all.remove(&id),
    };
}

pub(super) fn overridden(mut sections: Vec<Section>) -> Vec<Section> {
    let all = OVERRIDES.lock().unwrap_or_else(|e| e.into_inner());
    let hidden = HIDDEN.lock().unwrap_or_else(|e| e.into_inner());
    for s in &mut sections {
        s.items
            .retain(|i| !hidden.contains(to_plain_playlist_id(&i.id)));
        s.items
            .retain_mut(|i| match all.get(to_plain_playlist_id(&i.id)) {
                Some((change, at)) if at.elapsed() < OVERRIDE_FOR => match change {
                    Some(title) => {
                        i.title = title.clone();
                        true
                    }
                    None => false,
                },
                _ => true,
            });
    }
    sections
}

struct Shelf {
    sections: Vec<Section>,
    next: Option<String>,
}

async fn append_page(ctx: &Ctx, l: &Labels, shelf: &mut Shelf) -> Result<bool, String> {
    let Some(token) = shelf.next.clone() else {
        return Ok(false);
    };
    let cont = browse_page(ctx, l, None, None, Some(token.clone()), None).await?;
    let Some(last) = shelf.sections.last_mut() else {
        return Ok(false);
    };
    let before = last.items.len();
    let mut seen: HashSet<String> = last.items.iter().map(|i| i.id.clone()).collect();
    let fresh = cont.sections.into_iter().flat_map(|s| s.items);
    last.items
        .extend(fresh.filter(|i| seen.insert(i.id.clone())));
    shelf.next = cont.next.filter(|n| *n != token);
    Ok(last.items.len() > before)
}

async fn read_library(
    ctx: &Ctx,
    l: &Labels,
    browse_id: &str,
    whole: bool,
    show: &mut (dyn FnMut(&[Section]) + Send),
) -> Result<Vec<Section>, String> {
    let page = browse_page(ctx, l, Some(browse_id.into()), None, None, None)
        .await
        .map_err(|e| match e.starts_with("HTTP 401") {
            true => SESSION_EXPIRED.to_string(),
            false => e,
        })?;
    let mut shelf = Shelf {
        sections: dedupe_sections(page.sections),
        next: page.next,
    };
    if shelf.sections.is_empty() {
        return Ok(Vec::new());
    }
    let _ = append_page(ctx, l, &mut shelf).await;
    let (mut dry, mut failed) = (0, 0);
    for i in 1..=LIBRARY_PAGE_LIMIT {
        if !whole || shelf.next.is_none() || dry >= DRY_PAGES {
            break;
        }
        match append_page(ctx, l, &mut shelf).await {
            Ok(true) => (dry, failed) = (0, 0),
            Ok(false) => (dry, failed) = (dry + 1, 0),
            Err(_) if failed < PAGE_RETRIES => {
                failed += 1;
                tokio::time::sleep(PAGE_PAUSE * failed).await;
                continue;
            }
            Err(e) => {
                show(&overridden(shelf.sections.clone()));
                return Err(e);
            }
        }
        if i % SHOW_EVERY == 0 {
            show(&overridden(shelf.sections.clone()));
        }
    }
    Ok(shelf.sections)
}

fn sharpen_uploads(sections: &mut [Section], albums: &[Section]) {
    let covers: HashMap<&str, &str> = albums
        .iter()
        .flat_map(|s| &s.items)
        .map(|a| {
            let big = if a.cover_large.is_empty() {
                &a.cover
            } else {
                &a.cover_large
            };
            (a.id.as_str(), big.as_str())
        })
        .collect();
    for i in sections.iter_mut().flat_map(|s| &mut s.items) {
        let cover = i.album_id.as_deref().and_then(|a| covers.get(a));
        if let Some(c) = cover.filter(|c| !c.is_empty()) {
            i.cover = c.to_string();
            i.cover_large = c.to_string();
        }
    }
}

pub(super) async fn library(
    ctx: &Ctx,
    l: &Labels,
    category: &str,
    whole: bool,
    show: &mut (dyn FnMut(&[Section]) + Send),
) -> Result<Vec<Section>, String> {
    let (_, browse_id) = LIBRARY
        .iter()
        .find(|c| c.0 == category)
        .ok_or("unknown library category")?;
    if ctx.authorization().is_empty() {
        return Ok(Vec::new());
    }
    let mut sections = match read_library(ctx, l, browse_id, whole, show).await {
        Err(e) if e.starts_with("ytm error") => Vec::new(),
        read => read?,
    };
    if whole && category == "uploads" {
        let albums = "FEmusic_library_privately_owned_releases";
        let albums = read_library(ctx, l, albums, true, &mut quiet).await;
        sharpen_uploads(&mut sections, &albums.unwrap_or_default());
    }
    Ok(overridden(sections))
}

pub async fn library_native(
    category: String,
    whole: bool,
    mut show: impl FnMut(Value) + Send,
) -> Result<Value, String> {
    let (ctx, l) = native()?;
    let mut shown = |s: &[Section]| show(json!(s));
    to_json(library(&ctx, &l, &category, whole, &mut shown).await?)
}

pub(super) async fn user_playlists(ctx: &Ctx, l: &Labels) -> Result<Vec<Track>, String> {
    if ctx.authorization().is_empty() {
        return Ok(Vec::new());
    }
    let (playlists, landing) = join(
        library(ctx, l, "playlists", true, &mut quiet),
        library(ctx, l, "landing", false, &mut quiet),
    )
    .await;
    let (playlists, landing) = match (playlists, landing) {
        (Err(e), _) => return Err(e),
        (Ok(a), b) => (a, b.unwrap_or_default()),
    };
    let mut seen = HashSet::new();
    let mut out: Vec<Track> = playlists
        .iter()
        .chain(&landing)
        .flat_map(|s| &s.items)
        .filter(|i| i.kind == "playlist" && seen.insert(i.id.clone()))
        .cloned()
        .collect();
    if !out.iter().any(|p| p.title.to_lowercase().contains("liked")) {
        for item in landing.iter().flat_map(|s| &s.items) {
            let t = item.title.to_lowercase();
            let liked = t.contains("liked") || t.contains("ulubione");
            if item.id.starts_with("VL") && liked && seen.insert(item.id.clone()) {
                out.push(Track {
                    kind: "playlist",
                    ..item.clone()
                });
            }
        }
    }
    Ok(out)
}

pub async fn user_playlists_native() -> Result<Value, String> {
    let (ctx, l) = native()?;
    to_json(user_playlists(&ctx, &l).await?)
}

pub(super) async fn account_likes(ctx: &Ctx, l: &Labels) -> Vec<Track> {
    if ctx.authorization().is_empty() {
        return Vec::new();
    }
    let songs = |items: Vec<Track>| -> Vec<Track> {
        items.into_iter().filter(|t| t.kind == "track").collect()
    };
    let likes = songs(first_list(ctx, l, "VLLM").await);
    if !likes.is_empty() {
        return likes;
    }
    let lib = library(ctx, l, "songs", false, &mut quiet).await;
    songs(
        lib.unwrap_or_default()
            .into_iter()
            .flat_map(|s| s.items)
            .collect(),
    )
}

pub async fn account_likes_native() -> Result<Value, String> {
    let (ctx, l) = native()?;
    to_json(account_likes(&ctx, &l).await)
}

pub(super) fn followed<'a>(all: impl Iterator<Item = &'a Value>) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    for a in all.filter(|a| a["type"] == "artist") {
        let Some(id) = a["id"].as_str().filter(|id| id.starts_with("UC")) else {
            continue;
        };
        let entry = json!({ "id": id, "name": a["title"].as_str().unwrap_or_default() });
        match out.iter_mut().find(|o| o["id"] == id) {
            Some(o) => *o = entry,
            None => out.push(entry),
        }
    }
    out
}

pub async fn follow_artists_native(extra: Vec<Value>) -> Result<usize, String> {
    let (ctx, l) = native()?;
    let subs = library(&ctx, &l, "subscriptions", true, &mut quiet).await?;
    let subs: Vec<Value> = subs
        .iter()
        .flat_map(|s| &s.items)
        .map(|t| json!(t))
        .collect();
    let artists = followed(subs.iter().chain(&extra));
    let count = artists.len();
    let t = crate::i18n::texts(ctx.lang.code);
    let words = json!({ "one": t.get("releaseBy"), "many": t.get("releasesMany") });
    let parse = |e: serde_json::Error| e.to_string();
    let artists = serde_json::from_value(json!(artists)).map_err(parse)?;
    let words = serde_json::from_value(words).map_err(parse)?;
    let lang = ctx.lang.code.to_string();
    crate::rt::spawn_blocking(move || super::releases::follow_all(artists, lang, words))
        .await
        .map_err(|e| e.to_string())??;
    Ok(count)
}

pub async fn resolve_url_native(path: String) -> Result<Option<String>, String> {
    resolve_url(&native()?.0, &path).await
}

pub async fn taste_native() -> Result<Value, String> {
    to_json(taste(&native()?.0).await?)
}

pub async fn taste_save_native(shown: Vec<String>, picked: Vec<String>) -> Result<(), String> {
    taste_save(&native()?.0, shown, picked).await
}

pub async fn explicit_native(tracks: Vec<Value>) -> (Vec<String>, bool) {
    let songs = tracks
        .into_iter()
        .filter(|t| t["id"].as_str().is_some_and(is_video_id))
        .filter_map(|t| serde_json::from_value(t).ok())
        .collect();
    match Ctx::with_cookie("en", String::new()) {
        Ok(ctx) => explicit_among(&ctx, songs).await,
        Err(_) => (Vec::new(), false),
    }
}

pub fn signed_in_native() -> bool {
    super::native_signed_in()
}

pub async fn session_native() -> &'static str {
    match native() {
        Ok((ctx, _)) => session_state(&ctx).await,
        Err(_) => "network",
    }
}

pub async fn account_native() -> Option<Value> {
    let profile = account(&native().ok()?.0).await?;
    serde_json::to_value(profile).ok()
}

pub async fn action_native(endpoint: String, body: Value) -> Result<Option<String>, String> {
    let (ctx, _) = native()?;
    let out = action(&ctx, &endpoint, body.clone()).await?;
    super::early().clear();
    remember_override(&endpoint, &body);
    if let Some(id) = body["playlistId"].as_str().map(to_plain_playlist_id) {
        crate::offline_pages::forget(&format!("list:VL{id}"));
        crate::offline_pages::forget(&format!("list:{id}"));
    }
    Ok(out)
}
