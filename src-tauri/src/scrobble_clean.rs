use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::innertube::credits::{self, Credits};

// Dopiski kanałów YouTube nie zmieniają utworu, a Last.fm i ListenBrainz liczyłyby je jako osobne utwory.
const NOISE: &[&str] = &[
    "official",
    "video",
    "audio",
    "lyric",
    "lyrics",
    "visualizer",
    "visualiser",
    "hd",
    "hq",
    "4k",
    "mv",
    "remaster",
    "remastered",
];
// same nie czynią dopisku szumem, bo „(Music)” czy „(Full Version)” bywają częścią tytułu
const FILLER: &[&str] = &["music", "version", "only", "with", "full"];
const BRACKETS: [(char, char); 4] = [('(', ')'), ('[', ']'), ('（', '）'), ('【', '】')];
const SEPARATORS: [&str; 4] = [" - ", " – ", " — ", " | "];

fn is_noise(s: &str) -> bool {
    let s = s.to_lowercase().replace("m/v", "mv");
    let words: Vec<&str> = s
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let year = |w: &str| {
        w.len() == 4
            && (w.starts_with("19") || w.starts_with("20"))
            && w.bytes().all(|b| b.is_ascii_digit())
    };
    words.iter().any(|w| NOISE.contains(w))
        && words
            .iter()
            .all(|w| NOISE.contains(w) || FILLER.contains(w) || year(w))
}

fn drop_bracket(s: &str) -> Option<String> {
    s.char_indices().find_map(|(i, c)| {
        let close = BRACKETS.iter().find(|b| b.0 == c)?.1;
        let from = i + c.len_utf8();
        // wewnętrzny nawias zdejmujemy pierwszy, więc „(Official Video [HD])” schodzi w dwóch krokach
        let len = s[from..].find(|ch: char| ch == close || BRACKETS.iter().any(|b| b.0 == ch))?;
        let to = from + len;
        (s[to..].starts_with(close) && is_noise(&s[from..to]))
            .then(|| format!("{} {}", &s[..i], &s[to + close.len_utf8()..]))
    })
}

fn drop_suffix(s: &str) -> Option<String> {
    SEPARATORS.iter().find_map(|sep| {
        let (head, tail) = s.rsplit_once(sep)?;
        is_noise(tail).then(|| head.to_string())
    })
}

// „Sonne (Lyrics) HD”: jakość bywa dopisana także bez nawiasu
fn drop_quality(s: &str) -> Option<String> {
    [" HD", " HQ", " 4K"]
        .iter()
        .find_map(|q| s.strip_suffix(q).map(String::from))
}

fn clean_title(title: &str) -> String {
    let mut s = title.to_string();
    let mut changed = false;
    while let Some(next) = drop_bracket(&s)
        .or_else(|| drop_suffix(&s))
        .or_else(|| drop_quality(&s))
    {
        s = next;
        changed = true;
    }
    if !changed {
        return title.to_string();
    }
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let s = s.trim_matches(|c: char| c.is_whitespace() || "-–—|".contains(c));
    // tytuł złożony z samego dopisku zostaje, bo pusty serwisy odrzucają na stałe
    if s.is_empty() {
        title.to_string()
    } else {
        s.to_string()
    }
}

/// Sam wykonawca z podpisu „Wykonawca • Album • …”, który wiersze wyszukiwania niosą w polu artist.
pub fn credited_artist(byline: &str) -> &str {
    byline.split(" • ").next().unwrap_or(byline).trim()
}

// kanał „KatyPerryVEVO” to „Katy Perry”: zbite słowa rozdziela wielka litera po małej
fn without_vevo(artist: &str) -> Option<String> {
    let name = artist.strip_suffix("VEVO")?.trim_end();
    if name.is_empty() || name.contains(' ') {
        return (!name.is_empty()).then(|| name.to_string());
    }
    let mut out = String::new();
    let mut lower = false;
    for c in name.chars() {
        if c.is_uppercase() && lower {
            out.push(' ');
        }
        lower = c.is_lowercase();
        out.push(c);
    }
    Some(out)
}

/// Wykonawca i tytuł bez dopisków YouTube, wspólne dla Last.fm i ListenBrainz.
pub fn tidy(artist: &str, track: &str) -> (String, String) {
    let artist = credited_artist(artist);
    let artist = artist.strip_suffix(" - Topic").unwrap_or(artist);
    let artist = without_vevo(artist).unwrap_or_else(|| artist.to_string());
    (artist, clean_title(track))
}

