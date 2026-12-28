//! Linie tekstu piosenki alfabetem łacińskim, czytania nad kanji i tłumaczenie.

mod indic;
mod ja;
mod kana;
mod ko;
mod letters;
mod zh;

use serde_json::Value;
use sha2::{Digest, Sha256};
use std::cell::LazyCell;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{Mutex, OnceCell};

type Lines = Vec<Option<String>>;

// słownik ma 17 MB, więc idzie z CDN przy pierwszej japońskiej piosence zamiast do instalatora
const DICT_URL: &str = "https://cdn.jsdelivr.net/npm/@sglkc/kuromoji@1.1.0/dict";
// trzy okna i oba zapisy pytają o tę samą piosenkę zaraz po sobie, a otwarcie mapuje 65 MB plików
const KEEP: Duration = Duration::from_secs(20);

static DICT: Mutex<Option<Arc<ja::Dict>>> = Mutex::const_new(None);
static USES: AtomicU64 = AtomicU64::new(0);

async fn download(dir: &Path) -> Result<(), String> {
    let http = crate::player::client("", 180, true).ok_or("no http client")?;
    let missing = ja::FILES
        .iter()
        .map(|(name, sha)| (dir.join(name), name, sha));
    let jobs = missing
        .filter(|(path, ..)| !path.is_file() && !path.with_extension("raw").is_file())
        .map(|(path, name, sha)| {
            let request = http.get(format!("{DICT_URL}/{name}.dat.gz"));
            async move {
                let answer = request.send().await.and_then(|r| r.error_for_status());
                let file = answer.map_err(|e| e.to_string())?.bytes().await;
                let file = file.map_err(|e| e.to_string())?;
                if format!("{:x}", Sha256::digest(&file)) != *sha {
                    return Err(format!("{name}: wrong checksum"));
                }
                crate::fsx::write_atomic(&path, &file).map_err(|e| e.to_string())
            }
        });
    futures_util::future::try_join_all(jobs).await.map(|_| ())
}

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    crate::rt::spawn_blocking(f)
        .await
        .map_err(|e| e.to_string())?
}

/// Plik słownika rozpakowany strumieniem obok pobranego i zmapowany z dysku: 65 MB nie trafia na stertę,
/// a strony pliku nie liczą się do pamięci prywatnej procesu.
fn mapped(dir: &Path, name: &str) -> std::io::Result<ja::Blob> {
    let raw = dir.join(name).with_extension("raw");
    if !raw.is_file() {
        let gz = dir.join(name);
        let part = gz.with_extension("part");
        let mut out = std::io::BufWriter::new(std::fs::File::create(&part)?);
        ja::unpack(std::io::BufReader::new(std::fs::File::open(&gz)?), &mut out)?;
        out.into_inner().map_err(|e| e.into_error())?.sync_all()?;
        std::fs::rename(&part, &raw)?;
        let _ = std::fs::remove_file(&gz);
    }
    let file = std::fs::File::open(&raw)?;
    // SAFETY: plik leży w katalogu podręcznym programu i nic go nie zmienia, póki słownik żyje
    let map = unsafe { memmap2::Mmap::map(&file)? };
    Ok(Box::new(map))
}

fn load(dir: PathBuf) -> Result<Arc<ja::Dict>, String> {
    ja::Dict::load(|name| mapped(&dir, name))
        .map(Arc::new)
        .map_err(|e| {
            // uszkodzony plik pobierze się od nowa przy następnej próbie
            let _ = std::fs::remove_dir_all(&dir);
            e.to_string()
        })
}

async fn dictionary() -> Result<Arc<ja::Dict>, String> {
    let mut held = DICT.lock().await;
    let dict = match &*held {
        Some(d) => d.clone(),
        None => {
            let cache = crate::host::cache_dir().map_err(|e| e.to_string())?;
            let dir = cache.join("ja-dict");
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            download(&dir).await?;
            held.insert(blocking(move || load(dir)).await?).clone()
        }
    };
    let turn = USES.fetch_add(1, Ordering::SeqCst) + 1;
    crate::rt::spawn(async move {
        tokio::time::sleep(KEEP).await;
        let mut held = DICT.lock().await;
        if USES.load(Ordering::SeqCst) == turn {
            *held = None;
        }
    });
    Ok(dict)
}

fn is_kana(c: char) -> bool {
    matches!(c, '\u{3040}'..='\u{30ff}' | '\u{31f0}'..='\u{31ff}' | '\u{ff66}'..='\u{ff9f}')
}

fn is_han(c: char) -> bool {
    matches!(c, '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{f900}'..='\u{faff}')
}

fn is_hangul(c: char) -> bool {
    matches!(c, '\u{1100}'..='\u{11ff}' | '\u{3130}'..='\u{318f}' | '\u{ac00}'..='\u{d7af}')
}

