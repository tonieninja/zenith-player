// Wyszukiwanie: strona wyników, filtry i podpowiedzi.
use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use regex::Regex;

use serde_json::{json, Value};
use unicode_normalization::{char::is_combining_mark, UnicodeNormalization};

use super::{api_json, native_lang, search, suggestions, Ctx, Labels, Section, Track};

const SONGS_PARAMS: &str = "EgWKAQIIAWoKEAMQBBAJEAoQBQ==";
// to samo z polem „bez poprawiania literówek”
const EXACT: &str = "QgIIAQ==";
const EXACT_SONGS: &str = "EgWKAQIIAWoKEAMQBBAJEAoQBUICCAE=";

fn ctx() -> Result<(Ctx, Labels), String> {
    let lang = native_lang();
    let ctx = Ctx::with_cookie(&lang, crate::ytm_api::resolve_cookies_public())?;
    Ok((ctx, Labels::of(&lang)))
}

/// Wszystko i same utwory naraz, scalone; bez wyników filmy z YouTube, przy opisie zgadywanie.
/// `exact` szuka dosłownie tego, co wpisano, bez poprawiania literówek.
pub async fn search_page_native(query: String, exact: bool) -> Result<Value, String> {
    let q = query.trim().to_string();
    if q.is_empty() {
        return Ok(json!({ "sections": [], "chips": [] }));
    }
    let (ctx, l) = ctx()?;
    let t = crate::i18n::current();
    let (all, only_songs) = if exact {
        (Some(EXACT.to_string()), EXACT_SONGS)
    } else {
        (None, SONGS_PARAMS)
    };
    let (mixed, songs) = tokio::join!(
        search(&ctx, &l, Some(q.clone()), all, None),
        search(&ctx, &l, Some(q.clone()), Some(only_songs.into()), None)
    );
    let failed = usize::from(mixed.is_err()) + usize::from(songs.is_err());
    let why = mixed.as_ref().err().cloned().unwrap_or_default();
    let (mixed, chips, fix) =
        mixed.map_or_else(|_| Default::default(), |p| (p.sections, p.chips, p.fix));
    let songs = songs.map(|p| p.sections).unwrap_or_default();
    let mut sections = merge(mixed, songs, t.get("searchResults"));
    // zwykły YouTube odmawia temu samemu adresowi, więc zapasowe pytanie to tylko 8 s czekania więcej
    let refused = failed == 2 && ["403", "429"].iter().any(|c| why.contains(c));
    *no_search() = refused.then(Instant::now);
    if sections.is_empty() && !refused {
        sections = fallback(
            &q,
            t.get("searchResults"),
            t.get("unknownTrack"),
            t.get("variousArtists"),
        )
        .await;
    }
    let asked = fix.as_ref().map_or(&q, |f| &f.query);
    if failed < 2 && misses_query(asked, sections.iter().flat_map(|s| &s.items)) {
        let guess = super::guess::ytm_guess(native_lang(), q.clone());
        if let Ok(Ok(items)) = tokio::time::timeout(Duration::from_secs(8), guess).await {
            if !items.is_empty() {
                let title = t.get("searchGuess").to_string();
                sections.insert(
                    0,
                    Section {
                        title,
                        items,
                        ..Default::default()
                    },
                );
            }
        }
    }
    // bez sieci oba zapytania padają; „brak wyników” wmówiłby, że utworu nie ma
    if sections.is_empty() && failed == 2 {
        return Err(format!("search failed: {why}"));
    }
    Ok(json!({ "sections": sections, "chips": chips, "fix": fix }))
}

/// Kiedy YouTube ostatnio odmówił szukania; do następnej udanej odpowiedzi.
static NO_SEARCH: Mutex<Option<Instant>> = Mutex::new(None);

fn no_search() -> std::sync::MutexGuard<'static, Option<Instant>> {
    NO_SEARCH.lock().unwrap_or_else(|p| p.into_inner())
}

/// Wyniki frazy, na której ktoś przestał pisać; Enter pada zwykle zaraz potem, a YouTube liczy je 0,4 s.
/// Z kontem nie, bo YouTube zapisałby w historii wyszukiwania frazę, której nikt nie zatwierdził.
pub fn near_search(query: &str) {
    let q = query.trim();
    // pytania na zapas przedłużałyby blokadę
    if no_search().is_some_and(|at| at.elapsed() < Duration::from_secs(300)) {
        return;
    }
    if !super::native_signed_in() {
        super::ask_early(
            "search",
            vec![
                super::search_fields(q, None),
                super::search_fields(q, Some(SONGS_PARAMS)),
            ],
            false,
        );
    }
}

