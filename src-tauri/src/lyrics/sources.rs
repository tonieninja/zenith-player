use std::future::Future;
use std::time::Duration;

use futures_util::stream::{FuturesUnordered, StreamExt};
use serde_json::Value;

use super::http::Http;
use super::matching::{
    artist_similarity, duration_delta, is_acceptable, normalize, score, song, synced_duration_fits,
    title_variants,
};
use super::parse::{
    base64_utf8, decode_html_entities, normalize_synced, parse_lrc, parse_lyricsfile, parse_ttml,
    strip_credits, ttml_time, Sung,
};
use super::{
    enc, js_len, js_num, js_or_str, js_string, js_text, round_str, squash, str_of, truthy, Line,
    LyricsResult,
};

pub(crate) const LYRICS_BROWSER_UA: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36";
const UA: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Safari/537.36";

/// Tytuł i wykonawca już po oczyszczeniu, tak jak idą do serwisów z tekstami.
#[derive(Clone, Debug, Default)]
pub(crate) struct Query {
    pub title: String,
    pub artist: String,
    pub duration: Option<f64>,
    pub video_id: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Hit {
    pub synced: Option<Vec<Line>>,
    pub text: Option<String>,
    pub score: Option<i32>,
}

fn synced_hit(lines: Vec<Line>, score: Option<i32>) -> Option<Hit> {
    Some(Hit {
        synced: Some(lines),
        score,
        text: None,
    })
}

fn text_hit(text: String, score: Option<i32>) -> Option<Hit> {
    Some(Hit {
        text: Some(text),
        score,
        synced: None,
    })
}

pub(crate) fn source_result(provider: &str, hit: Option<Hit>) -> Option<LyricsResult> {
    let hit = hit?;
    match (hit.synced, hit.text) {
        (Some(lines), _) if !lines.is_empty() => {
            Some(LyricsResult::synced(provider, lines, hit.score))
        }
        (_, Some(text)) if !text.is_empty() => Some(LyricsResult::plain(provider, text, hit.score)),
        _ => None,
    }
}

async fn get_json(
    http: &Http,
    url: &str,
    name: &str,
    post: Option<String>,
    extra: &[(&str, &str)],
) -> Result<Value, String> {
    let mut headers = vec![("User-Agent", UA), ("Accept", "application/json")];
    for (k, v) in extra {
        match headers.iter_mut().find(|(n, _)| n.eq_ignore_ascii_case(k)) {
            Some(h) => h.1 = *v,
            None => headers.push((*k, *v)),
        }
    }
    let reply = match post {
        Some(body) => http.post(url, &headers, body).await?,
        None => http.get(url, &headers).await?,
    };
    if reply.status == 404 {
        return Ok(Value::Null);
    }
    if !reply.ok() {
        return Err(format!("{name} HTTP {}", reply.status));
    }
    serde_json::from_str(&reply.body).map_err(|_| format!("{name} sent something that isn't JSON"))
}

fn qs(params: &[(&str, String)]) -> String {
    params
        .iter()
        .filter(|(_, v)| !v.is_empty())
        .map(|(k, v)| format!("{}={}", enc(k), enc(v)))
        .collect::<Vec<_>>()
        .join("&")
}

// wartość z odpowiedzi jako parametr: brak pola go pomija, jak undefined w qs()
fn param(v: Option<&Value>) -> String {
    v.map(|x| js_string(Some(x))).unwrap_or_default()
}

fn duration_param(d: Option<f64>) -> String {
    d.filter(|d| *d != 0.0).map(round_str).unwrap_or_default()
}

struct Cand {
    title: String,
    artist: String,
    duration: Option<f64>,
}

// kandydat przechodzi te same progi co reszta źródeł; te źródła dają tekst z czasami
fn verdict(q: &Query, c: &Cand) -> Option<i32> {
    if !synced_duration_fits(q.duration, c.duration) {
        return None;
    }
    let query = song(&q.title, &q.artist, q.duration);
    let cand = song(&c.title, &c.artist, c.duration);
    let s = score(query, cand);
    is_acceptable(query, cand, Some(s)).then_some(s)
}

fn rank_candidates(q: &Query, items: &[Value], read: impl Fn(&Value) -> Cand) -> Vec<(usize, i32)> {
    let mut out: Vec<(usize, i32)> = items
        .iter()
        .enumerate()
        .filter_map(|(i, item)| verdict(q, &read(item)).map(|s| (i, s)))
        .collect();
    out.sort_by_key(|x| std::cmp::Reverse(x.1));
    out
}

// `Number(x) || undefined` z JS
fn some_num(x: f64) -> Option<f64> {
    (x != 0.0 && !x.is_nan()).then_some(x)
}

fn names(list: Option<&Value>) -> String {
    list.and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .map(|x| js_text(x.get("name")))
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default()
}

// pierwszy niepusty wynik wygrywa; błąd liczy się dopiero, gdy wszystkie zawiodły
async fn first_hit<F>(tries: Vec<F>) -> Result<Option<Hit>, String>
where
    F: Future<Output = Result<Option<Hit>, String>>,
{
    let total = tries.len();
    let mut set: FuturesUnordered<F> = tries.into_iter().collect();
    let mut error = None;
    let mut failed = 0;
    while let Some(r) = set.next().await {
        match r {
            Ok(Some(hit)) => return Ok(Some(hit)),
            Ok(None) => {}
            Err(e) => {
                error.get_or_insert(e);
                failed += 1;
            }
        }
    }
    match error {
        Some(e) if failed == total => Err(e),
        _ => Ok(None),
    }
}

// część źródeł sama wybiera utwór: tekst trwający dłużej niż piosenka jest z innej
fn fits_track(synced: &[Line], q: &Query) -> bool {
    match q.duration.filter(|d| *d != 0.0) {
        None => true,
        Some(d) => synced.last().map_or(0.0, |l| l.time) <= d + 10.0,
    }
}

// serwery mają osobne źródła i pamięć; główny po timeoucie źródeł potrafi zapamiętać 404 dla piosenki
const LYRICSPLUS_HOSTS: [&str; 2] = [
    "https://lyricsplus.binimum.org",
    "https://lyricsplus.prjktla.my.id",
];

pub(crate) async fn lyrics_plus(http: &Http, q: &Query) -> Result<Option<Hit>, String> {
    let query = qs(&[
        ("title", q.title.clone()),
        ("artist", q.artist.clone()),
        ("duration", duration_param(q.duration)),
    ]);
    let tries = LYRICSPLUS_HOSTS
        .iter()
        .map(|host| {
            let url = format!("{host}/v2/lyrics/get?{query}");
            async move {
                let data = get_json(http, &url, "LyricsPlus", None, &[]).await?;
                Ok(lyrics_plus_hit(&data, q))
            }
        })
        .collect();
    first_hit(tries).await
}

fn lyrics_plus_hit(data: &Value, q: &Query) -> Option<Hit> {
    let lyrics = data
        .get("lyrics")
        .and_then(Value::as_array)
        .filter(|a| !a.is_empty())?;
    let mut score = None;
    let meta = data.get("metadata").filter(|m| truthy(Some(m)));
    if let Some(meta) = meta.filter(|m| truthy(m.get("title"))) {
        let artists = names_or_join(meta.get("artists"));
        let cand = Cand {
            title: js_string(meta.get("title")),
            artist: if truthy(meta.get("artist")) {
                js_string(meta.get("artist"))
            } else if !artists.is_empty() {
                artists
            } else {
                q.artist.clone()
            },
            duration: ttml_time(str_of(meta.get("totalDuration"))),
        };
        score = Some(verdict(q, &cand)?);
    }
    let raw: Vec<Line> = lyrics
        .iter()
        .map(|l| {
            let time = js_num(l.get("time")) / 1000.0;
            let text = js_text(l.get("text"));
            let mut sung = Sung::default();
            for w in l
                .get("syllabus")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                let start = js_num(w.get("time")) / 1000.0;
                let end = start + js_num(w.get("duration")) / 1000.0;
                sung.push(&js_text(w.get("text")), Some((start, end)));
            }
            Line {
                time,
                // chórki bywają tylko w sylabach albo tylko w tekście linii i wtedy litery by się rozjechały
                words: (squash(&sung.text) == squash(&text))
                    .then(|| sung.words(time))
                    .flatten(),
                text,
                ..Line::default()
            }
        })
        .filter(|l| l.time.is_finite())
        .collect();
    let lines = strip_credits(normalize_synced(raw), &q.title);
    if str_of(data.get("type")) == Some("None") || lines.iter().all(|l| l.time == 0.0) {
        let text = lines
            .iter()
            .map(|l| l.text.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        return if text.is_empty() {
            None
        } else {
            text_hit(text, score)
        };
    }
    if lines.len() >= 2 && fits_track(&lines, q) {
        synced_hit(lines, score)
    } else {
        None
    }
}

fn names_or_join(list: Option<&Value>) -> String {
    list.and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .map(|x| js_text(Some(x)))
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default()
}

// Boidu trzyma teksty pod tytułem, wykonawcą i długością, bez długości nie ma czego pytać
pub(crate) async fn boidu(http: &Http, q: &Query) -> Result<Option<Hit>, String> {
    let Some(d) = q.duration.filter(|d| *d != 0.0) else {
        return Ok(None);
    };
    let url = format!(
        "https://lyrics-api.boidu.dev/getLyrics?{}",
        qs(&[
            ("s", q.title.clone()),
            ("a", q.artist.clone()),
            ("d", round_str(d))
        ])
    );
    let reply = http
        .get(&url, &[("User-Agent", UA), ("Accept", "application/json")])
        .await?;
    // 401 i 404 znaczą tu, że takiej piosenki nie ma w bazie
    if reply.status == 401 || reply.status == 404 {
        return Ok(None);
    }
    if !reply.ok() {
        return Err(format!("Boidu HTTP {}", reply.status));
    }
    let data: Value = serde_json::from_str(&reply.body)
        .map_err(|_| "Boidu sent something that isn't JSON".to_string())?;
    let raw = ["ttml", "syncedLyrics", "lrc", "lyrics"]
        .iter()
        .filter_map(|k| str_of(data.get(*k)))
        .find(|v| !v.trim().is_empty());
    let Some(raw) = raw else {
        return Ok(None);
    };
    let synced = if raw.contains("<tt") {
        parse_ttml(raw)
    } else {
        parse_lrc(raw)
    };
    Ok(if synced.len() >= 2 && fits_track(&synced, q) {
        synced_hit(synced, None)
    } else {
        None
    })
}

fn unison_hit(data: &Value, q: &Query, by_name: bool) -> Option<Hit> {
    let entry = data.get("data")?;
    let lyrics = str_of(entry.get("lyrics")).filter(|l| !l.trim().is_empty())?;
    let mut score = None;
    // po nazwie serwer zwraca najbliższy wpis, a ten bywa inną piosenką
    if by_name && truthy(entry.get("song")) {
        let cand = Cand {
            title: js_string(entry.get("song")),
            artist: if truthy(entry.get("artist")) {
                js_string(entry.get("artist"))
            } else {
                q.artist.clone()
            },
            duration: None,
        };
        score = Some(verdict(q, &cand)?);
    }
    let format = js_or_str(&[entry.get("format")]).to_lowercase();
    if format == "plain" {
        return text_hit(lyrics.trim().to_string(), score);
    }
    let synced = if lyrics.contains("<tt") {
        parse_ttml(lyrics)
    } else {
        parse_lrc(lyrics)
    };
    if synced.len() >= 2 {
        return if fits_track(&synced, q) {
            synced_hit(synced, score)
        } else {
            None
        };
    }
    text_hit(lyrics.trim().to_string(), score)
}

// najpierw po id filmu, bo społeczność wrzuca teksty pod konkretne nagranie
pub(crate) async fn unison(http: &Http, q: &Query) -> Result<Option<Hit>, String> {
    let base = "https://unison.betterlyrics.org/lyrics";
    if let Some(v) = &q.video_id {
        let url = format!("{base}?{}", qs(&[("v", v.clone())]));
        if let Some(hit) = unison_hit(&get_json(http, &url, "Unison", None, &[]).await?, q, false) {
            return Ok(Some(hit));
        }
    }
    let url = format!(
        "{base}?{}",
        qs(&[
            ("song", q.title.clone()),
            ("artist", q.artist.clone()),
            ("duration", duration_param(q.duration)),
        ])
    );
    Ok(unison_hit(
        &get_json(http, &url, "Unison", None, &[]).await?,
        q,
        true,
    ))
}

const NETEASE_REFERER: (&str, &str) = ("Referer", "https://music.163.com/");

fn array_at<'a>(v: &'a Value, path: &[&str]) -> &'a [Value] {
    path.iter()
        .try_fold(v, |acc, k| acc.get(*k))
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice)
}

