// Wyszukiwanie dla okna natywnego: searchMusicPage, searchFilterPage i podpowiedzi z api/ytm/search.ts.
use std::collections::{HashMap, HashSet};
use std::time::Duration;

use serde_json::{json, Value};
use unicode_normalization::{char::is_combining_mark, UnicodeNormalization};

use super::{api_json, native_lang, search, suggestions, Ctx, Labels, Section, Track};

const SONGS_PARAMS: &str = "EgWKAQIIAWoKEAMQBBAJEAoQBQ==";

fn ctx() -> Result<(Ctx, Labels), String> {
    let lang = native_lang();
    let ctx = Ctx::with_cookie(&lang, crate::ytm_api::resolve_cookies_public())?;
    Ok((ctx, Labels::of(&lang)))
}

/// searchMusicPage: wszystko i same utwory naraz, scalone; bez wyników filmy z YouTube, przy opisie zgadywanie.
pub async fn search_page_native(query: String) -> Result<Value, String> {
    let q = query.trim().to_string();
    if q.is_empty() {
        return Ok(json!({ "sections": [], "chips": [] }));
    }
    let (ctx, l) = ctx()?;
    let t = crate::i18n::current();
    let (mixed, songs) = tokio::join!(
        search(&ctx, &l, Some(q.clone()), None, None),
        search(&ctx, &l, Some(q.clone()), Some(SONGS_PARAMS.into()), None)
    );
    let failed = usize::from(mixed.is_err()) + usize::from(songs.is_err());
    let (mixed, chips) = mixed.map_or_else(|_| Default::default(), |p| (p.sections, p.chips));
    let songs = songs.map(|p| p.sections).unwrap_or_default();
    let mut sections = merge(mixed, songs, t.get("searchResults"));
    if sections.is_empty() {
        sections = fallback(
            &q,
            t.get("searchResults"),
            t.get("unknownTrack"),
            t.get("variousArtists"),
        )
        .await;
    }
    if failed < 2 && misses_query(&q, sections.iter().flat_map(|s| &s.items)) {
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
        return Err("search failed".into());
    }
    Ok(json!({ "sections": sections, "chips": chips }))
}

/// searchFilterPage: jedna strona wyników chipa, `next` to token następnej albo null.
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

/// getSearchSuggestions: podpowiedzi tekstowe i pozycje pod polem wyszukiwania.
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

/// mergeSearchSections: bez powtórzeń id, sekcje o tym samym tytule razem, brakujący wykonawca z filtra utworów.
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

/// searchFallback: filmy z YouTube, gdy YouTube Music nic nie znalazł.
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

fn similarity(a: &str, b: &str) -> f64 {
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

/// missesQuery: za mało słów zapytania w pierwszych wynikach, czyli opis albo zapis ze słuchu, nie literówka.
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