/// Jedna strona wyników chipa, `next` to token następnej albo null.
pub async fn search_filter_native(
    query: String,
    params: String,
    continuation: Option<String>,
) -> Result<Value, String> {
    let (ctx, l) = ctx()?;
    let page = match continuation {
        Some(token) => search(&ctx, &l, None, None, Some(token)).await?,
        None => search(&ctx, &l, Some(query.trim().into()), Some(params), None).await?,
    };
    let items: Vec<&Track> = page.sections.iter().flat_map(|s| &s.items).collect();
    Ok(json!({ "items": items, "next": page.next }))
}

const VIDEOS_PARAMS: &str = "EgWKAQIQAWoKEAMQBBAJEAoQBQ==";

/// Utwór pewny do wzięcia bez pytania albo do 3 podobnych, z których wybiera człowiek.
pub async fn find_on_youtube_native(
    song: crate::spotify_api::Song,
) -> Result<(Option<Value>, Vec<Value>), String> {
    use crate::spotify_api::{normalize_title, score_match, split_artists, MATCH_THRESHOLD};
    let (ctx, l) = ctx()?;
    let first = split_artists(&song.artist)
        .into_iter()
        .next()
        .unwrap_or_default();
    let query = format!("{} {first}", song.title).trim().to_string();
    let title = normalize_title(&song.title);
    let rate = |list: Vec<Track>| -> Vec<(Track, f64, bool)> {
        list.into_iter()
            .map(|c| {
                let score = score_match(
                    &song,
                    &c.title,
                    &split_artists(&c.artist),
                    c.duration_sec.unwrap_or(0.0) * 1000.0,
                );
                let same_length = match (song.duration_sec, c.duration_sec) {
                    (Some(a), Some(b)) if a > 0.0 && b > 0.0 => (a - b).abs() <= 3.0,
                    _ => false,
                };
                // sam wykonawca daje pół wyniku, więc bez tego „Hello Again” przeszłoby za „Hello”
                let same_title =
                    same_length || similarity(&title, &normalize_title(&c.title)) >= 0.8;
                (c, score, score >= MATCH_THRESHOLD && same_title)
            })
            .collect()
    };
    let by_score = |mut v: Vec<(Track, f64, bool)>| {
        v.sort_by(|a, b| b.1.total_cmp(&a.1));
        v
    };
    let items = |p: super::SearchPage| {
        p.sections
            .into_iter()
            .flat_map(|s| s.items)
            .collect::<Vec<_>>()
    };
    let songs = items(
        search(
            &ctx,
            &l,
            Some(query.clone()),
            Some(SONGS_PARAMS.into()),
            None,
        )
        .await?,
    );
    let songs = by_score(rate(
        songs.into_iter().filter(|t| t.kind == "track").collect(),
    ));
    let json = |t: Track| serde_json::to_value(t).unwrap_or_default();
    if let Some(pos) = songs.iter().position(|r| r.2) {
        return Ok((songs.into_iter().nth(pos).map(|r| json(r.0)), Vec::new()));
    }
    let videos = items(search(&ctx, &l, Some(query), Some(VIDEOS_PARAMS.into()), None).await?);
    let mut all = songs;
    all.extend(rate(videos));
    let options = by_score(all)
        .into_iter()
        .filter(|r| r.1 >= 0.35)
        .take(3)
        .map(|r| json(r.0))
        .collect();
    Ok((None, options))
}

/// Utwór tego wykonawcy z YouTube Music; inny wykonawca o podobnym tytule to inna piosenka.
pub(crate) async fn song_by(artist: &str, title: &str) -> Option<Value> {
    let (ctx, l) = ctx().ok()?;
    let q = format!("{artist} {title}");
    let page = search(&ctx, &l, Some(q), Some(SONGS_PARAMS.into()), None)
        .await
        .ok()?;
    let who = letters(artist);
    let mut found = page.sections.into_iter().flat_map(|s| s.items);
    let one = found.find(|t| t.kind == "track" && letters(&t.artist).contains(&who))?;
    serde_json::to_value(one).ok()
}

