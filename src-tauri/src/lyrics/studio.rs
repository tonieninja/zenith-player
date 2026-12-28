//! Własny tekst użytkownika: szkic edytora, zapis w bazie jako LRC z czasami słów i wysyłka do LRCLIB.

use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};

use super::{js_len, own_file, parse, squash, Line, LyricsResult};

/// Źródło na liście w widoku tekstu; pierwsze przed każdym innym.
pub const MINE: &str = "Mine";
const MAX_LRC: usize = 1024 * 1024;

/// Wiersz edytora; `words` to początki kolejnych słów, puste bez czasów słów.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    pub text: String,
    pub time: Option<f64>,
    pub words: Vec<f64>,
    pub right: bool,
    pub bg: Option<String>,
}

impl Row {
    fn of(l: &Line) -> Row {
        let mut row = Row {
            text: l.text.clone(),
            time: Some(l.time),
            words: Vec::new(),
            right: l.right,
            bg: l.bg.clone(),
        };
        let marks = l.words.as_deref().unwrap_or_default();
        let mut sung = 0;
        for w in l.text.split(' ') {
            // koniec poprzedniego słowa ma tę samą liczbę znaków, więc początek to ostatni taki znacznik
            match marks.iter().rev().find(|m| m.1 == sung) {
                Some(m) => row.words.push(l.time + m.0),
                None => {
                    row.words.clear();
                    break;
                }
            }
            sung += js_len(w) + usize::from(sung > 0);
        }
        row
    }

    pub fn word_count(&self) -> usize {
        self.text.split(' ').filter(|w| !w.is_empty()).count()
    }
}

fn stamp(t: f64) -> String {
    let cs = (t.max(0.0) * 100.0).round() as u64;
    format!("{:02}:{:02}.{:02}", cs / 6000, cs / 100 % 60, cs % 100)
}

/// LRC z czasami słów i podziałem na głosy; wiersz bez czasu psułby kolejność, więc wtedy zostaje sam tekst.
pub fn to_text(rows: &[Row]) -> String {
    let rows = || rows.iter().filter(|r| !r.text.trim().is_empty());
    if rows().any(|r| r.time.is_none()) {
        return rows().map(|r| &*r.text).collect::<Vec<_>>().join("\n");
    }
    let duet = rows().any(|r| r.right);
    let mut out = String::new();
    for r in rows() {
        let t = r.time.unwrap_or_default();
        out += &format!("[{}]", stamp(t));
        if duet {
            out += if r.right { "v2: " } else { "v1: " };
        }
        if r.words.len() == r.word_count() && r.words.len() > 1 {
            let words = r.text.split_whitespace().zip(&r.words);
            let words: Vec<String> = words
                .map(|(w, at)| format!("<{}>{w}", stamp(*at)))
                .collect();
            out += &words.join(" ");
        } else {
            out += &squash(&r.text);
        }
        out.push('\n');
        if let Some(bg) = r.bg.as_deref().filter(|b| !b.is_empty()) {
            out += &format!("[bg:{bg}]\n");
        }
    }
    out
}

/// Wiersze z pliku LRC, TTML albo zwykłego tekstu.
pub fn from_text(text: &str) -> Vec<Row> {
    let timed = match text.trim_start().starts_with('<') {
        true => parse::parse_ttml(text),
        false => parse::parse_lrc(text),
    };
    if !timed.is_empty() {
        return timed.iter().map(Row::of).collect();
    }
    let plain = text.lines().map(squash).filter(|t| !t.is_empty());
    plain
        .map(|text| Row {
            text,
            ..Row::default()
        })
        .collect()
}

pub fn from_file(path: &std::path::Path) -> Option<Vec<Row>> {
    let raw = std::fs::read(path).ok().filter(|b| b.len() <= MAX_LRC)?;
    Some(from_text(&own_file::decode(&raw))).filter(|r| !r.is_empty())
}

pub fn from_shown(r: &LyricsResult) -> Vec<Row> {
    match r.synced.as_deref().filter(|s| !s.is_empty()) {
        Some(lines) => lines.iter().map(Row::of).collect(),
        None => from_text(r.text.as_deref().unwrap_or("")),
    }
}

