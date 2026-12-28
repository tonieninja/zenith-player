use base64::Engine;
use serde_json::Value;

use super::{js_len, js_num, js_num_str, js_text, line, squash, Line};

const BREAK_MARK: &str = "♪";
// krótsza cisza między linijkami to oddech, nie przerwa instrumentalna
const BREAK_MIN_S: f64 = 5.0;

fn blank(text: &str) -> bool {
    re!(r"^[♪♫*\-_.\s]*$").is_match(text)
}

// pusta linijka to koniec wokalu: przed dłuższą przerwą wstawiamy ♪, żeby poprzednia linia zgasła
pub(crate) fn normalize_synced(mut lines: Vec<Line>) -> Vec<Line> {
    // JSON nie zna nieskończoności, więc okno dostałoby null zamiast czasu
    lines.retain(|l| l.time.is_finite());
    lines.sort_by(|a, b| a.time.total_cmp(&b.time));
    let mut out: Vec<Line> = Vec::new();
    let mut pause: Option<f64> = None;
    for l in lines {
        let text = squash(&l.text);
        if blank(&text) {
            if let Some(last) = out.last() {
                if pause.is_none() && l.time - last.time >= 1.0 {
                    pause = Some(l.time);
                }
            }
            continue;
        }
        if let Some(p) = pause {
            if l.time - p >= BREAK_MIN_S {
                out.push(line(p, BREAK_MARK));
            }
        }
        pause = None;
        if let Some(prev) = out.last_mut() {
            if prev.text == text && l.time - prev.time < 0.45 {
                continue;
            }
            // duet w jednym znaczniku: druga linijka nigdy nie zostałaby aktywna, więc łączymy obie
            if prev.time == l.time {
                prev.text = format!("{} / {}", prev.text, text);
                if prev.bg.is_none() {
                    (prev.bg, prev.bg_words) = (l.bg, l.bg_words);
                }
                prev.words = None;
                continue;
            }
        }
        out.push(Line { text, ..l });
    }
    if let Some(p) = pause {
        out.push(line(p, BREAK_MARK));
    }
    out
}