const DASHES: [&str; 3] = [" - ", " – ", " — "];
// tyle mówi o wersji, a nie o tytule: „Sonne - Live” to dalej „Sonne”
const VERSIONS: &[&str] = &[
    "live",
    "remix",
    "mix",
    "acoustic",
    "version",
    "edit",
    "radio",
    "single",
    "album",
    "extended",
    "instrumental",
    "karaoke",
    "demo",
    "cover",
    "original",
    "unplugged",
    "session",
    "bonus",
    "track",
    "club",
    "mono",
    "stereo",
    "sped",
    "up",
    "slowed",
    "reverb",
];
// tym kanały wykonawców różnią się od ich nazwy
const CHANNEL_WORDS: &[&str] = &["official", "music", "channel", "tv", "band", "vevo"];
const JOINERS: &[&str] = &["and", "x", "feat", "ft", "featuring", "vs", "with"];

fn words(s: &str) -> Vec<String> {
    s.to_lowercase()
        .replace(['&', ',', '+'], " and ")
        .replace('×', " x ")
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(String::from)
        .collect()
}

fn is_featuring(word: &str) -> bool {
    let w = word.trim_matches(|c: char| !c.is_alphanumeric());
    ["feat", "ft", "featuring"].contains(&w.to_lowercase().as_str())
}

fn before_feat(artist: &str) -> String {
    let own: Vec<&str> = artist
        .split_whitespace()
        .take_while(|w| !is_featuring(w))
        .collect();
    if own.is_empty() {
        artist.to_string()
    } else {
        own.join(" ")
    }
}

/// Wykonawca i tytuł z „Wykonawca - Tytuł”: zawsze u zwykłego kanału, u wykonawcy tylko z jego nazwą na początku.
fn split_title(artist: &str, title: &str, channel: bool) -> Option<(String, String)> {
    let (at, dash) = DASHES
        .iter()
        .filter_map(|d| title.find(d).map(|i| (i, d)))
        .min()?;
    let head = title[..at].trim();
    let tail = title[at + dash.len()..]
        .trim()
        .trim_matches(['"', '“', '”', '„']);
    let (who, mut known) = (words(head), words(artist));
    let version = words(tail)
        .iter()
        .all(|w| VERSIONS.contains(&w.as_str()) || w.bytes().all(|b| b.is_ascii_digit()));
    if who.is_empty() || version {
        return None;
    }
    if who == known {
        return Some((artist.to_string(), tail.to_string()));
    }
    while known.len() > 1
        && known
            .last()
            .is_some_and(|w| CHANNEL_WORDS.contains(&w.as_str()))
    {
        known.pop();
    }
    let with_guests = who.strip_prefix(known.as_slice()).is_some_and(|rest| {
        !known.is_empty() && rest.first().is_none_or(|w| JOINERS.contains(&w.as_str()))
    });
    (channel || with_guests).then(|| (head.to_string(), tail.to_string()))
}

/// Odsłuch tak, jak przychodzi z okna albo z kolejki grającej bez niego.
#[derive(Clone, Deserialize, Default)]
pub struct Listen {
    pub artist: String,
    pub track: String,
    pub album: Option<String>,
    pub duration: Option<u32>,
    pub timestamp: Option<u64>,
    pub video_id: Option<String>,
    /// Nazwa innego programu, który to gra; puste, gdy gra Zenith.
    #[serde(skip)]
    pub player: Option<String>,
}

/// To, co dostają Last.fm i ListenBrainz.
#[derive(Serialize, Debug, PartialEq)]
pub struct Named {
    pub artist: String,
    pub track: String,
    pub album: String,
    pub album_artist: String,
}

/// Poprawka użytkownika dla jednego utworu; puste pole zostawia to, co wyszło samo.
#[derive(Deserialize, Default)]
#[serde(default)]
struct Fix {
    artist: String,
    track: String,
    album: String,
}