/// Poprawiony tekst: niezmienione wiersze zachowują czasy, a nowe i zmienione czekają na wystukanie.
pub fn retext(old: &[Row], text: &str) -> Vec<Row> {
    let mut left = old;
    let lines = text.lines().map(squash).filter(|t| !t.is_empty());
    lines
        .map(|text| match left.iter().position(|r| r.text == text) {
            Some(i) => {
                let r = left[i].clone();
                left = &left[i + 1..];
                r
            }
            None => Row {
                text,
                ..Row::default()
            },
        })
        .collect()
}

/// Czyta bazę, więc poza wątkiem okna.
pub fn mine(id: &str) -> Option<String> {
    let read = |c: &Connection| {
        c.query_row("SELECT lrc FROM own_lyrics WHERE id=?1", [id], |r| r.get(0))
            .optional()
    };
    crate::db::with_idle(read).ok().flatten()
}

/// Zapis własnego tekstu; bez wierszy usuwa go i wracają źródła z sieci.
pub fn keep(id: &str, rows: &[Row]) -> Result<(), String> {
    let text = to_text(rows);
    let saved = crate::db::with(|c| match text.trim().is_empty() {
        true => c.execute("DELETE FROM own_lyrics WHERE id=?1", [id]),
        false => c.execute(
            "INSERT OR REPLACE INTO own_lyrics(id, lrc) VALUES(?1, ?2)",
            params![id, text],
        ),
    });
    saved.map(drop).map_err(|e| e.to_string())
}

pub(crate) fn found(id: &str) -> Option<LyricsResult> {
    let text = mine(id)?;
    let lines = parse::parse_lrc(&text);
    Some(match lines.is_empty() {
        true => LyricsResult::plain(MINE, text, None),
        false => LyricsResult::synced(MINE, lines, None),
    })
}

const LRCLIB: &str = "https://lrclib.net/api";
// zwykłe zadanie to kilkanaście milionów prób, więc dłuższe liczenie znaczy, że serwer podał coś dziwnego
const MAX_TRIES: u64 = 400_000_000;

/// LRCLIB zamiast konta chce chwili pracy procesora: liczby, z którą skrót spadnie poniżej progu.
fn solve(prefix: &str, target: &[u8]) -> Option<u64> {
    use sha2::{Digest, Sha256};
    let base = Sha256::new_with_prefix(prefix);
    (0..MAX_TRIES).find(|n| {
        let sum = base.clone().chain_update(n.to_string()).finalize();
        sum.as_slice() <= target
    })
}

fn hex(s: &str) -> Option<Vec<u8>> {
    let pairs = s.as_bytes().chunks(2);
    pairs
        .map(|p| u8::from_str_radix(std::str::from_utf8(p).ok()?, 16).ok())
        .collect()
}

/// Zapis YAML z czasami słów dla LRCLIB; w zwykłym LRC inne odtwarzacze pokazałyby te czasy jako tekst.
fn lyricsfile(track: &Value, rows: &[Row]) -> Option<String> {
    let whole = |r: &Row| r.words.len() == r.word_count() && r.words.len() > 1;
    if !rows.iter().any(whole) {
        return None;
    }
    let quote = |s: &str| format!("'{}'", squash(s).replace('\'', "''"));
    let field = |k: &str| quote(track[k].as_str().unwrap_or(""));
    let ms = |t: f64| (t.max(0.0) * 1000.0).round() as u64;
    let mut out = format!(
        "version: '1.0'\nmetadata:\n  title: {}\n  artist: {}\n  album: {}\n  duration_ms: {}\n  instrumental: false\nlines:\n",
        field("title"),
        field("artist"),
        field("album"),
        ms(track["durationSec"].as_f64().unwrap_or(0.0)),
    );
    for r in rows {
        out += &format!("- text: {}\n  start_ms: {}\n", quote(&r.text), ms(r.time?));
        if !whole(r) {
            continue;
        }
        out += "  words:\n";
        let last = r.words.len() - 1;
        for (i, (w, at)) in r.text.split_whitespace().zip(&r.words).enumerate() {
            let (w, gap) = (w.replace('\'', "''"), if i < last { " " } else { "" });
            out += &format!("  - text: '{w}{gap}'\n    start_ms: {}\n", ms(*at));
        }
    }
    Some(out)
}