/// LRC do zapisania w pliku, z setnymi sekundy jak w większości odtwarzaczy; wiersz LRC nie zniesie nowej linii.
pub(crate) fn as_lrc(lines: &[Line]) -> String {
    lines
        .iter()
        .map(|l| {
            let cs = (l.time.max(0.0) * 100.0).round() as u64;
            let text = l.text.replace(['\r', '\n'], " ");
            format!(
                "[{:02}:{:02}.{:02}]{text}",
                cs / 6000,
                cs / 100 % 60,
                cs % 100
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Składa linię z kawałków; odstępy między słowami przychodzą osobno i nie mają czasu.
#[derive(Default)]
pub(crate) struct Sung {
    pub text: String,
    marks: Vec<(f64, usize)>,
}

impl Sung {
    pub fn push(&mut self, text: &str, time: Option<(f64, f64)>) {
        let from = js_len(&squash(&self.text));
        self.text.push_str(text);
        let Some((start, end)) = time.filter(|(s, e)| s.is_finite() && e.is_finite()) else {
            return;
        };
        if text.trim().is_empty() {
            return;
        }
        // słowa potrafią zachodzić na siebie, a wypełnienie ma tylko jedną krawędź
        let before = self
            .marks
            .len()
            .checked_sub(2)
            .map_or(0.0, |i| self.marks[i].0);
        let start = start.max(before);
        if let Some(last) = self.marks.last_mut() {
            last.0 = last.0.min(start);
        }
        self.marks.push((start, from));
        self.marks
            .push((end.max(start), js_len(&squash(&self.text))));
    }

    /// Jedno „słowo” to po prostu czas całej linii, więc nic nie wnosi.
    pub fn words(self, begin: f64) -> Option<Vec<(f64, usize)>> {
        (self.marks.len() > 2).then(|| self.since(begin))
    }

    /// Chórki wchodzą w środku linii, więc i jedno „słowo” ma własny początek.
    pub fn backing(self, begin: f64) -> Option<Vec<(f64, usize)>> {
        (!self.marks.is_empty()).then(|| self.since(begin))
    }

    fn since(self, begin: f64) -> Vec<(f64, usize)> {
        let at = |t: f64| ((t - begin).max(0.0) * 1000.0).round() / 1000.0;
        self.marks.into_iter().map(|(t, n)| (at(t), n)).collect()
    }
}

/// Kolejne głosy stają na zmianę po lewej i prawej, a chór (grupa) zawsze po lewej.
#[derive(Default)]
struct Voices {
    solo: Vec<String>,
    groups: Vec<String>,
}

impl Voices {
    fn right(&mut self, id: &str) -> bool {
        if self.groups.iter().any(|g| g == id) {
            return false;
        }
        let i = self.solo.iter().position(|v| v == id).unwrap_or_else(|| {
            self.solo.push(id.to_string());
            self.solo.len() - 1
        });
        i % 2 == 1
    }
}

pub(crate) fn parse_lrc(text: &str) -> Vec<Line> {
    // dodatni [offset:] w LRC znaczy, że tekst ma wejść wcześniej
    let offset = re!(r"(?im)^\s*\[offset:\s*([+-]?[0-9]+)\s*\]")
        .captures(text)
        .map(|c| js_num_str(&c[1]))
        .unwrap_or(0.0)
        / 1000.0;
    let words = |s: &str| squash(&re!(r"<[^>]+>").replace_all(s, ""));
    let clock = |m: &regex::Captures| {
        let frac = m.get(3).map_or(0.0, |f| {
            js_num_str(f.as_str()) / 10f64.powi(f.as_str().len() as i32)
        });
        js_num_str(&m[1]) * 60.0 + js_num_str(&m[2]) + frac
    };
    let sung_of = |raw: &str| {
        let mut sung = Sung::default();
        let tags: Vec<_> = re!(r"<([0-9]+):([0-9]+)(?:[.:]([0-9]+))?>")
            .captures_iter(raw)
            .map(|m| (clock(&m), m.get(0).map_or(0..0, |g| g.range())))
            .collect();
        for (i, (start, at)) in tags.iter().enumerate() {
            let next = tags.get(i + 1);
            let part = &raw[at.end..next.map_or(raw.len(), |n| n.1.start)];
            sung.push(part, Some((*start, next.map_or(start + 0.6, |n| n.0))));
        }
        sung
    };
    let mut voices = Voices::default();
    let mut lines: Vec<Line> = Vec::new();
    for row in text.split('\n') {
        let row = row.strip_suffix('\r').unwrap_or(row);
        if let Some(bg) = re!(r"(?i)^\s*\[bg:(.*)\]\s*$").captures(row) {
            if let Some(last) = lines.last_mut() {
                last.bg = Some(words(&bg[1])).filter(|t| !t.is_empty());
                let sung =
                    Some(sung_of(&bg[1])).filter(|s| last.bg.as_deref() == Some(&*squash(&s.text)));
                last.bg_words = sung.and_then(|s| s.backing(last.time + offset));
            }
            continue;
        }
        let stamps: Vec<_> = re!(r"\[([0-9]+):([0-9]+)(?:[.:]([0-9]+))?\]")
            .captures_iter(row)
            .collect();
        if stamps.is_empty() {
            continue;
        }
        let raw = re!(r"\[[^\]]+\]").replace_all(row, "");
        let lyric = words(&raw);
        let voice = re!(r"^(v[0-9]+):\s*").captures(&lyric);
        let right = voice.as_ref().is_some_and(|v| voices.right(&v[1]));
        let lyric = &lyric[voice.map_or(0, |v| v[0].len())..];
        let mut sung = Sung::default();
        // linia powtarzana pod kilkoma czasami ma słowa tylko z pierwszego wykonania
        if stamps.len() == 1 {
            sung = sung_of(&raw);
        }
        let mut sung = (squash(&sung.text) == lyric).then_some(sung);
        for m in stamps {
            let t = clock(&m);
            lines.push(Line {
                words: sung.take().and_then(|s| s.words(t)),
                right,
                ..line((t - offset).max(0.0), lyric)
            });
        }
    }
    normalize_synced(lines)
}

/// Pole YAML w jednej linii; tekst zawinięty albo blokowy to None.
fn yaml_text(v: &str) -> Option<String> {
    let v = v.trim();
    if let Some(q) = v.strip_prefix('\'') {
        return Some(q.strip_suffix('\'')?.replace("''", "'"));
    }
    match v.chars().next() {
        Some('"') => serde_json::from_str(v).ok(),
        Some('|' | '>' | '[' | '{' | '&' | '*' | '!') => None,
        _ if matches!(v, "null" | "~") => Some(String::new()),
        _ => Some(v.to_string()),
    }
}

#[derive(Default)]
struct Timed {
    text: String,
    start: Option<f64>,
    end: Option<f64>,
}

/// Lyricsfile z LRCLIB: YAML z czasem każdego słowa. Zapis inny niż pole na linię oddaje None, wtedy zostaje LRC.
pub(crate) fn parse_lyricsfile(text: &str) -> Option<Vec<Line>> {
    let mut rows: Vec<(Timed, Vec<Timed>)> = Vec::new();
    let mut top = None;
    let body = text.lines().skip_while(|l| l.trim_end() != "lines:");
    for raw in body.skip(1).filter(|l| !l.trim().is_empty()) {
        let body = raw.trim_start();
        let indent = raw.len() - body.len();
        let item = body.strip_prefix("- ");
        if indent == 0 && item.is_none() {
            break;
        }
        let (key, value) = item.unwrap_or(body).split_once(':')?;
        let top = *top.get_or_insert(indent);
        if item.is_some() {
            match rows.last_mut().filter(|_| indent > top) {
                Some((_, words)) => words.push(Timed::default()),
                None => rows.push(Default::default()),
            }
        }
        let (row, words) = rows.last_mut()?;
        let column = indent + 2 * usize::from(item.is_some());
        let to = if column > top + 2 {
            words.last_mut()?
        } else {
            row
        };
        let secs = || Some(js_num_str(value) / 1000.0).filter(|t| t.is_finite());
        match key {
            "text" => to.text = yaml_text(value)?,
            "start_ms" => to.start = secs(),
            "end_ms" => to.end = secs(),
            _ => {}
        }
    }
    let mut lines = Vec::new();
    for (row, words) in rows {
        let Some(t) = row.start else { continue };
        let mut sung = Sung::default();
        for (i, w) in words.iter().enumerate() {
            let next = words.get(i + 1).map_or(row.end, |n| n.start);
            let time = w.start.map(|s| (s, w.end.or(next).unwrap_or(s + 0.6)));
            sung.push(&w.text, time);
        }
        let whole = squash(&sung.text) == squash(&row.text);
        lines.push(Line {
            words: sung.words(t).filter(|_| whole),
            ..line(t, &row.text)
        });
        // koniec śpiewanego wiersza, po nim może zacząć się przerwa instrumentalna
        lines.extend(row.end.filter(|e| *e > t).map(|e| line(e, "")));
    }
    Some(normalize_synced(lines))
}

fn first_set<'a>(vals: &[Option<&'a Value>]) -> Option<&'a Value> {
    vals.iter().copied().flatten().find(|v| !v.is_null())
}

pub(crate) fn parse_richsync(text: &str) -> Vec<Line> {
    let Ok(Value::Array(rows)) = serde_json::from_str::<Value>(text) else {
        return Vec::new();
    };
    let mut lines = Vec::new();
    for row in &rows {
        let time_v = row.get("time");
        let t = match first_set(&[row.get("ts"), time_v.and_then(|t| t.get("total"))]) {
            Some(v) => js_num(Some(v)),
            None => js_num(time_v),
        };
        // pole te to koniec śpiewanej linii, po nim może zacząć się przerwa instrumentalna
        let end = js_num(row.get("te"));
        let mut sung = Sung::default();
        match row.get("l") {
            Some(Value::Array(words)) => {
                for (i, w) in words.iter().enumerate() {
                    let start = t + js_num(w.get("o"));
                    let stop = words.get(i + 1).map_or(end, |n| t + js_num(n.get("o")));
                    let text = js_text(first_set(&[w.get("c"), w.get("text")]));
                    sung.push(&text, Some((start, stop)));
                }
            }
            _ => sung.text = js_text(first_set(&[row.get("x"), row.get("text")])),
        };
        if !t.is_finite() {
            continue;
        }
        lines.push(Line {
            time: t,
            text: sung.text.clone(),
            words: sung.words(t),
            ..Line::default()
        });
        if end.is_finite() && end > t {
            lines.push(line(end, ""));
        }
    }
    normalize_synced(lines)
}

pub(crate) fn parse_mxm_subtitles(text: &str) -> Vec<Line> {
    let Ok(Value::Array(rows)) = serde_json::from_str::<Value>(text) else {
        return Vec::new();
    };
    let mut lines = Vec::new();
    for row in &rows {
        let time_v = row.get("time");
        let t = match first_set(&[time_v.and_then(|t| t.get("total")), row.get("ts")]) {
            Some(v) => js_num(Some(v)),
            None => js_num(time_v),
        };
        if t.is_finite() {
            let text = js_text(first_set(&[row.get("text"), row.get("x")]));
            lines.push(line(t, &text));
        }
    }
    normalize_synced(lines)
}

pub(crate) fn parse_musixmatch_synced(body: &str) -> Vec<Line> {
    let trimmed = body.trim();
    if trimmed.starts_with('[') && trimmed.contains('{') {
        let rich = parse_richsync(trimmed);
        if !rich.is_empty() {
            return rich;
        }
        let mxm = parse_mxm_subtitles(trimmed);
        if !mxm.is_empty() {
            return mxm;
        }
    }
    parse_lrc(body)
}

fn entity(name: &str) -> Option<&'static str> {
    Some(match name {
        "amp" => "&",
        "lt" => "<",
        "gt" => ">",
        "quot" => "\"",
        "apos" => "'",
        "nbsp" => " ",
        _ => return None,
    })
}