static VIDEO_NOISE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(official|music|lyrics?|video|audio|visuali[sz]er|hd|hq|4k|explicit|uncensored|fixed|english|cc|mv)\b")
        .expect("stały wzorzec")
});
// koncert, cover albo sam napis z tekstem to nie teledysk tej piosenki
static OTHER_TAKE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(live|lyrics?|karaoke|cover|remix|acoustic|instrumental|slowed|sped|nightcore|reaction|teaser|trailer|audio|na żywo|akustycz\w*|en vivo|ao vivo|en directo|dal vivo|unplugged)\b")
        .expect("stały wzorzec")
});

/// Koncert, cover albo remiks to inne nagranie niż piosenka z albumu, nawet gdy tytuł poza nawiasem jest ten sam.
fn same_take(a: &str, b: &str) -> bool {
    static TAKE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\b(live|concert|karaoke|cover|remix|mix|acoustic|instrumental|demo|slowed|sped|nightcore|unplugged|na żywo|akustycz\w*|en vivo|ao vivo|en directo|dal vivo)\b")
            .expect("stały wzorzec")
    });
    let of = |s: &str| {
        let words = TAKE.find_iter(s).map(|m| m.as_str().to_lowercase());
        words.collect::<std::collections::BTreeSet<_>>()
    };
    of(a) == of(b)
}

fn letters(s: &str) -> String {
    s.nfkd()
        .filter(|c| c.is_alphanumeric())
        .collect::<String>()
        .to_lowercase()
}

/// Wrzutka fana ma w tytule „Wykonawca - Utwór (Official Video)”, a YouTube Music tylko „Utwór”.
pub(crate) fn song_of_video(title: &str, uploader: &str) -> Vec<(String, String)> {
    static BRACKETS: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\([^)]*\)|\[[^\]]*\]|【[^】]*】").expect("stały wzorzec"));
    static QUOTES: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"["'“”‘’`]+"#).expect("stały wzorzec"));
    static DASH: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\s[-–—|]\s").expect("stały wzorzec"));
    static TOPIC: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)\s*-\s*Topic$|VEVO$").expect("stały wzorzec"));
    let clean = QUOTES
        .replace_all(&BRACKETS.replace_all(title, " "), " ")
        .to_string();
    let parts: Vec<String> = DASH
        .split(&clean)
        .map(|s| {
            VIDEO_NOISE
                .replace_all(s, " ")
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        })
        .filter(|s| !s.is_empty())
        .collect();
    if parts.len() >= 2 {
        return vec![
            (parts[1].clone(), parts[0].clone()),
            (parts[0].clone(), parts[1].clone()),
        ];
    }
    let song = parts
        .into_iter()
        .next()
        .unwrap_or_else(|| title.to_string());
    vec![(song, TOPIC.replace(uploader, "").trim().to_string())]
}

/// Nagrania tej samej piosenki pod innym id.
fn same_song(title: &str, artist: &str, id: &str, found: Vec<Track>) -> Vec<Track> {
    let wants: Vec<(String, String)> = song_of_video(title, artist)
        .into_iter()
        .map(|(s, a)| (letters(&s), letters(&a)))
        .collect();
    let n = |x: &str| x.chars().count();
    found
        .into_iter()
        .filter(|f| {
            let (t, fa) = (letters(&f.title), letters(&f.artist));
            f.id != id
                && wants.iter().any(|(s, a)| {
                    (t == *s
                        || (n(s) >= 3 && t.starts_with(s.as_str()))
                        || (n(&t) >= 3 && s.starts_with(t.as_str())))
                        && (a.is_empty()
                            || fa.contains(a.as_str())
                            || (n(&fa) >= 3 && a.contains(fa.as_str())))
                })
        })
        .collect()
}

/// Ta sama piosenka wśród filmów, bez koncertów i coverów, najlepiej z identycznym tytułem.
pub(crate) fn pick_video_twin(
    title: &str,
    artist: &str,
    id: &str,
    found: Vec<Track>,
) -> Option<Track> {
    let other = OTHER_TAKE.is_match(title);
    let mut twins = same_song(title, artist, id, found);
    twins.retain(|f| other || !OTHER_TAKE.is_match(&f.title));
    let exact = twins
        .iter()
        .position(|f| letters(&f.title) == letters(title));
    match exact {
        Some(i) => Some(twins.swap_remove(i)),
        None => twins.into_iter().next(),
    }
}