/// Wysyła tekst do otwartej bazy LRCLIB, z której biorą go inne odtwarzacze.
pub async fn publish(track: &Value, rows: &[Row]) -> Result<(), String> {
    let synced = to_text(rows);
    let timed = rows.iter().all(|r| r.time.is_some());
    let plain: Vec<&str> = rows.iter().map(|r| r.text.as_str()).collect();
    let net = crate::stream_proxy::preferred_client().ok_or("connect")?;
    let agent = concat!("Zenith/", env!("CARGO_PKG_VERSION"));
    let post = |path: &str| {
        net.post(format!("{LRCLIB}/{path}"))
            .header(reqwest::header::USER_AGENT, agent)
            .timeout(std::time::Duration::from_secs(20))
    };
    let err = |e: reqwest::Error| e.without_url().to_string();
    let task = post("request-challenge").send().await.map_err(err)?;
    let task: Value = task.json().await.map_err(err)?;
    let prefix = task["prefix"].as_str().ok_or("no challenge")?.to_string();
    let target = task["target"]
        .as_str()
        .and_then(hex)
        .ok_or("no challenge")?;
    let seed = prefix.clone();
    let nonce = crate::rt::spawn_blocking(move || solve(&seed, &target))
        .await
        .map_err(|e| e.to_string())?
        .ok_or("challenge too hard")?;
    let body = json!({
        "trackName": track["title"],
        "artistName": track["artist"],
        "albumName": track["album"].as_str().unwrap_or(""),
        "duration": track["durationSec"].as_f64().unwrap_or(0.0).round(),
        "plainLyrics": plain.join("\n"),
        "syncedLyrics": if timed { synced.as_str() } else { "" },
        "lyricsfile": lyricsfile(track, rows),
    });
    let sent = post("publish")
        .header("X-Publish-Token", format!("{prefix}:{nonce}"))
        .json(&body)
        .send();
    let r = sent.await.map_err(err)?;
    match r.status().is_success() {
        true => Ok(()),
        false => Err(format!("http {}", r.status().as_u16())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(text: &str, time: f64, words: &[f64]) -> Row {
        Row {
            text: text.into(),
            time: Some(time),
            words: words.to_vec(),
            ..Row::default()
        }
    }

    #[test]
    fn tapped_words_survive_saving() {
        let rows = vec![
            row("Raz dwa trzy", 1.5, &[1.5, 2.0, 2.75]),
            Row {
                right: true,
                bg: Some("hej".into()),
                ..row("Cztery", 5.0, &[])
            },
        ];
        let text = to_text(&rows);
        assert!(text.starts_with("[00:01.50]v1: <00:01.50>Raz <00:02.00>dwa <00:02.75>trzy\n"));
        assert_eq!(from_text(&text), rows);
    }

    #[test]
    fn lrclib_gets_word_times_only_when_every_line_is_timed() {
        let track = json!({ "title": "It's", "artist": "A: B", "durationSec": 10.4 });
        let mut rows = vec![
            row("Don't stop now", 1.5, &[1.5, 2.0, 2.75]),
            row("oh", 9.0, &[]),
        ];
        let file = lyricsfile(&track, &rows).unwrap();
        assert!(file
            .contains("  title: 'It''s'\n  artist: 'A: B'\n  album: ''\n  duration_ms: 10400\n"));
        let back: Vec<Row> = parse::parse_lyricsfile(&file)
            .unwrap()
            .iter()
            .map(Row::of)
            .collect();
        assert_eq!(back, rows);
        rows[1].time = None;
        assert_eq!(lyricsfile(&track, &rows), None);
        rows[1].time = Some(9.0);
        rows[0].words.clear();
        assert_eq!(lyricsfile(&track, &rows), None);
    }

    #[test]
    fn a_fixed_line_loses_its_time_and_the_rest_keep_theirs() {
        let old = vec![row("a", 1.0, &[]), row("b", 2.0, &[]), row("a", 3.0, &[])];
        let new = retext(&old, "a\nB\n\na\nc");
        let times: Vec<_> = new.iter().map(|r| r.time).collect();
        assert_eq!(times, [Some(1.0), None, Some(3.0), None]);
        // z wierszem bez czasu zapisuje się sam tekst, a nie połowa synchronizacji
        assert_eq!(to_text(&new), "a\nB\na\nc");
        assert_eq!(retext(&old, "a\nb\na"), old);
    }

    #[test]
    fn the_challenge_answer_is_below_the_target() {
        use sha2::{Digest, Sha256};
        let target =
            hex("00FFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFF").unwrap();
        let n = solve("zenith", &target).unwrap();
        assert!(Sha256::digest(format!("zenith{n}")).as_slice() <= &target[..]);
        assert_eq!(hex("0g"), None);
    }
}