fn first_set<'a>(a: Option<&'a Value>, b: Option<&'a Value>) -> Option<&'a Value> {
    a.filter(|v| !v.is_null()).or(b)
}

pub(crate) async fn netease(http: &Http, q: &Query) -> Result<Option<Hit>, String> {
    let body = qs(&[
        ("s", format!("{} {}", q.title, q.artist)),
        ("type", "1".into()),
        ("limit", "8".into()),
        ("offset", "0".into()),
    ]);
    let found = get_json(
        http,
        "https://music.163.com/api/search/get",
        "Netease",
        Some(body),
        &[
            NETEASE_REFERER,
            ("Content-Type", "application/x-www-form-urlencoded"),
        ],
    )
    .await?;
    let songs = array_at(&found, &["result", "songs"]);
    let ranked = rank_candidates(q, songs, |s| Cand {
        title: js_text(s.get("name")),
        artist: names(first_set(s.get("artists"), s.get("ar"))),
        duration: some_num(js_num(first_set(s.get("duration"), s.get("dt"))) / 1000.0),
    });
    // błąd przy pierwszym kandydacie nie przekreśla drugiego; zwracamy go dopiero, gdy żaden nie dał tekstu
    let mut failed = None;
    for (i, score) in ranked.into_iter().take(2) {
        let url = format!(
            "https://music.163.com/api/song/lyric?{}",
            qs(&[
                ("id", param(songs[i].get("id"))),
                ("lv", "1".into()),
                ("kv", "1".into()),
                ("tv", "-1".into()),
            ])
        );
        let data = match get_json(http, &url, "Netease", None, &[NETEASE_REFERER]).await {
            Ok(data) => data,
            Err(e) => {
                failed = Some(e);
                continue;
            }
        };
        let Some(lrc) =
            str_of(data.get("lrc").and_then(|l| l.get("lyric"))).filter(|l| !l.trim().is_empty())
        else {
            continue;
        };
        let synced = strip_credits(parse_lrc(lrc), &q.title);
        if synced.len() >= 2 {
            return Ok(synced_hit(synced, Some(score)));
        }
    }
    failed.map_or(Ok(None), Err)
}

const QQ_REFERER: (&str, &str) = ("Referer", "https://y.qq.com/");