fn code_point(n: f64) -> Option<String> {
    if !n.is_finite() || n < 0.0 || n > u32::MAX as f64 {
        return None;
    }
    char::from_u32(n as u32).map(String::from)
}

fn parse_int(digits: &str, radix: u32) -> f64 {
    digits.chars().fold(0.0, |acc, c| {
        acc * f64::from(radix) + f64::from(c.to_digit(radix).unwrap_or(0))
    })
}

pub(crate) fn decode_entities(s: &str) -> String {
    re!(r"(?i)&(#x[0-9a-f]+|#[0-9]+|[a-z]+);")
        .replace_all(s, |c: &regex::Captures| {
            let e = &c[1];
            let decoded = if let Some(num) = e.strip_prefix('#') {
                match num.strip_prefix(['x', 'X']) {
                    Some(hex) => code_point(parse_int(hex, 16)),
                    None => code_point(parse_int(num, 10)),
                }
            } else {
                entity(&e.to_lowercase()).map(String::from)
            };
            decoded.unwrap_or_else(|| c[0].to_string())
        })
        .into_owned()
}

// TTML podaje czas jako 12.3, 12.3s, 1:02.5 albo 0:01:02.5
pub(crate) fn ttml_time(v: Option<&str>) -> Option<f64> {
    let v = v.filter(|v| !v.is_empty())?;
    let s = v.trim();
    let s = s.strip_suffix('s').unwrap_or(s);
    let mut acc = 0.0;
    for part in s.split(':') {
        let x = js_num_str(part);
        if !x.is_finite() {
            return None;
        }
        acc = acc * 60.0 + x;
    }
    Some(acc)
}

fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let at = tag.find(&format!(" {name}=\""))? + name.len() + 3;
    tag[at..].split('"').next()
}