fn tidy(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for word in text.split_whitespace() {
        if !out.is_empty() && !word.starts_with([',', '.', '!', '?', '」', '』', ')']) {
            out.push(' ');
        }
        out.push_str(word);
    }
    out
}

fn pinyin(line: &str, zh: &zh::Pinyin) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some(at) = rest.find(is_han) {
        let run = &rest[at..];
        let run = &run[..run.find(|c| !is_han(c)).unwrap_or(run.len())];
        out.push_str(&rest[..at]);
        out.push_str(&format!(" {} ", zh.read(run)));
        rest = &rest[at + run.len()..];
    }
    out + rest
}

// kanji bez kany w japońskiej piosence to nadal japoński, nie chiński
fn is_japanese(lines: &[String]) -> bool {
    lines.iter().any(|l| l.contains(is_kana))
}

/// Linia alfabetem łacińskim albo None, gdy nie ma czego zamieniać.
fn romanize(lines: &[String], ja: Option<&ja::Dict>) -> Lines {
    let zh = LazyCell::new(zh::Pinyin::load);
    let one = |line: &String| {
        let text = match ja {
            Some(ja) if line.contains(|c| is_kana(c) || is_han(c)) => {
                kana::latin(&kana::patch(ja.tokens(line)))
            }
            _ if line.contains(is_hangul) => ko::romanize(line),
            _ if line.contains(is_han) => pinyin(line, &zh),
            _ if line.contains(|c| matches!(c, 'Ѐ'..='ӿ')) => letters::cyrillic(line),
            _ if line.contains(letters::is_arabic) => letters::arabic(line),
            _ if line.contains(indic::is_indic) => indic::latin(line),
            _ if line.contains(letters::is_greek) => letters::greek(line),
            _ if line.contains(letters::is_georgian) => letters::georgian(line),
            _ => return None,
        };
        let text = tidy(&text);
        let same = text.to_lowercase() == line.trim().to_lowercase();
        (!text.is_empty() && !same).then_some(text)
    };
    lines.iter().map(one).collect()
}

pub async fn romanize_lyrics(lines: Vec<String>) -> Result<Lines, String> {
    let ja = match is_japanese(&lines) {
        true => Some(dictionary().await?),
        false => None,
    };
    blocking(move || Ok(romanize(&lines, ja.as_deref()))).await
}

/// Czytania nad kanji; linia bez kanji nie ma wpisu.
pub async fn furigana_lyrics(lines: Vec<String>) -> Result<Vec<Option<Vec<kana::Piece>>>, String> {
    let ja = dictionary().await?;
    let read = move |l: &String| {
        let pieces = || kana::furigana(&kana::patch(ja.tokens(l)));
        l.contains(is_han).then(pieces).flatten()
    };
    blocking(move || Ok(lines.iter().map(read).collect())).await
}

// Google tnie zapytania powyżej około 5000 znaków, zostaje zapas na kodowanie
const CHUNK_CHARS: usize = 3000;

fn chunks(lines: &[String]) -> Vec<std::ops::Range<usize>> {
    let mut out = Vec::new();
    let (mut from, mut size) = (0, 0);
    for (i, line) in lines.iter().enumerate() {
        let n = line.chars().count();
        if i > from && size + n > CHUNK_CHARS {
            out.push(from..i);
            (from, size) = (i, 0);
        }
        size += n + 3;
    }
    if from < lines.len() {
        out.push(from..lines.len());
    }
    out
}

/// Języki, które użytkownik zna, więc ich nie tłumaczymy (kody jak w wyborze języka okna).
pub const KNOWN_LANGS: &str = "zenith_lyrics_known";

pub fn known_langs() -> Vec<String> {
    let saved = crate::prefs::value(KNOWN_LANGS).and_then(|v| serde_json::from_str(&v).ok());
    saved.unwrap_or_default()
}

/// Google podaje „pt” dla „pt-BR”; tylko odmiany chińskiego różnią się pismem.
fn same_lang(a: &str, b: &str) -> bool {
    // Google nazywa bokmål „no”
    let base = |l: &str| {
        l.split('-')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase()
            .replace("no", "nb")
    };
    a == b || base(a) == base(b) && base(a) != "zh"
}

/// Odpowiedź to tekst albo [tekst, wykryty język], zależnie od liczby linii w zapytaniu.
fn translated(answer: &Value, lines: &[String], to: &str, known: &[String]) -> Option<Lines> {
    let rows = answer.as_array().filter(|a| a.len() == lines.len())?;
    let one = |(row, line): (&Value, &String)| {
        let text = row.as_str().or_else(|| row[0].as_str())?;
        let same = text.trim().to_lowercase() == line.trim().to_lowercase();
        let from = row[1].as_str().unwrap_or("");
        let read = same_lang(from, to) || known.iter().any(|k| same_lang(from, k));
        (!text.is_empty() && !same && !read).then(|| text.to_string())
    };
    Some(rows.iter().zip(lines).map(one).collect())
}