pub(crate) async fn qq_music(http: &Http, q: &Query) -> Result<Option<Hit>, String> {
    let url = format!(
        "https://c.y.qq.com/splcloud/fcgi-bin/smartbox_new.fcg?{}",
        qs(&[
            ("format", "json".into()),
            ("key", format!("{} {}", q.title, q.artist))
        ])
    );
    let found = get_json(http, &url, "QQ Music", None, &[QQ_REFERER]).await?;
    let mids: Vec<&str> = array_at(&found, &["data", "song", "itemlist"])
        .iter()
        .filter_map(|s| str_of(s.get("mid")))
        .filter(|m| re!(r"^[A-Za-z0-9_]+$").is_match(m))
        .collect();
    if mids.is_empty() {
        return Ok(None);
    }
    // podpowiedzi nie mają długości, więc szczegóły bierzemy jednym zapytaniem
    let url = format!(
        "https://c.y.qq.com/v8/fcg-bin/fcg_play_single_song.fcg?{}",
        qs(&[
            ("format", "json".into()),
            ("songmid", mids[..mids.len().min(6)].join(","))
        ])
    );
    let detail = get_json(http, &url, "QQ Music", None, &[QQ_REFERER]).await?;
    let songs = array_at(&detail, &["data"]);
    let ranked = rank_candidates(q, songs, |s| Cand {
        title: js_text(first_set(s.get("name"), s.get("title"))),
        artist: names(s.get("singer")),
        duration: some_num(js_num(s.get("interval"))),
    });
    let mut failed = None;
    for (i, score) in ranked.into_iter().take(2) {
        let url = format!(
            "https://c.y.qq.com/lyric/fcgi-bin/fcg_query_lyric_new.fcg?{}",
            qs(&[
                ("songmid", param(songs[i].get("mid"))),
                ("format", "json".into()),
                ("nobase64", "1".into()),
            ])
        );
        let data = match get_json(http, &url, "QQ Music", None, &[QQ_REFERER]).await {
            Ok(data) => data,
            Err(e) => {
                failed = Some(e);
                continue;
            }
        };
        let mut lrc = str_of(data.get("lyric")).unwrap_or("").to_string();
        // mimo nobase64 czasem i tak przychodzi base64
        if !lrc.is_empty() && !lrc.contains('[') {
            match base64_utf8(&lrc) {
                Some(decoded) => lrc = decoded,
                None => continue,
            }
        }
        let synced = strip_credits(parse_lrc(&lrc), &q.title);
        if synced.len() >= 2 {
            return Ok(synced_hit(synced, Some(score)));
        }
    }
    failed.map_or(Ok(None), Err)
}

// wyszukiwarka Kugou co któreś zapytanie oddaje pustą listę, więc pytamy dwa razy
async fn kugou_search(http: &Http, q: &Query) -> Result<Vec<Value>, String> {
    let url = format!(
        "https://songsearch.kugou.com/song_search_v2?{}",
        qs(&[
            ("keyword", format!("{} {}", q.title, q.artist)),
            ("page", "1".into()),
            ("pagesize", "8".into()),
        ])
    );
    for _ in 0..2 {
        let data = get_json(http, &url, "Kugou", None, &[]).await?;
        let lists = array_at(&data, &["data", "lists"]);
        if !lists.is_empty() {
            return Ok(lists.to_vec());
        }
    }
    Ok(Vec::new())
}

fn strip_tags(v: Option<&Value>) -> String {
    re!(r"<[^>]+>").replace_all(&js_text(v), "").into_owned()
}

pub(crate) async fn kugou(http: &Http, q: &Query) -> Result<Option<Hit>, String> {
    let lists = kugou_search(http, q).await?;
    let ranked = rank_candidates(q, &lists, |s| Cand {
        title: strip_tags(s.get("SongName")),
        artist: strip_tags(s.get("SingerName")),
        duration: some_num(js_num(s.get("Duration"))),
    });
    let mut failed = None;
    for (i, score) in ranked.into_iter().take(2) {
        let hash = js_text(lists[i].get("FileHash"));
        if !re!(r"(?i)^[0-9a-f]+$").is_match(&hash) {
            continue;
        }
        let url = format!(
            "https://krcs.kugou.com/search?{}",
            qs(&[
                ("ver", "1".into()),
                ("man", "yes".into()),
                ("client", "mobi".into()),
                ("hash", hash),
            ])
        );
        let found = match get_json(http, &url, "Kugou", None, &[]).await {
            Ok(found) => found,
            Err(e) => {
                failed = Some(e);
                continue;
            }
        };
        let cand = found.get("candidates").and_then(|c| c.get(0));
        let (id, key) = (
            cand.and_then(|c| c.get("id")),
            cand.and_then(|c| c.get("accesskey")),
        );
        if !truthy(id) || !truthy(key) {
            continue;
        }
        let url = format!(
            "https://lyrics.kugou.com/download?{}",
            qs(&[
                ("ver", "1".into()),
                ("client", "pc".into()),
                ("id", js_string(id)),
                ("accesskey", js_string(key)),
                ("fmt", "lrc".into()),
            ])
        );
        let dl = match get_json(http, &url, "Kugou", None, &[]).await {
            Ok(dl) => dl,
            Err(e) => {
                failed = Some(e);
                continue;
            }
        };
        let Some(content) = str_of(dl.get("content")).filter(|c| !c.is_empty()) else {
            continue;
        };
        let Some(lrc) = base64_utf8(content) else {
            continue;
        };
        let synced = strip_credits(parse_lrc(&lrc), &q.title);
        if synced.len() >= 2 {
            return Ok(synced_hit(synced, Some(score)));
        }
    }
    failed.map_or(Ok(None), Err)
}

#[derive(Clone, Debug)]
struct LrclibHit {
    score: i32,
    synced: Option<Vec<Line>>,
    plain: Option<String>,
    timed: bool,
}

const LRCLIB_SYNC_SEARCH: Duration = Duration::from_millis(4000);

// czasy o zgodnej długości biją tylko podobnie dopasowany zwykły tekst, nie ten sam tytuł innego wykonawcy
fn lrclib_better(a: &LrclibHit, b: Option<&LrclibHit>) -> bool {
    let Some(b) = b else {
        return true;
    };
    let lines = |h: &LrclibHit| h.synced.as_ref().map_or(0, Vec::len) as i64;
    let timed = if (a.score - b.score).abs() <= 4 {
        i64::from(a.timed) - i64::from(b.timed)
    } else {
        0
    };
    let sung = |h: &LrclibHit| {
        let mut lines = h.synced.iter().flatten();
        i64::from(lines.any(|l| l.words.is_some()))
    };
    // czasy słów nie nadrobią brakujących wierszy
    let whole = lines(a) * 4 >= lines(b) * 3 && lines(b) * 4 >= lines(a) * 3;
    let words = if whole { sung(a) - sung(b) } else { 0 };
    let score = i64::from(a.score - b.score);
    let first = [timed, score, words, lines(a) - lines(b)]
        .into_iter()
        .find(|x| *x != 0)
        .unwrap_or(0);
    first > 0
}

// ten sam zapis bez wspólnych słów to inny wykonawca; 松原みき wobec Miki Matsubara da się tylko zgadywać
fn other_artist(a: &str, b: &str) -> bool {
    let (x, y) = (normalize(a), normalize(b));
    let latin = |v: &str| re!(r"^[a-z0-9 ]+$").is_match(v);
    !x.is_empty() && !y.is_empty() && latin(&x) == latin(&y) && artist_similarity(&x, &y) == 0
}

