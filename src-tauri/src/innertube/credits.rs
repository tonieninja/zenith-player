//! Podpis grającego utworu dla scrobbli: główny wykonawca, album i to, czy wrzucił go zwykły kanał.
use std::collections::HashMap;

use tauri::AppHandle;

use super::releases::masked;
use super::*;

const SONG: &str = "contents.singleColumnMusicWatchNextResultsRenderer.tabbedRenderer.watchNextTabbedResultsRenderer.\
tabs.tabRenderer.content.musicQueueRenderer.content.playlistPanelRenderer.contents.\
playlistPanelVideoRenderer(videoId,longBylineText)";
const ALBUM: &str = "contents.twoColumnBrowseResultsRenderer.tabs.tabRenderer.content.sectionListRenderer.contents.\
musicResponsiveHeaderRenderer.straplineTextOne";

#[derive(Clone, Default, Debug, PartialEq)]
pub struct Credits {
    /// Pierwszy z wykonawców; YouTube rozdziela ich sam, więc „Tyler, The Creator” zostaje w całości.
    pub lead: String,
    /// Film zwykłego kanału: wykonawcą jest nazwa kanału, a prawdziwy stoi najwyżej w tytule.
    pub channel: bool,
    pub album: String,
    pub album_artist: String,
}

fn text(run: &Value) -> String {
    run["text"].as_str().unwrap_or_default().trim().to_string()
}

fn target(run: &Value) -> &Value {
    &run["navigationEndpoint"]["browseEndpoint"]
}

/// Podpis i adres strony albumu.
fn song(data: &Value, id: &str) -> Option<(Credits, Option<String>)> {
    let row = find_renderer(data, "playlistPanelVideoRenderer").filter(|r| r["videoId"] == id)?;
    let runs = row["longBylineText"]["runs"].as_array()?;
    let first = runs.first()?;
    let kind = &target(first)["browseEndpointContextSupportedConfigs"]
        ["browseEndpointContextMusicConfig"]["pageType"];
    let album = runs.iter().find_map(|r| {
        let id = target(r)["browseId"].as_str()?;
        id.starts_with("MPRE").then(|| (text(r), id.to_string()))
    });
    let (album, page) = album.unzip();
    Some((
        Credits {
            lead: text(first),
            channel: kind == "MUSIC_PAGE_TYPE_USER_CHANNEL",
            album: album.unwrap_or_default(),
            album_artist: String::new(),
        },
        page,
    ))
}

fn album_artist(data: &Value) -> String {
    let header = find_renderer(data, "musicResponsiveHeaderRenderer");
    header.map_or_else(String::new, |h| {
        artist_names(arr(&h["straplineTextOne"]["runs"]))
    })
}

async fn ask(names: &Ctx, english: &Ctx, id: &str) -> Result<Credits, String> {
    let data = masked(names, "next", json!({ "videoId": id }), SONG).await?;
    let (mut out, page) = song(&data, id).ok_or("no byline")?;
    if let Some(page) = page {
        // po angielsku, bo składanki muszą mieć „Various Artists”, a nie nazwę w języku aplikacji
        let head = masked(english, "browse", json!({ "browseId": page }), ALBUM).await;
        out.album_artist = head.map(|d| album_artist(&d)).unwrap_or_default();
    }
    Ok(out)
}

static KNOWN: LazyLock<tokio::sync::Mutex<HashMap<String, Credits>>> =
    LazyLock::new(Default::default);

/// Pytane jako gość i raz na utwór: „teraz gra” i scrobble obu serwisów korzystają z tej samej odpowiedzi.
pub async fn of(app: &AppHandle, id: &str) -> Option<Credits> {
    let mut known = KNOWN.lock().await;
    if let Some(c) = known.get(id) {
        return Some(c.clone());
    }
    let lang = crate::prefs::value("zenith_lang").unwrap_or_default();
    let guest = |lang: &str| Ctx::with_cookie(app, lang, String::new()).ok();
    let found = ask(&guest(&lang)?, &guest("en")?, id).await.ok()?;
    if known.len() > 300 {
        known.clear();
    }
    known.insert(id.to_string(), found.clone());
    Some(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(text: &str, id: &str, kind: &str) -> Value {
        json!({ "text": text, "navigationEndpoint": { "browseEndpoint": { "browseId": id,
            "browseEndpointContextSupportedConfigs": { "browseEndpointContextMusicConfig": { "pageType": kind } } } } })
    }

    fn next(runs: Value) -> Value {
        json!({ "contents": [{ "playlistPanelVideoRenderer": {
            "videoId": "abcdefghijk", "longBylineText": { "runs": runs } } }] })
    }

    #[test]
    fn a_song_gives_its_first_artist_and_album() {
        let artist = "MUSIC_PAGE_TYPE_ARTIST";
        let data = next(json!([
            run("Tyler, The Creator", "UCa", artist),
            { "text": " & " },
            run("Kali Uchis", "UCb", artist),
            { "text": " • " },
            run("Flower Boy", "MPREb_x", "MUSIC_PAGE_TYPE_ALBUM"),
            { "text": " • " },
            { "text": "2017" }
        ]));
        let (c, page) = song(&data, "abcdefghijk").unwrap();
        assert_eq!((c.lead.as_str(), c.channel), ("Tyler, The Creator", false));
        assert_eq!(
            (c.album.as_str(), page.as_deref()),
            ("Flower Boy", Some("MPREb_x"))
        );
        assert_eq!(song(&data, "otherothero"), None);
    }

    #[test]
    fn an_upload_of_a_plain_channel_is_marked() {
        let data = next(json!([
            run("Lyrics4U", "UCa", "MUSIC_PAGE_TYPE_USER_CHANNEL"),
            { "text": " • " },
            { "text": "20M views" }
        ]));
        let (c, page) = song(&data, "abcdefghijk").unwrap();
        assert!(c.channel && c.album.is_empty() && page.is_none());
    }

    #[test]
    fn the_album_artist_is_the_line_above_its_title() {
        let head = json!({ "musicResponsiveHeaderRenderer": { "straplineTextOne": { "runs": [
            { "text": "Lady Gaga" }, { "text": " & " }, { "text": "Bradley Cooper" } ] } } });
        assert_eq!(album_artist(&head), "Lady Gaga & Bradley Cooper");
        assert_eq!(album_artist(&json!({})), "");
    }
}
