use futures_util::future::join_all;
use serde_json::{json, Value};
use std::time::Duration;
use tokio::time::timeout;

use super::parse::{card_track, Track};
use crate::lyrics::matching::normalize;

const VIDEOS: usize = 10;
const WAIT: Duration = Duration::from_secs(4);
// słabszy wynik to jeden przypadkowy film, a nie odpowiedź
const LEAST: f64 = 0.35;

const NOUNS: &str = " piosenka piosenke piosenki muzyka muzyke utwor kawalek nuta nute lied musik cancion musica chanson musique canzone brano ";
// „music” i „soundtrack” ściągają muzykę z tła zamiast piosenki, więc w zapytaniu staje samo „song”
const ENGLISH_NOUNS: &str = " song songs music track tune soundtrack ost ";
const SCENES: &str = " scene movie film series show game trailer ad commercial scena sceny scenie filmu filmie serial serialu serialie gry grze reklama reklamy reklamie szene serie spiel werbung escena pelicula juego anuncio jeu pub gioco pubblicita cena filme novela jogo ";
const OPENING: &str =
    " start starts beginning intro opening poczatek poczatku anfang inicio principio debut inizio comeco ";
const ENDING: &str = " end ends ending koniec koncu ende final finale fin fine fim ";
const FILLER: &str = " the a an one ones that this which what whats name is was are it its im i my playing plays played play goes of for on in at with there where when from please find me \
 ten ta to te tego tej co ktora ktory ktore leci gra grala gralo jest byl byla bylo z ze w we na do od o po przy jak sie nazywa tytul \
 das der die ein eine aus von im am beim wo was wie heisst spielt lauft \
 el la los las un una de del en que suena se llama como cuando donde \
 le les l d du des dans au qui joue passe quand ou il lo gli di nel nella che suona quando dove si chiama o os as um do da no na toca quando onde ";

fn one_of(list: &str, word: &str) -> bool {
    !word.is_empty() && list.contains(&format!(" {word} "))
}

/// Opis sceny bez słów, które YouTube brałby dosłownie; None, gdy to nie opis, tylko tytuł albo bełkot.
fn scene_query(query: &str) -> Option<String> {
    let words: Vec<(&str, String)> = query
        .split_whitespace()
        .map(|w| (w, normalize(w)))
        .collect();
    let has = |list| words.iter().find(|(_, n)| one_of(list, n));
    let noun = has(NOUNS);
    if noun.or(has(ENGLISH_NOUNS)).or(has(SCENES)).is_none() {
        return None;
    }
    let mut kept: Vec<&str> = Vec::new();
    for (raw, n) in &words {
        let word = match n.as_str() {
            n if one_of(OPENING, n) => "opening",
            n if one_of(ENDING, n) => "ending",
            n if one_of(NOUNS, n) || one_of(ENGLISH_NOUNS, n) || one_of(FILLER, n) => continue,
            _ => raw,
        };
        if !kept.contains(&word) {
            kept.push(word);
        }
    }
    (!kept.is_empty()).then(|| format!("{} {}", kept.join(" "), noun.map_or("song", |(w, _)| w)))
}

struct Seen {
    title: String,
    music: Vec<Track>,
}

/// Głos filmu słabnie z miejscem na liście i rośnie, gdy jego tytuł mówi o tym, o co pytano.
fn count(query: &str, videos: Vec<Seen>) -> Vec<Track> {
    struct Song {
        name: String,
        votes: f64,
        track: Track,
        from: Vec<usize>,
    }
    let asked = normalize(query);
    let asked: Vec<&str> = asked.split(' ').filter(|w| w.len() > 2).collect();
    let titles: Vec<(String, f64)> = videos
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let title = normalize(&v.title);
            let hit = asked.iter().filter(|w| title.contains(**w)).count();
            let fits = 0.3 + hit as f64 / asked.len().max(1) as f64;
            (format!(" {title} "), fits / ((i + 1) as f64).sqrt())
        })
        .collect();
    let mut songs: Vec<Song> = Vec::new();
    for (i, v) in videos.into_iter().enumerate() {
        let music: Vec<Track> = v.music.into_iter().take(3).collect();
        let vote = titles[i].1 / music.len().max(1) as f64;
        for track in music {
            let (name, artist) = (normalize(&track.title), normalize(&track.artist));
            let known = songs
                .iter_mut()
                .find(|s| s.name == name && normalize(&s.track.artist) == artist);
            match known {
                Some(s) => {
                    s.votes += vote;
                    s.from.push(i);
                }
                None => songs.push(Song {
                    name,
                    votes: vote,
                    track,
                    from: vec![i],
                }),
            }
        }
    }
    songs.sort_by(|a, b| b.votes.total_cmp(&a.votes));
    let mut best: Vec<Song> = Vec::new();
    for s in songs {
        // covery i inne wydania oddają głosy najczęściej wskazywanemu wykonaniu
        match best.iter_mut().find(|b| b.name == s.name) {
            Some(b) => {
                b.votes += s.votes;
                b.from.extend(s.from);
            }
            None => best.push(s),
        }
    }
    for s in best.iter_mut().filter(|s| s.name.chars().count() > 3) {
        let name = format!(" {} ", s.name);
        s.votes += titles
            .iter()
            .enumerate()
            .filter(|(i, (title, _))| !s.from.contains(i) && title.contains(&name))
            .map(|(_, (_, weight))| weight)
            .sum::<f64>();
    }
    best.sort_by(|a, b| b.votes.total_cmp(&a.votes));
    let top = best.first().map_or(0.0, |s| s.votes);
    best.into_iter()
        .take_while(|s| s.votes >= LEAST.max(top / 4.0))
        .take(4)
        .map(|s| s.track)
        .collect()
}