pub(crate) fn parse_ttml(xml: &str) -> Vec<Line> {
    let (head, body) = xml.split_at(xml.find("<body").unwrap_or(0));
    let mut voices = Voices::default();
    for m in re!(r"<ttm:agent(?-u:\b)[^>]*>").find_iter(head) {
        let Some(id) = attr(m.as_str(), "xml:id") else {
            continue;
        };
        match attr(m.as_str(), "type") {
            Some("group") => voices.groups.push(id.to_string()),
            _ => voices.solo.push(id.to_string()),
        }
    }
    let mut lines = Vec::new();
    for m in re!(r"(<p(?-u:\b)[^>]*>)((?s:.)*?)</p>").captures_iter(body) {
        let Some(begin) = ttml_time(attr(&m[1], "begin")) else {
            continue;
        };
        // chórki (x-bg) osobno, bo w jednej linii zlewałyby się z głównym wokalem
        let (mut lead, mut backing) = (Sung::default(), Sung::default());
        let mut bg_depth = 0u32;
        let mut spans: Vec<Option<(f64, f64)>> = Vec::new();
        for tok in re!(r"</?span(?-u:\b)[^>]*>|<br\s*/?>|[^<]+|<[^>]*>").find_iter(&m[2]) {
            let t = tok.as_str();
            if t.starts_with("<span") {
                if bg_depth > 0 || t.contains("x-bg") {
                    bg_depth += 1;
                }
                spans.push(ttml_time(attr(t, "begin")).zip(ttml_time(attr(t, "end"))));
                continue;
            } else if t.starts_with("</span") {
                bg_depth = bg_depth.saturating_sub(1);
                spans.pop();
                continue;
            }
            let text = match t.starts_with('<') {
                true if t.starts_with("<br") => " ".to_string(),
                true => continue,
                false => decode_entities(t),
            };
            let part = if bg_depth > 0 {
                &mut backing
            } else {
                &mut lead
            };
            part.push(&text, spans.iter().rev().copied().flatten().next());
        }
        let (backing, bg_words) = (squash(&backing.text), backing.backing(begin));
        let (lead, words) = (squash(&lead.text), lead.words(begin));
        // linia z samymi chórkami staje się zwykłą, żeby nie zostało po niej puste miejsce
        let (text, bg) = match lead.is_empty() {
            true => (backing, None),
            false => (lead, Some(backing).filter(|b| !b.is_empty())),
        };
        if text.is_empty() {
            continue;
        }
        lines.push(Line {
            time: begin,
            text,
            right: attr(&m[1], "ttm:agent").is_some_and(|a| voices.right(a)),
            bg_words: bg_words.filter(|_| bg.is_some()),
            bg,
            words,
        });
        // pusty wpis na końcu linii pozwala normalize_synced wykryć przerwę instrumentalną
        if let Some(end) = ttml_time(attr(&m[1], "end")) {
            if end > begin {
                lines.push(line(end, ""));
            }
        }
    }
    normalize_synced(lines)
}

// chińskie serwisy wstawiają na początek linijki z autorami, w tekście nie mają czego szukać
fn is_credit(text: &str) -> bool {
    re!(r"(?i)^\s*(作词|作詞|作曲|编曲|編曲|制作人|製作人|监制|監製|混音|母带|母帶|录音|錄音|和声|和聲|吉他|贝斯|鼓|弦乐|出品|发行|發行|OP|SP|词|詞|曲|lyrics?\s*by|written\s*by|composed\s*by|produced\s*by|producer|composer|lyricist|arranged\s*by|mixed\s*by|mastered\s*by)\s*[:：]")
        .is_match(text)
}

// krótka etykieta, dwukropek i nazwisko, np. "Drums：David Stewart"
fn is_label(text: &str) -> bool {
    re!(r"^[^:：]{1,24}\s*[:：]\s*\S").is_match(text)
        && re!(r"[:：]")
            .split(text)
            .next()
            .unwrap_or("")
            .split_whitespace()
            .count()
            <= 4
}

fn is_name_list(text: &str) -> bool {
    let parts: Vec<&str> = text.split('/').collect();
    parts.len() >= 2
        && parts
            .iter()
            .all(|p| re!(r"^\S+( \S+){0,5}$").is_match(p.trim()) && p.trim() == *p)
}

pub(crate) fn strip_credits(lines: Vec<Line>, title: &str) -> Vec<Line> {
    let t = title.trim().to_lowercase();
    let mut head = true;
    lines
        .into_iter()
        .enumerate()
        .filter(|(i, l)| {
            if is_credit(&l.text) {
                return false;
            }
            // pierwsza linijka bywa samym "Tytuł - Wykonawca"
            if *i == 0
                && !t.is_empty()
                && l.text.to_lowercase().starts_with(&t)
                && re!(r"\s[-–]\s").is_match(&l.text)
            {
                return false;
            }
            // blok opisów przed pierwszą prawdziwą linijką tekstu, też sama lista autorów "A/B/C"
            if head && (is_label(&l.text) || is_name_list(&l.text)) {
                return false;
            }
            head = false;
            true
        })
        .map(|(_, l)| l)
        .collect()
}