fn named(t: &Listen, known: &Credits, main_only: bool, fix: &Fix) -> Named {
    let (mut artist, mut track) = tidy(&t.artist, &t.track);
    let mut album = t.album.clone().unwrap_or_default();
    if album.is_empty() {
        album.clone_from(&known.album);
    }
    // piosenka z albumem ma metadane od wytwórni, a myślnik w jej tytule to część tytułu
    let split = album
        .is_empty()
        .then(|| split_title(&artist, &track, known.channel));
    let from_title = split.flatten();
    let lead = Some(&known.lead).filter(|l| !l.is_empty() && from_title.is_none());
    if main_only {
        if let Some(lead) = lead {
            artist = tidy(lead, "").0;
        }
    }
    if let Some((a, t)) = from_title {
        (artist, track) = (a, t);
    }
    if main_only {
        artist = before_feat(&artist);
    }
    let same_album = album == known.album;
    for (own, auto) in [
        (&fix.artist, &mut artist),
        (&fix.track, &mut track),
        (&fix.album, &mut album),
    ] {
        if !own.trim().is_empty() {
            *auto = own.trim().to_string();
        }
    }
    let album_artist = if same_album && fix.album.trim().is_empty() && known.album_artist != artist
    {
        known.album_artist.clone()
    } else {
        String::new()
    };
    Named {
        artist,
        track,
        album,
        album_artist,
    }
}

async fn credits_of(app: &tauri::AppHandle, t: &Listen) -> Credits {
    let id = t
        .video_id
        .as_deref()
        .filter(|id| crate::downloads::valid_id(id) && !crate::local_files::is_local_id(id));
    match id {
        Some(id) => credits::of(app, id).await.unwrap_or_default(),
        None => Credits::default(),
    }
}

fn main_only() -> bool {
    crate::prefs::value("zenith_scrobble_main").as_deref() == Some("1")
}

/// Wszystko, co wiadomo o utworze, razem z ustawieniami i poprawką użytkownika.
pub async fn name(app: &tauri::AppHandle, t: &Listen) -> Named {
    let known = credits_of(app, t).await;
    let fix = crate::prefs::value("zenith_scrobble_fixes")
        .and_then(|s| serde_json::from_str::<HashMap<String, Fix>>(&s).ok())
        .and_then(|mut all| all.remove(t.video_id.as_deref()?))
        .unwrap_or_default();
    named(t, &known, main_only(), &fix)
}

