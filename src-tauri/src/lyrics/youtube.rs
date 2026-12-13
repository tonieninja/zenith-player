use std::fmt;
use std::time::Duration;

use serde::de::{Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use serde_json::json;

use super::http::Reply;
use super::matching::captions_match_lyrics;
use super::parse::parse_vtt;
use super::sources::LYRICS_BROWSER_UA;
use super::{enc, js_len, Ctx, Lang, Line, LyricsResult};

const YTM_ORIGIN: &str = "https://music.youtube.com";
const YTM_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

/// JSON z zachowaną kolejnością kluczy: drzewo YTM przechodzimy w tej samej kolejności co JS.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum J {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<J>),
    Obj(Vec<(String, J)>),
}

impl J {
    fn get(&self, key: &str) -> Option<&J> {
        match self {
            J::Obj(entries) => entries.iter().rev().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    fn at(&self, path: &[&str]) -> Option<&J> {
        path.iter().try_fold(self, |node, k| node.get(k))
    }

    fn as_str(&self) -> Option<&str> {
        match self {
            J::Str(s) => Some(s),
            _ => None,
        }
    }

    fn truthy(&self) -> bool {
        match self {
            J::Null => false,
            J::Bool(b) => *b,
            J::Num(n) => *n != 0.0 && !n.is_nan(),
            J::Str(s) => !s.is_empty(),
            _ => true,
        }
    }

    /// Element złączany przez `join('')` w JS: brak i null dają pusty tekst.
    fn join_text(v: Option<&J>) -> String {
        match v {
            None | Some(J::Null) => String::new(),
            Some(J::Str(s)) => s.clone(),
            Some(J::Bool(b)) => b.to_string(),
            Some(J::Num(n)) => n.to_string(),
            Some(J::Arr(_)) | Some(J::Obj(_)) => String::new(),
        }
    }

    fn runs_text(runs: &J) -> Option<String> {
        match runs {
            J::Arr(items) => Some(items.iter().map(|r| J::join_text(r.get("text"))).collect()),
            _ => None,
        }
    }
}

impl<'de> Deserialize<'de> for J {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<J, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = J;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("JSON")
            }
            fn visit_unit<E>(self) -> Result<J, E> {
                Ok(J::Null)
            }
            fn visit_bool<E>(self, b: bool) -> Result<J, E> {
                Ok(J::Bool(b))
            }
            fn visit_i64<E>(self, n: i64) -> Result<J, E> {
                Ok(J::Num(n as f64))
            }
            fn visit_u64<E>(self, n: u64) -> Result<J, E> {
                Ok(J::Num(n as f64))
            }
            fn visit_f64<E>(self, n: f64) -> Result<J, E> {
                Ok(J::Num(n))
            }
            fn visit_str<E>(self, s: &str) -> Result<J, E> {
                Ok(J::Str(s.to_string()))
            }
            fn visit_string<E>(self, s: String) -> Result<J, E> {
                Ok(J::Str(s))
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<J, A::Error> {
                let mut out = Vec::new();
                while let Some(v) = seq.next_element()? {
                    out.push(v);
                }
                Ok(J::Arr(out))
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<J, A::Error> {
                let mut out = Vec::new();
                while let Some(entry) = map.next_entry()? {
                    out.push(entry);
                }
                Ok(J::Obj(out))
            }
        }
        d.deserialize_any(V)
    }
}

fn caption_url_ok(raw: &str) -> bool {
    raw.starts_with("http")
        && (re!(r"(?i)timedtext|caption").is_match(raw)
            || re!(r"[?&](?:kind|lang|fmt|v)=").is_match(raw))
}

pub(crate) fn caption_track_urls(data: &J) -> Vec<String> {
    fn add(raw: Option<&J>, urls: &mut Vec<String>) {
        if let Some(J::Str(raw)) = raw {
            if caption_url_ok(raw) && !urls.contains(raw) {
                urls.push(raw.clone());
            }
        }
    }
    fn walk(node: &J, depth: usize, urls: &mut Vec<String>) {
        if !node.truthy() || depth > 12 || urls.len() >= 16 {
            return;
        }
        match node {
            J::Arr(items) => items.iter().for_each(|i| walk(i, depth + 1, urls)),
            J::Obj(entries) => {
                add(node.get("baseUrl"), urls);
                if let Some(J::Arr(tracks)) = node.get("captionTracks") {
                    for t in tracks.iter().filter(|t| matches!(t, J::Obj(_))) {
                        add(t.get("baseUrl"), urls);
                    }
                }
                entries.iter().for_each(|(_, v)| walk(v, depth + 1, urls));
            }
            _ => {}
        }
    }
    let mut urls = Vec::new();
    walk(data, 0, &mut urls);
    urls
}

pub(crate) fn find_lyrics_browse_id(data: &J, lang: Lang) -> Option<String> {
    fn walk(node: &J, tokens: &[&str], found: &mut Option<String>) {
        if found.is_some() || !node.truthy() {
            return;
        }
        match node {
            J::Arr(items) => items.iter().for_each(|i| walk(i, tokens, found)),
            J::Obj(entries) => {
                let has = |s: &str| {
                    let s = s.to_lowercase();
                    tokens.iter().any(|t| s.contains(t))
                };
                let tab = node.get("tabRenderer");
                let tab_id = tab.and_then(|t| t.at(&["endpoint", "browseEndpoint", "browseId"]));
                // identyfikator zakładki tekstu zaczyna się od MPLY w każdym języku interfejsu, a jej tytuł już nie
                if let Some(id) = tab_id
                    .and_then(J::as_str)
                    .filter(|id| id.starts_with("MPLY"))
                {
                    *found = Some(id.to_string());
                    return;
                }
                let title = tab.and_then(|t| t.get("title")).and_then(J::as_str);
                if title.is_some_and(|t| !t.is_empty() && has(t)) {
                    if let Some(id) = tab_id.and_then(J::as_str).filter(|id| !id.is_empty()) {
                        *found = Some(id.to_string());
                        return;
                    }
                }
                let runs = node.at(&["text", "runs"]).filter(|r| r.truthy());
                if runs.and_then(J::runs_text).is_some_and(|t| has(&t)) {
                    let id = node.at(&["endpoint", "browseEndpoint", "browseId"]);
                    if let Some(id) = id.and_then(J::as_str).filter(|id| !id.is_empty()) {
                        *found = Some(id.to_string());
                        return;
                    }
                }
                entries.iter().for_each(|(_, v)| walk(v, tokens, found));
            }
            _ => {}
        }
    }
    let tokens: &[&str] = if lang.code == "pl" {
        &["tekst", "lyrics"]
    } else {
        &["lyrics"]
    };
    let mut found = None;
    walk(data, tokens, &mut found);
    found
}

pub(crate) fn extract_lyrics_text(data: &J) -> Option<String> {
    fn walk(node: &J, found: &mut Option<String>) {
        if found.is_some() || !node.truthy() {
            return;
        }
        match node {
            J::Arr(items) => items.iter().for_each(|i| walk(i, found)),
            J::Obj(entries) => {
                let d = node
                    .at(&["musicDescriptionShelfRenderer", "description"])
                    .filter(|d| **d != J::Null)
                    .or_else(|| node.get("description"));
                let runs = d.and_then(|d| d.get("runs")).filter(|r| r.truthy());
                if let Some(text) = runs.and_then(J::runs_text) {
                    let text = text.trim();
                    if !text.is_empty() {
                        *found = Some(text.to_string());
                        return;
                    }
                }
                entries.iter().for_each(|(_, v)| walk(v, found));
            }
            _ => {}
        }
    }
    let mut found = None;
    walk(data, &mut found);
    found
}

pub(crate) fn with_vtt_fmt(url: &str) -> String {
    if re!(r"[?&]fmt=").is_match(url) {
        return url.to_string();
    }
    let sep = if url.contains('?') { '&' } else { '?' };
    format!("{url}{sep}fmt=vtt")
}

async fn fetch_timedtext_vtt(ctx: &Ctx, url: &str, video_id: &str) -> Option<Vec<Line>> {
    // adres napisów pochodzi z odpowiedzi: tylko https na youtube.com, jak wcześniej w zakresie wtyczki http
    let parsed = url::Url::parse(url).ok()?;
    let host = parsed.host_str().unwrap_or("");
    if parsed.scheme() != "https" || !(host == "youtube.com" || host.ends_with(".youtube.com")) {
        return None;
    }
    let referer = format!("https://www.youtube.com/watch?v={}", enc(video_id));
    let mut headers = vec![
        ("Accept", "text/vtt, text/plain, */*"),
        ("Accept-Language", "en-US,en;q=0.9,pl;q=0.8"),
        ("User-Agent", LYRICS_BROWSER_UA),
        ("Referer", referer.as_str()),
        ("Origin", "https://www.youtube.com"),
    ];
    if !ctx.cookie.is_empty() {
        headers.push(("Cookie", ctx.cookie.as_str()));
    }
    let reply = ctx.http.get(&with_vtt_fmt(url), &headers).await.ok()?;
    if !reply.ok() || js_len(&reply.body) < 20 || !reply.body.contains("-->") {
        return None;
    }
    let synced = parse_vtt(&reply.body);
    (synced.len() >= 4).then_some(synced)
}

async fn youtube_timedtext(ctx: &Ctx, video_id: &str) -> Option<Vec<Line>> {
    if !re!(r"^[A-Za-z0-9_-]{11}$").is_match(video_id) {
        return None;
    }
    let mut langs: Vec<&str> = Vec::new();
    for l in [ctx.lang.hl, "en", "en-US", "en-GB", "pl"] {
        if !langs.contains(&l) {
            langs.push(l);
        }
    }
    // bez napisów ASR: rozpoznana mowa to nie tekst piosenki
    for lang in langs {
        let url = format!(
            "https://www.youtube.com/api/timedtext?v={}&fmt=vtt&lang={lang}",
            enc(video_id)
        );
        if let Some(synced) = fetch_timedtext_vtt(ctx, &url, video_id).await {
            return Some(synced);
        }
    }
    None
}

async fn ytm_post(ctx: &Ctx, action: &str, key: &str, value: &str) -> Result<Reply, String> {
    let url = format!(
        "https://music.youtube.com/youtubei/v1/{action}?prettyPrint=false&key={}",
        ctx.api_key
    );
    let body = json!({
        "context": {"client": {
            "clientName": "WEB_REMIX",
            "clientVersion": ctx.client_version,
            "hl": ctx.lang.hl,
            "gl": crate::region::content(ctx.lang.gl),
        }},
        key: value,
    });
    let accept = ctx.lang.accept_language();
    let who = crate::auth_store::identity().headers();
    let mut headers = vec![
        ("Content-Type", "application/json"),
        ("Origin", YTM_ORIGIN),
        ("User-Agent", YTM_UA),
        ("Accept", "*/*"),
        ("Accept-Language", accept.as_str()),
    ];
    let auth = if ctx.cookie.is_empty() {
        String::new()
    } else {
        crate::ytm_api::sapisid_authorization(&ctx.cookie, YTM_ORIGIN, crate::now_secs())
    };
    if !auth.is_empty() {
        headers.extend([
            ("Cookie", ctx.cookie.as_str()),
            ("Authorization", auth.as_str()),
            ("X-Origin", YTM_ORIGIN),
        ]);
        headers.extend(who.iter().map(|(k, v)| (*k, v.as_str())));
    }
    ctx.http.post(&url, &headers, body.to_string()).await
}

async fn browse_lyrics(ctx: &Ctx, browse_id: &str) -> Result<Option<String>, String> {
    let reply = ytm_post(ctx, "browse", "browseId", browse_id).await?;
    if !reply.ok() {
        return Err(format!("YouTube Music lyrics HTTP {}", reply.status));
    }
    let data: J = serde_json::from_str(&reply.body).map_err(|e| e.to_string())?;
    Ok(extract_lyrics_text(&data))
}

async fn lyrics_tab(
    ctx: &Ctx,
    video_id: &str,
    captions: &mut Vec<String>,
) -> Result<String, String> {
    let reply = ytm_post(ctx, "next", "videoId", video_id).await?;
    if !reply.ok() {
        return Err(format!("YouTube Music HTTP {}", reply.status));
    }
    let data: J = serde_json::from_str(&reply.body).map_err(|e| e.to_string())?;
    *captions = caption_track_urls(&data)
        .into_iter()
        .filter(|u| !re!(r"[?&]kind=asr(?-u:\b)").is_match(u))
        .collect();
    let browse_id = find_lyrics_browse_id(&data, ctx.lang)
        .ok_or("This video has no Lyrics tab on YouTube Music")?;
    let mut text = browse_lyrics(ctx, &browse_id).await?;
    if text.is_none() {
        tokio::time::sleep(Duration::from_millis(450)).await;
        text = browse_lyrics(ctx, &browse_id).await?;
    }
    text.ok_or_else(|| "Lyrics tab exists but returned no text (possibly region-restricted)".into())
}

pub(crate) async fn ytm_lyrics(ctx: &Ctx, video_id: &str) -> Result<Option<LyricsResult>, String> {
    let mut captions = Vec::new();
    let text = lyrics_tab(ctx, video_id, &mut captions).await?;
    // napisy filmu bywają tłumaczeniem, więc bez karty Tekst nie ma ich z czym sprawdzić
    let usable = |synced: &[Line]| !synced.is_empty() && captions_match_lyrics(synced, &text);
    let timed = |synced: Vec<Line>| LyricsResult::synced("YouTube Music", synced, Some(3));
    for url in &captions {
        if let Some(synced) = fetch_timedtext_vtt(ctx, url, video_id).await {
            if usable(&synced) {
                return Ok(Some(timed(synced)));
            }
        }
    }
    if let Some(synced) = youtube_timedtext(ctx, video_id).await {
        if usable(&synced) {
            return Ok(Some(timed(synced)));
        }
    }
    Ok(Some(LyricsResult::plain("YouTube Music", text, None)))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::lyrics::http::fake::{json, reply, serve};

    fn parse(v: serde_json::Value) -> J {
        serde_json::from_str(&v.to_string()).unwrap()
    }

    const VTT: &str = "WEBVTT\n\n00:00:00.000 --> 00:00:02.000\nraz\n\n00:00:02.000 --> 00:00:04.000\ndwa\n\n00:00:04.000 --> 00:00:06.000\ntrzy\n\n00:00:06.000 --> 00:00:08.000\ncztery\n";

    #[test]
    fn caption_urls_come_from_the_player_payload_and_ask_for_vtt() {
        let urls = caption_track_urls(&parse(
            json!({"captions": {"playerCaptionsTracklistRenderer": {
            "captionTracks": [{"baseUrl": "https://www.youtube.com/api/timedtext?v=vid0000000a&lang=pl"},
                              {"baseUrl": "https://example.com/logo.png"}]}}}),
        ));
        assert_eq!(
            urls,
            ["https://www.youtube.com/api/timedtext?v=vid0000000a&lang=pl"]
        );
        assert!(with_vtt_fmt(&urls[0]).ends_with("&fmt=vtt"));
        assert_eq!(with_vtt_fmt("https://x/t?fmt=srv3"), "https://x/t?fmt=srv3");
    }

    #[test]
    fn lyrics_tab_is_found_by_its_mply_id_or_its_title() {
        let lang = Lang::of("pl");
        let mply = parse(json!({"tabs": [
            {"tabRenderer": {"title": "Dalej", "endpoint": {"browseEndpoint": {"browseId": "MPTAx"}}}},
            {"tabRenderer": {"title": "Cokolwiek", "endpoint": {"browseEndpoint": {"browseId": "MPLYt_1"}}}}]}));
        assert_eq!(
            find_lyrics_browse_id(&mply, lang).as_deref(),
            Some("MPLYt_1")
        );
        let titled = parse(
            json!({"tabs": [{"tabRenderer": {"title": "Tekst", "endpoint": {"browseEndpoint": {"browseId": "X1"}}}}]}),
        );
        assert_eq!(find_lyrics_browse_id(&titled, lang).as_deref(), Some("X1"));
        assert_eq!(find_lyrics_browse_id(&titled, Lang::of("en")), None);
    }

    #[test]
    fn lyrics_text_is_the_first_description_in_document_order() {
        let data: J = serde_json::from_str(
            r#"{"zz": {"musicDescriptionShelfRenderer": {"description": {"runs": [{"text": "line one\n"}, {"text": "line two"}]}}},
                "aa": {"description": {"runs": [{"text": "a footer"}]}}}"#,
        )
        .unwrap();
        assert_eq!(
            extract_lyrics_text(&data).as_deref(),
            Some("line one\nline two")
        );
    }