async fn tracks_like(title: &str, artist: &str, params: &str) -> Result<Vec<Track>, String> {
    let (ctx, l) = ctx()?;
    let (song, who) = song_of_video(title, artist)
        .into_iter()
        .next()
        .unwrap_or_default();
    let query = format!("{song} {who}").trim().to_string();
    let page = search(&ctx, &l, Some(query), Some(params.into()), None).await?;
    Ok(page
        .sections
        .into_iter()
        .flat_map(|s| s.items)
        .filter(|t| t.kind == "track")
        .collect())
}

/// Teledysk piosenki, która sama ma tylko okładkę; gość nie dostaje od YouTube tej pary.
pub async fn video_twin_native(
    id: String,
    title: String,
    artist: String,
) -> Result<Option<Value>, String> {
    let found = tracks_like(&title, &artist, VIDEOS_PARAMS).await?;
    Ok(pick_video_twin(&title, &artist, &id, found).and_then(|t| serde_json::to_value(t).ok()))
}

/// Nagranie z albumu w miejsce oficjalnego teledysku, który bywa dłuższy o wstęp i napisy.
pub(crate) async fn song_twin_native(
    id: String,
    title: String,
    artist: String,
    secs: Option<f64>,
) -> Result<Option<Value>, String> {
    let mut found = tracks_like(&title, &artist, SONGS_PARAMS).await?;
    found.retain(|f| close_enough(secs, f.duration_sec) && same_take(&title, &f.title));
    Ok(pick_video_twin(&title, &artist, &id, found).and_then(|t| serde_json::to_value(t).ok()))
}

fn close_enough(clip: Option<f64>, song: Option<f64>) -> bool {
    match (clip, song) {
        (Some(c), Some(s)) => (-20.0..=90.0).contains(&(c - s)),
        _ => true,
    }
}

/// Najpierw piosenka, potem teledysk, bo mają osobne licencje i blokady.
pub(crate) async fn other_versions_native(
    id: String,
    title: String,
    artist: String,
) -> Vec<String> {
    let (songs, videos) = tokio::join!(
        tracks_like(&title, &artist, SONGS_PARAMS),
        tracks_like(&title, &artist, VIDEOS_PARAMS)
    );
    let songs = same_song(&title, &artist, &id, songs.unwrap_or_default());
    let video = pick_video_twin(&title, &artist, &id, videos.unwrap_or_default());
    other_ids(songs, video)
}