fn pick_lrclib_hit(data: &[Value], q: &Query, plain_only: bool) -> Option<LrclibHit> {
    let mut best: Option<LrclibHit> = None;
    for item in data {
        if truthy(item.get("instrumental")) {
            continue;
        }
        let cand = Cand {
            title: js_or_str(&[item.get("trackName"), item.get("name")]),
            artist: js_or_str(&[item.get("artistName"), item.get("artist")]),
            duration: Some(js_num(item.get("duration"))).filter(|d| d.is_finite() && *d > 0.0),
        };
        let query = song(&q.title, &q.artist, q.duration);
        let c = song(&cand.title, &cand.artist, cand.duration);
        let s = score(query, c);
        if !is_acceptable(query, c, Some(s)) {
            continue;
        }
        let hit = if !plain_only
            && truthy(item.get("syncedLyrics"))
            && synced_duration_fits(q.duration, cand.duration)
        {
            let file = str_of(item.get("lyricsfile")).filter(|_| truthy(item.get("hasWordSync")));
            let synced = file
                .and_then(parse_lyricsfile)
                .filter(|l| l.len() > 1)
                .unwrap_or_else(|| parse_lrc(&js_string(item.get("syncedLyrics"))));
            let synced = strip_credits(synced, &cand.title);
            if synced.len() < 2 {
                continue;
            }
            let timed = duration_delta(q.duration, cand.duration).is_some()
                && !other_artist(&q.artist, &cand.artist);
            LrclibHit {
                score: s,
                synced: Some(synced),
                plain: None,
                timed,
            }
        } else if truthy(item.get("plainLyrics")) {
            LrclibHit {
                score: s,
                synced: None,
                plain: Some(js_string(item.get("plainLyrics"))),
                timed: false,
            }
        } else {
            continue;
        };
        if lrclib_better(&hit, best.as_ref()) {
            best = Some(hit);
        }
    }
    best
}

fn lrclib_plain(hit: &LrclibHit) -> Option<LyricsResult> {
    let text = hit.plain.clone()?;
    Some(LyricsResult::plain("LRCLib", text, Some(hit.score)))
}

pub(crate) async fn lrclib(http: &Http, q: &Query) -> Result<Option<LyricsResult>, String> {
    let by_name = |t: &str| format!("track_name={}&artist_name={}", enc(t), enc(&q.artist));
    let mut attempts = vec![
        by_name(&q.title),
        format!("q={}", enc(&format!("{} {}", q.title, q.artist))),
        format!("track_name={}", enc(&q.title)),
    ];
    attempts.extend(title_variants(&q.title).iter().map(|t| by_name(t)));
    let mut last_err: Option<String> = None;
    let mut fetched: Vec<Vec<Value>> = Vec::new();
    let mut kept: Option<LrclibHit> = None;
    let started = tokio::time::Instant::now();

    for query in attempts {
        // zwykły tekst już jest, a dalsze zapytania szukają tylko czasów i nie mogą przekroczyć limitu źródła
        if kept.is_some() && started.elapsed() > LRCLIB_SYNC_SEARCH {
            break;
        }
        let url = format!("https://lrclib.net/api/search?{query}");
        let request = http.get(&url, &[("Accept", "application/json")]);
        // wiszące zapytanie po czasy nie może zabrać już znalezionego zwykłego tekstu razem z limitem źródła
        let reply = if kept.is_some() {
            let left = LRCLIB_SYNC_SEARCH
                .saturating_sub(started.elapsed())
                .max(Duration::from_millis(1));
            tokio::time::timeout(left, request)
                .await
                .unwrap_or_else(|_| Err("LRCLib request timed out".into()))
        } else {
            request.await
        };
        let reply = match reply {
            Ok(r) => r,
            Err(e) => {
                last_err = Some(e);
                continue;
            }
        };
        if !reply.ok() {
            last_err = Some(format!("LRCLib HTTP {}", reply.status));
            continue;
        }
        let data = match serde_json::from_str::<Value>(&reply.body) {
            Ok(Value::Array(items)) if !items.is_empty() => items,
            Ok(_) => {
                last_err = Some("No entry in the LRCLib database for this title/artist".into());
                continue;
            }
            Err(e) => {
                last_err = Some(e.to_string());
                continue;
            }
        };
        if let Some(hit) = pick_lrclib_hit(&data, q, false) {
            if lrclib_better(&hit, kept.as_ref()) {
                kept = Some(hit);
            }
        }
        fetched.push(data);
        if let Some(lines) = kept.as_ref().and_then(|k| k.synced.clone()) {
            let score = kept.as_ref().map(|k| k.score);
            return Ok(Some(LyricsResult::synced("LRCLib", lines, score)));
        }
    }
    if let Some(plain) = kept.as_ref().and_then(lrclib_plain) {
        return Ok(Some(plain));
    }
    if q.duration.is_some() {
        // bez sprawdzania długości tylko zwykły tekst: czasy z innego cięcia rozjeżdżają się przez cały utwór
        let loose = Query {
            duration: None,
            ..q.clone()
        };
        for data in &fetched {
            if let Some(plain) = pick_lrclib_hit(data, &loose, true)
                .as_ref()
                .and_then(lrclib_plain)
            {
                return Ok(Some(plain));
            }
        }
    }
    Err(last_err.unwrap_or_else(|| "LRCLib failed".into()))
}

pub(crate) async fn lyrics_ovh(http: &Http, q: &Query) -> Result<Option<LyricsResult>, String> {
    let url = format!(
        "https://api.lyrics.ovh/v1/{}/{}",
        enc(&q.artist),
        enc(&q.title)
    );
    let reply = http.get(&url, &[("Accept", "application/json")]).await?;
    if reply.status == 404 {
        return Err("Not in the Lyrics.ovh database".into());
    }
    if !reply.ok() {
        return Err(format!("Lyrics.ovh HTTP {}", reply.status));
    }
    let data: Value = serde_json::from_str(&reply.body).map_err(|e| e.to_string())?;
    if truthy(data.get("lyrics")) {
        return Ok(Some(LyricsResult::plain(
            "Lyrics.ovh",
            js_string(data.get("lyrics")),
            None,
        )));
    }
    Err(if truthy(data.get("error")) {
        format!("Lyrics.ovh: {}", js_string(data.get("error")))
    } else {
        "Empty response from Lyrics.ovh".into()
    })
}

const GENIUS_HEADERS: [(&str, &str); 5] = [
    ("Accept", "application/json, text/html;q=0.9, */*;q=0.8"),
    ("Accept-Language", "en-US,en;q=0.9"),
    ("User-Agent", LYRICS_BROWSER_UA),
    ("Referer", "https://genius.com/"),
    ("Origin", "https://genius.com"),
];

pub(crate) fn genius_http_error(status: u16, page: bool) -> String {
    match (status, page) {
        (403, true) => "Genius blocked this request (HTTP 403). The site denied automated access; try another lyrics provider.".into(),
        (403, false) => "Genius search was blocked (HTTP 403). The site denied automated access; try another lyrics provider.".into(),
        (s, true) => format!("Genius page HTTP {s}"),
        (s, false) => format!("Genius search HTTP {s}"),
    }
}

fn strip_html(input: &str) -> String {
    let s = re!(r"(?i)<br\s*/?>").replace_all(input, "\n");
    let s = re!(r"(?i)</p>").replace_all(&s, "\n");
    let s = re!(r"<[^>]*>").replace_all(&s, "");
    let s = decode_html_entities(&s);
    re!(r"\n{3,}").replace_all(&s, "\n\n").trim().to_string()
}