fn cards(data: &Value, video: &str) -> Vec<Track> {
    let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
    list(&data["engagementPanels"])
        .iter()
        .flat_map(|p| {
            list(
                &p["engagementPanelSectionListRenderer"]["content"]
                    ["structuredDescriptionContentRenderer"]["items"],
            )
        })
        .flat_map(|i| list(&i["horizontalCardListRenderer"]["cards"]))
        .filter_map(|c| card_track(&c["videoAttributeViewModel"], video))
        .collect()
}

async fn music_in(video: &str, lang: &str) -> Vec<Track> {
    const CARD: &str = "engagementPanels.engagementPanelSectionListRenderer.content.structuredDescriptionContentRenderer.items.horizontalCardListRenderer.cards.videoAttributeViewModel";
    let mask = [
        "title",
        "subtitle",
        "secondarySubtitle.content",
        "image.sources.url",
        "onTap.innertubeCommand.watchEndpoint.videoId",
    ]
    .map(|f| format!("{CARD}.{f}"))
    .join(",");
    let page = crate::marks::next(json!({ "videoId": video }), lang, &mask);
    match timeout(WAIT, page).await {
        Ok(Ok(data)) => cards(&data, video),
        _ => Vec::new(),
    }
}

/// Utwór po opisie („muzyka z początku filmu”) albo zapisany ze słuchu: wskazują go filmy, w których gra.
#[tauri::command]
pub async fn ytm_guess(lang: String, query: String) -> Result<Vec<Track>, String> {
    let scene = scene_query(&query);
    let first = scene.as_deref().unwrap_or(&query);
    let find = |q| crate::stream::yt_search_in(q, VIDEOS, &lang, scene.is_some());
    // „łi łil rok ju”: YouTube poprawia taki zapis dopiero z „w”
    let second = match scene {
        Some(_) => Some(query.clone()),
        None => Some(query.replace(['ł', 'Ł'], "w")).filter(|q| *q != query),
    };
    let (a, b) = futures_util::join!(find(first), async {
        match &second {
            Some(q) => find(q).await.unwrap_or_default(),
            None => Vec::new(),
        }
    });
    let (a, b) = (a?, b);
    let mut found = Vec::new();
    for i in 0..VIDEOS {
        for v in [a.get(i), b.get(i)].into_iter().flatten() {
            if !found.contains(v) {
                found.push(v.clone());
            }
        }
    }
    found.truncate(VIDEOS);
    let music = join_all(found.iter().map(|v| music_in(&v.id, &lang))).await;
    let videos = found
        .iter()
        .zip(music)
        .map(|(v, music)| Seen {
            title: v.title.clone(),
            music,
        })
        .collect();
    Ok(count(first, videos))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(title: &str, artist: &str) -> Value {
        json!({ "videoAttributeViewModel": {
            "title": title, "subtitle": artist,
            "secondarySubtitle": { "content": "Album" },
            "image": { "sources": [{ "url": "https://yt3.googleusercontent.com/abc" }] },
            "onTap": { "innertubeCommand": { "watchEndpoint": { "videoId": "aaaaaaaaaaa" } } }
        } })
    }

    fn video(title: &str, music: &[(&str, &str)]) -> Seen {
        let page = json!({ "engagementPanels": [{}, { "engagementPanelSectionListRenderer": { "content": {
            "structuredDescriptionContentRenderer": { "items": [{}, { "horizontalCardListRenderer": {
                "cards": music.iter().map(|(t, a)| card(t, a)).collect::<Vec<_>>()
            } }] } } } }] });
        Seen {
            title: title.into(),
            music: cards(&page, "bbbbbbbbbbb"),
        }
    }

    fn names(list: Vec<Track>) -> Vec<String> {
        list.into_iter().map(|t| t.title).collect()
    }

    #[test]
    fn a_description_loses_the_words_youtube_would_take_literally() {
        let q = |s| scene_query(s).unwrap_or_default();
        assert_eq!(
            q("the one music from deadpool that is playing on start"),
            "deadpool opening song"
        );
        assert_eq!(
            q("piosenka ze Shreka na początku"),
            "Shreka opening piosenka"
        );
        assert_eq!(q("wednesday dance scene"), "wednesday dance scene song");
        assert_eq!(scene_query("wi ar de czempions"), None);
        assert_eq!(scene_query("the song"), None);
    }

    #[test]
    fn the_song_most_of_the_matching_videos_use_wins() {
        let got = count(
            "deadpool opening scene song",
            vec![
                video("Deadpool Opening", &[]),
                video("Love Ballad (Official Video)", &[("Love Ballad", "A")]),
                video("Deadpool opening scene", &[("Dance Tune (Remaster)", "B")]),
                video("Dance Tune Opening Scene | Deadpool", &[]),
                video("Love Ballad from Deadpool", &[]),
                video("Cooking with friends", &[("Kitchen", "C")]),
            ],
        );
        assert_eq!(names(got), ["Dance Tune (Remaster)", "Love Ballad"]);
    }

    #[test]
    fn covers_give_their_votes_to_the_version_seen_most() {
        let got = count(
            "dance tune",
            vec![
                video("x", &[("Dance Tune", "Original")]),
                video("dance tune", &[("Dance Tune", "Cover")]),
                video("y", &[("Dance Tune", "Original")]),
                video("dance tune", &[("Dance Tune", "Original")]),
            ],
        );
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].artist, "Original");
        assert_eq!(got[0].id, "aaaaaaaaaaa");
        assert_eq!(got[0].album.as_deref(), Some("Album"));
    }

    #[test]
    fn one_unrelated_video_is_not_an_answer() {
        assert!(count("abc def", vec![video("nothing", &[("Kitchen", "C")])]).is_empty());
        assert!(count("abc def", vec![]).is_empty());
    }
}