/// Dane bez poprawki, żeby okno poprawiania pokazało, co wychodzi samo.
#[tauri::command]
pub async fn scrobble_preview(app: tauri::AppHandle, t: Listen) -> Named {
    let known = credits_of(&app, &t).await;
    named(&t, &known, main_only(), &Fix::default())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listen(artist: &str, track: &str) -> Listen {
        Listen {
            artist: artist.into(),
            track: track.into(),
            ..Default::default()
        }
    }

    fn pair(artist: &str, track: &str, channel: bool) -> (String, String) {
        let known = Credits {
            channel,
            ..Default::default()
        };
        let n = named(&listen(artist, track), &known, false, &Fix::default());
        (n.artist, n.track)
    }

    #[test]
    fn uploads_of_plain_channels_are_split_into_artist_and_title() {
        for (title, artist, track) in [
            ("Rammstein - Sonne (lyrics) HD", "Rammstein", "Sonne"),
            ("Rammstein – Sonne (Lyrics)", "Rammstein", "Sonne"),
            (
                "Flume - Sleepless (Cosmo's Midnight Remix)",
                "Flume",
                "Sleepless (Cosmo's Midnight Remix)",
            ),
            ("Oasis - Live Forever", "Oasis", "Live Forever"),
            ("Artist - \"Song\" (Official Video)", "Artist", "Song"),
            ("Just a title", "Lyrics4U", "Just a title"),
            ("Sonne - Live", "Lyrics4U", "Sonne - Live"),
            ("Sonne - 2011 Version", "Lyrics4U", "Sonne - 2011 Version"),
        ] {
            let got = pair("Lyrics4U", title, true);
            assert_eq!(got, (artist.to_string(), track.to_string()), "{title}");
        }
    }

    #[test]
    fn an_artist_channel_is_split_only_by_its_own_name() {
        for (by, title, artist, track) in [
            ("Rammstein", "Rammstein - Sonne", "Rammstein", "Sonne"),
            ("RammsteinVEVO", "RAMMSTEIN - Sonne", "Rammstein", "Sonne"),
            (
                "Rammstein Official",
                "Rammstein - Sonne",
                "Rammstein",
                "Sonne",
            ),
            (
                "Daft Punk",
                "Daft Punk ft. Pharrell - Get Lucky",
                "Daft Punk ft. Pharrell",
                "Get Lucky",
            ),
            (
                "Queen",
                "Queen of the Night - Aria",
                "Queen",
                "Queen of the Night - Aria",
            ),
            (
                "Max Richter",
                "Spring 1 - 2012",
                "Max Richter",
                "Spring 1 - 2012",
            ),
            (
                "Bach",
                "Suite No. 1 - Prelude",
                "Bach",
                "Suite No. 1 - Prelude",
            ),
            (
                "Black Sabbath",
                "Black Sabbath - Live",
                "Black Sabbath",
                "Black Sabbath - Live",
            ),
        ] {
            let got = pair(by, title, false);
            assert_eq!(
                got,
                (artist.to_string(), track.to_string()),
                "{by}: {title}"
            );
        }
    }

    #[test]
    fn a_song_with_an_album_keeps_its_title_and_gets_the_album_artist() {
        let known = Credits {
            lead: "Lady Gaga".into(),
            album: "A Star Is Born Soundtrack".into(),
            album_artist: "Lady Gaga & Bradley Cooper".into(),
            channel: true,
        };
        let t = listen("Lady Gaga & Bradley Cooper", "Lady Gaga - Shallow");
        let n = named(&t, &known, false, &Fix::default());
        assert_eq!(n.track, "Lady Gaga - Shallow");
        assert_eq!(n.album, "A Star Is Born Soundtrack");
        assert_eq!(n.album_artist, "");
        let n = named(&t, &known, true, &Fix::default());
        assert_eq!(n.artist, "Lady Gaga");
        assert_eq!(n.album_artist, "Lady Gaga & Bradley Cooper");
        // inny album niż ten z YouTube nie dostaje jego wykonawcy
        let other = Listen {
            album: Some("Single".into()),
            ..listen("Lady Gaga", "Shallow")
        };
        let n = named(&other, &known, true, &Fix::default());
        assert_eq!((n.album.as_str(), n.album_artist.as_str()), ("Single", ""));
    }

    #[test]
    fn main_artist_only_trusts_youtube_and_never_cuts_names_on_its_own() {
        let one = |lead: &str, artist: &str| {
            let known = Credits {
                lead: lead.into(),
                ..Default::default()
            };
            named(&listen(artist, "x"), &known, true, &Fix::default()).artist
        };
        assert_eq!(
            one("Tyler, The Creator", "Tyler, The Creator & Kali Uchis"),
            "Tyler, The Creator"
        );
        assert_eq!(one("", "Earth, Wind & Fire"), "Earth, Wind & Fire");
        assert_eq!(one("", "Justice feat. Tame Impala"), "Justice");
        assert_eq!(one("", "Ft. Worth"), "Ft. Worth");
    }

    #[test]
    fn a_correction_wins_field_by_field() {
        let fix = Fix {
            track: " Own title ".into(),
            album: "Own album".into(),
            ..Default::default()
        };
        let known = Credits {
            album: "Theirs".into(),
            album_artist: "Various Artists".into(),
            ..Default::default()
        };
        let n = named(&listen("A", "B"), &known, false, &fix);
        let want = Named {
            artist: "A".into(),
            track: "Own title".into(),
            album: "Own album".into(),
            album_artist: String::new(),
        };
        assert_eq!(n, want);
    }

    #[test]
    fn scrobbles_get_the_artist_without_album_topic_or_vevo() {
        for (raw, want) in [
            ("Daft Punk • TRON: Legacy", "Daft Punk"),
            (
                "Daft Punk, Pharrell Williams & Nile Rodgers • Random Access Memories",
                "Daft Punk, Pharrell Williams & Nile Rodgers",
            ),
            ("Daft Punk - Topic", "Daft Punk"),
            ("KatyPerryVEVO", "Katy Perry"),
            ("BTSVEVO", "BTS"),
            ("Katy Perry VEVO", "Katy Perry"),
            ("VEVO", "VEVO"),
            ("deadmau5", "deadmau5"),
        ] {
            assert_eq!(tidy(raw, "Song").0, want, "{raw}");
        }
    }

    #[test]
    fn upload_tags_are_dropped() {
        for (raw, want) in [
            ("Sonne (Official Video)", "Sonne"),
            ("Sonne (Official Music Video)", "Sonne"),
            ("Sonne (Official Audio)", "Sonne"),
            ("Sonne (Lyric Video)", "Sonne"),
            ("Sonne (Official Lyric Video)", "Sonne"),
            ("Sonne (Lyrics)", "Sonne"),
            ("Sonne [Lyrics]", "Sonne"),
            ("Sonne (Audio)", "Sonne"),
            ("Sonne (Visualizer)", "Sonne"),
            ("Sonne (Official Visualiser)", "Sonne"),
            ("Sonne [HD]", "Sonne"),
            ("Sonne [4K]", "Sonne"),
            ("Sonne [4K Remaster]", "Sonne"),
            ("Sonne (Remastered)", "Sonne"),
            ("Sonne (Remastered 2011)", "Sonne"),
            ("Sonne (2011 Remaster)", "Sonne"),
            ("Sonne (2015 Remastered Version)", "Sonne"),
            ("Sonne - Remastered 2009", "Sonne"),
            ("Sonne – Remastered", "Sonne"),
            ("Sonne | Official Video", "Sonne"),
            ("Sonne - Official Music Video", "Sonne"),
            ("Sonne (Audio Only)", "Sonne"),
            ("Sonne (OFFICIAL VIDEO)", "Sonne"),
            ("Sonne (official video)", "Sonne"),
            ("Sonne (Official Video) [HD]", "Sonne"),
            ("Sonne (Official Video [HD])", "Sonne"),
            ("Sonne - (Official Video)", "Sonne"),
            ("Sonne [Official Video] | HD", "Sonne"),
            ("[MV] Sonne", "Sonne"),
            ("[M/V] Sonne", "Sonne"),
        ] {
            assert_eq!(clean_title(raw), want, "{raw}");
        }
    }

    #[test]
    fn tags_that_change_the_recording_stay() {
        for raw in [
            "Sonne (Live)",
            "Sonne (Remix)",
            "Sonne (Acoustic)",
            "Sonne (Club Mix)",
            "Sonne (feat. Ola)",
            "Sonne (Radio Edit)",
            "Sonne (Instrumental)",
            "Sonne - Live",
            "Sonne - Radio Edit",
            "Sonne (Live Audio)",
            "Sonne (Official Live Video)",
            "Sonne (Music)",
            "Sonne (2011)",
            "Artist - Sonne",
            "Video Killed the Star",
            "(Official Video)",
            "Sonne  (Live)",
        ] {
            assert_eq!(clean_title(raw), raw);
        }
        assert_eq!(
            clean_title("Sonne (feat. Ola) (Official Audio)"),
            "Sonne (feat. Ola)"
        );
        assert_eq!(clean_title("Sonne (Live) [Official Video]"), "Sonne (Live)");
        assert_eq!(clean_title("Sonne (Remix) | Lyrics"), "Sonne (Remix)");
    }

    #[test]
    fn polish_and_cjk_titles() {
        for (raw, want) in [
            ("Zażółć gęślą jaźń (Official Video)", "Zażółć gęślą jaźń"),
            ("Łąka nad Wisłą [4K]", "Łąka nad Wisłą"),
            ("Źdźbło - Remastered 2009", "Źdźbło"),
            ("Ćma (Teledysk)", "Ćma (Teledysk)"),
            ("夜の散歩 (Official Music Video)", "夜の散歩"),
            ("【MV】夜の散歩", "夜の散歩"),
            ("夜の散歩（Official Video）", "夜の散歩"),
            ("夜の散歩 (Live)", "夜の散歩 (Live)"),
            ("푸른 바다 (Remastered 2011)", "푸른 바다"),
            ("푸른 바다 [Lyrics]", "푸른 바다"),
        ] {
            assert_eq!(clean_title(raw), want, "{raw}");
        }
    }

    #[test]
    fn topic_channel_suffix_leaves_the_artist() {
        assert_eq!(
            tidy("Rammstein - Topic", "Sonne (Official Video)"),
            ("Rammstein".to_string(), "Sonne".to_string())
        );
        assert_eq!(tidy("Topic", "Sonne").0, "Topic");
        assert_eq!(tidy("Kwiat Jabłoni - Topic", "x").0, "Kwiat Jabłoni");
    }
}