fn other_ids(songs: Vec<Track>, video: Option<Track>) -> Vec<String> {
    let mut songs = songs.into_iter().map(|t| t.id).take(3);
    let mut ids: Vec<String> = Vec::new();
    for id in songs
        .next()
        .into_iter()
        .chain(video.map(|v| v.id))
        .chain(songs)
    {
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    ids
}

/// Podpowiedzi tekstowe i pozycje pod polem wyszukiwania.
pub async fn suggestions_native(input: String) -> Result<Value, String> {
    let (ctx, l) = ctx()?;
    let data = api_json(
        &ctx,
        "music/get_search_suggestions",
        json!({ "input": input.trim() }),
        6,
    )
    .await?;
    serde_json::to_value(suggestions(&data, &l)).map_err(|e| e.to_string())
}

/// Bez powtórzeń id, sekcje o tym samym tytule razem, brakujący wykonawca z filtra utworów.
fn merge(mixed: Vec<Section>, songs: Vec<Section>, untitled: &str) -> Vec<Section> {
    // karta najlepszego wyniku poza kartą wykonawcy nie podaje wykonawcy, a filtr utworów go zna
    let artists: HashMap<String, String> = songs
        .iter()
        .flat_map(|s| &s.items)
        .map(|i| (i.id.clone(), i.artist.clone()))
        .collect();
    let mut seen = HashSet::new();
    let mut out: Vec<Section> = Vec::new();
    for s in mixed.into_iter().chain(songs) {
        let items: Vec<Track> = s
            .items
            .into_iter()
            .filter(|i| seen.insert(i.id.clone()))
            .map(|mut i| {
                if i.artist.is_empty() {
                    i.artist = artists.get(&i.id).cloned().unwrap_or_default();
                }
                i
            })
            .collect();
        if items.is_empty() {
            continue;
        }
        let title = if s.title.is_empty() {
            untitled.to_string()
        } else {
            s.title
        };
        match out.iter_mut().find(|o| o.title == title) {
            Some(o) => o.items.extend(items),
            None => out.push(Section {
                title,
                items,
                ..Default::default()
            }),
        }
    }
    out
}

/// Filmy z YouTube, gdy YouTube Music nic nie znalazł.
async fn fallback(q: &str, title: &str, unknown: &str, various: &str) -> Vec<Section> {
    let Ok(hits) = crate::stream::search_videos(q.to_string(), 24).await else {
        return Vec::new();
    };
    let items: Vec<Track> = hits
        .into_iter()
        .filter_map(|h| {
            let v = serde_json::to_value(h).ok()?;
            let s = |k: &str| v[k].as_str().unwrap_or("").to_string();
            let or = |k: &str, d: &str| Some(s(k)).filter(|x| !x.is_empty()).unwrap_or(d.into());
            Some(Track {
                id: s("id"),
                kind: "track",
                title: or("title", unknown),
                artist: or("artist", various),
                cover: s("cover"),
                cover_small: s("cover_small"),
                cover_large: s("cover_large"),
                ..Default::default()
            })
        })
        .collect();
    if items.is_empty() {
        return Vec::new();
    }
    vec![Section {
        title: title.into(),
        items,
        ..Default::default()
    }]
}

// „ł” nie rozkłada się w NFD na literę i znak, a „lodz” ma znaleźć „Łódź”
fn fold(s: &str) -> String {
    s.nfd()
        .filter(|c| !is_combining_mark(*c))
        .collect::<String>()
        .to_lowercase()
        .replace('ł', "l")
}

fn words(s: &str) -> Vec<String> {
    fold(s)
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(String::from)
        .collect()
}

pub(crate) fn similarity(a: &str, b: &str) -> f64 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    if a == b {
        return 1.0;
    }
    let grams = |s: &str| {
        let t: Vec<char> = format!(" {s} ").chars().collect();
        let mut m: HashMap<(char, char), usize> = HashMap::new();
        for w in t.windows(2) {
            *m.entry((w[0], w[1])).or_default() += 1;
        }
        m
    };
    let (a, b) = (grams(a), grams(b));
    let hit: usize = a
        .iter()
        .map(|(g, n)| (*n).min(b.get(g).copied().unwrap_or(0)))
        .sum();
    let total: usize = a.values().sum::<usize>() + b.values().sum::<usize>();
    2.0 * hit as f64 / total as f64
}

