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

fn clean_title(title: &str) -> String {
    let mut s = title.to_string();
    let mut changed = false;
    while let Some(next) = drop_bracket(&s).or_else(|| drop_suffix(&s)) {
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

#[cfg(test)]
mod tests {
    use super::*;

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