/// `atob` z JS (bez paddingu, z ignorowaniem bitów na końcu), potem UTF-8.
pub(crate) fn atob(s: &str) -> Option<Vec<u8>> {
    use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};
    const LENIENT: GeneralPurpose = GeneralPurpose::new(
        &base64::alphabet::STANDARD,
        GeneralPurposeConfig::new()
            .with_decode_padding_mode(DecodePaddingMode::Indifferent)
            .with_decode_allow_trailing_bits(true),
    );
    let clean: String = s.chars().filter(|c| !c.is_ascii_whitespace()).collect();
    LENIENT.decode(clean).ok()
}

pub(crate) fn base64_utf8(s: &str) -> Option<String> {
    let clean: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    atob(&clean).map(|b| String::from_utf8_lossy(&b).into_owned())
}

pub(crate) const NAMED_HTML: [(&str, &str); 13] = [
    ("amp", "&"),
    ("lt", "<"),
    ("gt", ">"),
    ("quot", "\""),
    ("apos", "'"),
    ("nbsp", " "),
    ("hellip", "…"),
    ("mdash", "\u{2014}"),
    ("ndash", "–"),
    ("lsquo", "\u{2018}"),
    ("rsquo", "\u{2019}"),
    ("ldquo", "\u{201C}"),
    ("rdquo", "\u{201D}"),
];

/// Wariant z modułu YouTube: trzy przebiegi po kolei, nazwy z szerszej tabeli.
pub(crate) fn decode_html_entities(input: &str) -> String {
    let s = re!(r"(?i)&#x([0-9a-f]+);").replace_all(input, |c: &regex::Captures| {
        code_point(parse_int(&c[1], 16)).unwrap_or_else(|| c[0].to_string())
    });
    let s = re!(r"&#([0-9]+);").replace_all(&s, |c: &regex::Captures| {
        code_point(parse_int(&c[1], 10)).unwrap_or_else(|| c[0].to_string())
    });
    re!(r"(?i)&([a-z]+);")
        .replace_all(&s, |c: &regex::Captures| {
            let name = c[1].to_lowercase();
            NAMED_HTML
                .iter()
                .find(|(n, _)| *n == name)
                .map(|(_, v)| v.to_string())
                .unwrap_or_else(|| c[0].to_string())
        })
        .into_owned()
}

pub(crate) fn parse_vtt(text: &str) -> Vec<Line> {
    let text = text.replace('\r', "");
    let mut lines = Vec::new();
    for block in re!(r"\n\n+").split(&text) {
        let Some(m) =
            re!(r"(?:([0-9]{2}):)?([0-9]{2}):([0-9]{2})[.,]([0-9]{3})\s*-->").captures(block)
        else {
            continue;
        };
        let hours = m.get(1).map_or(0.0, |h| js_num_str(h.as_str()));
        let time = hours * 3600.0
            + js_num_str(&m[2]) * 60.0
            + js_num_str(&m[3])
            + js_num_str(&m[4]) / 1000.0;
        let joined = block
            .split('\n')
            .filter(|l| {
                !l.is_empty()
                    && !l.contains("-->")
                    && *l != "WEBVTT"
                    && !re!(r"^[0-9]+$").is_match(l.trim())
            })
            .collect::<Vec<_>>()
            .join(" ");
        let no_tags = re!(r"<[^>]+>").replace_all(&joined, "");
        let payload = decode_html_entities(&no_tags.replace("&nbsp;", " "));
        let payload = payload.trim();
        if payload.is_empty() || re!(r"^[♪♫*\-_.\s]+$").is_match(payload) {
            continue;
        }
        lines.push(line(time, payload));
    }
    normalize_synced(merge_caption_phrases(lines))
}