fn clean_lyrics_text(input: &str) -> String {
    input
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .filter(|line| {
            let t = line.trim();
            !t.is_empty()
                && !re!(r"(?i)contributors?").is_match(t)
                && !(re!(r"(?i)(?-u:\b)lyrics(?-u:\b)").is_match(t) && js_len(t) < 24)
                && !re!(r"(?i)embed").is_match(t)
                && !re!(r"(?i)you might also like").is_match(t)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn genius_html_to_plain(html: &str) -> String {
    let s = re!(r"(?i)<br\s*/?>").replace_all(html, "\n");
    let s = re!(r"(?i)</p>").replace_all(&s, "\n");
    let s = re!(r"(?i)</div>").replace_all(&s, "\n");
    clean_lyrics_text(&strip_html(&s))
}

pub(crate) fn genius_page_lyrics(html: &str) -> Result<String, String> {
    let preloaded = re!(r"(?is)<script[^>]*>(.*?)</script>")
        .captures_iter(html)
        .filter(|m| m[1].contains("window.__PRELOADED_STATE__"))
        .find_map(|m| {
            re!(r"__PRELOADED_STATE__ = JSON\.parse\('(.*?)'\);")
                .captures(&m[1])
                .map(|c| c[1].replace("\\\"", "\""))
                .filter(|s| !s.is_empty())
        });
    let lyrics_html = preloaded.as_deref().and_then(|raw| {
        re!(r#"body":\{"html":"(.*?)","children""#)
            .captures(raw)
            .map(|c| {
                c[1].replace("\\/", "/")
                    .replace("\\\\", "\\")
                    .replace("\\n", "\n")
                    .replace("\\'", "'")
                    .replace("\\\"", "\"")
            })
    });
    if let Some(lyrics_html) = lyrics_html.filter(|h| !h.is_empty()) {
        let lyrics = genius_html_to_plain(&lyrics_html);
        if lyrics.trim().to_lowercase().replace(['[', ']'], "") == "instrumental" {
            return Err("Genius marks this track as instrumental".into());
        }
        if !lyrics.is_empty() {
            return Ok(lyrics);
        }
    }
    if preloaded
        .as_deref()
        .is_some_and(|raw| re!(r"lyricsPlaceholderReason.{1,5}unreleased").is_match(raw))
    {
        return Err("Genius marks this track as unreleased".into());
    }
    let parts: Vec<String> = re!(r#"(?is)data-lyrics-container="true"[^>]*>(.*?)</div>"#)
        .captures_iter(html)
        .map(|m| clean_lyrics_text(&strip_html(&m[1])))
        .filter(|p| !p.is_empty())
        .collect();
    if parts.is_empty() {
        Err("Genius page found but lyrics could not be extracted".into())
    } else {
        Ok(parts.join("\n"))
    }
}

pub(crate) async fn genius(http: &Http, q: &Query) -> Result<Option<LyricsResult>, String> {
    let (title, artist) = (q.title.as_str(), q.artist.as_str());
    let query = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("q", format!("{title} {artist}").trim())
        .append_pair("page", "1")
        .append_pair("per_page", "10")
        .finish();
    let search_urls = [
        format!("https://genius.com/api/search/song?{query}"),
        format!("https://genius.com/api/search/multi?{query}"),
        format!("https://genius.com/api/search?{query}"),
    ];
    let mut found = None;
    let mut last_status = 0;
    'attempts: for attempt in 0..3u64 {
        if attempt > 0 {
            tokio::time::sleep(Duration::from_millis(400 * attempt)).await;
        }
        for url in &search_urls {
            let res = http.get(url, &GENIUS_HEADERS).await?;
            last_status = res.status;
            if res.ok() {
                found = Some(res);
                break 'attempts;
            }
            if res.status != 403 && res.status != 429 {
                return Err(genius_http_error(res.status, false));
            }
        }
    }
    let Some(found) = found else {
        return Err(genius_http_error(
            if last_status == 0 { 403 } else { last_status },
            false,
        ));
    };
    let data: Value = serde_json::from_str(&found.body).map_err(|e| e.to_string())?;
    let response = data.get("response");
    let sections = response
        .and_then(|r| r.get("sections"))
        .and_then(Value::as_array);
    let mut hits: Vec<&Value> = sections
        .into_iter()
        .flatten()
        .flat_map(|s| {
            s.get("hits")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
        })
        .chain(
            response
                .and_then(|r| r.get("hits"))
                .and_then(Value::as_array)
                .into_iter()
                .flatten(),
        )
        .filter(|h| {
            truthy(Some(h)) && (str_of(h.get("type")) == Some("song") || truthy(h.get("result")))
        })
        .collect();
    if hits.is_empty() {
        return Err("No search result on Genius for this title/artist".into());
    }
    let field = |r: Option<&Value>, path: &[&str]| -> String {
        r.and_then(|r| path.iter().try_fold(r, |acc, k| acc.get(*k)))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    };
    let rank = |h: &Value| {
        let r = h.get("result");
        let t = field(r, &["title"]);
        let same = str_of(r.and_then(|r| r.get("title")))
            .is_some_and(|x| x.to_lowercase() == title.to_lowercase());
        let exact = if same { 2 } else { 0 };
        exact
            + score(
                song(title, artist, None),
                song(&t, &field(r, &["primary_artist", "name"]), None),
            )
    };
    hits.sort_by_cached_key(|h| std::cmp::Reverse(rank(h)));
    let hit = hits[0].get("result");
    let (hit_title, hit_artist) = (
        field(hit, &["title"]),
        field(hit, &["primary_artist", "name"]),
    );
    let query = song(title, artist, q.duration);
    let cand = song(&hit_title, &hit_artist, None);
    let hit_score = score(query, cand);
    let path = field(hit, &["path"]);
    // ścieżka przychodzi z odpowiedzi: tylko względna, żeby zapytanie nie wyszło poza genius.com
    if !path.starts_with('/')
        || field(hit, &["primary_artist", "url"]) == "https://genius.com/artists/Deleted-artist"
    {
        return Err("No usable Genius result for this title/artist".into());
    }
    if !is_acceptable(query, cand, Some(hit_score)) {
        return Err("Genius search did not return a close enough title/artist match".into());
    }
    let mut headers = GENIUS_HEADERS.to_vec();
    headers[0].1 = "text/html,application/xhtml+xml";
    let page = http
        .get(&format!("https://genius.com{path}"), &headers)
        .await?;
    if !page.ok() {
        return Err(genius_http_error(page.status, true));
    }
    let text = genius_page_lyrics(&page.body)?;
    Ok(Some(LyricsResult::plain(
        "LyricsGenius",
        text,
        Some(hit_score),
    )))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::lyrics::http::fake::{json, reply, serve};
    use crate::lyrics::line;

    #[test]
    fn lyrics_plus_keeps_word_times_only_when_the_letters_match() {
        let words = |text: &str| {
            let data = json!({ "type": "Word", "lyrics": [
                { "time": 1000, "text": text, "syllabus": [
                    { "time": 1000, "duration": 400, "text": "made " },
                    { "time": 1500, "duration": 500, "text": "up" }
                ] },
                { "time": 5000, "text": "second line" }
            ] });
            let hit = lyrics_plus_hit(&data, &q()).expect("lyrics");
            hit.synced.expect("lines")[0].words.clone()
        };
        assert_eq!(
            words("made up"),
            Some(vec![(0.0, 0), (0.4, 4), (0.5, 4), (1.0, 7)])
        );
        assert_eq!(words("made up (echo)"), None);
    }

    fn q() -> Query {
        Query {
            title: "Blinding Lights".into(),
            artist: "The Weeknd".into(),
            duration: Some(200.0),
            video_id: None,
        }
    }

    fn texts(hit: &Option<Hit>) -> Vec<String> {
        hit.as_ref()
            .and_then(|h| h.synced.as_ref())
            .map(|s| s.iter().map(|l| l.text.clone()).collect())
            .unwrap_or_default()
    }

    #[tokio::test]
    async fn lyrics_plus_turns_millisecond_lines_into_synced_lyrics() {
        let (http, urls) = serve(|_| {
            json(
                200,
                json!({"type": "Word", "metadata": {"title": "Blinding Lights"},
                    "lyrics": [{"time": 27395, "duration": 1565, "text": "line one"},
                               {"time": 30189, "duration": 2340, "text": "line two"}]}),
            )
        });
        let hit = lyrics_plus(&http, &q()).await.unwrap();
        assert_eq!(
            hit.unwrap().synced.unwrap(),
            vec![line(27.395, "line one"), line(30.189, "line two")]
        );
        assert!(urls.lock().unwrap()[0].contains("duration=200"));
    }

    #[tokio::test]
    async fn lyrics_plus_rejects_another_song_and_treats_404_as_nothing() {
        let (http, _) = serve(|_| {
            json(
                200,
                json!({"type": "Line", "metadata": {"title": "Totally Other Song"},
                    "lyrics": [{"time": 1, "text": "x"}]}),
            )
        });
        assert_eq!(lyrics_plus(&http, &q()).await, Ok(None));
        let (http, _) = serve(|_| json(404, json!({"error": "nope"})));
        assert_eq!(lyrics_plus(&http, &q()).await, Ok(None));
        let (http, _) = serve(|_| json(500, json!({})));
        assert_eq!(
            lyrics_plus(&http, &q()).await,
            Err("LyricsPlus HTTP 500".into())
        );
    }

    #[tokio::test]
    async fn lyrics_plus_falls_back_to_the_second_server_without_the_writers_line() {
        let (http, urls) = serve(|r| {
            if r.url.contains("binimum") {
                json(404, json!({"error": "not found"}))
            } else {
                json(
                    200,
                    json!({"type": "Word", "metadata": {"title": "Blinding Lights"},
                        "lyrics": [{"time": 120, "text": "Ann Example/Bob Example/Cy Example"},
                                   {"time": 27395, "text": "line one"},
                                   {"time": 30189, "text": "line two"}]}),
                )
            }
        });
        let hit = lyrics_plus(&http, &q()).await.unwrap();
        assert_eq!(texts(&hit), ["line one", "line two"]);
        assert_eq!(urls.lock().unwrap().len(), 2);
    }

    #[tokio::test]
    async fn boidu_needs_a_duration_and_reads_ttml() {
        let (http, urls) = serve(|_| {
            json(
                200,
                json!({"ttml": "<tt><body><p begin=\"1.0\"><span>Hello</span></p><p begin=\"2.5\">there</p></body></tt>"}),
            )
        });
        let no_len = Query {
            duration: None,
            ..q()
        };
        assert_eq!(boidu(&http, &no_len).await, Ok(None));
        assert!(urls.lock().unwrap().is_empty());
        let hit = boidu(&http, &q()).await.unwrap().unwrap();
        assert_eq!(
            hit.synced.unwrap(),
            vec![line(1.0, "Hello"), line(2.5, "there")]
        );
    }

    #[tokio::test]
    async fn boidu_401_means_not_in_the_database_and_long_lyrics_are_another_song() {
        let (http, _) = serve(|_| json(401, json!({"error": "not cached"})));
        assert_eq!(boidu(&http, &q()).await, Ok(None));
        let (http, _) = serve(|_| json(200, json!({"lrc": "[00:10.00]one\n[04:20.00]two"})));
        assert_eq!(boidu(&http, &q()).await, Ok(None));
    }

    #[tokio::test]
    async fn unison_asks_by_video_id_first_then_by_name() {
        let (http, urls) = serve(|r| {
            if r.url.contains("v=") {
                json(404, json!({"success": false}))
            } else {
                json(
                    200,
                    json!({"data": {"format": "lrc", "lyrics": "[00:01.00]one\n[00:02.00]two"}}),
                )
            }
        });
        let with_video = Query {
            video_id: Some("abcdefghijk".into()),
            ..q()
        };
        let hit = unison(&http, &with_video).await.unwrap();
        assert_eq!(texts(&hit), ["one", "two"]);
        let urls = urls.lock().unwrap();
        assert!(urls[0].contains("v=abcdefghijk"));
        assert!(urls[1].contains("song=Blinding%20Lights"));
    }

    #[tokio::test]
    async fn unison_keeps_plain_plain_and_checks_name_searches() {
        let (http, _) = serve(|_| {
            json(
                200,
                json!({"data": {"format": "plain", "lyrics": "just words"}}),
            )
        });
        assert_eq!(
            unison(&http, &q()).await.unwrap().unwrap().text.as_deref(),
            Some("just words")
        );
        let other = json!({"data": {"song": "Save Your Tears", "artist": "The Weeknd", "format": "plain", "lyrics": "x"}});
        let (http, _) = serve(move |_| json(200, other.clone()));
        assert_eq!(unison(&http, &q()).await, Ok(None));
        let with_video = Query {
            video_id: Some("abcdefghijk".into()),
            ..q()
        };
        assert_eq!(
            unison(&http, &with_video)
                .await
                .unwrap()
                .unwrap()
                .text
                .as_deref(),
            Some("x")
        );
        let same = json!({"data": {"song": "Blinding Lights", "artist": "The Weeknd", "format": "plain", "lyrics": "x"}});
        let (http, _) = serve(move |_| json(200, same.clone()));
        assert!(unison(&http, &q()).await.unwrap().unwrap().score.unwrap() > 0);
    }

    #[tokio::test]
    async fn netease_skips_a_match_without_lyrics_and_strips_credits() {
        let (http, urls) = serve(|r| {
            if r.url.contains("search/get") {
                assert!(r
                    .body
                    .as_deref()
                    .unwrap()
                    .contains("s=Blinding%20Lights%20The%20Weeknd"));
                return json(
                    200,
                    json!({"result": {"songs": [
                        {"id": 1, "name": "Blinding Lights", "artists": [{"name": "The Weeknd"}], "duration": 200045},
                        {"id": 2, "name": "Blinding Lights", "artists": [{"name": "The Weeknd"}], "duration": 201000},
                        {"id": 3, "name": "Some Other Song", "artists": [{"name": "Nobody"}], "duration": 90000}
                    ]}}),
                );
            }
            if r.url.contains("id=1") {
                return json(200, json!({"lrc": {"lyric": ""}}));
            }
            json(
                200,
                json!({"lrc": {"lyric": "[00:00.00] 作词 : Someone\n[00:27.39]line one\n[00:30.18]line two"}}),
            )
        });
        let hit = netease(&http, &q()).await.unwrap();
        assert_eq!(
            hit.unwrap().synced.unwrap(),
            vec![line(27.39, "line one"), line(30.18, "line two")]
        );
        assert!(!urls.lock().unwrap().iter().any(|u| u.contains("id=3")));
    }

    // limit albo zerwane połączenie przy pierwszym kandydacie nie może ukryć tekstu drugiego
    #[tokio::test]
    async fn a_failed_first_candidate_still_tries_the_second() {
        let lrc = "[00:27.39]line one\n[00:30.18]line two";
        let (http, _) = serve(move |r| {
            if r.url.contains("search/get") {
                return json(
                    200,
                    json!({"result": {"songs": [
                        {"id": 1, "name": "Blinding Lights", "artists": [{"name": "The Weeknd"}], "duration": 200045},
                        {"id": 2, "name": "Blinding Lights", "artists": [{"name": "The Weeknd"}], "duration": 201000}
                    ]}}),
                );
            }
            if r.url.contains("id=1") {
                return json(429, json!({}));
            }
            json(200, json!({"lrc": {"lyric": lrc}}))
        });
        assert_eq!(
            texts(&netease(&http, &q()).await.unwrap()),
            ["line one", "line two"]
        );

        let (http, _) = serve(move |r| {
            if r.url.contains("smartbox") {
                return json(
                    200,
                    json!({"data": {"song": {"itemlist": [{"mid": "aaa"}, {"mid": "bbb"}]}}}),
                );
            }
            if r.url.contains("play_single_song") {
                return json(
                    200,
                    json!({"data": [
                        {"mid": "aaa", "name": "Blinding Lights", "singer": [{"name": "The Weeknd"}], "interval": 200},
                        {"mid": "bbb", "name": "Blinding Lights", "singer": [{"name": "The Weeknd"}], "interval": 201}
                    ]}),
                );
            }
            if r.url.contains("songmid=aaa") {
                return json(503, json!({}));
            }
            json(200, json!({"lyric": lrc}))
        });
        assert_eq!(
            texts(&qq_music(&http, &q()).await.unwrap()),
            ["line one", "line two"]
        );

        let (http, _) = serve(move |r| {
            if r.url.contains("song_search_v2") {
                return json(
                    200,
                    json!({"data": {"lists": [
                        {"SongName": "Blinding Lights", "SingerName": "The Weeknd", "Duration": 200, "FileHash": "AAA"},
                        {"SongName": "Blinding Lights", "SingerName": "The Weeknd", "Duration": 201, "FileHash": "BBB"}
                    ]}}),
                );
            }
            if r.url.contains("hash=AAA") {
                return json(500, json!({}));
            }
            if r.url.contains("krcs.kugou.com") {
                return json(
                    200,
                    json!({"candidates": [{"id": "42", "accesskey": "KEY"}]}),
                );
            }
            json(
                200,
                json!({"content": base64::Engine::encode(&base64::engine::general_purpose::STANDARD, lrc)}),
            )
        });
        assert_eq!(
            texts(&kugou(&http, &q()).await.unwrap()),
            ["line one", "line two"]
        );

        // oba nieosiągalne: to błąd źródła, a nie „brak tekstu”
        let (http, _) = serve(|r| {
            if r.url.contains("search/get") {
                return json(
                    200,
                    json!({"result": {"songs": [{"id": 1, "name": "Blinding Lights", "artists": [{"name": "The Weeknd"}], "duration": 200045}]}}),
                );
            }
            json(429, json!({}))
        });
        assert!(netease(&http, &q()).await.is_err());
    }

    #[tokio::test]
    async fn netease_skips_a_cut_of_another_length() {
        let (http, urls) = serve(|_| {
            json(
                200,
                json!({"result": {"songs": [{"id": 7, "name": "Blinding Lights", "artists": [{"name": "The Weeknd"}], "dt": 262000}]}}),
            )
        });
        assert_eq!(netease(&http, &q()).await, Ok(None));
        assert_eq!(urls.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn qq_music_looks_up_durations_then_base64_lyrics() {
        let (http, _) = serve(|r| {
            if r.url.contains("smartbox") {
                return json(
                    200,
                    json!({"data": {"song": {"itemlist": [{"mid": "aaa"}, {"mid": "bbb"}]}}}),
                );
            }
            if r.url.contains("play_single_song") {
                assert!(r.url.contains("songmid=aaa%2Cbbb"));
                return json(
                    200,
                    json!({"data": [
                        {"mid": "aaa", "name": "Blinding Lights", "singer": [{"name": "The Weeknd"}], "interval": 261},
                        {"mid": "bbb", "name": "Blinding Lights", "singer": [{"name": "The Weeknd"}], "interval": 200}
                    ]}),
                );
            }
            assert!(r.url.contains("songmid=bbb"));
            let lrc = "[00:04.69]Lyrics by：Someone\n[00:27.39]line one\n[00:30.18]line two";
            json(
                200,
                json!({"lyric": base64::Engine::encode(&base64::engine::general_purpose::STANDARD, lrc)}),
            )
        });
        let hit = qq_music(&http, &q()).await.unwrap();
        assert_eq!(texts(&hit), ["line one", "line two"]);
    }

    #[tokio::test]
    async fn kugou_retries_an_empty_search_then_follows_hash_candidate_and_download() {
        let searches = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = searches.clone();
        let (http, _) = serve(move |r| {
            if r.url.contains("song_search_v2") {
                if count.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 {
                    return json(200, json!({"data": {"lists": []}}));
                }
                return json(
                    200,
                    json!({"data": {"lists": [{"SongName": "<em>Blinding Lights</em>",
                        "SingerName": "The Weeknd", "Duration": 200, "FileHash": "ABC123"}]}}),
                );
            }
            if r.url.contains("krcs.kugou.com") {
                assert!(r.url.contains("hash=ABC123"));
                return json(
                    200,
                    json!({"candidates": [{"id": "42", "accesskey": "KEY"}]}),
                );
            }
            assert!(r.url.contains("accesskey=KEY"));
            let lrc = "[00:27.39]line one\n[00:30.18]line two";
            json(
                200,
                json!({"content": base64::Engine::encode(&base64::engine::general_purpose::STANDARD, lrc)}),
            )
        });
        let hit = kugou(&http, &q()).await.unwrap();
        assert_eq!(texts(&hit), ["line one", "line two"]);
        assert_eq!(searches.load(std::sync::atomic::Ordering::SeqCst), 2);
    }

    const LRC: &str = "[00:01.00] a made up first line\n[00:05.00] a made up second line";

    fn club() -> Query {
        Query {
            title: "Stay With Me (Club Mix)".into(),
            artist: "Miki Matsubara".into(),
            duration: Some(343.0),
            video_id: None,
        }
    }

    fn lrclib_serve(
        pick: impl Fn(&str) -> Value + Send + Sync + 'static,
    ) -> (Http, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
        serve(move |r| {
            let u = url::form_urlencoded::parse(r.url.split_once('?').unwrap().1.as_bytes())
                .map(|(k, v)| format!("{k}={v}"))
                .collect::<Vec<_>>()
                .join("&");
            json(200, pick(&u))
        })
    }

    #[tokio::test]
    async fn lrclib_takes_synced_lyrics_of_the_right_length_over_closer_plain_text() {
        let (http, _) = lrclib_serve(|_| {
            json!([
                {"trackName": "Stay With Me (Club Mix)", "artistName": "Miki Matsubara", "duration": 343, "plainLyrics": "plain"},
                {"trackName": "Mayonaka no Door / Stay With Me (club mix)", "artistName": "Miki Matsubara", "duration": 343, "syncedLyrics": LRC}
            ])
        });
        let res = lrclib(&http, &club()).await.unwrap().unwrap();
        assert_eq!(res.synced.unwrap().len(), 2);
    }

    #[tokio::test]
    async fn lrclib_takes_word_times_unless_that_entry_has_too_few_lines() {
        let words = |n: usize| {
            let row = |i: usize| {
                let ms = (i + 1) * 9000;
                format!("- text: line {i}\n  start_ms: {ms}\n  words:\n  - text: 'line '\n    start_ms: {ms}\n  - text: {i}\n    start_ms: {}\n", ms + 500)
            };
            format!("lines:\n{}", (0..n).map(row).collect::<String>())
        };
        let lrc: String = (0..8)
            .map(|i| format!("[00:{:02}.00]line {i}\n", i * 7))
            .collect();
        for (n, word_by_word) in [(7, true), (4, false)] {
            let (file, lrc) = (words(n), lrc.clone());
            let (http, _) = lrclib_serve(move |_| {
                let entry = |file: Option<&str>| {
                    json!({"trackName": "Stay With Me (club mix)", "artistName": "Miki Matsubara", "duration": 343,
                        "syncedLyrics": lrc, "lyricsfile": file, "hasWordSync": file.is_some()})
                };
                json!([entry(None), entry(Some(&file))])
            });
            let got = lrclib(&http, &club())
                .await
                .unwrap()
                .unwrap()
                .synced
                .unwrap();
            assert_eq!(got.iter().any(|l| l.words.is_some()), word_by_word, "{n}");
        }
    }

    #[tokio::test]
    async fn lrclib_keeps_asking_past_plain_text_when_only_another_query_has_timings() {
        let (http, urls) = lrclib_serve(|u| {
            if u.starts_with("q=") {
                json!([{"trackName": "真夜中のドア／Stay With Me", "artistName": "松原みき", "duration": 346, "syncedLyrics": LRC}])
            } else {
                json!([{"trackName": "真夜中のドア〜stay with me", "artistName": "Miki Matsubara", "duration": 312, "syncedLyrics": LRC, "plainLyrics": "plain"}])
            }
        });
        let song = Query {
            title: "真夜中のドア〜stay with me".into(),
            duration: Some(346.0),
            ..club()
        };
        let res = lrclib(&http, &song).await.unwrap().unwrap();
        assert_eq!(res.synced.unwrap().len(), 2);
        assert_eq!(urls.lock().unwrap().len(), 2);
    }

    #[tokio::test]
    async fn lrclib_keeps_plain_text_of_the_right_artist_over_timings_of_another_song() {
        let (http, _) = lrclib_serve(|u| {
            if u.contains("artist_name=") {
                json!([{"trackName": "Stay", "artistName": "Zedd", "duration": 210, "plainLyrics": "plain"}])
            } else {
                json!([{"trackName": "Stay", "artistName": "Someone Else", "duration": 211, "syncedLyrics": LRC}])
            }
        });
        let song = Query {
            title: "Stay".into(),
            artist: "Zedd".into(),
            duration: Some(210.0),
            video_id: None,
        };
        let res = lrclib(&http, &song).await.unwrap().unwrap();
        assert!(res.synced.is_none());
        assert_eq!(res.text.as_deref(), Some("plain"));
    }

    #[tokio::test]
    async fn lrclib_tries_the_title_without_the_mix_note_and_keeps_plain_text() {
        let (http, urls) = lrclib_serve(|u| {
            if u.starts_with("track_name=Stay With Me&") {
                json!([{"trackName": "Stay With Me", "artistName": "Miki Matsubara", "duration": 312, "syncedLyrics": LRC, "plainLyrics": "plain"}])
            } else {
                json!([])
            }
        });
        let res = lrclib(&http, &club()).await.unwrap().unwrap();
        assert!(res.synced.is_none());
        assert_eq!(res.text.as_deref(), Some("plain"));
        let last = urls.lock().unwrap().last().cloned().unwrap();
        assert!(last.ends_with("track_name=Stay%20With%20Me&artist_name=Miki%20Matsubara"));
    }

    #[tokio::test]
    async fn lrclib_reports_the_last_error_when_nothing_matches() {
        let (http, _) = serve(|_| reply(503, ""));
        assert_eq!(lrclib(&http, &club()).await, Err("LRCLib HTTP 503".into()));
    }

    #[tokio::test]
    async fn lyrics_ovh_maps_errors() {
        let (http, urls) = serve(|_| json(404, json!({})));
        assert_eq!(
            lyrics_ovh(&http, &q()).await,
            Err("Not in the Lyrics.ovh database".into())
        );
        assert!(urls.lock().unwrap()[0].ends_with("/v1/The%20Weeknd/Blinding%20Lights"));
        let (http, _) = serve(|_| json(200, json!({"error": "nope"})));
        assert_eq!(
            lyrics_ovh(&http, &q()).await,
            Err("Lyrics.ovh: nope".into())
        );
        let (http, _) = serve(|_| json(200, json!({"lyrics": "line one"})));
        let res = lyrics_ovh(&http, &q()).await.unwrap().unwrap();
        assert_eq!(res.text.as_deref(), Some("line one"));
    }

    #[test]
    fn genius_reads_the_preloaded_state_and_the_containers() {
        let state = r#"<script>window.__PRELOADED_STATE__ = JSON.parse('{\"songPage\":{\"lyricsData\":{\"body\":{\"html\":\"<p>[Verse]<br>line one<br>line &amp; two<\/p>\",\"children\":[]}}}}');</script>"#;
        assert_eq!(
            genius_page_lyrics(state).unwrap(),
            "[Verse]\nline one\nline & two"
        );
        let containers = r#"<div data-lyrics-container="true">line one<br/>Example Lyrics<br>line two</div><div data-lyrics-container="true">line three</div>"#;
        assert_eq!(
            genius_page_lyrics(containers).unwrap(),
            "line one\nline two\nline three"
        );
        let unreleased = r#"<script>window.__PRELOADED_STATE__ = JSON.parse('{\"lyricsPlaceholderReason\":\"unreleased\"}');</script>"#;
        assert_eq!(
            genius_page_lyrics(unreleased),
            Err("Genius marks this track as unreleased".into())
        );
        assert!(genius_page_lyrics("<html></html>").is_err());
    }

    #[tokio::test]
    async fn genius_searches_checks_the_match_and_stays_on_genius() {
        let (http, urls) = serve(|r| {
            if r.url.contains("/api/search/song") {
                assert!(r.url.contains("q=Blinding+Lights+The+Weeknd"));
                return json(
                    200,
                    json!({"response": {"sections": [{"hits": [
                        {"type": "song", "result": {"title": "Other", "path": "/other", "primary_artist": {"name": "Nobody"}}},
                        {"type": "song", "result": {"title": "Blinding Lights", "path": "/The-weeknd-blinding-lights-lyrics", "primary_artist": {"name": "The Weeknd"}}}
                    ]}]}}),
                );
            }
            assert_eq!(r.header("accept"), Some("text/html,application/xhtml+xml"));
            reply(200, r#"<div data-lyrics-container="true">line one</div>"#)
        });
        let res = genius(&http, &q()).await.unwrap().unwrap();
        assert_eq!(res.text.as_deref(), Some("line one"));
        assert!(urls.lock().unwrap()[1].starts_with("https://genius.com/The-weeknd"));

        let (http, _) = serve(|_| {
            json(
                200,
                json!({"response": {"hits": [{"type": "song", "result": {"title": "Blinding Lights", "path": "@evil.example/x", "primary_artist": {"name": "The Weeknd"}}}]}}),
            )
        });
        assert_eq!(
            genius(&http, &q()).await,
            Err("No usable Genius result for this title/artist".into())
        );
        let (http, _) = serve(|_| reply(500, ""));
        assert_eq!(
            genius(&http, &q()).await,
            Err("Genius search HTTP 500".into())
        );
        assert!(genius_http_error(403, false).contains("another lyrics provider"));
    }
}