    fn ctx(http: super::super::http::Http) -> Ctx {
        Ctx::test(http)
    }

    #[tokio::test]
    async fn timedtext_sends_a_watch_referer_and_ua() {
        let (http, urls) = serve(|r| {
            if r.url.contains("/next") {
                return json(
                    200,
                    json!({"tabs": [{"tabRenderer": {"endpoint": {"browseEndpoint": {"browseId": "MPLYx"}}}}]}),
                );
            }
            if r.url.contains("/browse") {
                return json(
                    200,
                    json!({"contents": {"musicDescriptionShelfRenderer": {"description": {"runs": [{"text": "raz\ndwa\ntrzy\ncztery"}]}}}}),
                );
            }
            if r.url.contains("timedtext") {
                assert_eq!(
                    r.header("referer"),
                    Some("https://www.youtube.com/watch?v=vid0000000a")
                );
                assert_eq!(r.header("origin"), Some("https://www.youtube.com"));
                assert!(r.header("user-agent").unwrap().starts_with("Mozilla"));
                return reply(200, VTT);
            }
            reply(404, "")
        });
        let res = ytm_lyrics(&ctx(http), "vid0000000a")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(res.provider, "YouTube Music");
        assert_eq!(res.synced.unwrap().len(), 4);
        assert_eq!(res.match_score, Some(3));
        assert!(urls.lock().unwrap()[0].contains("youtubei/v1/next"));
    }