pub(crate) fn merge_caption_phrases(lines: Vec<Line>) -> Vec<Line> {
    if lines.len() < 10 {
        return lines;
    }
    let mut gaps: Vec<f64> = lines.windows(2).map(|w| w[1].time - w[0].time).collect();
    gaps.sort_by(f64::total_cmp);
    if gaps[gaps.len() / 2] > 1.05 {
        return lines;
    }
    let mut out = Vec::new();
    let mut buf = String::new();
    let mut start = 0.0;
    for (i, l) in lines.iter().enumerate() {
        let next_gap = lines.get(i + 1).map_or(99.0, |n| n.time - l.time);
        if buf.is_empty() {
            start = l.time;
            buf = l.text.clone();
        } else {
            buf = format!("{buf} {}", l.text);
        }
        let long = js_len(&buf) >= 42 || buf.split(' ').count() >= 8;
        if next_gap > 1.2 || long {
            out.push(line(start, &squash(&buf)));
            buf.clear();
        }
    }
    if !buf.trim().is_empty() {
        out.push(line(start, &squash(&buf)));
    }
    if out.len() >= 4 {
        out
    } else {
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn l(time: f64, text: &str) -> Line {
        line(time, text)
    }

    /// Teksty przychodzą z cudzych serwerów; losowo popsute nie mogą wywrócić programu ani dać czasu, którego nie ma.
    #[test]
    fn broken_lyrics_never_panic_and_always_have_real_times() {
        type Parser = fn(&str) -> Vec<Line>;
        let samples: [(Parser, &str); 5] = [
            (
                parse_lrc,
                "[ti:x]\n[offset:+120]\n[00:01.20]v1: one <00:01.50>two\n[bg: three]\n[00:09.00][01:10]\n[02:00.5]♪",
            ),
            (
                parse_ttml,
                r#"<tt><head><ttm:agent type="group" xml:id="v9"/></head><body><p begin="1.5s" end="0:02.5" ttm:agent="v1"><span>a</span> <span ttm:role="x-bg"><span>b</span></span><br/>&#x41;&amp;</p><p begin="0:00:09">c</p></body></tt>"#,
            ),
            (
                parse_vtt,
                "WEBVTT\n\n1\n00:01.000 --> 00:02.000\n<c>one</c> &#39;&nbsp;\n\n01:00:03,500 --> 01:00:04.000\n♪\n\n00:05.000 --> x\ntwo",
            ),
            (
                parse_musixmatch_synced,
                r#"[{"ts":1.5,"te":2,"l":[{"c":"a","o":0},{"text":"b"}],"x":"ab"},{"time":{"total":12.5},"text":"c"}]"#,
            ),
            (parse_mxm_subtitles, r#"[{"time":{"total":1},"text":"a"},{"time":null,"x":"b"}]"#),
        ];
        let digits = "9".repeat(400);
        let junk = [
            "[",
            "]",
            "<",
            ">",
            "</",
            "\"",
            ":",
            ".",
            "-",
            "-1",
            "&#x",
            ";",
            "\r",
            "\n\n",
            "null",
            "1e999",
            "NaN",
            "♪",
            "ą",
            "\u{202e}",
            "🎵",
            "<p begin=\"",
            "</p>",
            "<span x-bg>",
            "-->",
            "[offset:-",
            &digits,
        ];
        // stałe ziarno: nieudany przebieg da się powtórzyć
        let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
        let mut pick = move |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % n as u64) as usize
        };
        for (parser, sample) in samples {
            assert!(!parser(sample).is_empty(), "{sample}");
            for _ in 0..3000 {
                let mut text: Vec<char> = sample.chars().collect();
                for _ in 0..=pick(6) {
                    let at = pick(text.len() + 1);
                    let end = (at + pick(12)).min(text.len());
                    match pick(3) {
                        0 => drop(text.drain(at..end)),
                        1 => drop(text.splice(at..at, junk[pick(junk.len())].chars())),
                        _ => {
                            let copy = text[at..end].to_vec();
                            let to = pick(text.len() + 1);
                            text.splice(to..to, copy);
                        }
                    }
                }
                let text: String = text.into_iter().collect();
                for l in parser(&text) {
                    assert!(l.time.is_finite() && !l.text.is_empty(), "{l:?} z {text:?}");
                }
            }
        }
    }

    #[test]
    fn lrc_written_for_a_file_reads_back_the_same() {
        let lines = vec![line(0.0, "a"), line(65.256, "b\nc"), line(3601.5, "")];
        let lrc = as_lrc(&lines);
        assert_eq!(lrc, "[00:00.00]a\n[01:05.26]b c\n[60:01.50]");
        let back = parse_lrc(&lrc);
        assert_eq!(back[0].text, "a");
        assert!((back[1].time - 65.26).abs() < 0.001 && back[1].text == "b c");
    }

    #[test]
    fn lrc_turns_a_blank_stamp_before_a_long_solo_into_a_break() {
        let lrc =
            "[00:10.00]before the solo\n[00:13.00]\n[00:45.00]after\n[00:47.00] \n[00:49.00]next";
        assert_eq!(
            parse_lrc(lrc),
            vec![
                l(10.0, "before the solo"),
                l(13.0, "♪"),
                l(45.0, "after"),
                l(49.0, "next")
            ]
        );
        assert_eq!(
            parse_lrc("[00:01.00]one\n[00:02.00]two\n[00:04.00]♪"),
            vec![l(1.0, "one"), l(2.0, "two"), l(4.0, "♪")]
        );
    }

    #[test]
    fn a_lyricsfile_keeps_the_time_of_every_word_in_both_common_layouts() {
        let flat = "version: '1.0'\nmetadata:\n  title: x\nlines:\n- text: It's: a day\n  start_ms: 1000\n  \
            end_ms: 3000\n  words:\n  - text: 'It''s: '\n    start_ms: 1100\n  - text: \"a \"\n    start_ms: 1500\n    \
            end_ms: 1700\n  - text: day\n    start_ms: 2000\n- text: two\n  start_ms: 9000\nplain: |-\n  - text: no\n";
        let nested = "lines:\n  - text: \"It's: a day\"\n    start_ms: 1000\n    words:\n      - text: \"It's: \"\n        \
            start_ms: 1100\n      - text: \"a \"\n        start_ms: 1500\n        end_ms: 1700\n      - text: day\n        \
            start_ms: 2000\n    end_ms: 3000\n  - text: two\n    start_ms: 9000\n";
        let sung = vec![(0.1, 0), (0.5, 5), (0.5, 5), (0.7, 7), (1.0, 7), (2.0, 11)];
        let want = [
            Line {
                words: Some(sung),
                ..line(1.0, "It's: a day")
            },
            line(3.0, "♪"),
            line(9.0, "two"),
        ];
        assert_eq!(parse_lyricsfile(flat).unwrap(), want);
        assert_eq!(parse_lyricsfile(nested).unwrap(), want);
        let other = flat.replace("text: two", "text: >-");
        assert_eq!(parse_lyricsfile(&other), None);
        let torn = flat.replace("text: day\n    start", "text: night\n    start");
        assert_eq!(
            parse_lyricsfile(&torn).unwrap()[0],
            line(1.0, "It's: a day")
        );
    }

    #[test]
    fn lrc_joins_duet_lines_and_applies_the_offset_tag() {
        assert_eq!(
            parse_lrc("[offset:+500]\n[00:05.00]me\n[00:05.00]you\n[00:07.00]us"),
            vec![l(4.5, "me / you"), l(6.5, "us")]
        );
        assert_eq!(parse_lrc("[00:27.39]x\r\n[01:02]y")[1], l(62.0, "y"));
        assert_eq!(parse_lrc("[00:27.39]x")[0].time, 27.39);
    }

    #[test]
    fn richsync_line_end_starts_a_break() {
        let body = r#"[{"ts":1,"te":3,"x":"first"},{"ts":20,"te":22,"x":"second"}]"#;
        assert_eq!(
            parse_richsync(body),
            vec![
                l(1.0, "first"),
                l(3.0, "♪"),
                l(20.0, "second"),
                l(22.0, "♪")
            ]
        );
        let words = r#"[{"ts":"2.5","l":[{"c":"wo"},{"c":"rd"}]}]"#;
        assert_eq!(parse_richsync(words), vec![l(2.5, "word")]);
        assert!(parse_richsync("not json").is_empty());
    }

    #[test]
    fn musixmatch_body_falls_back_from_json_to_lrc() {
        let subs =
            r#"[{"text":"line one","time":{"total":1.5}},{"text":"line two","time":{"total":3}}]"#;
        assert_eq!(
            parse_musixmatch_synced(subs),
            vec![l(1.5, "line one"), l(3.0, "line two")]
        );
        assert_eq!(
            parse_musixmatch_synced("[00:01.00]one"),
            vec![l(1.0, "one")]
        );
    }

    #[test]
    fn ttml_reads_every_time_format() {
        assert_eq!(ttml_time(Some("27.395")), Some(27.395));
        assert_eq!(ttml_time(Some("27.395s")), Some(27.395));
        assert!((ttml_time(Some("3:21.570")).unwrap() - 201.57).abs() < 1e-9);
        assert_eq!(ttml_time(Some("0:01:02.5")), Some(62.5));
        assert_eq!(ttml_time(Some("x")), None);
        assert_eq!(ttml_time(None), None);
    }

    #[test]
    fn ttml_joins_word_spans_and_keeps_background_vocals_apart() {
        let xml = r#"<tt><body><div><p begin="27.395" end="28.9"><span begin="27.395">line</span> <span begin="27.5">one</span></p><p begin="30.1"><span>t</span><span>wo</span> <span ttm:role="x-bg"><span>(ooh)</span></span> &amp; more</p><p begin="31">  </p></div></body></tt>"#;
        assert_eq!(
            parse_ttml(xml),
            vec![
                l(27.395, "line one"),
                Line {
                    bg: Some("(ooh)".into()),
                    ..l(30.1, "two & more")
                }
            ]
        );
    }

    #[test]
    fn ttml_puts_the_second_singer_on_the_right_and_the_choir_on_the_left() {
        let p = |t: u32, agent: &str| {
            format!(r#"<p begin="{t}" ttm:agent="{agent}"><span>{agent}</span></p>"#)
        };
        let body: String = [(1, "v1"), (2, "v2"), (3, "v1000"), (4, "v2"), (5, "v3")]
            .map(|(t, a)| p(t, a))
            .concat();
        let xml = format!(
            r#"<tt><head><metadata><ttm:agent type="person" xml:id="v1"><ttm:name type="full">A</ttm:name></ttm:agent><ttm:agent type="person" xml:id="v2"/><ttm:agent type="group" xml:id="v1000"/></metadata></head><body><div>{body}<p begin="6"><span ttm:role="x-bg"><span>(la)</span></span></p></div></body></tt>"#
        );
        let got = parse_ttml(&xml);
        let right: Vec<bool> = got.iter().map(|l| l.right).collect();
        assert_eq!(right, [false, true, false, true, false, false]);
        assert_eq!(got[5], l(6.0, "(la)"));
    }

    #[test]
    fn lrc_reads_voice_marks_and_backing_lines() {
        let lrc = "[00:01.00]v1: <00:01.00>one <00:01.50>two\n[bg: <00:02.00>(ooh)]\n[00:03.00]v2:three\n[00:05.00]v8 engine: loud";
        assert_eq!(
            parse_lrc(lrc),
            vec![
                Line {
                    bg: Some("(ooh)".into()),
                    words: Some(vec![(0.0, 0), (0.5, 3), (0.5, 3), (1.1, 7)]),
                    bg_words: Some(vec![(1.0, 0), (1.6, 5)]),
                    ..l(1.0, "one two")
                },
                Line {
                    right: true,
                    ..l(3.0, "three")
                },
                l(5.0, "v8 engine: loud")
            ]
        );
    }

    #[test]
    fn ttml_marks_the_gap_after_a_line_end_as_a_break() {
        let xml = r#"<tt><body><p begin="10" end="12">verse</p><p begin="40" end="42">chorus</p></body></tt>"#;
        assert_eq!(
            parse_ttml(xml),
            vec![
                l(10.0, "verse"),
                l(12.0, "♪"),
                l(40.0, "chorus"),
                l(42.0, "♪")
            ]
        );
    }

    #[test]
    fn credits_and_title_header_are_removed() {
        let lines = vec![
            l(0.0, "Made Up Song - Some Artist"),
            l(1.0, "作词 : Someone"),
            l(2.0, "Lyrics by：Someone Else"),
            l(3.0, "Drums：A Drummer"),
            l(4.0, "Background Vocals : Someone"),
            l(5.0, "Ann Beth Cora Dana Example/Bob Example/Cy Example"),
            l(27.0, "line one"),
            l(40.0, "Note: line two"),
        ];
        assert_eq!(
            strip_credits(lines, "Made Up Song"),
            vec![l(27.0, "line one"), l(40.0, "Note: line two")]
        );
    }

    #[test]
    fn base64_decodes_utf8_and_tolerates_missing_padding() {
        let enc = base64::engine::general_purpose::STANDARD.encode("[00:01.00]你好");
        assert_eq!(base64_utf8(&enc).as_deref(), Some("[00:01.00]你好"));
        assert_eq!(atob("YWI").as_deref(), Some(&b"ab"[..]));
        assert!(base64_utf8("%%%").is_none());
    }

    #[test]
    fn entities_decode_like_the_browser() {
        assert_eq!(
            decode_entities("a &amp; b &#65;&#x42; &bogus;"),
            "a & b AB &bogus;"
        );
        assert_eq!(decode_html_entities("x&hellip;&NDASH;&#x1F600;"), "x…–😀");
    }

    const VTT: &str = "WEBVTT\n\n00:00:00.000 --> 00:00:02.000\nraz\n\n00:00:02.000 --> 00:00:04.000\ndwa\n\n00:00:04.000 --> 00:00:06.000\n<c>trzy</c>\n\n2\n00:06.000 --> 00:08.000\ncztery &amp; pięć\n\n00:00:09.000 --> 00:00:10.000\n♪\n";

    #[test]
    fn vtt_reads_cues_and_skips_music_notes() {
        assert_eq!(
            parse_vtt(VTT),
            vec![
                l(0.0, "raz"),
                l(2.0, "dwa"),
                l(4.0, "trzy"),
                l(6.0, "cztery & pięć")
            ]
        );
    }

    #[test]
    fn fast_caption_fragments_merge_into_phrases() {
        let words: Vec<Line> = (0..36).map(|i| l(f64::from(i) * 0.5, "word")).collect();
        let merged = merge_caption_phrases(words);
        assert_eq!(merged.len(), 5);
        assert_eq!(merged[0].text, "word word word word word word word word");
        assert_eq!(merged[1].time, 4.0);
        assert_eq!(merged[4].text, "word word word word");
        let slow: Vec<Line> = (0..12).map(|i| l(f64::from(i) * 3.0, "word")).collect();
        assert_eq!(merge_caption_phrases(slow.clone()), slow);
    }

    #[test]
    fn words_keep_their_times_in_every_format() {
        let rich = r#"[{"ts":10.0,"te":12.0,"l":[{"c":"made","o":0},{"c":" ","o":0.5},{"c":"up","o":0.6}]}]"#;
        assert_eq!(
            parse_richsync(rich)[0].words,
            Some(vec![(0.0, 0), (0.5, 4), (0.6, 4), (2.0, 7)])
        );
        let ttml = r#"<tt><body><p begin="5.0" end="8.0"><span begin="5.0" end="5.4">Wa</span><span begin="5.4" end="6.0">ter</span> <span begin="6.5" end="7.0">&amp; air</span><span ttm:role="x-bg"><span begin="7.0" end="7.5">(echo)</span></span></p></body></tt>"#;
        let got = &parse_ttml(ttml)[0];
        assert_eq!(
            (got.text.as_str(), got.bg.as_deref()),
            ("Water & air", Some("(echo)"))
        );
        assert_eq!(
            got.words,
            Some(vec![
                (0.0, 0),
                (0.4, 2),
                (0.4, 2),
                (1.0, 5),
                (1.5, 5),
                (2.0, 11)
            ])
        );
        let lrc = "[offset:500]\n[00:10.00]v1: <00:10.00>made <00:10.50>up <00:11.00>words<00:11.40>\n[00:20.00]plain";
        let got = parse_lrc(lrc);
        assert_eq!((got[0].time, got[0].text.as_str()), (9.5, "made up words"));
        assert_eq!(
            got[0].words.as_deref().map(|w| (w.len(), w[5])),
            Some((6, (1.4, 13)))
        );
        assert_eq!(got[1].words, None);
    }

    #[test]
    fn overlapping_words_never_run_backwards() {
        let mut s = Sung::default();
        s.push("one ", Some((1.0, 3.0)));
        s.push("two ", Some((2.0, 2.5)));
        s.push("three", Some((1.5, 4.0)));
        assert_eq!(
            s.words(1.0),
            Some(vec![
                (0.0, 0),
                (1.0, 3),
                (1.0, 3),
                (1.0, 7),
                (1.0, 7),
                (3.0, 13)
            ])
        );
        let mut one = Sung::default();
        one.push("whole line", Some((1.0, 3.0)));
        assert_eq!(one.words(1.0), None);
    }

    #[test]
    fn two_voices_at_once_lose_word_times() {
        let words = Some(vec![(0.0, 0), (1.0, 3), (1.0, 3), (2.0, 7)]);
        let l = |text: &str| Line {
            words: words.clone(),
            ..line(1.0, text)
        };
        assert_eq!(
            normalize_synced(vec![l("one two"), l("six ten")])[0].words,
            None
        );
    }
}