/// Za mało słów zapytania w pierwszych wynikach, czyli opis albo zapis ze słuchu, nie literówka.
fn misses_query<'a>(query: &str, results: impl Iterator<Item = &'a Track>) -> bool {
    let found: Vec<String> = results
        .take(3)
        .flat_map(|r| words(&format!("{} {}", r.title, r.artist)))
        .collect();
    let asked: Vec<String> = words(query)
        .into_iter()
        .filter(|w| w.chars().count() > 2)
        .collect();
    let hit = asked
        .iter()
        .filter(|w| {
            found
                .iter()
                .any(|f| f.contains(w.as_str()) || similarity(w, f) >= 0.5)
        })
        .count();
    (hit as f64) < asked.len() as f64 * 0.6
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_concert_clip_is_not_the_album_recording() {
        let same = super::same_take;
        assert!(!same(
            "Dancing Queen (from ABBA In Concert)",
            "Dancing Queen"
        ));
        assert!(same(
            "Dancing Queen (Official Music Video)",
            "Dancing Queen"
        ));
        assert!(same("Live and Let Die", "Live And Let Die (Remastered)"));
    }

    #[test]
    fn video_twin_takes_the_same_song_and_skips_live_takes() {
        let t = |id: &str, title: &str, artist: &str| super::Track {
            id: id.into(),
            kind: "track",
            title: title.into(),
            artist: artist.into(),
            ..Default::default()
        };
        assert_eq!(
            super::song_of_video("Queen - Bohemian Rhapsody (Official Video)", "QueenVEVO")[0],
            ("Bohemian Rhapsody".to_string(), "Queen".to_string())
        );
        let found = vec![
            t("aaaaaaaaaaa", "Bohemian Rhapsody (Live Aid 1985)", "Queen"),
            t("bbbbbbbbbbb", "Bohemian Rhapsody", "Queen"),
            t("ccccccccccc", "Don't Stop Me Now", "Queen"),
        ];
        let got = super::pick_video_twin("Bohemian Rhapsody", "Queen", "zzzzzzzzzzz", found);
        assert_eq!(got.map(|t| t.id), Some("bbbbbbbbbbb".into()));
    }

    #[test]
    fn a_clip_gives_way_only_to_a_song_of_similar_length() {
        assert!(close_enough(Some(260.0), Some(213.0)));
        assert!(close_enough(Some(210.0), Some(213.0)));
        assert!(
            !close_enough(Some(210.0), Some(400.0)),
            "wersja rozszerzona"
        );
        assert!(
            !close_enough(Some(900.0), Some(213.0)),
            "film krótkometrażowy"
        );
        assert!(close_enough(None, Some(213.0)));
    }

    #[tokio::test]
    #[ignore = "talks to youtube"]
    async fn live_clips_give_way_to_album_songs() {
        let mut ok = 0;
        for (title, artist) in [
            ("Despacito", "Luis Fonsi"),
            ("Uptown Funk", "Mark Ronson"),
            ("Take On Me", "a-ha"),
            ("Someone Like You", "Adele"),
        ] {
            let found = tracks_like(title, artist, VIDEOS_PARAMS).await.unwrap();
            let Some(c) = found.into_iter().find(|t| t.clip) else {
                println!("{title}: no clip");
                continue;
            };
            let was = format!("{} | {} | {:?}", c.title, c.artist, c.duration_sec);
            let song = song_twin_native(c.id, c.title, c.artist, c.duration_sec).await;
            let song = song.unwrap();
            ok += song.is_some() as usize;
            let s = song.unwrap_or_default();
            println!(
                "{was} -> {} | {} | {}",
                s["title"], s["album"], s["durationSec"]
            );
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        }
        assert!(ok >= 3, "{ok}/4");
    }

    #[test]
    fn other_versions_start_with_a_song_then_the_video() {
        let songs = ["s1", "s2", "v", "s4"].map(|id| track(id, "Song", "A"));
        let got = other_ids(songs.into(), Some(track("v", "Song", "A")));
        assert_eq!(got, ["s1", "v", "s2"]);
        assert_eq!(other_ids(Vec::new(), None), Vec::<String>::new());
        let found = vec![track("me", "Song", "A"), track("x", "Another", "A")];
        assert!(same_song("Song", "A", "me", found).is_empty());
    }

    use super::*;

    fn track(id: &str, title: &str, artist: &str) -> Track {
        Track {
            id: id.into(),
            kind: "track",
            title: title.into(),
            artist: artist.into(),
            ..Default::default()
        }
    }

    fn section(title: &str, items: Vec<Track>) -> Section {
        Section {
            title: title.into(),
            items,
            ..Default::default()
        }
    }

    #[test]
    fn merge_drops_repeats_joins_titles_and_borrows_artists() {
        let mixed = vec![
            section("Top result", vec![track("a", "Song", "")]),
            section("", vec![track("b", "Other", "X")]),
        ];
        let songs = vec![section(
            "Songs",
            vec![track("a", "Song", "Singer"), track("c", "Third", "Y")],
        )];
        let out = merge(mixed, songs, "Search results");
        assert_eq!(out.len(), 3);
        assert_eq!(out[0].items[0].artist, "Singer");
        assert_eq!(out[1].title, "Search results");
        assert_eq!(
            out[2]
                .items
                .iter()
                .map(|i| i.id.as_str())
                .collect::<Vec<_>>(),
            ["c"]
        );
        let twice = merge(
            vec![section("S", vec![track("a", "", "")])],
            vec![section("S", vec![track("b", "", "")])],
            "",
        );
        assert_eq!(twice.len(), 1);
        assert_eq!(twice[0].items.len(), 2);
    }

    #[test]
    fn a_description_misses_the_query_but_a_typo_does_not() {
        let hits = [track("a", "Bohemian Rhapsody", "Queen")];
        assert!(!misses_query("bohemian rapsody queen", hits.iter()));
        assert!(misses_query(
            "song from the beginning of the movie",
            hits.iter()
        ));
        assert!(!misses_query("lodz", [track("b", "Łódź", "")].iter()));
    }
}