    #[tokio::test]
    async fn tab_text_wins_over_captions_that_are_a_translation() {
        let (http, _) = serve(|r| {
            if r.url.contains("/next") {
                assert!(r
                    .body
                    .as_deref()
                    .unwrap()
                    .contains("\"videoId\":\"vid0000000a\""));
                return json(
                    200,
                    json!({"tabs": [{"tabRenderer": {"endpoint": {"browseEndpoint": {"browseId": "MPLYx"}}}}],
                        "captionTracks": [{"baseUrl": "https://www.youtube.com/api/timedtext?v=vid0000000a&lang=en&kind=asr"}]}),
                );
            }
            if r.url.contains("/browse") {
                return json(
                    200,
                    json!({"contents": {"musicDescriptionShelfRenderer": {"description": {"runs": [{"text": "jeden\ndwa"}]}}}}),
                );
            }
            assert!(!r.url.contains("kind=asr"));
            reply(200, VTT)
        });
        let res = ytm_lyrics(&ctx(http), "vid0000000a")
            .await
            .unwrap()
            .unwrap();
        assert!(res.synced.is_none());
        assert_eq!(res.text.as_deref(), Some("jeden\ndwa"));
    }

    #[tokio::test]
    async fn a_missing_tab_reports_its_error_even_when_captions_exist() {
        let (http, urls) = serve(|r| {
            if r.url.contains("/next") {
                return json(
                    200,
                    json!({"captionTracks": [{"baseUrl": "https://www.youtube.com/api/timedtext?v=vid0000000a&lang=pl"}]}),
                );
            }
            reply(200, VTT)
        });
        assert_eq!(
            ytm_lyrics(&ctx(http), "vid0000000a").await,
            Err("This video has no Lyrics tab on YouTube Music".into())
        );
        assert!(!urls.lock().unwrap().iter().any(|u| u.contains("timedtext")));
    }

    #[tokio::test]
    async fn signed_in_requests_carry_the_sapisid_hash_and_captions_stay_on_youtube() {
        let (http, urls) = serve(|r| {
            if r.url.contains("music.youtube.com") {
                assert_eq!(r.header("cookie"), Some("SAPISID=abc"));
                assert!(r
                    .header("authorization")
                    .unwrap()
                    .starts_with("SAPISIDHASH "));
                return json(
                    200,
                    json!({"captionTracks": [{"baseUrl": "https://evil.example/timedtext?v=1"}]}),
                );
            }
            reply(404, "")
        });
        let mut c = ctx(http);
        c.cookie = "SAPISID=abc".into();
        assert!(ytm_lyrics(&c, "vid0000000a").await.is_err());
        assert!(!urls.lock().unwrap().iter().any(|u| u.contains("evil")));
    }
}