async fn translate(lines: &[String], to: &str, known: &[String]) -> Result<Lines, String> {
    let http = crate::player::client("", 20, false).ok_or("no http client")?;
    let mut out = Vec::with_capacity(lines.len());
    for part in chunks(lines) {
        let part = &lines[part];
        let form: Vec<(&str, &String)> = part.iter().map(|l| ("q", l)).collect();
        let answer = http
            .post("https://translate.googleapis.com/translate_a/t")
            .query(&[("client", "gtx"), ("sl", "auto"), ("tl", to)])
            .form(&form)
            .send()
            .await
            .and_then(|r| r.error_for_status())
            .map_err(|e| e.without_url().to_string())?;
        let answer: Value = answer.json().await.map_err(|e| e.to_string())?;
        out.extend(translated(&answer, part, to, known).unwrap_or_else(|| vec![None; part.len()]));
    }
    Ok(out)
}

/// Tłumaczenie linii; okna z tym samym tekstem (główne, mini, nakładka) dzielą jedno zapytanie.
pub async fn translate_lyrics(lines: Vec<String>, to: String) -> Result<Lines, String> {
    type Asked = (String, Vec<String>, Vec<String>);
    type Answer = Arc<OnceCell<Lines>>;
    static RECENT: Mutex<VecDeque<(Asked, Answer)>> = Mutex::const_new(VecDeque::new());
    let asked = (to, lines, known_langs());
    let answer = {
        let mut recent = RECENT.lock().await;
        match recent.iter().find(|(a, _)| *a == asked) {
            Some((_, answer)) => answer.clone(),
            None => {
                let answer = Answer::default();
                recent.push_back((asked.clone(), answer.clone()));
                if recent.len() > 8 {
                    recent.pop_front();
                }
                answer
            }
        }
    };
    let out = answer.get_or_try_init(|| translate(&asked.1, &asked.0, &asked.2));
    out.await.cloned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn lines(l: &[&str]) -> Vec<String> {
        l.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn each_line_is_read_in_its_own_script() {
        let out = romanize(
            &lines(&[
                "사랑해요",
                "我爱你 hello",
                "Я тебя люблю",
                "just english",
                "مرحبا يا صديقي",
                "तुम ही हो",
                "Μου λείπεις",
                "",
            ]),
            None,
        );
        let want = [
            Some("saranghaeyo"),
            Some("wǒ ài nǐ hello"),
            Some("Ya tebya lyublyu"),
            None,
            Some("mrhba ya sdiqi"),
            Some("tum hi ho"),
            Some("Mou leipeis"),
            None,
        ];
        assert_eq!(out.iter().map(Option::as_deref).collect::<Vec<_>>(), want);
    }

    #[test]
    fn kanji_next_to_kana_lines_count_as_japanese() {
        assert!(is_japanese(&lines(&["東京", "さくら"])));
        assert!(is_japanese(&lines(&["ｶﾅ"])));
        assert!(!is_japanese(&lines(&["我爱你", "hello"])));
    }

    #[test]
    fn spaces_before_punctuation_go_away() {
        assert_eq!(tidy("  a  ,\u{3000}b !  c ) "), "a, b! c)");
    }

    #[test]
    fn translations_skip_lines_already_in_the_target_language() {
        let asked = lines(&["좋은 날", "witam", "Hej"]);
        let answer = json!([["dobry dzień", "ko"], ["witam", "pl"], "hej"]);
        let want = vec![Some("dobry dzień".into()), None, None];
        assert_eq!(translated(&answer, &asked, "pl", &[]), Some(want));
        let one = json!(["cześć"]);
        assert_eq!(
            translated(&one, &asked[..1], "pl", &[]),
            Some(vec![Some("cześć".into())])
        );
        assert_eq!(translated(&json!(["a"]), &asked, "pl", &[]), None);
        assert_eq!(translated(&json!({ "e": 1 }), &asked, "pl", &[]), None);
        let knows = translated(&answer, &asked, "pl", &["ko".into()]);
        assert_eq!(knows, Some(vec![None, None, None]));
        assert!(
            same_lang("pt", "pt-BR")
                && same_lang("no", "nb")
                && !same_lang("zh-TW", "zh-CN")
                && !same_lang("", "en")
        );
    }

    #[test]
    fn long_lyrics_go_out_in_parts() {
        let l = vec!["x".repeat(1000); 7];
        assert_eq!(chunks(&l), [0..2, 2..4, 4..6, 6..7]);
        assert_eq!(chunks(&["x".repeat(9000)]).len(), 1);
        assert!(chunks(&[]).is_empty());
    }
}
